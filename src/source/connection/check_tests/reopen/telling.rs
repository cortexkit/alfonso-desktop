//! What the person is told once the window is gone, for everything a request
//! to open the installed copy can come to.

use super::*;
use crate::placement::last_step::Next;

const CLOSED: &str = "Alfonso closed but couldn’t open again. Open it from your apps.";
const IN_DOUBT: &str = "Alfonso may already be opening: CortexKit didn’t answer. If it doesn’t \
                        appear, open it again.";

fn pressed() -> LastStep {
    let last = LastStep::default();
    last.follow_with(Next::OpenInstalled);
    last
}

/// Everything told by the last step of a copy whose request a Subconscious
/// that acts out `script` gets, and how many requests that were.
fn told(script: Script, limits: Limits) -> (Vec<String>, usize) {
    let daemon = Daemon::start(script);
    let last = pressed();
    let mut told = Vec::new();
    // The process calls its last step a second time in a run with no window.
    for _ in 0..2 {
        last.finish(
            || dial(daemon.file(), DEFAULT_CALL_TIMEOUT),
            limits,
            |sentence| told.push(sentence),
        );
    }
    let asked = daemon.held().requests(OPEN).len();
    (told, asked)
}

fn answering(open: Reply) -> Script {
    Script {
        open,
        ..Script::new(neither(), launch("ready_release"))
    }
}

#[test]
fn each_outcome_is_told_once_or_not_at_all() {
    // Subconscious took the request. What it did then isn't known here, and
    // nothing is claimed.
    for status in ["launched", "already_running", "a status of a later version"] {
        let reply = Reply::Body(json!({"op": OPEN, "status": status, "pid": 4242}));
        assert_eq!(told(answering(reply), PATIENT), (vec![], 1), "{status}");
    }

    let failed_checks = format!(
        "Alfonso wasn’t opened: CortexKit couldn’t confirm that the installed copy is genuine \
         ({RAW}). Install Alfonso again."
    );
    for (code, sentence) in [
        ("app_verification_failed", failed_checks.as_str()),
        ("app_not_installed", CLOSED),
        ("app_open_disabled", CLOSED),
        ("a code of a later version", CLOSED),
    ] {
        let outcome = told(answering(Reply::Refuse(code)), PATIENT);
        assert_eq!(outcome, (vec![sentence.into()], 1), "{code}");
    }

    // The request arrived, so the copy may well be opening.
    let cut = Script {
        cut: Some(Cut::At(OPEN)),
        ..answering(Reply::Never)
    };
    let unreadable = answering(Reply::Body(json!({"op": OPEN, "status": 7})));
    for (script, error) in [
        (cut, "request outcome unknown: "),
        (unreadable, "failed to decode app.open: "),
    ] {
        let (told, asked) = told(script, PATIENT);
        let [sentence] = &told[..] else {
            panic!("{told:?}");
        };
        let start = format!("Alfonso may already be opening: CortexKit didn’t answer ({error}");
        assert!(sentence.starts_with(&start), "{sentence}");
        assert!(
            sentence.ends_with("). If it doesn’t appear, open it again."),
            "{sentence}"
        );
        assert_eq!(asked, 1);
    }
}

#[test]
fn a_connection_that_fails_or_takes_too_long_is_told_as_not_opening() {
    let mut told = Vec::new();
    let nowhere = private_folder().join("nothing.json");
    pressed().finish(
        || dial(nowhere, DEFAULT_CALL_TIMEOUT),
        PATIENT,
        |sentence| told.push(sentence),
    );
    let started = Instant::now();
    let limits = Limits {
        connection: SHORT,
        ..PATIENT
    };
    pressed().finish(std::future::pending, limits, |sentence| told.push(sentence));
    assert!(started.elapsed() >= SHORT && started.elapsed() < LIMIT);
    assert_eq!(told, [CLOSED, CLOSED]);
}

#[test]
fn an_answer_that_takes_too_long_is_told_as_perhaps_opening() {
    let started = Instant::now();
    let limits = Limits {
        answer: SHORT,
        ..PATIENT
    };
    assert_eq!(
        told(answering(Reply::Never), limits),
        (vec![IN_DOUBT.into()], 1)
    );
    assert!(started.elapsed() >= SHORT && started.elapsed() < LIMIT);
}

/// The person's own ordinary quit.
#[test]
fn a_quit_no_press_asked_for_tells_nothing() {
    LastStep::default().finish(
        || async { panic!("connected") },
        PATIENT,
        |sentence| panic!("{sentence}"),
    );
}

/// The app's real way of telling, in a process of its own that ends right
/// after, as the app does. On macOS there is none.
#[cfg(any(target_os = "linux", windows))]
mod process {
    use super::*;
    use crate::placement::last_step::telling;
    use std::fs::File;
    use std::process::{Child, Command, Stdio};

    #[cfg(target_os = "linux")]
    mod notified;
    #[cfg(windows)]
    mod shown;

    /// How the child is to run, as words.
    const AS: &str = "ALFONSO_TEST_REOPEN_AS";
    /// How long telling may take, which is the app's own limit.
    const TELLING: Duration = Duration::from_secs(2);
    /// What a busy computer may add to a limit. Without a limit nothing here
    /// would ever end.
    const SLACK: Duration = Duration::from_secs(6);
    const NEW_COPY: &str = "the first line of the new copy\n";

    /// What becomes of the lines on the child's standard error.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Errors {
        Kept,
        /// A pipe that is full and that nobody reads.
        Stuck,
        /// A pipe whose reader is gone.
        Gone,
    }

    #[derive(Clone, Copy, Debug)]
    struct Case {
        /// It holds the lock, and so has a log file.
        locked: bool,
        /// Its log file has no room for another line.
        full: bool,
        errors: Errors,
        /// Subconscious refuses the request, or never answers it, and then
        /// the child waits for [`SHORT`].
        answered: bool,
    }

    const CASE: Case = Case {
        locked: true,
        full: false,
        errors: Errors::Kept,
        answered: true,
    };

    impl Case {
        fn sentence(self) -> &'static str {
            if self.answered { CLOSED } else { IN_DOUBT }
        }

        /// The longest from the request to the telling.
        fn answer(self) -> Duration {
            if self.answered { Duration::ZERO } else { SHORT }
        }
    }

    /// A copy of the app that has quit, for the tests below.
    #[test]
    #[ignore = "run only by another test, as a child process"]
    fn a_copy_that_tells() {
        let folder = PathBuf::from(std::env::var_os(CHILD).expect("the folder to work in"));
        let words = std::env::var(AS).expect("how to run");
        let is = |word: &str| words.split(' ').any(|held| held == word);
        let last = pressed();
        if is("locked") {
            let Claim::Held(lock) = claim(&folder.join("lock"), LOCK) else {
                panic!("the lock is free");
            };
            log::to_file(&folder.join("app.log")).unwrap();
            if is("full") {
                // Room for its own time and name, and not for a sentence.
                let long = usize::try_from(log::MOST_BYTES).unwrap() - 60;
                alfonso_core::log_line!("{}", "x".repeat(long));
            }
            last.keep(Some(lock), Some(log::background().expect("the writer")));
        }
        if is("stuck") {
            fill_standard_error();
            if is("locked") {
                // The log's writer is stuck as well, then.
                alfonso_core::log_line!("a line nobody can write");
            }
        }
        let limits = Limits {
            answer: if is("unanswered") { SHORT } else { LIMIT },
            ..PATIENT
        };
        last.finish(
            || dial(folder.join("connection.json"), LIMIT),
            limits,
            telling::tell,
        );
        // Nothing the test harness still says may wait for standard error.
        std::process::exit(0);
    }

    /// Writes until a write no longer ends, and leaves that one waiting.
    fn fill_standard_error() {
        use std::io::Write as _;
        #[cfg(unix)]
        use std::os::fd::AsFd as _;
        #[cfg(windows)]
        use std::os::windows::io::AsHandle as _;

        #[cfg(unix)]
        let own = std::io::stderr().as_fd().try_clone_to_owned().unwrap();
        #[cfg(windows)]
        let own = std::io::stderr().as_handle().try_clone_to_owned().unwrap();
        let written = Arc::new(AtomicUsize::new(0));
        let count = written.clone();
        std::thread::spawn(move || {
            let mut pipe = File::from(own);
            while pipe.write_all(b".").is_ok() {
                count.fetch_add(1, Ordering::SeqCst);
            }
        });
        let mut before = 0;
        loop {
            std::thread::sleep(Duration::from_millis(200));
            let now = written.load(Ordering::SeqCst);
            if now > 0 && now == before {
                return;
            }
            before = now;
        }
    }

    /// The copy that quit, seen from outside. As its request arrives, a new
    /// copy takes the lock and sets the log aside.
    struct Quit {
        child: Child,
        case: Case,
        daemon: Daemon,
        asked: Arc<Mutex<Option<(Instant, Claim)>>>,
    }

    impl Drop for Quit {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    impl Quit {
        fn start(case: Case, with: impl FnOnce(&Daemon, &mut Command)) -> Self {
            let daemon = Daemon::start(answering(if case.answered {
                Reply::Refuse("app_not_installed")
            } else {
                Reply::Never
            }));
            let asked = Arc::new(Mutex::new(None));
            let (folder, seen) = (daemon.folder.clone(), asked.clone());
            daemon.held().script.on_open = Some(Arc::new(move || {
                let new_copy = claim(&folder.join("lock"), LOCK);
                if case.locked {
                    let log = folder.join("app.log");
                    std::fs::rename(&log, log::previous(&log)).unwrap();
                    std::fs::write(&log, NEW_COPY).unwrap();
                }
                *seen.lock().unwrap() = Some((Instant::now(), new_copy));
            }));
            let words = [
                (case.locked, "locked"),
                (case.full, "full"),
                (case.errors == Errors::Stuck, "stuck"),
                (!case.answered, "unanswered"),
            ];
            let words: Vec<&str> = words
                .into_iter()
                .filter_map(|(is, word)| is.then_some(word))
                .collect();
            let said = File::create(daemon.folder.join("child.txt")).unwrap();
            let errors = File::create(daemon.folder.join("errors.txt")).unwrap();
            let mut command = Command::new(std::env::current_exe().unwrap());
            command
                .args([
                    "--exact",
                    "source::connection::check_tests::reopen::telling::process::a_copy_that_tells",
                    "--ignored",
                    "--nocapture",
                ])
                .env(CHILD, &daemon.folder)
                .env(AS, words.join(" "))
                .stdin(Stdio::null())
                .stdout(said)
                .stderr(if case.errors == Errors::Kept {
                    Stdio::from(errors)
                } else {
                    Stdio::piped()
                });
            with(&daemon, &mut command);
            let mut child = command.spawn().unwrap();
            if case.errors == Errors::Gone {
                drop(child.stderr.take());
            }
            Self {
                child,
                case,
                daemon,
                asked,
            }
        }

        /// Runs `look` until it gives something, or fails once `until` passed.
        #[track_caller]
        fn wait<T>(
            &mut self,
            what: &str,
            until: Instant,
            mut look: impl FnMut(&mut Self) -> Option<T>,
        ) -> T {
            loop {
                if let Some(seen) = look(self) {
                    return seen;
                }
                assert!(
                    Instant::now() < until,
                    "{what}, {:?}: {}",
                    self.case,
                    self.read("child.txt")
                );
                std::thread::sleep(Duration::from_millis(5));
            }
        }

        /// When its request arrived, which was after it had given up the lock.
        #[track_caller]
        fn asked(&mut self) -> Instant {
            let until = Instant::now() + 3 * LIMIT;
            self.wait("no request came", until, |quit| {
                // Looked at first: a child that asks and ends within one round
                // has asked by the time this sees its end.
                let ended = quit.child.try_wait().unwrap().is_some();
                let asked = quit.asked.lock().unwrap();
                let Some((at, new_copy)) = asked.as_ref() else {
                    assert!(!ended, "it ended early");
                    return None;
                };
                assert!(matches!(new_copy, Claim::Held(_)), "{new_copy:?}");
                Some(*at)
            })
        }

        /// Waits for its end, which has to come by `until`.
        #[track_caller]
        fn ends_by(&mut self, until: Instant) {
            let status = self.wait("it didn't end in time", until, |quit| {
                quit.child.try_wait().unwrap()
            });
            assert!(status.success(), "{}", self.read("child.txt"));
            assert_eq!(self.daemon.held().requests(OPEN).len(), 1);
        }

        fn read(&self, name: &str) -> String {
            std::fs::read_to_string(self.daemon.folder.join(name)).unwrap_or_default()
        }

        /// How often the sentence stands in its own log, which the new copy
        /// set aside, and on standard error. The new copy's log and folder
        /// hold only what that copy put there.
        #[track_caller]
        fn logged(&self) -> (usize, usize) {
            let times = |name: &str| self.read(name).matches(self.case.sentence()).count();
            if self.case.locked {
                assert_eq!(self.read("app.log"), NEW_COPY);
            } else {
                assert!(!self.daemon.folder.join("app.log").exists());
            }
            assert!(!self.daemon.folder.join("app.previous.2.log").exists());
            (times("app.previous.log"), times("errors.txt"))
        }
    }
}
