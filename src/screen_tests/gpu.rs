//! The one graphics device every test of this program draws with.
//!
//! Tests run side by side in one process, and a graphics driver is native
//! code that a test cannot make safe. On Windows' software device the test
//! program died with an access violation about one run in three when several
//! tests each made a device and drew at the same time, while every one of
//! them alone, and all of them one after another, passed. So the tests share
//! one device, which is never dropped, and take turns with it: making a
//! target, drawing to it, reading it back and dropping it all happen under
//! one lock.

use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

use rune::Runtime;
use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};

use crate::state::App;

static GPU: LazyLock<Mutex<Gpu>> = LazyLock::new(|| Mutex::new(Gpu::headless()));

fn device() -> MutexGuard<'static, Gpu> {
    // A test that failed while it held the device left the device as it was,
    // so the tests after it still draw.
    GPU.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Runs `f` with the shared device, for a test that drives its own render
/// passes (the status page's brain compositor) rather than a whole window.
/// The device is held for all of `f`, so nothing else draws meanwhile.
pub(crate) fn with_device<R>(f: impl FnOnce(&Gpu) -> R) -> R {
    f(&device())
}

/// An off-screen picture of one size, and the renderer that draws it. The
/// renderer is kept from one picture to the next, so the glyphs uploaded for
/// the first are there for the second.
pub(crate) struct Pictures {
    // `None` only while dropping, which has to happen under the lock too.
    drawn: Option<(Renderer, Offscreen)>,
}

impl Pictures {
    /// The size the arrival tests crop their panes from.
    pub(crate) fn new() -> Self {
        Self::sized(super::arrivals::WIDTH, super::arrivals::HEIGHT)
    }

    pub(crate) fn sized(width: u32, height: u32) -> Self {
        let gpu = device();
        let renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
        let target = Offscreen::new(&gpu.device, width, height);
        Self {
            drawn: Some((renderer, target)),
        }
    }

    /// The window as it stands, as RGBA rows.
    pub(crate) fn capture(&mut self, rt: &mut Runtime<App>) -> Vec<u8> {
        let gpu = device();
        let (renderer, target) = self.drawn.as_mut().expect("only a drop empties it");
        renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, target, rt);
        target.read(&gpu.device)
    }
}

impl Drop for Pictures {
    fn drop(&mut self) {
        let _gpu = device();
        self.drawn = None;
    }
}

/// A test that makes a device of its own draws beside the others again, which
/// is what crashed. This reads the program's own source for one.
#[test]
fn every_test_draws_with_the_shared_device() {
    fn walk(dir: &std::path::Path, found: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, found);
            } else if path.extension().is_some_and(|ext| ext == "rs")
                && !path.ends_with("screen_tests/gpu.rs")
            {
                let source = std::fs::read_to_string(&path).unwrap();
                // Written in two parts so this file's own text can't match.
                let made = ["Gpu::", "headless"].concat();
                if source.contains(&made) || source.contains("Gpu::test_headless") {
                    found.push(path.display().to_string());
                }
            }
        }
    }
    let mut found = Vec::new();
    let repository = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    for (_, folder) in crate::palette::fence::window_sources(repository) {
        walk(&folder, &mut found);
    }
    assert!(
        found.is_empty(),
        "these make a graphics device of their own; use screen_tests::gpu::Pictures: {found:?}"
    );
}
