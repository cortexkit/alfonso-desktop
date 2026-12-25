//! Pictures of the account-order scenes for `crates/design-check` to
//! compare with reference pictures, which aren't in the repository
//! (`route.png`, `none.png`, `pick.png` and `set.png`, each drawn at
//! 980×640 and scale 2), and the contrast of every account's words as
//! drawn, in the light palette and a dark one.
//!
//! Each scene is drawn at 980×640, 1280×800 and 1728×1080, at scale 2. The
//! reference pictures of a page show the page alone, without the window
//! around Settings, so a page is cut to 980×640 points round its column:
//! the column's left edge 90 points in and its first words where those
//! reference pictures put theirs. A picture of the sheet is the sheet with
//! 6 points round it, and the reference picture of the sheet is cut the
//! same way before comparing. Each picture's frame lists the boxes of the
//! parts the reference pictures draw, from the picture's corner.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use rune::render::write_png;
use rune::{ElementInfo, Runtime};
use serde_json::{Value, json};

use super::*;
use crate::panes::settings::{fields, review, scope_picker, settings_pane};
use crate::screen_tests::gpu::Pictures;
use crate::screen_tests::{rect_of, settle, window_of};

/// The board name the pictures are grouped under for the comparison.
const BOARD: &str = "threshold";
/// Two pixels to a point, as the reference pictures are drawn.
const SCALE: f32 = 2.;
const SIZES: [(f32, f32); 3] = [(980., 640.), (1280., 800.), (1728., 1080.)];
/// The reference pictures' size in points, and where they put the left edge
/// of the page's column.
const DRAWN: (f32, f32) = (980., 640.);
const COLUMN_LEFT: f32 = 90.;
/// Where the reference pictures put the top of the page's first line of
/// words: Routing's title on its own page, the link back to Routing on an
/// order's page. Each is the top of the words' line, a few points above the
/// letters, found by matching the letters' tops in the pictures.
const FIRST_WORDS_ROUTE: f32 = 41.;
const FIRST_WORDS_PAGE: f32 = 45.;
/// The window shown round the sheet in a picture of it, in points.
const MARGIN: f32 = 6.;

/// Every scene, by the name of its picture: the four with reference
/// pictures (`route`, `none`, `pick` and `set`), then the two states they
/// leave out, drawn only to look at and measure.
const SCENES: [(&str, State); 6] = [
    ("route", State::Route),
    ("none", State::NoPreference),
    ("pick", State::Pick),
    ("set", State::Set),
    ("rows", State::Rows),
    ("refused", State::Refused),
];

/// A dark palette to measure the words in. The app has no dark theme of
/// its own, so this one stands in for it: light words on near-black
/// grounds, every other colour role as the light theme has it.
fn darken(s: &mut App) {
    use crate::palette::{Srgb, Theme};
    let dark = Theme {
        dark: true,
        foreground: Srgb::rgb(0xe9e9e9),
        background: Srgb::rgb(0x151515),
        popover: Srgb::rgb(0x1e1e1e),
        muted: Srgb::rgb(0x262626),
        secondary: Srgb::rgb(0x2a2a2a),
        border: Srgb::rgb(0x353535),
        ..Theme::DEFAULT_LIGHT
    };
    let (palette, kit) = crate::theme::window(&dark, Default::default(), Some(&s.palette))
        .expect("the dark palette is made");
    *s.palette = palette;
    *s.kit = kit;
}

/// The scene of `state` in a window of `size`, drawn at scale 2, in the
/// dark palette when `dark`, and its picture as RGBA rows. One renderer
/// draws the window, made before its first frame, so what it uploaded is
/// what the picture shows.
fn drawn(state: State, size: (f32, f32), dark: bool) -> (Runtime<App>, Vec<u8>) {
    let pixels = |points: f32| (points * SCALE).round() as u32;
    let mut pictures = Pictures::sized(pixels(size.0), pixels(size.1));
    let mut rt = window_of(size);
    rt.update(|s, _| {
        show(s, state);
        if dark {
            darken(s);
        }
    });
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
    assert!(steady, "{state:?} at {size:?} keeps changing");
    (rt, picture)
}

fn pane(rt: &Runtime<App>) -> u64 {
    settings_pane(&rt.state, crate::state::FIRST).expect("the window shows Settings")
}

/// The part of the window a picture of `state` shows, in window points: the
/// sheet with [`MARGIN`] round it, or the reference pictures' cut round the
/// page's column, as much of it as the window holds.
fn part(rt: &Runtime<App>, state: State, size: (f32, f32)) -> [f32; 4] {
    if matches!(state, State::Pick | State::Refused) {
        let [x, y, w, h] = rect_of(rt, crate::dialog::SURFACE).expect("the sheet is drawn");
        return [x - MARGIN, y - MARGIN, w + 2. * MARGIN, h + 2. * MARGIN];
    }
    let [x, y, _, _] =
        rect_of(rt, &format!("settings-head-{}", pane(rt))).expect("the page's head is drawn");
    let first = if state == State::Route {
        FIRST_WORDS_ROUTE
    } else {
        FIRST_WORDS_PAGE
    };
    let left = (x - COLUMN_LEFT).max(0.);
    let top = (y - first).max(0.);
    let right = (left + DRAWN.0).min(size.0);
    let bottom = (top + DRAWN.1).min(size.1);
    [left, top, right - left, bottom - top]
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

/// The parts the reference pictures draw, by the names their frames give
/// them, with the keys the app draws them under.
fn parts(rt: &Runtime<App>, state: State) -> Vec<(String, String)> {
    let pane = pane(rt);
    let mut found = vec![
        ("head".to_owned(), format!("settings-head-{pane}")),
        ("scope".to_owned(), scope_picker::key(pane)),
        ("add".to_owned(), fields::control_key(pane, ORDER)),
        ("list".to_owned(), format!("settings-list-{pane}-{ORDER}")),
        ("foot".to_owned(), "settings-edits".to_owned()),
        ("discard".to_owned(), review::DISCARD.to_owned()),
        ("review".to_owned(), review::REVIEW.to_owned()),
    ];
    if matches!(state, State::Pick | State::Refused) {
        found = vec![
            ("sheet".to_owned(), crate::dialog::SURFACE.to_owned()),
            ("sheet-head".to_owned(), crate::dialog::HEAD.to_owned()),
            ("sheet-foot".to_owned(), crate::dialog::FOOT.to_owned()),
            ("search".to_owned(), account_pick::SEARCH.to_owned()),
            ("cancel".to_owned(), account_pick::CANCEL.to_owned()),
            ("confirm".to_owned(), account_pick::ADD.to_owned()),
        ];
        let ids = [PERSONAL, WORKSPACE, REAUTH, EXPIRED, API_KEY];
        found.extend(
            ids.iter()
                .map(|id| (format!("account-{id}"), account_pick::row_key(id))),
        );
    }
    found
}

/// Writes the picture `(width, height, rgba)` as `<name>.png` in
/// `folder`'s board, with its frame `<name>.json` listing `boxes`.
fn write(
    folder: &Path,
    name: &str,
    (width, height, rgba): &(u32, u32, Vec<u8>),
    boxes: Vec<Value>,
) {
    let place = folder.join(BOARD);
    std::fs::create_dir_all(&place).expect("the pictures' folder");
    write_png(&place.join(format!("{name}.png")), *width, *height, rgba).expect("a picture");
    let frame = json!({
        "board": BOARD,
        "state": name,
        "width": *width as f32 / SCALE,
        "height": *height as f32 / SCALE,
        "scale": SCALE,
        "boxes": boxes,
    });
    std::fs::write(
        place.join(format!("{name}.json")),
        serde_json::to_vec_pretty(&frame).expect("a frame"),
    )
    .expect("a frame");
}

/// The boxes of the parts `rt` draws, from the picture's corner `origin`.
/// The search is the field round the sheet's text box, as the reference
/// picture draws it.
fn boxes(rt: &Runtime<App>, state: State, origin: [f32; 2]) -> Vec<Value> {
    let all = rt.elements();
    parts(rt, state)
        .into_iter()
        .filter_map(|(id, key)| {
            let at = all
                .iter()
                .position(|e| !e.exiting && e.key.as_deref() == Some(key.as_str()))?;
            let at = if key == account_pick::SEARCH {
                all[at].parent?
            } else {
                at
            };
            let [x, y, w, h] = all[at].rect;
            Some(json!({"id": id, "x": x - origin[0], "y": y - origin[1], "w": w, "h": h}))
        })
        .collect()
}

/// An sRGB colour's relative luminance, as WCAG 2 defines it.
fn luminance([r, g, b]: [u8; 3]) -> f64 {
    let linear = |c: u8| {
        let c = f64::from(c) / 255.;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
}

/// The contrast ratio of two colours, as WCAG 2 defines it.
fn contrast(a: [u8; 3], b: [u8; 3]) -> f64 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// The words of `e` as the picture shows them: the colour most of their
/// box is (the ground they stand on) and the colour of their strokes,
/// taken as the pixel that stands out from the ground most. None when the
/// box holds no strokes, or when part of it is out of sight: past the
/// window's edge, or past the edge of a part that scrolls or clips what it
/// holds.
fn measured(
    all: &[ElementInfo],
    at: usize,
    picture: &[u8],
    width: u32,
) -> Option<([u8; 3], [u8; 3])> {
    let e = &all[at];
    let [x, y, _, _] = e.rect;
    let [tw, th] = e.text_size?;
    let (left, top) = (x + e.inset[0], y + e.inset[1]);
    let (right, bottom) = (left + tw, top + th);
    let height = picture.len() / (width as usize * 4);
    let window = [0., 0., width as f32 / SCALE, height as f32 / SCALE];
    let mut next = Some(at);
    let mut sight = vec![window];
    while let Some(up) = next {
        if all[up].clips {
            sight.push(all[up].rect);
        }
        next = all[up].parent;
    }
    if sight.iter().any(|[sx, sy, sw, sh]| {
        left < sx - 0.5 || top < sy - 0.5 || right > sx + sw + 0.5 || bottom > sy + sh + 0.5
    }) {
        return None;
    }
    let pixel = |points: f32| (points * SCALE).round().max(0.) as usize;
    let (x0, y0) = (pixel(left), pixel(top));
    let (x1, y1) = (pixel(right).min(width as usize), pixel(bottom).min(height));
    let mut counts = std::collections::HashMap::<[u8; 3], usize>::new();
    for row in y0..y1 {
        for column in x0..x1 {
            let at = (row * width as usize + column) * 4;
            *counts
                .entry([picture[at], picture[at + 1], picture[at + 2]])
                .or_default() += 1;
        }
    }
    let (&ground, _) = counts
        .iter()
        .max_by_key(|(colour, count)| (**count, std::cmp::Reverse(**colour)))?;
    let ink = counts
        .keys()
        .copied()
        .max_by(|a, b| contrast(*a, ground).total_cmp(&contrast(*b, ground)))?;
    (ink != ground).then_some((ground, ink))
}

/// Whether element `at` is drawn inside an element keyed one of `keys`.
fn within(all: &[ElementInfo], at: usize, keys: &[String]) -> bool {
    let mut next = all[at].parent;
    while let Some(up) = next {
        if all[up]
            .key
            .as_deref()
            .is_some_and(|key| keys.iter().any(|held| held == key))
        {
            return true;
        }
        next = all[up].parent;
    }
    false
}

/// The words the order's pictures show, as the picture draws them: on
/// Routing's page the rows of account selection, the order and its
/// direction; on an order's page the page; on the sheet the sheet. One
/// line each: the words, whether they are dimmed (an account that can't be
/// picked), their contrast as drawn, the least they need, and the contrast
/// of the colour they were given with the ground drawn under them.
fn legibility(rt: &Runtime<App>, picture: &[u8], width: u32, state: State) -> Vec<String> {
    let all = rt.elements();
    let pane = pane(rt);
    let holders = match state {
        State::Pick | State::Refused => vec![crate::dialog::SURFACE.to_owned()],
        State::Route => ["/accounts/strategy", ORDER, "/accounts/ordered"]
            .map(|path| format!("settings-field-{pane}-{path}"))
            .to_vec(),
        State::NoPreference | State::Set | State::Rows => vec![
            format!("settings-head-{pane}"),
            format!("settings-page-{pane}"),
        ],
    };
    let mut lines = Vec::new();
    for (at, e) in all.iter().enumerate() {
        let Some(words) = e.text.as_deref() else {
            continue;
        };
        if e.exiting || words.trim().is_empty() || !within(&all, at, &holders) {
            continue;
        }
        let Some((ground, ink)) = measured(&all, at, picture, width) else {
            continue;
        };
        let least = if e.disabled { 3. } else { 4.5 };
        let drawn = contrast(ink, ground);
        // Rune's colours are linear, so their luminance is WCAG's.
        let given = e.text_color.map_or(f64::NAN, |colour| {
            let (a, b) = (f64::from(colour.luminance()), luminance(ground));
            (a.max(b) + 0.05) / (a.min(b) + 0.05)
        });
        let mut line = String::new();
        let _ = write!(
            line,
            "{}\t{words}\t{}\t{drawn:.2}\t{least}\t{given:.2}",
            if drawn + 0.005 >= least {
                "PASS"
            } else {
                "FAIL"
            },
            if e.disabled { "dimmed" } else { "plain" },
        );
        lines.push(line);
    }
    lines
}

/// Draws every scene at each size, in the light palette under `BOARD` in
/// `$ALFONSO_ACCOUNT_PICTURES/<width>/` and in the dark one into
/// `<width>-dark/`, and writes `legibility.tsv` there: the words of every
/// scene in both palettes, with their contrast as drawn.
#[test]
#[ignore = "draws pictures for crates/design-check into the folder ALFONSO_ACCOUNT_PICTURES names"]
fn account_order_pictures_for_reference_comparison() {
    let folder = PathBuf::from(
        std::env::var_os("ALFONSO_ACCOUNT_PICTURES")
            .expect("ALFONSO_ACCOUNT_PICTURES names the folder for the pictures"),
    );
    let mut table = vec![
        "palette\tscene\tsize\tresult\twords\tdrawn as\tcontrast\tleast\tgiven colour".to_owned(),
    ];
    for size in SIZES {
        let width = (size.0 * SCALE).round() as u32;
        for dark in [false, true] {
            let palette = if dark { "dark" } else { "light" };
            let at = if dark {
                folder.join(format!("{}-dark", size.0))
            } else {
                folder.join(format!("{}", size.0))
            };
            for (name, state) in SCENES {
                let (rt, picture) = drawn(state, size, dark);
                let part = part(&rt, state, size);
                let shown = cut(&picture, width, part);
                write(&at, name, &shown, boxes(&rt, state, [part[0], part[1]]));
                for line in legibility(&rt, &picture, width, state) {
                    table.push(format!("{palette}\t{name}\t{}x{}\t{line}", size.0, size.1));
                }
            }
        }
    }
    std::fs::create_dir_all(&folder).expect("the pictures' folder");
    std::fs::write(folder.join("legibility.tsv"), table.join("\n") + "\n")
        .expect("the legibility table");
}
