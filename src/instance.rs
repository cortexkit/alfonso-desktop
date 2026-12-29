//! Classifies window runs and claims the per-user lock for a live window.

use std::{fs::File, path::PathBuf, sync::OnceLock, time::Duration};

use alfonso_core::instance::{self, Claim};
use alfonso_launcher::{OpenCopy, Shown};

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Run {
    looks_only: bool,
    headless_or_scripted: bool,
    desktop: bool,
    sample: bool,
    review: bool,
    /// Drawn for a picture of one chat or pane (`--alone`, `--pane`).
    pictures: bool,
    /// The installer has its own identity ([`instance::is_setup_program`])
    /// and no desktop integration.
    setup: bool,
    /// The person's own live window, the regular app's or the setup
    /// program's: it may claim its lock and start `ck`.
    own_window: bool,
}

static RUN: OnceLock<Run> = OnceLock::new();

pub(crate) fn has_script_args() -> bool {
    std::env::args_os().any(|arg| {
        arg == "--window-script"
            || arg == "--scene"
            || arg.to_str().is_some_and(|arg| {
                arg.starts_with("--window-script=") || arg.starts_with("--scene=")
            })
    })
}

/// `--check-start`: say whether a window could open on this system, and open
/// none.
#[cfg(target_os = "linux")]
pub(crate) fn only_checks_start() -> bool {
    std::env::args_os()
        .skip(1)
        .any(|arg| arg == "--check-start")
}

impl Run {
    pub(crate) fn start(sample: bool) -> Self {
        *RUN.get_or_init(|| {
            let setup = instance::is_setup_program();
            let pictures =
                !setup && std::env::args_os().any(|arg| arg == "--alone" || arg == "--pane");
            Self::classify(
                sample,
                rune::tooling::is_headless(),
                has_script_args(),
                cfg!(any(test, feature = "test-support")),
                instance::is_review_copy(),
            )
            .with_pictures(pictures)
            .with_setup(setup)
        })
    }

    pub(crate) fn classify(
        sample: bool,
        headless: bool,
        scripted: bool,
        testing: bool,
        review: bool,
    ) -> Self {
        let headless_or_scripted = headless || scripted;
        let looks_only = headless_or_scripted || review;
        let own_window = !sample && !looks_only && !testing;
        Self {
            looks_only,
            headless_or_scripted,
            desktop: own_window,
            sample,
            review,
            pictures: false,
            setup: false,
            own_window,
        }
    }

    /// This run as the setup program's, when `setup`. The setup program
    /// takes no part in what the regular app does on the desktop: its
    /// notifications, its presence, its account and its keys.
    pub(crate) fn with_setup(mut self, setup: bool) -> Self {
        self.setup = setup;
        self.desktop &= !setup;
        self
    }

    pub(crate) fn is_setup(self) -> bool {
        self.setup
    }

    /// The folder of the regular app's saved files (its pages, windows,
    /// drafts and settings), which the setup program neither reads nor
    /// writes: it has none.
    pub(crate) fn saved_files<T>(self, folder: Option<T>) -> Option<T> {
        folder.filter(|_| !self.setup)
    }

    pub(crate) fn clock(self, testing: bool) -> crate::scene_clock::Clock {
        self.clock_with(testing, crate::state::now_ms)
    }

    pub(crate) fn clock_with(self, testing: bool, wall: fn() -> i64) -> crate::scene_clock::Clock {
        crate::scene_clock::Clock::new(self.sample && (!self.has_real_window() || testing), wall)
    }

    /// Fixed at startup. A scene can replace the model it draws, but that
    /// cannot change whether this run will connect to the daemon.
    pub(crate) fn uses_sample_data(self) -> bool {
        self.sample
    }

    pub(crate) fn read_live<T>(self, start: impl FnOnce() -> T) -> Option<T> {
        (!self.uses_sample_data()).then(start)
    }

    pub(crate) fn current() -> Self {
        RUN.get().copied().unwrap_or_default()
    }

    pub(crate) fn for_window(sample: bool) -> Self {
        RUN.get()
            .copied()
            .unwrap_or_else(|| Self::classify(sample, false, false, true, false))
    }

    pub(crate) fn looks_only(self) -> bool {
        self.looks_only
    }

    /// A run drawn for a picture of one chat or pane. It may still send,
    /// but it changes its page in memory only, so it writes neither the
    /// window file nor the views file.
    pub(crate) fn draws_pictures(self) -> bool {
        self.pictures
    }

    pub(crate) fn with_pictures(mut self, pictures: bool) -> Self {
        self.pictures = pictures;
        self
    }

    /// A window for a person to look at, rather than a script to drive or render.
    pub(crate) fn has_real_window(self) -> bool {
        !self.headless_or_scripted
    }

    pub(crate) fn window_title(self) -> &'static str {
        if self.setup {
            instance::SETUP_NAME
        } else if self.review {
            "Alfonso Review"
        } else {
            instance::APP_NAME
        }
    }

    /// Claims the lock, keeps the log and starts `ck` only for the person's
    /// own live window, in the regular app and the setup program alike.
    pub(crate) fn own_window<T>(self, start: impl FnOnce() -> T) -> Option<T> {
        self.own_window.then(start)
    }

    /// Runs the regular app's desktop integration only for the person's own
    /// live window.
    pub(crate) fn desktop<T>(self, start: impl FnOnce() -> T) -> Option<T> {
        self.desktop.then(start)
    }

    /// Open the account and key stores only for the person's own live window.
    pub(crate) fn account<T>(self, open: impl FnOnce() -> T) -> Option<T> {
        self.desktop.then(open)
    }
}

/// Makes this run the only copy, when it is the person's own live window. The
/// caller keeps the file open for the whole run. While another copy holds the
/// lock, this waits a few seconds for it. `Err` means that the other copy still
/// runs and the person has been shown it, so this one leaves. It passes no data
/// to the running copy.
pub(crate) fn only_copy(run: Run) -> Result<Option<File>, ()> {
    only_copy_with(
        run,
        || wait_at(instance::lock_place(), std::thread::sleep),
        || show_open_copy(run),
    )
}

/// [`only_copy`] with the wait for the lock and what the person is shown
/// passed in. A script, a picture or a scene reaches neither.
fn only_copy_with(
    run: Run,
    wait: impl FnOnce() -> Option<Claim>,
    show: impl FnOnce(),
) -> Result<Option<File>, ()> {
    run.own_window(|| settle(wait()).inspect_err(|()| show()))
        .unwrap_or(Ok(None))
}

fn wait_at(place: Option<(PathBuf, String)>, pause: impl FnMut(Duration)) -> Option<Claim> {
    let (dir, name) = place?;
    Some(instance::claim_with_patience(
        || instance::claim(&dir, &name),
        pause,
    ))
}

/// Brings the running copy's window forward, or tells the person it's open.
fn show_open_copy(run: Run) {
    let shown = alfonso_launcher::show_open_copy(OpenCopy {
        name: run.window_title(),
        // Without the file no window is found, and the person is told.
        program: &std::env::current_exe().unwrap_or_default(),
        bundle_id: instance::bundle_id().as_deref(),
    });
    alfonso_core::log_line!(
        "{}",
        match shown {
            Shown::CameForward => "the running copy was brought forward",
            Shown::Told => "no window came forward, so the person was told that it's already open",
        }
    );
}

/// Tries for the lock once and shows the person nothing. For a run that ends
/// before it has a window and only wants to know whether it may write the log.
#[cfg(target_os = "linux")]
pub(crate) fn claim() -> Result<Option<File>, ()> {
    claim_at(instance::lock_place())
}

#[cfg(any(test, target_os = "linux"))]
fn claim_at(place: Option<(PathBuf, String)>) -> Result<Option<File>, ()> {
    settle(place.map(|(dir, name)| instance::claim(&dir, &name)))
}

/// What the claim means for this copy: it runs, with the lock where there is
/// one to hold, or it leaves.
fn settle(claim: Option<Claim>) -> Result<Option<File>, ()> {
    match claim {
        Some(Claim::Held(file)) => Ok(Some(file)),
        Some(Claim::Taken) => {
            alfonso_core::log_line!("another copy of Alfonso is running, so this one exits");
            Err(())
        }
        Some(Claim::Untried(error)) => {
            alfonso_core::log_line!("couldn't check for another running copy: {error}");
            Ok(None)
        }
        None => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{App, Options};
    use alfonso_core::clock::Zone;

    fn review_window() -> Run {
        Run::classify(false, false, false, false, true)
    }

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("alfonso-review-{name}-{}", std::process::id()));
            std::fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_review_window_is_real_but_may_not_write() {
        for (headless, scripted) in [(false, false), (true, false), (false, true), (true, true)] {
            let ordinary = Run::classify(false, headless, scripted, false, false);
            assert_eq!(ordinary.has_real_window(), !headless && !scripted);
            assert_eq!(ordinary.looks_only(), headless || scripted);
            assert_eq!(ordinary.window_title(), "Alfonso");
            for sample in [false, true] {
                for testing in [false, true] {
                    let review = Run::classify(sample, headless, scripted, testing, true);
                    assert_eq!(review.has_real_window(), ordinary.has_real_window());
                    assert!(review.looks_only());
                    assert_eq!(review.desktop(|| ()), None);
                    assert_eq!(review.window_title(), "Alfonso Review");
                }
            }
        }
    }

    #[test]
    fn a_review_window_gate_never_authorizes_a_write() {
        use alfonso_core::gate::{DWELL, Operation, Press};

        let run = review_window();
        let mut app = App::with_clock(Options::default(), None, run, run.clock_with(false, || 7));
        let now = crate::gate::now(&app);
        app.windows
            .first_mut()
            .gate
            .set_active(0, true, now - DWELL);
        let operation = Operation {
            kind: "ask.answer",
            target: "an ask".into(),
            choice: "Yes".into(),
        };
        assert!(
            !app.allows_press(crate::state::FIRST, "Answer", &operation, Press::Direct),
            "the review window authorized a write"
        );
    }

    #[test]
    fn a_review_copy_never_claims_an_instance_lock() {
        let dir = Scratch::new("lock");
        let place = || Some((dir.0.clone(), "running.lock".into()));
        let ordinary = Run::classify(false, false, false, false, false);
        assert!(
            review_window().desktop(|| claim_at(place())).is_none(),
            "the review copy tried to claim a lock before the ordinary copy"
        );
        let held = ordinary.desktop(|| claim_at(place())).unwrap().unwrap();
        assert!(held.is_some(), "the ordinary copy held the lock");
        assert!(
            review_window().desktop(|| claim_at(place())).is_none(),
            "the review copy tried to claim an already held lock"
        );
    }

    #[test]
    fn a_review_window_reports_no_presence_and_raises_no_notifications() {
        let run = review_window();
        let presence = run.desktop(crate::presence::Look::default);
        let mut posted = false;
        run.desktop(|| posted = true);
        assert!(
            presence.is_none() && !posted,
            "the review window started presence or notifications"
        );
    }

    #[test]
    fn a_review_copy_never_opens_the_account_or_key_store() {
        let mut opened = false;
        review_window().account(|| opened = true);
        assert!(
            !opened,
            "the review copy reached the account and key opener"
        );
    }

    #[test]
    fn a_review_window_reads_settings_but_cannot_save_them() {
        use alfonso_core::{appearance, drafts};

        let dir = Scratch::new("settings");
        let views_path = dir.0.join("views.json");
        let appearance_path = dir.0.join(appearance::FILE);
        let views = br#"{"views":[],"rail_open":false}"#;
        let appearance = br#"{"accent":"violet"}"#;
        std::fs::write(&views_path, views).unwrap();
        std::fs::write(&appearance_path, appearance).unwrap();
        let run = review_window();
        let mut app = App::with_clock(
            Options::default(),
            Some(&dir.0),
            run,
            run.clock_with(false, || 7),
        );
        assert!(
            !*app.windows.first().rail_open,
            "the review window must read saved views"
        );
        assert_eq!(app.palette.accent, appearance::Accent::Violet);

        *app.windows.first_mut().rail_open = true;
        crate::pages::save(&mut app);
        app.drafts.set_text("chat", "An unsent thought".into());
        app.drafts
            .flush_pending(app.windows.first().gate.looks_only());
        app.pick_accent(appearance::Accent::Blue);
        assert_eq!(app.palette.accent, appearance::Accent::Blue);
        assert_eq!(
            std::fs::read(&views_path).unwrap(),
            views,
            "the review window saved views.json"
        );
        assert!(
            !dir.0.join(drafts::FILE).exists(),
            "the review window saved drafts.json"
        );
        assert_eq!(
            std::fs::read(&appearance_path).unwrap(),
            appearance,
            "the review window saved appearance.json"
        );
    }

    #[test]
    fn a_review_window_reads_live_data_and_keeps_the_real_clock() {
        let run = review_window();
        assert_eq!(run.read_live(|| "live source"), Some("live source"));
        let clock = run.clock_with(false, || 7);
        assert_eq!(clock.now(), 7);
        assert!(matches!(clock.zone(), Zone::Local));
        assert!(
            run.looks_only(),
            "the review window must read live without becoming writable"
        );
    }

    #[test]
    fn the_setup_program_keeps_to_its_own_lock_and_none_of_the_apps_services() {
        let app = Run::classify(false, false, false, false, false);
        let setup = app.with_setup(true);
        assert!(setup.is_setup() && !app.is_setup());
        assert_eq!(setup.window_title(), "Alfonso Setup");
        assert_eq!(app.with_setup(false).window_title(), "Alfonso");
        // It claims a lock, keeps a log and starts `ck` as the app does.
        assert_eq!(setup.own_window(|| 1), Some(1));
        assert_eq!(app.own_window(|| 1), Some(1));
        // Notifications, presence, the account and the keys stay the app's.
        assert_eq!(setup.desktop(|| 1), None);
        assert_eq!(setup.account(|| 1), None);
        assert_eq!(app.desktop(|| 1), Some(1));
        // The app's saved files are not its to read or write.
        assert_eq!(setup.saved_files(Some("folder")), None);
        assert_eq!(app.saved_files(Some("folder")), Some("folder"));
        // A script or a picture run of it starts nothing either.
        for (headless, scripted) in [(true, false), (false, true)] {
            let run = Run::classify(false, headless, scripted, false, false).with_setup(true);
            assert_eq!(run.own_window(|| 1), None);
            assert!(run.looks_only());
        }
    }

    #[test]
    fn a_look_only_sample_run_pins_utc_and_starts_no_source() {
        for (headless, scripted) in [(true, false), (false, true)] {
            let run = Run::classify(true, headless, scripted, false, false);
            let clock = run.clock_with(false, || panic!("the sample drew from the real clock"));
            assert!(clock.is_pinned());
            assert!(matches!(clock.zone(), Zone::Utc));
            assert_eq!(clock.now(), 1_792_843_200_000);
            assert_eq!(
                run.read_live(|| panic!("the sample started a live source")),
                None::<()>
            );
        }
        let window = Run::classify(true, false, false, false, false).clock_with(false, || 7);
        assert_eq!(
            window.now(),
            7,
            "a window on the sample keeps the running clock"
        );
        assert!(matches!(window.zone(), Zone::Local));
    }

    #[test]
    fn a_look_only_live_run_starts_its_source_and_keeps_the_real_clock() {
        // A windowless live script may choose its page with --scene or leave it out.
        for named_scene in [false, true] {
            let run = Run::classify(false, true, named_scene, false, false);
            assert!(run.looks_only());
            assert_eq!(run.read_live(|| "live source"), Some("live source"));
            let clock = run.clock_with(false, || 7);
            assert_eq!(clock.now(), 7);
            assert!(matches!(clock.zone(), Zone::Local));
        }
    }

    #[test]
    fn presence_and_instance_are_not_started_for_a_snapshot_sample_or_test() {
        let modes = [
            Run::classify(false, true, false, false, false),
            Run::classify(true, false, false, false, false),
            Run::classify(false, false, false, true, false),
        ];
        for mode in modes {
            assert!(
                mode.desktop(|| panic!("non-live run tried to start desktop services"))
                    .is_none()
            );
        }
        assert_eq!(
            Run::classify(false, false, false, false, false).desktop(|| 1),
            Some(1)
        );
    }

    #[test]
    fn scripted_window_reports_no_presence_and_claims_no_instance_lock() {
        let mode = Run::classify(false, false, true, false, false);
        assert!(mode.looks_only());
        let mut reports = Vec::new();
        let mut claims = Vec::new();
        mode.desktop(|| claims.push(()));
        mode.desktop(|| reports.push("active"));
        assert!(reports.is_empty(), "the script reported presence");
        assert!(claims.is_empty(), "the script claimed the instance lock");
    }

    #[test]
    fn a_script_never_opens_the_desktop_account_store() {
        let scripted = Run::classify(false, false, true, false, false);
        let mut opened = 0;
        scripted.account(|| opened += 1);
        assert_eq!(opened, 0, "a scripted window reached the account opener");
        for offline in [
            Run::classify(true, false, false, false, false),
            Run::classify(false, true, false, false, false),
            Run::classify(false, false, false, true, false),
        ] {
            assert!(offline.account(|| ()).is_none());
        }
        assert_eq!(
            Run::classify(false, false, false, false, false).account(|| 1),
            Some(1)
        );
    }

    #[test]
    fn the_desktop_claims_only_one_lock_and_refuses_a_second_copy() {
        let root =
            std::env::temp_dir().join(format!("alfonso-desktop-lock-{}", std::process::id()));
        let (_, name) = instance::lock_place().expect("a lock directory for the test user");
        // Cargo runs the test executable outside a macOS bundle.
        assert_eq!(name, "running.lock");
        let place = || Some((root.clone(), name.clone()));
        let first = claim_at(place()).expect("first copy").expect("held lock");
        assert_eq!(
            std::fs::read_dir(&root)
                .unwrap()
                .map(|entry| entry.unwrap().file_name())
                .collect::<Vec<_>>(),
            ["running.lock"],
            "the desktop should claim only the configured lock"
        );
        assert!(claim_at(place()).is_err(), "the second copy must leave");
        drop(first);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_script_a_picture_or_a_scene_waits_for_no_lock_and_shows_no_window() {
        let all = [false, true];
        let mut own = 0;
        for sample in all {
            for headless in all {
                for scripted in all {
                    for testing in all {
                        for review in all {
                            let run = Run::classify(sample, headless, scripted, testing, review);
                            for run in [run, run.with_setup(true)] {
                                if !(sample || headless || scripted || testing || review) {
                                    own += 1;
                                    continue;
                                }
                                let started = only_copy_with(
                                    run,
                                    || panic!("{run:?} tried for the lock"),
                                    || panic!("{run:?} asked for the open copy's window"),
                                );
                                assert!(matches!(started, Ok(None)), "{run:?}");
                            }
                        }
                    }
                }
            }
        }
        assert_eq!(own, 2, "only the app's and the setup program's own window");
    }

    #[test]
    fn a_start_shows_the_open_copy_only_while_that_copy_holds_the_lock() {
        let own = Run::classify(false, false, false, false, false);
        let file = || File::open(std::env::current_exe().unwrap()).unwrap();
        let no_folder = || std::io::Error::other("no folder");
        // What the wait came to, whether this copy opens, and whether the
        // person is shown the open one.
        for (wait, opens, shows) in [
            (Some(Claim::Held(file())), true, false),
            (Some(Claim::Untried(no_folder())), true, false),
            (None, true, false),
            (Some(Claim::Taken), false, true),
        ] {
            let case = format!("{wait:?}");
            let mut shown = false;
            let started = only_copy_with(own, || wait, || shown = true);
            assert_eq!((started.is_ok(), shown), (opens, shows), "{case}");
        }
    }

    #[test]
    fn of_two_copies_started_at_once_one_opens_and_the_other_shows_it() {
        let dir = Scratch::new("two-at-once");
        let own = Run::classify(false, false, false, false, false);
        let together = std::sync::Barrier::new(2);
        let start = || {
            together.wait();
            let mut shown = false;
            let started = only_copy_with(
                own,
                || wait_at(Some((dir.0.clone(), "running.lock".into())), |_| ()),
                || shown = true,
            );
            // Neither lets go before the other has its answer.
            together.wait();
            (matches!(started, Ok(Some(_))), shown)
        };
        let mut ends = std::thread::scope(|scope| {
            let other = scope.spawn(start);
            [start(), other.join().unwrap()]
        });
        ends.sort_unstable();
        // Whether each opened, and whether it showed the other.
        assert_eq!(ends, [(false, true), (true, false)]);
    }

    #[test]
    fn the_desktop_can_open_if_the_lock_cannot_be_tried() {
        let not_a_folder = std::env::current_exe().unwrap();
        assert!(not_a_folder.is_file());
        assert!(matches!(
            claim_at(Some((not_a_folder, "running.lock".into()))),
            Ok(None)
        ));
        assert!(matches!(claim_at(None), Ok(None)));
    }
}
