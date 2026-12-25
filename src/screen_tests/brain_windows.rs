//! The status page's brain in a window opened beside the first. The first
//! window is the app's main window; every later one (⌘N, "Open in a new
//! window", or a saved window restored at start) shares its state. Each
//! must draw the brain into the slot its status page leaves for it, which
//! only happens when that window has the brain's compositor of its own.
//!
//! The windows are drawn on Rune's virtual desktop with no screen, the same
//! path `--desktop` takes, so the window opened by ⌘N is a real shared
//! window, built as the app builds it.

use std::path::Path;

use rune::{RunOptions, WindowSpec};
use serde_json::Value;

use crate::placement::WindowFile;
use crate::state::window::{MAIN, shared_key};
use crate::state::{OPTIONS, Options};

/// The desktop the windows are drawn on, in points, at one pixel a point.
const DESKTOP: (u32, u32) = (2400, 1500);

/// When the picture and the element tree are taken: long after ⌘N, so the
/// second window has laid its page out and drawn it more than once.
const END: f64 = 1.5;

/// A rectangle in points: x, y, width, height.
type Rect = [f64; 4];

/// A folder of its own for one run's files, removed when the test ends.
struct Folder(std::path::PathBuf);

impl Folder {
    fn new(test: &str) -> Folder {
        let dir = std::env::temp_dir().join(format!(
            "alfonso-brain-windows-{test}-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).expect("a folder for the run");
        Folder(dir)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn rect(value: &Value) -> Option<Rect> {
    let numbers: Vec<f64> = value.as_array()?.iter().filter_map(Value::as_f64).collect();
    numbers.try_into().ok()
}

/// The sample started as the real start starts it, on the status page,
/// with a second window opened from the first by ⌘N. Returns the desktop's
/// picture and the element tree of the window keyed `window`, with every
/// window's frame on the desktop.
fn desktop(dir: &Path, window: &str) -> (image::RgbaImage, Value) {
    let _ = OPTIONS.set(Options {
        sample: true,
        ..Options::default()
    });
    crate::windows::let_tests_open_windows();
    let backdrop = dir.join("backdrop.png");
    image::RgbaImage::from_pixel(DESKTOP.0, DESKTOP.1, image::Rgba([40, 60, 90, 255]))
        .save(&backdrop)
        .expect("the backdrop is written");
    let script = dir.join("script.json");
    let events = serde_json::json!([
        {"t": 0.3, "type": "key", "name": "n", "cmd": true},
        {"t": END, "type": "mark", "name": "end"},
    ]);
    std::fs::write(&script, events.to_string()).expect("the script is written");
    let (snap, tree) = (dir.join("desktop.png"), dir.join("tree.json"));
    let path = |p: &Path| p.display().to_string();
    let args = [
        "--scene".into(),
        "status-page".into(),
        "--desktop".into(),
        path(&backdrop),
        "--script".into(),
        path(&script),
        "--scale".into(),
        "1".into(),
        "--fps".into(),
        "30".into(),
        "--at".into(),
        "mark:end".into(),
        "--window".into(),
        window.to_owned(),
        "--snap".into(),
        path(&snap),
        "--tree".into(),
        path(&tree),
    ];
    // The run makes its own graphics device; holding the one every other
    // test draws with keeps any of them from drawing at the same time.
    let run = crate::screen_tests::gpu::with_device(|_| {
        rune::tooling::try_run_windows_with_args(RunOptions::default(), args, |displays| {
            let file = WindowFile::chosen(None, Vec::new());
            [WindowSpec::from_app(
                MAIN,
                crate::placement::start(crate::app(), file, displays, false),
            )]
        })
    });
    run.expect("the desktop is drawn");
    let picture = image::open(&snap)
        .expect("the desktop's picture is written")
        .into_rgba8();
    let tree = std::fs::read_to_string(&tree).expect("the element tree is written");
    (
        picture,
        serde_json::from_str(&tree).expect("the element tree is JSON"),
    )
}

/// Where the brain's rectangle of the window keyed `window` lies on the
/// desktop, from that window's element tree and its frame. The window must
/// be shown and hold the keyboard, which puts it in front, so the pixels
/// there are its own and not those of a window behind it.
fn brain_on_desktop(tree: &Value, window: &str) -> Rect {
    let windows = tree["windows"]
        .as_array()
        .expect("the tree lists the windows");
    let keys: Vec<&str> = windows.iter().filter_map(|w| w["key"].as_str()).collect();
    let shown = windows
        .iter()
        .find(|w| w["key"] == window)
        .unwrap_or_else(|| panic!("{window} is open on the desktop: {keys:?}"));
    assert!(
        shown["visible"] == true && shown["focused"] == true,
        "{window} is shown in front: {shown}"
    );
    let frame = rect(&shown["frame"]).expect("the window has a frame");
    let elements = tree["elements"]
        .as_array()
        .expect("the tree lists the elements");
    let area = elements
        .iter()
        .find(|e| {
            e["key"]
                .as_str()
                .is_some_and(|k| k.starts_with("status-brain-"))
        })
        .and_then(|e| rect(&e["rect"]))
        .unwrap_or_else(|| panic!("{window} shows the status page with room for the brain"));
    [frame[0] + area[0], frame[1] + area[1], area[2], area[3]]
}

/// The share of pixels in the middle of `area` (half its width and half its
/// height) that differ from their row's ground. The page fills the brain's
/// rectangle with a gradient from top to bottom, so the ground of a row is
/// the colour most of that row's pixels have. Without the brain only a
/// label or a leader line crosses the middle.
fn covered(picture: &image::RgbaImage, area: Rect) -> f64 {
    let [x, y, w, h] = area.map(|v| v.round() as u32);
    let (mut differ, mut all) = (0u32, 0u32);
    for row in y + h / 4..y + h * 3 / 4 {
        let mut counts = std::collections::HashMap::new();
        for col in x..x + w {
            *counts.entry(picture.get_pixel(col, row).0).or_insert(0u32) += 1;
        }
        let ground = counts
            .into_iter()
            .max_by_key(|(_, count)| *count)
            .map(|(colour, _)| colour)
            .expect("the row has pixels");
        for col in x + w / 4..x + w * 3 / 4 {
            let pixel = picture.get_pixel(col, row).0;
            all += 1;
            if pixel.iter().zip(ground).any(|(a, b)| a.abs_diff(b) > 8) {
                differ += 1;
            }
        }
    }
    f64::from(differ) / f64::from(all)
}

#[test]
fn a_window_opened_beside_the_first_draws_the_brain_on_its_status_page() {
    let dir = Folder::new("second");
    let second = shared_key(2);
    let (picture, tree) = desktop(&dir.0, &second);
    let area = brain_on_desktop(&tree, &second);
    let share = covered(&picture, area);
    // Where the brain is drawn, about half of the middle differs from the
    // ground (48% for the main window on the software renderer); where it
    // is not, only a label and a leader line do (0.1%).
    assert!(
        share > 0.2,
        "the second window draws the brain in its rectangle {area:?}: only {:.1}% of its middle differs from the ground",
        share * 100.
    );
}
