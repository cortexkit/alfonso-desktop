//! Pictures of a key's cost and its dialog, for `crates/design-check` to
//! compare with reference pictures, which aren't in the repository.
//!
//! Each state is drawn once at each of the three window sizes its reference
//! picture was made at, at scale 2. From that one picture come the whole
//! window (`<state>-<width>`) and the reference picture's cut
//! (`<state>-dialog-<width>`): the dialog with 6 points of the window round
//! it, or for a row's state the key's Cost line across its row, 6 points
//! round it, at the reference line's height. The reference pictures carry
//! no measured parts, so the frames list none and the comparison is of the
//! whole picture; the parts the report measures are written beside the
//! pictures.
//!
//! A scene reads no allowance report, so the four states of how much is
//! left are reached instead as a live window reaches them, with made-up
//! replies played back through the place's own route (`cost_states`).
//! The long-words dialog has no reference picture: it goes to a folder of
//! its own, outside what the comparison reads.

use std::path::{Path, PathBuf};

use alfonso_core::views::Component;
use rune::Runtime;
use rune::render::write_png;
use serde_json::json;

use super::super::{actions, cost_dialog, cost_edit, row_key};
use super::cost_states::{self, Left};
use crate::dialog::SURFACE;
use crate::screen_tests::gpu::Pictures;
use crate::screen_tests::{rect_of, settle, window_of};
use crate::state::App;

/// The board name the pictures are grouped under for the comparison.
const BOARD: &str = "key-cost";
/// Two pixels to a point, as the reference pictures are drawn.
const SCALE: f32 = 2.;
/// The window shown round a cut in the reference pictures, in points.
const MARGIN: f32 = 6.;
const SIZES: [(f32, f32); 3] = [(980., 640.), (1280., 800.), (1728., 1080.)];

/// What a picture cuts from its window to match a reference picture.
#[derive(Clone, Copy)]
enum Cut {
    /// The Cost line of the open row, at its reference height.
    Row(f32),
    Dialog,
}

/// How a picture comes to show its state.
#[derive(Clone, Copy)]
enum Shown {
    /// The picture scene of this name.
    Scene(&'static str),
    /// An allowance report played back through the live route.
    Report(Left),
}

/// Height of the cut for a cost on one line, and one with a warning under
/// it.
const LINE: f32 = 34.;
const WARNED: f32 = 52.;

/// Each reference picture's name, with what shows it and what its cut
/// shows.
const DRAWINGS: [(&str, Shown, Cut); 13] = [
    ("normal", Shown::Scene("key-cost-normal"), Cut::Row(LINE)),
    ("balance", Shown::Report(Left::Balance), Cut::Row(LINE)),
    ("partial", Shown::Report(Left::Partial), Cut::Row(WARNED)),
    ("missing", Shown::Report(Left::Missing), Cut::Row(WARNED)),
    ("unit", Shown::Report(Left::Unit), Cut::Row(WARNED)),
    ("covered", Shown::Scene("key-cost-covered"), Cut::Row(LINE)),
    ("unknown", Shown::Scene("key-cost-unknown"), Cut::Row(LINE)),
    ("amount", Shown::Scene("key-cost-amount"), Cut::Dialog),
    ("invalid", Shown::Scene("key-cost-invalid"), Cut::Dialog),
    ("plain", Shown::Scene("key-cost-plain"), Cut::Dialog),
    ("plan", Shown::Scene("key-cost-plan"), Cut::Dialog),
    ("reset", Shown::Scene("key-cost-reset"), Cut::Dialog),
    ("changed", Shown::Scene("key-cost-changed"), Cut::Dialog),
];

/// What `shown` shows in a window of `size`, drawn at scale 2, and its
/// picture as RGBA rows. One renderer draws the window, made before its
/// first frame, so what it uploaded is what the picture shows.
fn drawn(shown: Shown, size: (f32, f32)) -> (Runtime<App>, Vec<u8>) {
    let pixels = |points: f32| (points * SCALE).round() as u32;
    let mut pictures = Pictures::sized(pixels(size.0), pixels(size.1));
    let mut rt = window_of(size);
    match shown {
        Shown::Scene(name) => {
            let show = crate::scene_table::picture_scenes()
                .iter()
                .find(|(scene, _)| *scene == name)
                .unwrap_or_else(|| panic!("no scene {name}"))
                .1;
            rt.update(|s, _| show(s));
        }
        Shown::Report(left) => cost_states::reach(&mut rt, left),
    }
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
    assert!(steady, "{} at {size:?} keeps changing", what(shown));
    (rt, picture)
}

fn what(shown: Shown) -> String {
    match shown {
        Shown::Scene(name) => name.to_owned(),
        Shown::Report(left) => format!("{left:?}"),
    }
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

/// The open row and its Cost line's keys.
fn row_keys(rt: &Runtime<App>) -> (String, String) {
    let s = &rt.state;
    let window = s.windows.first_id();
    let (pane, _) = s
        .shown_panes(window)
        .into_iter()
        .find(|(_, component)| *component == Component::SignIns)
        .expect("the window shows Sign-ins & keys");
    let at = actions::opened(&s.panes.sign_ins).expect("the window opens the key");
    let row = row_key(pane, &at);
    let line = format!("{row}-cost");
    (row, line)
}

/// The open row's Cost line, `tall` points high round its middle, across
/// the whole row, with the margin round it.
fn row_cut(rt: &Runtime<App>, tall: f32) -> [f32; 4] {
    let (row, line) = row_keys(rt);
    let [x, _, w, _] = rect_of(rt, &row).expect("the open row is drawn");
    let [_, y, _, h] = rect_of(rt, &line).expect("the Cost line is drawn");
    let middle = y + h / 2.;
    [
        x - MARGIN,
        middle - tall / 2. - MARGIN,
        w + 2. * MARGIN,
        tall + 2. * MARGIN,
    ]
}

/// Draws `shown` at each size: the whole window and its cut into `folder`,
/// and the cut's measured parts beside it.
fn draw(folder: &Path, drawing: &str, shown: Shown, part: Cut) {
    for size in SIZES {
        let (rt, picture) = drawn(shown, size);
        let width = (size.0 * SCALE).round() as u32;
        write(
            folder,
            &format!("{drawing}-{}", size.0),
            &cut(&picture, width, [0., 0., size.0, size.1]),
        );
        let name = format!("{drawing}-dialog-{}", size.0);
        let (region, parts) = match part {
            Cut::Row(tall) => {
                let (row, line) = row_keys(&rt);
                let button = format!("{row}-change-cost");
                let parts = vec![
                    ("open-row".to_owned(), row),
                    ("cost-line".to_owned(), line),
                    ("change-cost".to_owned(), button),
                ];
                (row_cut(&rt, tall), parts)
            }
            Cut::Dialog => {
                let [x, y, w, h] = rect_of(&rt, SURFACE).expect("the dialog is drawn");
                let parts = dialog_parts()
                    .into_iter()
                    .map(|key| (key.to_owned(), key.to_owned()))
                    .collect();
                (
                    [x - MARGIN, y - MARGIN, w + 2. * MARGIN, h + 2. * MARGIN],
                    parts,
                )
            }
        };
        write(folder, &name, &cut(&picture, width, region));
        write_parts(folder, &name, &rt, [region[0], region[1]], parts);
    }
}

/// Draws each picture at each size into the folder
/// `ALFONSO_COST_PICTURES` names, and the long-words dialog, which has no
/// reference picture, into an `unreferenced` folder beside it.
#[test]
#[ignore = "draws pictures for crates/design-check into the folder ALFONSO_COST_PICTURES names"]
fn cost_pictures_for_reference_comparison() {
    let folder = PathBuf::from(
        std::env::var_os("ALFONSO_COST_PICTURES")
            .expect("ALFONSO_COST_PICTURES names the folder for the pictures"),
    );
    for (drawing, shown, part) in DRAWINGS {
        draw(&folder, drawing, shown, part);
    }
    draw(
        &folder.with_file_name("unreferenced"),
        "long-words",
        Shown::Scene("key-cost-long-words"),
        Cut::Dialog,
    );
}

/// The dialog's parts the report measures, by their keys.
fn dialog_parts() -> Vec<&'static str> {
    vec![
        crate::dialog::HEAD,
        cost_dialog::NOTICE,
        cost_dialog::CHOICES,
        cost_dialog::choice_key(cost_edit::Pick::Default),
        cost_dialog::choice_key(cost_edit::Pick::PayPerUse),
        cost_dialog::choice_key(cost_edit::Pick::Covered),
        cost_dialog::ALLOWANCE,
        cost_dialog::AMOUNT,
        cost_dialog::UNIT,
        cost_dialog::AMOUNT_NOTE,
        cost_dialog::AFTER,
        cost_dialog::APPLIES,
        crate::dialog::FOOT,
        cost_dialog::CANCEL,
        cost_edit::SAVE,
    ]
}

/// Where each measured part was drawn, in points from the picture's
/// corner, as `<name>.json` in a `parts` folder beside the pictures'
/// folder, where the comparison doesn't take it for a picture's frame.
/// `parts` names each part and gives the key it is drawn under.
fn write_parts(
    folder: &Path,
    name: &str,
    rt: &Runtime<App>,
    origin: [f32; 2],
    parts: Vec<(String, String)>,
) {
    let parts: serde_json::Map<String, serde_json::Value> = parts
        .into_iter()
        .filter_map(|(part, key)| {
            let [x, y, w, h] = rect_of(rt, &key)?;
            Some((part, json!([x - origin[0], y - origin[1], w, h])))
        })
        .collect();
    let place = folder.with_file_name(match folder.file_name() {
        Some(own) if own == "unreferenced" => "unreferenced-parts",
        _ => "parts",
    });
    std::fs::create_dir_all(&place).expect("the parts' folder");
    std::fs::write(
        place.join(format!("{name}.json")),
        serde_json::to_vec_pretty(&parts).expect("the parts"),
    )
    .expect("the parts");
}
