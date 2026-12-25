//! A folder of its own for each test, holding a copy of the stand-in
//! renderer and the script it follows, and a viewer whose results a test
//! can wait for.

use alfonso_pdf_client::{Outcome, Service, Viewer};
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

/// The stand-in renderer Cargo built for these tests.
const FAKE: &str = env!("CARGO_BIN_EXE_alfonso-pdf-fake-renderer");

/// A deadline no run that should succeed comes near, even on a busy machine.
pub const LONG: Duration = Duration::from_secs(30);

/// A deadline short enough for tests that wait it out.
pub const SHORT: Duration = Duration::from_secs(1);

/// The longest a test waits for a result before failing.
const PATIENCE: Duration = Duration::from_secs(60);

/// The renderer's file name, as the app installs it.
pub fn renderer_name() -> String {
    format!("alfonso-desktop-pdf{}", std::env::consts::EXE_SUFFIX)
}

pub struct Scratch {
    dir: tempfile::TempDir,
    pub program: PathBuf,
}

impl Scratch {
    /// A folder with the stand-in renderer following `script`.
    pub fn new(script: &str) -> Self {
        let scratch = Self::empty();
        scratch.install();
        scratch.script(script);
        scratch
    }

    /// A folder where the renderer would go, with nothing in it.
    pub fn empty() -> Self {
        // Beside Cargo's build, so the stand-in can be linked rather than
        // copied: a copy being written while another test starts a program
        // could be held open by that program and refuse to run.
        let dir = tempfile::Builder::new()
            .prefix("pdf-client-")
            .tempdir_in(env!("CARGO_TARGET_TMPDIR"))
            .expect("a scratch folder");
        let program = dir.path().join(renderer_name());
        Self { dir, program }
    }

    /// Puts the stand-in renderer in place.
    pub fn install(&self) {
        if fs::hard_link(FAKE, &self.program).is_err() {
            fs::copy(FAKE, &self.program).expect("copy the stand-in renderer");
        }
    }

    pub fn script(&self, script: &str) {
        fs::write(self.path().join("fake-script"), script).expect("write the script");
    }

    pub fn path(&self) -> &Path {
        self.dir.path()
    }

    pub fn service(&self, deadline: Duration) -> Service {
        Service::with_renderer(&self.program, deadline)
    }

    /// The lines the stand-ins added to `log`, in order.
    pub fn log(&self) -> Vec<String> {
        fs::read_to_string(self.path().join("log"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    /// The lines the stand-ins added to `trace` as each began and ended,
    /// in order: what a failing test shows of how its renderers ended.
    pub fn trace(&self) -> Vec<String> {
        fs::read_to_string(self.path().join("trace"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    /// What the stand-in wrote to `report`.
    pub fn report(&self) -> String {
        fs::read_to_string(self.path().join("report")).expect("the stand-in's report")
    }

    /// How many stand-ins that ran `alive` are still running: each holds
    /// the lock on its own file until it ends. The probe takes a shared
    /// lock, so it never makes a stand-in probing at the same moment see a
    /// file as held.
    pub fn alive(&self) -> usize {
        fs::read_dir(self.path())
            .expect("list the scratch folder")
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().starts_with("alive-"))
            .filter(|entry| {
                File::open(entry.path())
                    .is_ok_and(|f| matches!(f.try_lock_shared(), Err(fs::TryLockError::WouldBlock)))
            })
            .count()
    }

    /// How many stand-ins ran `alive` at all.
    pub fn started(&self) -> usize {
        self.log().iter().filter(|l| l.starts_with("live ")).count()
    }

    /// Waits until `holds` is true of this folder, failing the test after
    /// `within`.
    #[track_caller]
    pub fn wait_for(&self, within: Duration, what: &str, holds: impl Fn(&Self) -> bool) {
        let end = Instant::now() + within;
        while !holds(self) {
            assert!(Instant::now() < end, "waited {within:?} for {what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// A document the stand-in knows by `name`.
pub fn document(name: &str) -> Arc<Vec<u8>> {
    Arc::new(name.as_bytes().to_vec())
}

/// A document the stand-in knows by `name`, `size` bytes long.
pub fn large_document(name: &str, size: usize) -> Arc<Vec<u8>> {
    let mut bytes = format!("{name}\n").into_bytes();
    bytes.resize(size, b' ');
    Arc::new(bytes)
}

/// A viewer and the signal its wake function sends.
pub struct Watch {
    pub viewer: Viewer,
    woken: mpsc::Receiver<()>,
}

impl Watch {
    pub fn new(service: &Service) -> Self {
        let (wake, woken) = mpsc::channel();
        let viewer = service.viewer(move || {
            let _ = wake.send(());
        });
        Self { viewer, woken }
    }

    /// Waits up to `within` for the viewer to be woken, without taking
    /// its results.
    pub fn woken_within(&self, within: Duration) -> bool {
        self.woken.recv_timeout(within).is_ok()
    }

    /// The results that arrive within `within`, taken as soon as the
    /// viewer is woken; none if nothing arrives.
    pub fn outcomes_within(&self, within: Duration) -> Vec<Outcome> {
        let end = Instant::now() + within;
        loop {
            let taken = self.viewer.take();
            if !taken.is_empty() {
                return taken;
            }
            let Some(left) = end.checked_duration_since(Instant::now()) else {
                return Vec::new();
            };
            if self.woken.recv_timeout(left).is_err() {
                return self.viewer.take();
            }
        }
    }

    /// The next result, failing the test if none arrives.
    #[track_caller]
    pub fn next(&self) -> Outcome {
        let mut outcomes = self.outcomes_within(PATIENCE);
        assert_eq!(
            outcomes.len(),
            1,
            "expected one result: {:?}",
            summary(&outcomes)
        );
        outcomes.remove(0)
    }

    /// The next `count` results, failing the test if they don't arrive.
    #[track_caller]
    pub fn collect(&self, count: usize) -> Vec<Outcome> {
        let end = Instant::now() + PATIENCE;
        let mut outcomes = Vec::new();
        while outcomes.len() < count {
            let left = end.saturating_duration_since(Instant::now());
            assert!(
                !left.is_zero(),
                "only these results: {:?}",
                summary(&outcomes)
            );
            outcomes.extend(self.outcomes_within(left));
        }
        assert_eq!(outcomes.len(), count, "{:?}", summary(&outcomes));
        outcomes
    }
}

/// Whether `outcome` is an image of `page` from a `count`-page document.
pub fn rendered(outcome: &Outcome, count: u32, page: u32) -> bool {
    matches!(outcome, Outcome::Rendered(r) if r.count() == count && r.page() == page)
}

/// A result in a few words, for a failing test's message: an image's
/// pixels would fill pages.
pub fn describe(outcome: &Outcome) -> String {
    match outcome {
        Outcome::Measured(m) => format!("measured {} pages", m.count()),
        Outcome::Rendered(r) => format!(
            "page {} of {} at {}x{}",
            r.page(),
            r.count(),
            r.width(),
            r.height()
        ),
        other => format!("{other:?}"),
    }
}

/// Results in a few words each.
pub fn summary(outcomes: &[Outcome]) -> Vec<String> {
    outcomes.iter().map(describe).collect()
}
