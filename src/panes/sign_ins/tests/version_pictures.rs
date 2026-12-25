//! Pictures of choosing a version, for `crates/design-check` to compare
//! with reference pictures, which aren't in the repository.
//!
//! Each state is drawn at the three window sizes its reference picture was
//! made at, at scale 2, from the scene of the same look. For a list the
//! picture is the whole window; for a dialog it is the dialog with 6 points
//! of the window around it, as the reference pictures are cut. The
//! reference pictures carry no measured parts, so the frames list none and
//! the comparison is of the whole picture.

use std::path::{Path, PathBuf};

use rune::Runtime;
use rune::render::write_png;
use serde_json::json;

use super::App;
use crate::dialog::SURFACE;
use crate::screen_tests::gpu::Pictures;
use crate::screen_tests::{rect_of, settle, window_of};

/// The board name the pictures are grouped under for the comparison.
const BOARD: &str = "key-choice";
/// Two pixels to a point, as the reference pictures are drawn.
const SCALE: f32 = 2.;
/// The window shown round the dialog in the reference pictures, in points.
const MARGIN: f32 = 6.;
const SIZES: [(f32, f32); 3] = [(980., 640.), (1280., 800.), (1728., 1080.)];

/// Each reference picture's name, with the scene that draws it and
/// whether it is the dialog alone.
const DRAWINGS: [(&str, &str, bool); 10] = [
    // Existing scenes of these two pages, paired with their reference pictures.
    ("sign-ins-shared", "sign-ins-shared", false),
    ("story-rest", "story-rest", false),
    ("list", "key-versions-list", false),
    ("choose-dialog", "key-versions-choose", true),
    ("picked-dialog", "key-versions-picked", true),
    ("changed-dialog", "key-versions-changed", true),
    (
        "two-from-studio-dialog",
        "key-versions-two-from-studio",
        true,
    ),
    ("secret-list", "secret-versions-list", false),
    ("secret-picked-dialog", "secret-versions-picked", true),
    // Long words have no reference picture: drawn to be looked at.
    ("long-words-dialog", "key-versions-long-words", true),
];

/// The scene `name` in a window of `size`, drawn at scale 2, and its
/// picture as RGBA rows. One renderer draws the window, made before its
/// first frame, so what it uploaded is what the picture shows.
pub(super) fn drawn(name: &str, size: (f32, f32)) -> (Runtime<App>, Vec<u8>) {
    let pixels = |points: f32| (points * SCALE).round() as u32;
    let mut pictures = Pictures::sized(pixels(size.0), pixels(size.1));
    let mut rt = window_of(size);
    let show = crate::scene_table::picture_scenes()
        .iter()
        .find(|(scene, _)| *scene == name)
        .unwrap_or_else(|| panic!("no scene {name}"))
        .1;
    rt.update(|s, _| show(s));
    // The page settles: its reads are the scene's, so a few frames do.
    for _ in 0..30 {
        rt.frame(1. / 60.);
    }
    rt.set_viewport(size, SCALE);
    settle(&mut rt, 3);
    let mut picture = pictures.capture(&mut rt);
    let mut steady = false;
    for _ in 0..4 {
        rt.frame(0.);
        let again = pictures.capture(&mut rt);
        steady = again == picture;
        picture = again;
        if steady {
            break;
        }
    }
    assert!(steady, "{name} at {size:?} keeps changing");
    (rt, picture)
}

/// The part `[x, y, w, h]` (in window points) of a picture `width` pixels
/// wide, with its size in pixels.
fn cut(picture: &[u8], width: u32, [x, y, w, h]: [f32; 4]) -> (u32, u32, Vec<u8>) {
    let pixel = |points: f32| (points * SCALE).round() as usize;
    let (left, top, right, bottom) = (pixel(x), pixel(y), pixel(x + w), pixel(y + h));
    let stride = width as usize * 4;
    let rgba = (top..bottom)
        .flat_map(|row| picture[row * stride + left * 4..row * stride + right * 4].to_vec())
        .collect();
    ((right - left) as u32, (bottom - top) as u32, rgba)
}

fn write(folder: &Path, name: &str, (width, height, rgba): &(u32, u32, Vec<u8>)) {
    let place = folder.join(BOARD);
    std::fs::create_dir_all(&place).expect("the pictures' folder");
    write_png(&place.join(format!("{name}.png")), *width, *height, rgba).expect("a picture");
    let frame = json!({
        "board": BOARD,
        "state": name,
        "width": *width as f32 / SCALE,
        "height": *height as f32 / SCALE,
        "scale": SCALE,
        "boxes": [],
    });
    std::fs::write(
        place.join(format!("{name}.json")),
        serde_json::to_vec_pretty(&frame).expect("a frame"),
    )
    .expect("a frame");
}

/// Draws each reference picture's state at each size into the folder
/// `ALFONSO_VERSION_PICTURES` names.
#[test]
#[ignore = "draws pictures for crates/design-check into the folder ALFONSO_VERSION_PICTURES names"]
fn version_pictures_for_reference_comparison() {
    let folder = PathBuf::from(
        std::env::var_os("ALFONSO_VERSION_PICTURES")
            .expect("ALFONSO_VERSION_PICTURES names the folder for the pictures"),
    );
    for (drawing, scene, dialog) in DRAWINGS {
        for size in SIZES {
            let name = format!("{drawing}-{}", size.0);
            let (rt, picture) = drawn(scene, size);
            let width = (size.0 * SCALE).round() as u32;
            let part = if dialog {
                let [x, y, w, h] = rect_of(&rt, SURFACE).expect("the dialog is drawn");
                [x - MARGIN, y - MARGIN, w + 2. * MARGIN, h + 2. * MARGIN]
            } else {
                [0., 0., size.0, size.1]
            };
            write(&folder, &name, &cut(&picture, width, part));
            if dialog {
                write_parts(&folder, &name, &rt, [part[0], part[1]]);
            }
        }
    }
}

/// The dialog's parts the report measures, by their keys.
fn parts() -> Vec<String> {
    let mut keys: Vec<String> = [
        crate::dialog::HEAD,
        "versions-notice",
        "versions-lead",
        "versions-choices",
        "versions-summary",
        "versions-note",
        crate::dialog::FOOT,
        crate::panes::sign_ins::versions::CANCEL,
        crate::panes::sign_ins::versions::KEEP,
    ]
    .map(str::to_owned)
    .to_vec();
    keys.extend((0..3).map(crate::panes::sign_ins::versions::choice_key));
    keys
}

/// Where each measured part was drawn, in points from the picture's
/// corner, as `<name>.json` in a `parts` folder beside the pictures'
/// folder, where the comparison doesn't take it for a picture's frame.
fn write_parts(folder: &Path, name: &str, rt: &Runtime<App>, origin: [f32; 2]) {
    let parts: serde_json::Map<String, serde_json::Value> = parts()
        .into_iter()
        .filter_map(|key| {
            let [x, y, w, h] = rect_of(rt, &key)?;
            Some((key, json!([x - origin[0], y - origin[1], w, h])))
        })
        .collect();
    let place = folder.with_file_name("parts");
    std::fs::create_dir_all(&place).expect("the parts' folder");
    std::fs::write(
        place.join(format!("{name}.json")),
        serde_json::to_vec_pretty(&parts).expect("the parts"),
    )
    .expect("the parts");
}
