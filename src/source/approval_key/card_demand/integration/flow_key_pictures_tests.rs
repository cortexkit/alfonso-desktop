//! Illustrations of an automation install's key uses, drawn by the real dialog over
//! the real check of each recorded card, with only what a look-only picture may
//! stand in for (`ask_dialog::flow_key_study`): that a connection still needs its
//! key, the name the vault's catalog gives its provider, and the answers as they
//! stand before any press.
//!
//! The same cards are drawn again without the stand-ins, into a folder of
//! their own: those pictures and their checks are what this build shows.
//! Nothing matched here says anything about the live dialog.
//!
//! With `ALFONSO_FLOW_KEY_PICTURES` naming a folder, each window is written there
//! at two pixels per point, as `illustration/<state>-<shot>.png` and
//! `production/<state>-<shot>.png`. With `ALFONSO_FLOW_KEY_REFERENCES` naming a
//! folder holding reference pictures and their notes (`cards/` and `filing/`, which
//! aren't in this repository) as well, each illustration is compared with its
//! reference picture pixel by pixel, and the counts and a picture of the
//! differences go beside it. Without them the windows are still drawn and checked.

use std::path::{Path, PathBuf};

use rune::Runtime;
use rune::render::write_png;

use super::flow_key_window_tests::{
    BODY, CONNECT_SECTION, Case, FOOT, Held, KEY_ACCESS, Route, SCROLL, STUDY, case, drawn_whole,
    offers_its_answers, said_in_order, spoken, texts, three_connections, uses_drawn, whole_in_body,
    words_in,
};
use super::flow_keys::{recorded, says_any};
use super::*;
use crate::panes::ask_dialog::flow_key_study::{self, Study};
use crate::screen_tests::gpu::Pictures;
use crate::screen_tests::{rect_of, window_at_scale};

const PICTURES: &str = "ALFONSO_FLOW_KEY_PICTURES";
const REFERENCES: &str = "ALFONSO_FLOW_KEY_REFERENCES";
/// Two pixels per point.
const SCALE: u32 = 2;
const LARGE: (u32, u32) = (1280, 800);
const COMPACT: (u32, u32) = (980, 640);
/// The reference folder for this computer's own cards. It also holds older
/// reference pictures of a paired computer's card, which are never compared.
const LOCAL_FRAMES: &str = "cards";
/// The reference folder for a paired computer's card, whose pictures take the place
/// of the paired ones in the folder above.
const PAIRED_FRAMES: &str = "filing";
/// What a picture stands in for: the name the vault's catalog gives the
/// recordings' one provider, whose key is missing.
const ANTHROPIC: (&str, &str) = ("anthropic", "Anthropic");
/// The sentence a paired computer's card shows for it.
const ADD_ANTHROPIC: &str = "Add the Anthropic key on Study computer.";
const ADD_KEY_ROW: &str = "connect-anthropic-new-key-row";
/// The words of a pictured row whose tile has a logo, in any order: its name,
/// its line and its button. A tile without one shows a letter.
const ANTHROPIC_ROW: [&str; 3] = ["Add key\u{2026}", "Anthropic", "Needs a key"];

/// The words of the row keyed `key`, sorted.
fn row_words(rt: &Runtime<App>, key: &str) -> Vec<String> {
    let mut words = texts(&words_in(rt, key));
    words.sort();
    words
}

/// One reference case: a recorded card on a route at a size, with the shots taken
/// of it.
struct Frame {
    case: &'static str,
    route: Route,
    size: (u32, u32),
    shots: &'static [&'static str],
}

const FRAMES: [Frame; 7] = [
    Frame {
        case: "connect-only",
        route: Route::Local,
        size: LARGE,
        shots: &["top", "end"],
    },
    Frame {
        case: "bound-credential",
        route: Route::Local,
        size: LARGE,
        shots: &["top", "end"],
    },
    Frame {
        case: "mixed",
        route: Route::Local,
        size: LARGE,
        shots: &["top", "end"],
    },
    Frame {
        case: "mixed",
        route: Route::Local,
        size: COMPACT,
        shots: &["top", "scrolled-1", "end"],
    },
    Frame {
        case: "vault-declared",
        route: Route::Local,
        size: LARGE,
        shots: &["top", "end"],
    },
    Frame {
        case: "mixed",
        route: Route::Paired,
        size: LARGE,
        shots: &["top", "end"],
    },
    Frame {
        case: "mixed",
        route: Route::Paired,
        size: COMPACT,
        shots: &["top", "scrolled-1", "end"],
    },
];

impl Frame {
    fn state(&self) -> String {
        format!(
            "{}-{}-{}x{}",
            self.case,
            self.route.short(),
            self.size.0,
            self.size.1
        )
    }

    fn connects(&self) -> bool {
        case(self.case)
            .uses
            .iter()
            .any(|one| one.kind == "Connection")
    }
}

/// Where the pictures go and where the reference pictures are, when a run names
/// them.
struct Board {
    out: Option<PathBuf>,
    references: Option<PathBuf>,
}

impl Board {
    fn new() -> Self {
        Self {
            out: std::env::var_os(PICTURES).map(PathBuf::from),
            references: std::env::var_os(REFERENCES).map(PathBuf::from),
        }
    }
}

/// The pictures of one window, when the run names a folder.
struct Shots {
    pictures: Option<Pictures>,
    size: (u32, u32),
}

impl Shots {
    fn new(board: &Board, (width, height): (u32, u32)) -> Self {
        let size = (width * SCALE, height * SCALE);
        Self {
            pictures: board.out.as_ref().map(|_| Pictures::sized(size.0, size.1)),
            size,
        }
    }

    /// The window as it stands, after a frame with nothing new, so every
    /// glyph the last change brought is uploaded.
    fn take(&mut self, rt: &mut Runtime<App>) -> Option<Vec<u8>> {
        let pictures = self.pictures.as_mut()?;
        pictures.capture(rt);
        Some(pictures.capture(rt))
    }
}

/// Puts the recorded card on its route in a window of `size` at two pixels per
/// point, over the Asks place.
fn window(route: Route, size: (u32, u32), card: Value) -> Held {
    let mut held = Held::new(
        route,
        window_at_scale((size.0 as f32, size.1 as f32), SCALE as f32),
    );
    held.w
        .rt
        .update(|s, _| s.show_view_keyed(crate::views::NEEDS_PLACE));
    held.show(card);
    // The explanation offers Show all until it is measured; one line needs
    // none.
    for _ in 0..60 {
        if rect_of(&held.w.rt, "approval-show-all").is_none() {
            break;
        }
        held.w.rt.frame(0.);
    }
    held
}

/// Gives the dialog the picture's stand-ins, and has the window look only.
fn illustrate(held: &mut Held) {
    held.w.rt.update(|s, _| {
        let which = s.windows.first_id();
        assert!(flow_key_study::show(s, which, Study::missing(&[ANTHROPIC])));
        s.windows.scene_mut().gate.look_only();
    });
    for _ in 0..4 {
        held.w.rt.frame(0.);
    }
}

fn scrolled(rt: &Runtime<App>) -> f32 {
    rt.scroll_offset_f64(SCROLL).map_or(0., |(_, y)| y as f32)
}

fn scroll_to(rt: &mut Runtime<App>, y: f32) {
    rt.update(move |_, tx| tx.scroll_to_instant(SCROLL, 0., y));
    for _ in 0..3 {
        rt.frame(0.);
    }
}

fn to_end(rt: &mut Runtime<App>) {
    for _ in 0..20 {
        let before = scrolled(rt);
        rt.update(|_, tx| tx.scroll_to_bottom_instant(SCROLL));
        for _ in 0..3 {
            rt.frame(0.);
        }
        if (scrolled(rt) - before).abs() < 0.5 {
            return;
        }
    }
}

/// The body's words wholly in sight.
fn in_sight(rt: &Runtime<App>) -> Vec<String> {
    words_in(rt, BODY)
        .into_iter()
        .filter(|e| whole_in_body(rt, e.rect))
        .filter_map(|e| e.text)
        .collect()
}

/// What the reference notes record for `shot`: how far the body is scrolled, and
/// the words wholly in sight.
fn noted(board: &Board, frame: &Frame, shot: &str) -> Option<(f32, Vec<String>)> {
    let folder = match frame.route {
        Route::Local => LOCAL_FRAMES,
        Route::Paired => PAIRED_FRAMES,
    };
    let path = board
        .references
        .as_ref()?
        .join(folder)
        .join(format!("{}-{shot}.json", frame.state()));
    let notes: Value = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    let words = notes["words"]
        .as_array()?
        .iter()
        .filter_map(|words| words.as_str().map(str::to_owned))
        .collect();
    Some((notes["scroll"].as_f64()? as f32, words))
}

/// How `ours` differs from the reference picture at `reference`, pixel by pixel:
/// every pixel whose colour differs at all, those that differ by more than 16 of
/// 255 in some channel, the same two inside the dialog, and the smallest box
/// holding them. A picture of the differences goes to `diff`.
fn compare(
    ours: &[u8],
    size: (u32, u32),
    reference: &Path,
    dialog: [f32; 4],
    diff: &Path,
) -> Value {
    let Ok(approved) = image::open(reference) else {
        return json!({"reference": "missing"});
    };
    let approved = approved.to_rgba8();
    if approved.dimensions() != size {
        return json!({"reference": "another size", "size": approved.dimensions()});
    }
    let approved = approved.into_raw();
    let [x, y, w, h] = dialog.map(|v| v * SCALE as f32);
    let inside = |px: u32, py: u32| {
        (px as f32) >= x && (px as f32) < x + w && (py as f32) >= y && (py as f32) < y + h
    };
    let (mut any, mut over, mut any_in, mut over_in) = (0u64, 0u64, 0u64, 0u64);
    let mut most = 0u8;
    let mut bounds: Option<[u32; 4]> = None;
    let mut picture = Vec::with_capacity(ours.len());
    for (at, (a, b)) in ours.chunks(4).zip(approved.chunks(4)).enumerate() {
        let (px, py) = (at as u32 % size.0, at as u32 / size.0);
        let delta = (0..3).map(|c| a[c].abs_diff(b[c])).max().unwrap_or(0);
        if delta > 0 {
            any += 1;
            most = most.max(delta);
            if inside(px, py) {
                any_in += 1;
            }
            if delta > 16 {
                over += 1;
                if inside(px, py) {
                    over_in += 1;
                }
            }
            let [x0, y0, x1, y1] = bounds.get_or_insert([px, py, px, py]);
            *x0 = (*x0).min(px);
            *y0 = (*y0).min(py);
            *x1 = (*x1).max(px);
            *y1 = (*y1).max(py);
            picture.extend_from_slice(&[255, 0, 0, 255]);
        } else {
            // What matches stands faded, so the differences stand out.
            picture.extend(b[..3].iter().map(|v| 170 + v / 3));
            picture.push(255);
        }
    }
    let _ = write_png(diff, size.0, size.1, &picture);
    json!({
        "pixels": u64::from(size.0) * u64::from(size.1),
        "differing": any,
        "differing_over_16": over,
        "differing_in_dialog": any_in,
        "differing_in_dialog_over_16": over_in,
        "largest_channel_difference": most,
        "bounds": bounds,
        "dialog": [x, y, w, h],
    })
}

/// Draws `frame` with the picture's stand-ins, checks what it shows, and
/// when the run names folders writes and compares each shot. Returns the
/// comparison of each shot.
fn illustration(board: &Board, frame: &Frame) -> Vec<Value> {
    let state = frame.state();
    let mut held = window(
        frame.route,
        frame.size,
        recorded(case(frame.case).sample, frame.route.recorded()),
    );
    let mut shots = Shots::new(board, frame.size);
    illustrate(&mut held);
    let w = &mut held.w;
    let case: &Case = case(frame.case);
    assert_eq!(uses_drawn(&w.rt), case.uses.len(), "{state}");
    for (at, expected) in case.uses.iter().enumerate() {
        assert_eq!(
            texts(&words_in(&w.rt, &format!("vault-item-{at}"))),
            expected.words(),
            "{state}: use {at}"
        );
    }
    // The stand-ins: the row or the sentence right after the uses, and the
    // answers before any press.
    let connect = rect_of(&w.rt, CONNECT_SECTION);
    assert_eq!(connect.is_some(), frame.connects(), "{state}");
    if let Some([_, connect_top, ..]) = connect {
        let [_, uses_top, _, uses_high] = rect_of(&w.rt, KEY_ACCESS).unwrap();
        assert!(connect_top > uses_top + uses_high - 0.5, "{state}");
        let drawn = texts(&words_in(&w.rt, CONNECT_SECTION));
        assert_eq!(
            drawn.first().map(String::as_str),
            Some("CONNECT WHAT IT NEEDS"),
            "{state}"
        );
        match frame.route {
            Route::Local => assert_eq!(row_words(&w.rt, ADD_KEY_ROW), ANTHROPIC_ROW, "{state}"),
            Route::Paired => {
                assert_eq!(drawn[1..], [ADD_ANTHROPIC], "{state}");
                let said = spoken(&w.rt);
                assert_eq!(
                    said.iter().filter(|words| *words == ADD_ANTHROPIC).count(),
                    1,
                    "{state}"
                );
            }
        }
        assert!(!says_any(w, alfonso_core::connect::NOTE), "{state}");
    }
    let foot = texts(&words_in(&w.rt, FOOT));
    assert!(
        foot.iter().any(|words| words == "Approve") && foot.iter().any(|words| words == "Decline"),
        "{state}: {foot:?}"
    );
    drawn_whole(&w.rt, frame.size.0 as f32);

    let dialog = rect_of(&w.rt, crate::dialog::SURFACE).unwrap();
    let mut results = Vec::new();
    for shot in frame.shots {
        let reference = noted(board, frame, shot);
        match *shot {
            "top" => scroll_to(&mut w.rt, 0.),
            "end" => to_end(&mut w.rt),
            _ => {
                let at = reference.as_ref().map_or(0., |(scroll, _)| *scroll);
                scroll_to(&mut w.rt, at);
            }
        }
        let words = in_sight(&w.rt);
        let mut result = json!({
            "state": state,
            "shot": shot,
            "scroll": scrolled(&w.rt),
            "words": words,
        });
        if let Some((scroll, approved)) = &reference {
            result["approved_scroll"] = json!(scroll);
            result["words_match"] = json!(*approved == words);
            if *approved != words {
                result["approved_words"] = json!(approved);
            }
        }
        if let (Some(out), Some(rgba)) = (&board.out, shots.take(&mut w.rt)) {
            let folder = out.join("illustration");
            std::fs::create_dir_all(&folder).unwrap();
            let name = format!("{state}-{shot}");
            write_png(
                &folder.join(format!("{name}.png")),
                shots.size.0,
                shots.size.1,
                &rgba,
            )
            .unwrap();
            if let Some(references) = &board.references {
                let frames = match frame.route {
                    Route::Local => LOCAL_FRAMES,
                    Route::Paired => PAIRED_FRAMES,
                };
                result["pixels"] = compare(
                    &rgba,
                    shots.size,
                    &references.join(frames).join(format!("{name}.png")),
                    dialog,
                    &folder.join(format!("{name}-diff.png")),
                );
            }
        }
        results.push(result);
    }
    results
}

/// Draws the same card as the person gets it, with no stand-ins, at the
/// frame's size: its uses listed, its own answers, and nothing to connect or
/// to add elsewhere. Writes its top and end when the run names a
/// folder.
fn production(board: &Board, frame: &Frame) -> Value {
    let state = frame.state();
    let mut held = window(
        frame.route,
        frame.size,
        recorded(case(frame.case).sample, frame.route.recorded()),
    );
    let mut shots = Shots::new(board, frame.size);
    let w = &mut held.w;
    assert_eq!(uses_drawn(&w.rt), case(frame.case).uses.len(), "{state}");
    offers_its_answers(w, case(frame.case).uses.len() == 1);
    let mut written = Vec::new();
    for shot in ["top", "end"] {
        if shot == "end" {
            to_end(&mut w.rt);
        }
        offers_its_answers(w, case(frame.case).uses.len() == 1);
        if let (Some(out), Some(rgba)) = (&board.out, shots.take(&mut w.rt)) {
            let folder = out.join("production");
            std::fs::create_dir_all(&folder).unwrap();
            let name = format!("{state}-{shot}");
            write_png(
                &folder.join(format!("{name}.png")),
                shots.size.0,
                shots.size.1,
                &rgba,
            )
            .unwrap();
            written.push(name);
        }
    }
    held.sent_nothing();
    json!({"state": state, "uses": uses_drawn(&held.w.rt), "written": written})
}

/// Writes `results` as `name` in the run's folder, when it names one.
fn report(board: &Board, name: &str, results: &Value) {
    if let Some(out) = &board.out {
        std::fs::create_dir_all(out).unwrap();
        std::fs::write(out.join(name), serde_json::to_vec_pretty(results).unwrap()).unwrap();
    }
}

#[test]
fn the_illustrations_draw_with_the_real_check_and_the_pictures_stand_ins() {
    let board = Board::new();
    let results: Vec<Value> = FRAMES
        .iter()
        .flat_map(|frame| illustration(&board, frame))
        .collect();
    report(&board, "illustration.json", &json!(results));
}

#[test]
fn the_same_cards_without_stand_ins_offer_nothing_to_connect() {
    let board = Board::new();
    let results: Vec<Value> = FRAMES
        .iter()
        .map(|frame| production(&board, frame))
        .collect();
    report(&board, "production.json", &json!(results));
}

/// The look-only sentence for a paired computer's card says each provider
/// once, in the card's order, however many of its connections use it; this
/// computer's pictured rows stay one per reference.
#[test]
fn a_provider_used_twice_is_named_once_on_a_paired_computers_card() {
    let long = (
        "storyboard-preview-accessibility-verification-provider",
        "Storyboard Preview",
    );
    for route in [Route::Local, Route::Paired] {
        let mut held = Held::new(route, crate::screen_tests::window_of((980., 640.)));
        held.show(three_connections(route));
        held.w.rt.update(|s, _| {
            let which = s.windows.first_id();
            assert!(flow_key_study::show(
                s,
                which,
                Study::missing(&[ANTHROPIC, long])
            ));
        });
        for _ in 0..4 {
            held.w.rt.frame(0.);
        }
        let drawn = texts(&words_in(&held.w.rt, CONNECT_SECTION));
        let said = spoken(&held.w.rt);
        match route {
            Route::Local => {
                assert_eq!(row_words(&held.w.rt, ADD_KEY_ROW), ANTHROPIC_ROW);
                assert_eq!(
                    row_words(&held.w.rt, "connect-anthropic-second-key-row"),
                    ANTHROPIC_ROW
                );
                assert_eq!(
                    row_words(&held.w.rt, &format!("connect-{}-long-key-row", long.0)),
                    ["Add key\u{2026}", "Needs a key", "S", "Storyboard Preview"]
                );
            }
            Route::Paired => {
                let sentences = [
                    ADD_ANTHROPIC.to_owned(),
                    flow_key_study::add_on("Storyboard Preview", STUDY),
                ];
                assert_eq!(drawn[1..], sentences);
                said_in_order(&said, &sentences);
                assert_eq!(
                    said.iter().filter(|words| **words == sentences[0]).count(),
                    1
                );
            }
        }
        held.sent_nothing();
    }
}

/// A pictured row's button, pressed in a window whose gate takes presses,
/// opens no key form and sends nothing: it acts only on a need the card
/// itself shows, which a fleet install's connection never is here.
#[test]
fn a_pictured_add_key_opens_and_sends_nothing() {
    let mut held = Held::new(Route::Local, crate::screen_tests::window_of((1280., 800.)));
    held.show(recorded(case("mixed").sample, "local-desktop"));
    held.w.rt.update(|s, _| {
        let which = s.windows.first_id();
        assert!(flow_key_study::show(s, which, Study::missing(&[ANTHROPIC])));
    });
    for _ in 0..4 {
        held.w.rt.frame(0.);
    }
    let add = "connect-anthropic-new-key-button";
    assert!(rect_of(&held.w.rt, ADD_KEY_ROW).is_some());
    assert!(rect_of(&held.w.rt, add).is_some());
    assert!(
        held.w
            .rt
            .accessibility_action(add, rune::accesskit::Action::Click, None)
    );
    for _ in 0..4 {
        held.w.rt.frame(0.);
    }
    assert!(rect_of(&held.w.rt, "connect-anthropic-new-key-field-0").is_none());
    let mut describes = 0;
    held.w
        .rt
        .update(|s, _| describes = crate::panes::sign_ins::connect_describes_for_test(s).len());
    assert_eq!(describes, 0);
    held.sent_nothing();
}

/// What a run calls the section captions' ink it draws, named by
/// `ALFONSO_FLOW_KEY_CAPTION` ("current" when unset), for the folder it
/// writes to; the build itself decides the ink.
const CAPTION: &str = "ALFONSO_FLOW_KEY_CAPTION";

/// Each section caption drawn in the dialog, as it reads, with its contrast
/// on the ground it is drawn on.
fn caption_ratios(rt: &Runtime<App>) -> Vec<(String, f32)> {
    let elements = rt.elements();
    let paper = rt.state.palette.paper;
    words_in(rt, crate::dialog::SURFACE)
        .into_iter()
        .filter(|e| {
            e.role == "heading"
                && e.text
                    .as_ref()
                    .zip(e.label.as_ref())
                    .is_some_and(|(text, label)| *text == label.to_uppercase() && text != label)
        })
        .map(|e| {
            let ground = super::flow_key_window_tests::ground(&elements, &e, paper);
            let ink = e.text_color.expect("drawn words have a colour");
            let ink = ground.mix(ink.alpha(1.), ink.a);
            (
                e.text.clone().unwrap_or_default(),
                super::flow_key_window_tests::ratio(ink, ground),
            )
        })
        .collect()
}

/// To compare one ink for the section captions with another: the mixed
/// card's dialog on both routes, with and without the picture's stand-ins,
/// in each of the app's themes, written with each caption's measured
/// contrast under `captions/<variant>/<theme>/`. Runs only when a run names
/// a folder.
#[test]
fn section_captions_drawn_for_the_ink_comparison() {
    use crate::palette::{Palette, Theme};
    let board = Board::new();
    let Some(out) = board.out.clone() else {
        return;
    };
    let variant = std::env::var(CAPTION).unwrap_or_else(|_| "current".into());
    let mut measured = Vec::new();
    for (theme_name, theme) in [("light", Theme::DEFAULT_LIGHT), ("warm", Theme::WARM_LIGHT)] {
        let folder = out.join("captions").join(&variant).join(theme_name);
        std::fs::create_dir_all(&folder).unwrap();
        for (route, illustrated) in [
            (Route::Local, false),
            (Route::Paired, false),
            (Route::Local, true),
        ] {
            let mut held = Held::new(
                route,
                window_at_scale((LARGE.0 as f32, LARGE.1 as f32), SCALE as f32),
            );
            held.w.rt.update(move |s, _| {
                *s.palette = Palette::of(&theme);
                s.show_view_keyed(crate::views::NEEDS_PLACE);
            });
            held.show(recorded(case("mixed").sample, route.recorded()));
            if illustrated {
                illustrate(&mut held);
            }
            let mut shots = Shots::new(&board, LARGE);
            let w = &mut held.w;
            for shot in ["top", "end"] {
                if shot == "end" {
                    to_end(&mut w.rt);
                }
                let state = format!(
                    "mixed-{}-{}-1280x800-{shot}",
                    route.short(),
                    if illustrated {
                        "illustration"
                    } else {
                        "production"
                    }
                );
                if let Some(rgba) = shots.take(&mut w.rt) {
                    write_png(
                        &folder.join(format!("{state}.png")),
                        shots.size.0,
                        shots.size.1,
                        &rgba,
                    )
                    .unwrap();
                }
                for (caption, ratio) in caption_ratios(&w.rt) {
                    measured.push(json!({
                        "variant": variant,
                        "theme": theme_name,
                        "frame": state,
                        "caption": caption,
                        "ratio": (ratio * 100.).round() / 100.,
                    }));
                }
            }
        }
    }
    std::fs::write(
        out.join("captions").join(format!("{variant}.json")),
        serde_json::to_vec_pretty(&measured).unwrap(),
    )
    .unwrap();
}
