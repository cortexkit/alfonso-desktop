//! The Questions row of a Fonso's details in each sample state, drawn and
//! cropped for `crates/design-check` as
//! [`crate::screen_tests::questions_design`] says, at both window sizes. Then,
//! only checked here and drawn to be looked at: the editor's keyboard order and
//! labels, a long exact number at the smaller size, and focus, a number out of
//! range and an unavailable Save in a dark palette. Each state is reached as
//! the person reaches it: Change…, then typing, a pointer on a stop, or a key
//! on the slider. Its file sits with the Details dialog's other tests.

use crate::screen_tests::questions_design::{
    Approved, Board, Camera, assert_apart, darken, differing, pixel_box,
};

use super::*;

const BOARD: &str = "details-questions";
/// The two window sizes the pictures are drawn at; the row is the same at both.
const SIZES: [(f32, f32); 2] = [(980., 640.), (1280., 800.)];
/// The reference pictures, which aren't in this repository: the closed rows,
/// and the editor with the stops.
const CLOSED: &str = "Fonso details.png";
const SHEET: &str = "stops/Fonso details.png";

/// How a state is reached once the details are open.
#[derive(Clone, Copy)]
enum Reach {
    /// The row as it opens.
    Closed,
    /// Change…, then these words typed in the empty box.
    Typed(&'static str),
    /// Change…, then a pointer on the stop at this place.
    Stop(usize),
    /// Change…, then End on the slider.
    End,
}

/// Each state: its name, the number the Fonso holds (none: it follows
/// Settings), how it is reached, and its part of the pictures.
const STATES: [(&str, Option<&str>, Reach, Approved); 5] = [
    (
        "inherited",
        None,
        Reach::Closed,
        Approved {
            file: CLOSED,
            rect: [0, 0, 600, 58],
        },
    ),
    (
        "saved",
        Some("0.372"),
        Reach::Closed,
        Approved {
            file: CLOSED,
            rect: [0, 312, 600, 370],
        },
    ),
    (
        "editing-0372",
        None,
        Reach::Typed("0.372"),
        Approved {
            file: SHEET,
            rect: [0, 0, 600, 215],
        },
    ),
    (
        "editing-09",
        None,
        Reach::Stop(2),
        Approved {
            file: SHEET,
            rect: [0, 231, 600, 446],
        },
    ),
    (
        "editing-1",
        None,
        Reach::End,
        Approved {
            file: SHEET,
            rect: [0, 462, 600, 677],
        },
    ),
];

/// The details open in a window of `size`, the Fonso holding `saved`, and
/// what pictures the window.
fn sized(size: (f32, f32), saved: Option<&str>) -> (Runtime<App>, Camera) {
    let level = saved.map(|text| serde_json::from_str(text).unwrap());
    let (mut rt, ..) = ready(Server::holding(3, level));
    rt.set_viewport(size, 1.);
    settle(&mut rt, 4);
    (rt, Camera::new(size))
}

fn reach(rt: &mut Runtime<App>, how: Reach) {
    if let Reach::Closed = how {
        return;
    }
    press(rt, CHANGE);
    match how {
        Reach::Closed => {}
        Reach::Typed(words) => {
            focus(rt, FIELD);
            tap(rt, Key::Text(words.into()));
        }
        Reach::Stop(at) => pick(rt, at),
        Reach::End => {
            focus(rt, &slider());
            tap(rt, Key::End);
        }
    }
}

/// Nothing holds the keyboard.
fn rest(rt: &mut Runtime<App>) {
    rt.update(|_, tx| tx.blur());
    settle(rt, 3);
}

/// The editor's parts, by the names the comparison gives their boxes.
fn editor_parts() -> Vec<(&'static str, String)> {
    let mut parts = vec![
        ("field", FIELD.to_owned()),
        ("slider", slider()),
        ("inherit", INHERIT.to_owned()),
        ("cancel", CANCEL.to_owned()),
        ("save", SAVE.to_owned()),
    ];
    for (at, id) in ["stop-0", "stop-1", "stop-2", "stop-3"]
        .into_iter()
        .enumerate()
    {
        parts.push((id, level::stop_key(LEVEL, at)));
    }
    parts
}

fn keys(parts: &[(&str, String)]) -> Vec<String> {
    parts.iter().map(|(_, key)| key.clone()).collect()
}

fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting)
        .and_then(|e| e.key)
}

/// What a screen reader calls the element keyed `key`.
fn label_of(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.accessibility_tree()
        .nodes
        .iter()
        .find(|(_, node)| node.author_id() == Some(key))
        .and_then(|(_, node)| node.label().map(str::to_owned))
}

/// Whether Save would send what the editor holds now.
fn save_ready(rt: &Runtime<App>) -> bool {
    let s = &rt.state;
    let window = s.windows.id_of(crate::state::FIRST);
    opened(s, window).is_some_and(|opened| drawn(s, opened, window).is_some())
}

/// The mean colour of the pixels of `rect`, at one pixel to a point, in a
/// picture of a window `width` pixels wide.
fn mean(pixels: &[u8], width: u32, rect: [f32; 4]) -> [f64; 3] {
    let [x, y, w, h] = rect.map(|edge| edge.round() as u32);
    let mut sum = [0f64; 3];
    for row in y..y + h {
        for col in x..x + w {
            let at = ((row * width + col) * 4) as usize;
            for (channel, total) in sum.iter_mut().enumerate() {
                *total += f64::from(pixels[at + channel]);
            }
        }
    }
    sum.map(|total| total / f64::from(w * h))
}

/// What a screen reader reads as the value of the element keyed `key`.
fn value_of(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.accessibility_tree()
        .nodes
        .iter()
        .find(|(_, node)| node.author_id() == Some(key))
        .and_then(|(_, node)| node.value().map(str::to_owned))
}

#[test]
#[ignore = "writes pictures for design-check; requires a headless graphics adapter"]
fn questions_details_states_at_both_sizes() {
    let board = Board::new(BOARD);
    for size in SIZES {
        for (state, saved, how, approved) in STATES {
            let (mut rt, mut camera) = sized(size, saved);
            reach(&mut rt, how);
            rest(&mut rt);
            let mut parts = vec![("row", ROW.to_owned())];
            match how {
                Reach::Closed => {
                    parts.push(("change", CHANGE.to_owned()));
                    assert!(!questions(&rt).editing(), "{state}");
                }
                _ => {
                    parts.extend(editor_parts());
                    assert!(staged(&rt).is_some(), "{state}: a change is staged");
                }
            }
            assert_apart(&rt, size, ROW, &keys(&parts[1..]));
            let name = format!("{state}-{}", size.0);
            let bounds = board.write(&mut rt, &mut camera, &name, ROW, &parts, approved);
            println!("details {name}: the row at {bounds:?}");
        }
    }
}

/// The editor's keyboard order and labels: over a Fonso that follows
/// Settings, where the slider says so and neither Inherit from Settings nor
/// Save takes the keyboard, then with a number typed.
#[test]
#[ignore = "draws the row for design-check's pictures; requires a headless graphics adapter"]
fn questions_details_keyboard_and_labels() {
    let board = Board::new(BOARD);
    let size = SIZES[0];
    let (mut rt, mut camera) = sized(size, None);
    press(&mut rt, CHANGE);
    assert_eq!(
        focused(&rt).as_deref(),
        Some(FIELD),
        "Change… gives the box the keyboard"
    );
    assert!(text(
        &rt,
        "If you don\u{2019}t answer: Inherit from Settings"
    ));
    assert_eq!(spoken(&rt).as_deref(), Some(level::INHERIT));
    assert_eq!(value_of(&rt, &slider()).as_deref(), Some(level::INHERIT));
    let mut order = Vec::new();
    for _ in 0..2 {
        tap(&mut rt, Key::Tab);
        order.push(focused(&rt).unwrap_or_default());
    }
    assert_eq!(order, [slider(), CANCEL.to_owned()]);
    board.extra(&mut rt, &mut camera, "keyboard-inherited");

    focus(&mut rt, FIELD);
    tap(&mut rt, Key::Text("0.372".into()));
    let mut order = Vec::new();
    for _ in 0..4 {
        tap(&mut rt, Key::Tab);
        order.push(focused(&rt).unwrap_or_default());
    }
    assert_eq!(
        order,
        [
            slider(),
            INHERIT.to_owned(),
            CANCEL.to_owned(),
            SAVE.to_owned()
        ]
    );
    for (key, label) in [
        (FIELD.to_owned(), "If you don\u{2019}t answer"),
        (slider(), "If you don\u{2019}t answer"),
        (INHERIT.to_owned(), level::INHERIT),
        (CANCEL.to_owned(), "Cancel"),
        (SAVE.to_owned(), "Save"),
    ] {
        assert_eq!(label_of(&rt, &key).as_deref(), Some(label), "{key}");
    }
    assert_eq!(value_of(&rt, &slider()).as_deref(), Some("0.372"));
    board.extra(&mut rt, &mut camera, "keyboard-typed");
}

/// At the smaller size, a long exact number shows whole on the row, and in
/// the editor stays as read, can be changed a digit at a time, and with a
/// mistake typed keeps its warning and every action in sight, apart.
#[test]
#[ignore = "draws the row for design-check's pictures; requires a headless graphics adapter"]
fn questions_details_a_long_number_at_the_smaller_size() {
    let board = Board::new(BOARD);
    let size = SIZES[0];
    let long = "0.1234567890123456";
    let (mut rt, mut camera) = sized(size, Some(long));
    let words = format!("If you don\u{2019}t answer: {long}");
    assert!(text(&rt, &words), "the row shows every digit");
    let line = rt
        .elements()
        .into_iter()
        .find(|e| e.text.as_deref() == Some(words.as_str()))
        .unwrap();
    let [width, _] = line.text_size.expect("the words are measured");
    assert!(width <= line.rect[2] + 0.5, "the words are not cut");
    assert_apart(&rt, size, ROW, &[CHANGE.to_owned()]);
    board.extra(&mut rt, &mut camera, "long-closed");

    press(&mut rt, CHANGE);
    assert_eq!(box_text(&rt), long, "the box holds the number as read");
    assert_eq!(value_of(&rt, FIELD).as_deref(), Some(long));
    assert_eq!(staged(&rt), None);
    tap(&mut rt, Key::End);
    tap(&mut rt, Key::Backspace);
    assert_eq!(box_text(&rt), "0.123456789012345");
    assert_eq!(staged(&rt), Some(Change::Set(level("0.123456789012345"))));
    assert!(save_ready(&rt));
    tap(&mut rt, Key::Text("6".into()));
    assert_eq!(box_text(&rt), long);
    assert!(!save_ready(&rt), "back to the number read, nothing to save");
    let parts = editor_parts();
    assert_apart(&rt, size, ROW, &keys(&parts));
    board.extra(&mut rt, &mut camera, "long-editing");

    tap(&mut rt, Key::Text("7".into()));
    assert_eq!(box_text(&rt), "0.12345678901234567", "never rounded");
    tap(&mut rt, Key::Text("x".into()));
    assert!(rect_of(&rt, INVALID_NOTE).is_some(), "the warning shows");
    let mut keys = keys(&parts);
    keys.push(INVALID_NOTE.to_owned());
    assert_apart(&rt, size, ROW, &keys);
    board.extra(&mut rt, &mut camera, "long-invalid");
}

/// In a dark palette: the box with the keyboard, the box holding a number
/// out of range, and Save unavailable each look apart from the ordinary
/// ones.
#[test]
#[ignore = "draws the row for design-check's pictures; requires a headless graphics adapter"]
fn questions_details_dark_focus_warning_and_unavailable_save() {
    let board = Board::new(BOARD);
    let size = SIZES[0];
    let width = size.0 as u32;
    let (mut rt, mut camera) = sized(size, None);
    rt.update(|s, _| darken(s));
    settle(&mut rt, 3);
    reach(&mut rt, Reach::Typed("0.372"));
    rest(&mut rt);
    let field = rect_of(&rt, FIELD).unwrap();
    let save = rect_of(&rt, SAVE).unwrap();
    assert!(save_ready(&rt));
    let plain = board.extra(&mut rt, &mut camera, "dark-plain");

    rt.update(|_, tx| tx.focus(FIELD.to_owned(), true));
    settle(&mut rt, 3);
    assert_eq!(focused(&rt).as_deref(), Some(FIELD));
    let with_keyboard = board.extra(&mut rt, &mut camera, "dark-focused");
    let ring = differing(&plain, &with_keyboard, width, field, 3.);
    println!("dark: {ring} pixels round the box change with the keyboard");
    assert!(ring >= 40, "the keyboard's ring shows: {ring} pixels");

    rt.update(|s, _| {
        let window = s.windows.first_id();
        let editor = opened_mut(s, window)
            .and_then(|opened| opened.questions.editor.as_mut())
            .unwrap();
        editor.field = TextEdit::new("1.5");
    });
    settle(&mut rt, 3);
    rest(&mut rt);
    assert_eq!(staged(&rt), None);
    assert!(!save_ready(&rt));
    assert!(rect_of(&rt, INVALID_NOTE).is_some());
    let out_of_range = board.extra(&mut rt, &mut camera, "dark-invalid");
    let edge = differing(&plain, &out_of_range, width, field, 1.);
    println!("dark: {edge} pixels of the box change when out of range");
    assert!(edge >= 40, "the box's warning edge shows: {edge} pixels");
    // The warning moves what is under it down, so Save is measured where
    // each picture draws it.
    let (ready, unavailable) = (
        mean(&plain, width, save),
        mean(&out_of_range, width, rect_of(&rt, SAVE).unwrap()),
    );
    println!("dark: Save's mean colour {ready:?} ready and {unavailable:?} unavailable");
    assert!(
        ready
            .iter()
            .zip(unavailable)
            .any(|(a, b)| (a - b).abs() > 24.),
        "Save unavailable looks apart"
    );
    let note = pixel_box(&rt, INVALID_NOTE);
    assert!(note[2] <= width && note[3] <= size.1 as u32);
}
