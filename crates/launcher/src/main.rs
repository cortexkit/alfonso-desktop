//! Opens Alfonso on Windows and Linux. The Start menu entry or the desktop
//! file runs this small program rather than the app itself. It asks the
//! CortexKit daemon to start the app (`app.open`), because there the daemon
//! recognises a running app as the signed Alfonso app (its `operator_app`
//! stamp) only when the daemon started that process itself. The daemon
//! verifies the app at its built-in install path before starting it; once
//! connected, the app asks the daemon whether it was recognised.
//!
//! Right after login the daemon may still be starting, so the launcher asks
//! again for a few seconds while there is no daemon to take the request. It
//! also asks again while the daemon puts a new version of the app in place.
//!
//! When the daemon won't start the app, the launcher starts the copy beside
//! itself directly: the daemon may have been stopped, or may not start apps on
//! this computer yet. A copy started that way is simply not recognised, so
//! its actions keep the daemon's confirmation prompt. It starts it only when
//! the daemon certainly isn't starting one: no daemon to ask, the request
//! never sent, or a refusal. A request that went out with no answer may
//! already be starting the app, so then it asks the person to try again
//! rather than risk a second copy (the app also exits when another copy is
//! running). The launcher never works around two refusals: the installed app
//! failing the daemon's checks, since that copy may have been altered, and a
//! new version being put in place just then, since the copy beside the
//! launcher is what is being replaced.
//!
//! When the daemon says that Alfonso is already running, its window comes
//! forward on Windows. On Linux, and where no window came forward, the person
//! is told that it's open (`lib.rs`, which the app uses for the same).
//!
//! The launcher holds no authority of its own, so it connects as any local
//! program does. macOS needs no launcher: the app opens from the Dock, and
//! the daemon there answers `app.open` with `app_open_not_used`.

#![cfg_attr(windows, windows_subsystem = "windows")]

use std::path::PathBuf;
use std::process::{Command, ExitCode, Stdio};
use std::time::Duration;

// Named so that the linker takes its functions into the program.
#[cfg(target_os = "linux")]
use alfonso_older_glibc as _;

use alfonso_launcher::{OpenCopy, Shown, show_running_alfonso};
use subc_client_rs::{
    AppOpenError, AppOpenReply, AppOpenStatus, CallError, ConsumerOptions, SubcConsumer,
};

/// The name the daemon knows Alfonso by, the same as in its `operator_app`
/// stamp.
const APP: &str = "alfonso-desktop";

/// The name the person knows it by.
const APP_NAME: &str = "Alfonso";

/// The app's file beside the launcher, as the release archives and CortexKit's
/// setup name it.
const APP_FILE: &str = if cfg!(windows) {
    "Alfonso.exe"
} else {
    "alfonso-desktop"
};

/// The daemon's refusal while a new version of the app is being put in
/// place. Its message says so and asks to try again in a moment.
const UPDATING: &str = "app_updating";

/// The daemon's refusal when the installed app failed its checks.
const FAILED_CHECKS: &str = "app_verification_failed";

/// How long the launcher asks again while there is no daemon to take the
/// request. Somebody who opens Alfonso right after login waits this long at
/// most before it opens. The daemon isn't started from here: when it is
/// missing for longer, the person stopped it, and the app then offers to start
/// it.
const PATIENCE: Duration = Duration::from_secs(5);

/// The pause between two of those requests.
const PAUSE: Duration = Duration::from_millis(250);

/// How long the launcher asks again while a new version is being put in
/// place, which takes a few seconds, and the pause between two requests.
const UPDATE_PATIENCE: Duration = Duration::from_secs(60);
const UPDATE_PAUSE: Duration = Duration::from_secs(1);

/// What the launcher does after asking the daemon.
#[derive(Debug, PartialEq, Eq)]
enum Next {
    /// The daemon started the app, so its window is on its way.
    Done,
    /// The app was running already, so show the person where it is.
    AlreadyOpen(Option<u32>),
    /// Start the app beside the launcher, for this reason.
    StartHere(String),
    /// Start nothing, and tell the person why.
    Stop(String),
}

/// What to do after the daemon's answer to `app.open`.
fn next(answer: Result<AppOpenReply, AppOpenError>) -> Next {
    match answer {
        // A status newer than this launcher still means the daemon took the
        // request, so starting a second copy here would be wrong.
        Ok(reply) => match reply.status {
            AppOpenStatus::Launched | AppOpenStatus::Unknown(_) => Next::Done,
            AppOpenStatus::AlreadyRunning => {
                Next::AlreadyOpen((reply.pid != 0).then_some(reply.pid))
            }
        },
        Err(AppOpenError::Refused { code, message }) if code == FAILED_CHECKS => {
            Next::Stop(format!(
                "Alfonso wasn’t opened: the installed copy failed the CortexKit service’s \
                 checks ({message}). Install Alfonso again."
            ))
        }
        Err(AppOpenError::Refused { code, message }) if code == UPDATING => Next::Stop(message),
        Err(AppOpenError::Refused { code, message })
            if matches!(code.as_str(), "app_no_desktop" | "app_ended_at_start") =>
        {
            Next::Stop(message)
        }
        Err(AppOpenError::Refused { code, message }) => {
            Next::StartHere(format!("Subconscious didn’t start it: {message} ({code})"))
        }
        Err(AppOpenError::Call(CallError::NotSent(cause))) => {
            Next::StartHere(format!("the request never reached Subconscious: {cause}"))
        }
        Err(error) => Next::Stop(format!(
            "Alfonso may already be opening: the CortexKit service didn’t answer ({error}). If \
             it doesn’t appear, open it again."
        )),
    }
}

/// How one request to the daemon ended.
enum Asked {
    /// The daemon has the request, or may have it: this is final.
    Answered(Result<AppOpenReply, AppOpenError>),
    /// The request certainly never went out, for this reason. Asking again
    /// can't start a second copy.
    NotThere(String),
}

async fn ask() -> Asked {
    match SubcConsumer::connect_default(ConsumerOptions::default()).await {
        Ok(consumer) => match consumer.app_open(APP).await {
            Err(AppOpenError::Call(CallError::NotSent(cause))) => {
                Asked::NotThere(format!("the request never reached Subconscious: {cause}"))
            }
            answer => Asked::Answered(answer),
        },
        Err(error) => Asked::NotThere(format!("no daemon to ask: {error}")),
    }
}

/// Asks with `ask` until the daemon has the request, for [`PATIENCE`] at most,
/// and through an update of the app, for [`UPDATE_PATIENCE`] at most. A refused
/// request started nothing, so repeating it can't open a second copy.
async fn ask_until_taken<F: Future<Output = Asked>>(mut ask: impl FnMut() -> F) -> Next {
    let begun = tokio::time::Instant::now();
    loop {
        let (otherwise, patience, pause) = match ask().await {
            Asked::Answered(answer) => {
                let updating =
                    matches!(&answer, Err(AppOpenError::Refused { code, .. }) if code == UPDATING);
                let next = next(answer);
                if !updating {
                    return next;
                }
                (next, UPDATE_PATIENCE, UPDATE_PAUSE)
            }
            Asked::NotThere(why) => (Next::StartHere(why), PATIENCE, PAUSE),
        };
        if begun.elapsed() + pause > patience {
            return otherwise;
        }
        tokio::time::sleep(pause).await;
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    match ask_until_taken(ask).await {
        Next::Done => {}
        Next::AlreadyOpen(pid) => show_running_app(pid),
        Next::StartHere(why) => {
            eprintln!("alfonso-launcher: starting Alfonso directly, since {why}");
            if let Err(error) = start_here() {
                tell(&format!("Alfonso couldn’t be opened: {error}."));
                return ExitCode::FAILURE;
            }
        }
        Next::Stop(why) => {
            tell(&why);
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}

/// The app's program file, which stands beside the launcher.
fn app_file() -> std::io::Result<PathBuf> {
    Ok(std::env::current_exe()?.with_file_name(APP_FILE))
}

/// Brings the running app's window forward, or tells the person it's open.
fn show_running_app(pid: Option<u32>) {
    let shown = show_running_alfonso(
        OpenCopy {
            name: APP_NAME,
            program: &app_file().unwrap_or_default(),
            bundle_id: None,
        },
        pid,
    );
    if shown == Shown::Told {
        eprintln!(
            "alfonso-launcher: {}. {}",
            alfonso_launcher::title(APP_NAME),
            alfonso_launcher::text(APP_NAME)
        );
    }
}

/// Starts the app beside the launcher, with no arguments and no console,
/// and leaves it running when the launcher exits.
fn start_here() -> std::io::Result<()> {
    let mut command = Command::new(app_file()?);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        // DETACHED_PROCESS and CREATE_NEW_PROCESS_GROUP: no console, and not
        // ended with the launcher.
        command.creation_flags(0x0000_0008 | 0x0000_0200);
    }
    command.spawn().map(|_| ())
}

/// Tells the person why Alfonso didn't open. On Windows the launcher has no
/// console, so this is a message box. On Linux it is a desktop notification,
/// since nobody reads what a program from the applications menu prints, unless
/// the person started the launcher in a terminal and reads it there. It is
/// printed either way: a script, or a computer without a notification service,
/// would otherwise see a launcher that ends without a word.
fn tell(text: &str) {
    #[cfg(windows)]
    alfonso_launcher::message_box(APP_NAME, text, alfonso_launcher::MB_ICONERROR);
    #[cfg(target_os = "linux")]
    tell_with(
        text,
        std::io::IsTerminal::is_terminal(&std::io::stderr()),
        |text| eprintln!("{text}"),
        |title, text| alfonso_launcher::post_and_wait(APP_NAME, title, text),
    );
    #[cfg(not(any(windows, target_os = "linux")))]
    eprintln!("alfonso-launcher: {text}");
}

/// [`tell`] on Linux, with what it knows and uses of the system passed in:
/// whether standard error is a terminal, what prints a line there, and what
/// shows a notification's title and text.
#[cfg(any(target_os = "linux", test))]
fn tell_with(
    text: &str,
    in_terminal: bool,
    print: impl FnOnce(&str),
    notify: impl FnOnce(&str, &str),
) {
    print(&format!("alfonso-launcher: {text}"));
    if !in_terminal {
        notify(APP_NAME, text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(name: &str) -> serde_json::Value {
        let text = match name {
            "launched" => include_str!("../../../fixtures/app-open-v1/launched.json"),
            "already_running" => include_str!("../../../fixtures/app-open-v1/already_running.json"),
            "app_open_not_used" => {
                include_str!("../../../fixtures/app-open-v1/app_open_not_used.json")
            }
            "app_open_disabled" => {
                include_str!("../../../fixtures/app-open-v1/app_open_disabled.json")
            }
            "app_updating" => {
                include_str!("../../../fixtures/app-open-v1/app_updating.json")
            }
            "app_unknown" => include_str!("../../../fixtures/app-open-v1/app_unknown.json"),
            "app_not_installed" => {
                include_str!("../../../fixtures/app-open-v1/app_not_installed.json")
            }
            "app_verification_failed" => {
                include_str!("../../../fixtures/app-open-v1/app_verification_failed.json")
            }
            "app_no_desktop" => include_str!("../../../fixtures/app-open-v1/app_no_desktop.json"),
            "app_ended_at_start" => {
                include_str!("../../../fixtures/app-open-v1/app_ended_at_start.json")
            }
            _ => panic!("unknown app.open sample: {name}"),
        };
        serde_json::from_str(text).unwrap()
    }

    /// The daemon's answer in sample `name`, as the client returns it.
    fn answer(name: &str) -> Result<AppOpenReply, AppOpenError> {
        let sample = sample(name);
        match sample.get("reply") {
            Some(reply) => Ok(serde_json::from_value(reply.clone()).unwrap()),
            None => Err(AppOpenError::Refused {
                code: sample["error"]["code"].as_str().unwrap().into(),
                message: sample["error"]["message"].as_str().unwrap().into(),
            }),
        }
    }

    /// What the person sees after the daemon took the request: nothing more
    /// than the app opening, unless it was open already.
    #[test]
    fn only_an_app_that_already_ran_is_shown_or_told_of() {
        let newer = || {
            let mut reply = sample("launched")["reply"].clone();
            reply["status"] = "a_status_from_the_future".into();
            Ok(serde_json::from_value(reply).unwrap())
        };
        let no_pid = || {
            let mut reply = sample("already_running")["reply"].clone();
            reply["pid"] = 0.into();
            Ok(serde_json::from_value(reply).unwrap())
        };
        for (answer, came, saw) in [
            (answer("launched"), true, None),
            (answer("launched"), false, None),
            (newer(), true, None),
            (newer(), false, None),
            (
                answer("already_running"),
                true,
                Some((Some(4242), Shown::CameForward)),
            ),
            (
                answer("already_running"),
                false,
                Some((Some(4242), Shown::Told)),
            ),
            (no_pid(), true, Some((None, Shown::CameForward))),
        ] {
            let case = format!("{answer:?}, came forward: {came}");
            let shown = match next(answer) {
                Next::Done => None,
                Next::AlreadyOpen(pid) => Some((
                    pid,
                    alfonso_launcher::show_with(APP_NAME, || came, |_, _| ()),
                )),
                other => panic!("{case}: {other:?}"),
            };
            assert_eq!(shown, saw, "{case}");
        }
    }

    #[test]
    fn a_refused_launch_starts_the_copy_beside_the_launcher() {
        for name in [
            "app_open_not_used",
            "app_open_disabled",
            "app_unknown",
            "app_not_installed",
        ] {
            assert!(matches!(next(answer(name)), Next::StartHere(_)), "{name}");
        }
    }

    #[test]
    fn only_a_request_that_never_went_out_starts_the_copy_here() {
        let cause = || Box::new(std::io::Error::other("the connection closed"));
        let never_sent = AppOpenError::Call(CallError::NotSent(cause()));
        assert!(matches!(next(Err(never_sent)), Next::StartHere(_)));
        // The daemon may have it and be starting the app.
        let unknown = AppOpenError::Call(CallError::OutcomeUnknown(cause()));
        assert!(matches!(next(Err(unknown)), Next::Stop(_)));
    }

    /// Asks as `main` does, with `last` as the answer once the daemon has
    /// missed `missing` requests. Returns what the launcher does, how often it
    /// asked and how long it took.
    async fn asked(
        missing: usize,
        last: impl Fn() -> Result<AppOpenReply, AppOpenError>,
    ) -> (Next, usize, Duration) {
        let (count, begun) = (std::cell::Cell::new(0), tokio::time::Instant::now());
        let next = ask_until_taken(|| {
            count.set(count.get() + 1);
            let asked = if count.get() > missing {
                Asked::Answered(last())
            } else {
                Asked::NotThere("no daemon to ask".into())
            };
            async { asked }
        })
        .await;
        (next, count.get(), begun.elapsed())
    }

    #[tokio::test(start_paused = true)]
    async fn a_daemon_that_is_still_starting_opens_the_app_itself() {
        let (next, count, waited) = asked(8, || answer("launched")).await;
        assert_eq!((next, count), (Next::Done, 9));
        assert_eq!(waited, PAUSE * 8);
    }

    #[tokio::test(start_paused = true)]
    async fn without_a_daemon_the_copy_here_starts_after_five_seconds() {
        let (next, count, waited) = asked(usize::MAX, || unreachable!()).await;
        assert_eq!(next, Next::StartHere("no daemon to ask".into()));
        assert_eq!(count, 21);
        assert_eq!(waited, PATIENCE);
    }

    /// Whatever else the daemon says ends the wait: a refusal isn't asked
    /// again, and neither is a request that may be starting the app already.
    #[tokio::test(start_paused = true)]
    async fn an_answered_or_unanswered_request_is_never_repeated() {
        let unknown = || {
            let cause = Box::new(std::io::Error::other("the connection closed"));
            Err(AppOpenError::Call(CallError::OutcomeUnknown(cause)))
        };
        let (next, count, _) = asked(1, unknown).await;
        assert!(matches!(next, Next::Stop(_)), "{next:?}");
        assert_eq!(count, 2);
        for name in ["app_open_disabled", "app_verification_failed"] {
            assert_eq!(asked(0, || answer(name)).await.1, 1, "{name}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn an_update_is_waited_out_and_the_new_version_opened() {
        let begun = tokio::time::Instant::now();
        let mut count = 0;
        let next = ask_until_taken(|| {
            count += 1;
            let name = if count > 7 {
                "launched"
            } else {
                "app_updating"
            };
            async move { Asked::Answered(answer(name)) }
        })
        .await;
        assert_eq!((next, count), (Next::Done, 8));
        assert_eq!(begun.elapsed(), UPDATE_PAUSE * 7);
    }

    /// The copy beside the launcher is the one being replaced.
    #[tokio::test(start_paused = true)]
    async fn an_update_that_never_ends_starts_nothing_and_tells_the_daemons_sentence() {
        let (next, count, waited) = asked(0, || answer("app_updating")).await;
        let sentence = sample("app_updating")["error"]["message"].clone();
        assert_eq!(next, Next::Stop(sentence.as_str().unwrap().into()));
        assert_eq!((count, waited), (61, UPDATE_PATIENCE));
    }

    /// Started from the applications menu, the launcher has nobody who reads
    /// what it prints.
    #[test]
    fn a_reason_reaches_the_person_by_the_way_they_can_see() {
        let Next::Stop(why) = next(answer("app_verification_failed")) else {
            panic!("no reason to tell");
        };
        for in_terminal in [false, true] {
            let (mut printed, mut notified) = (None, None);
            tell_with(
                &why,
                in_terminal,
                |line| printed = Some(line.to_owned()),
                |title, text| notified = Some((title.to_owned(), text.to_owned())),
            );
            let expected = (
                Some(format!("alfonso-launcher: {why}")),
                (!in_terminal).then(|| ("Alfonso".to_owned(), why.clone())),
            );
            assert_eq!(
                (printed, notified),
                expected,
                "in a terminal: {in_terminal}"
            );
        }
    }

    /// The names under which the release archives carry the app, and
    /// CortexKit's setup installs it, beside the launcher.
    #[test]
    fn the_app_beside_the_launcher_has_the_name_its_archive_gives_it() {
        let name = app_file().unwrap();
        let name = name.file_name().unwrap().to_str().unwrap();
        if cfg!(windows) {
            assert_eq!(name, "Alfonso.exe");
        } else {
            assert_eq!(name, "alfonso-desktop");
            let packed = include_str!("../../../script/release/package-unix-archives.sh");
            assert!(packed.contains(&format!("\"$source/{name}\" \"$source/alfonso-launcher\"")));
        }
    }

    #[test]
    fn an_installed_copy_that_failed_the_checks_is_never_started() {
        let Next::Stop(why) = next(answer("app_verification_failed")) else {
            panic!("a copy that failed Subconscious's checks was started");
        };
        assert!(why.contains("Install Alfonso again"), "{why}");
    }

    #[test]
    fn app_open_shows_the_desktop_and_early_exit_refusals_without_starting_again() {
        for name in ["app_no_desktop", "app_ended_at_start"] {
            let recording = sample(name);
            assert_eq!(recording["error"]["code"], name);
            assert_eq!(
                next(answer(name)),
                Next::Stop(recording["error"]["message"].as_str().unwrap().into()),
                "{name}"
            );
        }
    }
}
