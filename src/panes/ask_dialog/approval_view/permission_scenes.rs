//! Pictures of a bot permission review, one for each state of the set: the
//! first rows of the 37-row card (`first`), the same card scrolled to its end
//! (`last`), the two-row card (`mixed`), that card with Details open and
//! scrolled to its end (`details`) and the one-repository card (`one`). Each is
//! drawn at the three window sizes of `SIZES`.
//!
//! Every picture is a real window with no screen. The Permissions page stands
//! behind the dialog, set up by that page's own offline scene. The card is the
//! producer's served example in fixtures/grant-card-v2.3, read by the same
//! decoder a live `consent.get` reply goes through, listed as a watch change
//! lists it and opened as a press opens it. The test footer shows the two
//! answers and records which one was pressed. It never asks the input gate to
//! authorize a write or sends an answer.
//!
//! Run with `ALFONSO_PERMISSION_PICTURES` naming a folder, each window is
//! written there in `BOARD`'s subfolder as `<name>-<width>.png`. Beside it, a
//! frame (`.json`) records where the dialog, its pinned head, the part of its
//! body in sight and its answers were drawn. `crates/design-check` can compare
//! those pictures and frames with reference pictures. The times are worded in
//! Madrid's calendar, so that run must set `TZ=Europe/Madrid`: the window then
//! words dates from a fixed clock of its own. Without the folder the windows
//! are still set up and checked, but nothing is drawn to a file.

use std::path::{Path, PathBuf};

use alfonso_core::clock::Zone;
use alfonso_core::model::Model;
use alfonso_core::wire::consent::{self, Card, Update};
use chrono::Offset;
use rune::render::write_png;
use rune::{ElementInfo, Runtime};
use serde_json::{Value, json};

use super::permission::{self as view, Chosen, begin_study};
use super::{CARD, FOOT};
use crate::dialog::one_holder::By;
use crate::dialog::{Dialog, SURFACE};
use crate::scene_clock::Clock;
use crate::screen_tests::gpu::Pictures;
use crate::screen_tests::{click, rect_of, settle, top_of, window_of};
use crate::state::App;

/// The subfolder under the output folder that the pictures go in.
const BOARD: &str = "grant-groups";

/// The window sizes each state is drawn at, in points at scale 1.
const SIZES: [(u32, u32); 3] = [(980, 640), (1280, 800), (1728, 1080)];

/// The Permissions page as its offline scene leaves it, shown behind the
/// dialog.
const BACKDROP: &str = "permission-results-all";

/// When the served cards were made: 15 January 2027, 08:00 UTC, 09:00 in
/// Madrid. The window's clock stands still here, ten minutes before each
/// card's answer deadline.
pub(crate) const AT: i64 = 1_800_000_000_000;

/// The served cards' delivery deadline, 08:10 UTC, and the note that words it
/// in Madrid's calendar.
const DELIVER_BY: i64 = 1_800_000_600_000;
const MADRID_NOTE: &str = "Each computer must receive this approval by 15 January 2027 at 09:10.";

/// The clock the window reads: always [`AT`].
fn scene_wall() -> i64 {
    AT
}

/// One scene of the set: the served case it shows, whether Details is open and
/// whether the body is scrolled to its very end rather than left at its top.
struct Drawing {
    name: &'static str,
    case: &'static str,
    details: bool,
    end: bool,
}

const FIRST: Drawing = Drawing {
    name: "first",
    case: "keep-existing-37-rows",
    details: false,
    end: false,
};
const LAST: Drawing = Drawing {
    name: "last",
    case: "keep-existing-37-rows",
    details: false,
    end: true,
};
const MIXED: Drawing = Drawing {
    name: "mixed",
    case: "use-mixed",
    details: false,
    end: false,
};
const DETAILS: Drawing = Drawing {
    name: "details",
    case: "use-mixed",
    details: true,
    end: true,
};
const ONE: Drawing = Drawing {
    name: "one",
    case: "use-one-repository",
    details: false,
    end: false,
};

/// The served `consent.get` reply for `case`, as it came, with its
/// `result` wrapper.
fn served(case: &str) -> Value {
    let vectors: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/grant-card-v2.3/cases.json"
    ))
    .expect("the served examples");
    vectors["cases"]
        .as_array()
        .expect("a list of served examples")
        .iter()
        .find(|served| served["case"] == case)
        .unwrap_or_else(|| panic!("no served case {case}"))["get"]["reply"]
        .clone()
}

/// The folder pictures go to, if this run draws them.
fn picture_folder() -> Option<PathBuf> {
    std::env::var_os("ALFONSO_PERMISSION_PICTURES").map(PathBuf::from)
}

/// Puts the Permissions page behind the approval dialog, with the window's
/// clock standing still at [`AT`]. The tests that draw the review from the
/// grant driver's own states share it, so their pictures stand over the same
/// page.
pub(crate) fn backdrop(s: &mut App) {
    let (_, backdrop) = crate::panes::permissions::scenes::SCENES
        .iter()
        .find(|(name, _)| *name == BACKDROP)
        .expect("the Permissions page's offline scene");
    backdrop(s);
    // That scene leaves its own removal review open over the page; only
    // the page itself stays behind the approval.
    let window = s.windows.first_id();
    s.close_dialog(window);
    s.pin_sample_time(AT);
    // A clock of the window's own that isn't pinned to the sample's, so
    // the window words dates in the local calendar, not in UTC.
    s.clock = Clock::new(false, scene_wall);
}

/// Gives the window the sample's own Alfonsos and asks at [`AT`] again, with
/// the listed card `id` joining those asks as the model lists it, so the page
/// and its counts include the listed card. A window with a connection builds
/// its model from what it has read, which holds none of the sample's.
pub(crate) fn sample_with(s: &mut App, id: &str) {
    let listed = crate::source::model(&s.data, AT).asks;
    *s.model = Model::sample(AT);
    s.model
        .asks
        .extend(listed.into_iter().filter(|ask| ask.id == id));
}

/// Shows the Permissions page with `card` listed and its answers visible
/// in the approval dialog. The window's clock stays at the card's creation.
fn show(s: &mut App, card: Card) {
    backdrop(s);
    let window = s.windows.first_id();
    let id = card.id.clone();
    s.data.approvals.apply(Update::Changed(Box::new(card)));
    // The sample's own asks stay listed; the card joins them.
    sample_with(s, &id);
    assert!(
        super::super::open(s, By::Itself(window), &id),
        "the permission card opens in the approval dialog"
    );
    let Some(Dialog::Ask(opened)) = &mut *s.windows.first_mut().dialog else {
        panic!("the approval dialog is not open")
    };
    begin_study(opened, Chosen::default());
}

pub(in crate::panes::ask_dialog) fn show_case(s: &mut App, case: &str, details: bool) {
    let reply = serde_json::to_vec(&served(case)).unwrap();
    show(
        s,
        consent::card_from_bytes(&reply).expect("the served permission card"),
    );
    if let Some(Dialog::Ask(opened)) = &mut *s.windows.first_mut().dialog {
        opened.approval_folds.details = Some(details);
    }
}

fn keyed(rt: &Runtime<App>, key: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|element| !element.exiting && element.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} is not drawn"))
}

/// Whether the element `key` is drawn whole inside the body's viewport.
fn whole_in_body(rt: &Runtime<App>, key: &str) -> bool {
    let [_, top, _, high] = keyed(rt, key).rect;
    let [_, body_top, _, body_high] = rect_of(rt, CARD).expect("the review's body is drawn");
    top >= body_top - 0.5 && top + high <= body_top + body_high + 0.5
}

fn scrolled(rt: &Runtime<App>) -> f64 {
    rt.scroll_offset_f64(CARD)
        .expect("the review's body scrolls")
        .1
}

/// Scrolls the review's body to its very end and waits there: rows built
/// on the way can lengthen the body, so it goes again until it stays.
pub(crate) fn to_end(rt: &mut Runtime<App>) {
    for _ in 0..20 {
        let before = scrolled(rt);
        rt.update(|_, tx| tx.scroll_to_bottom_instant(CARD));
        settle(rt, 3);
        if (scrolled(rt) - before).abs() < 0.5 {
            return;
        }
    }
    panic!("the review's body never came to rest at its end");
}

/// The four parts measured beside each picture, each by the key it is drawn
/// under: the whole dialog with its outer rule, the pinned head, the part of
/// the body in sight and the answers with the rule above them.
const MEASURED: [(&str, &str); 4] = [
    ("dialog", SURFACE),
    ("head", view::PERMISSION_HEAD),
    ("body", CARD),
    ("answers", FOOT),
];

/// The JSON frame written beside a picture: its size and scale, and where each
/// measured part was drawn, in window points. Gives the names of the parts that
/// weren't drawn as well.
fn frame(
    rt: &Runtime<App>,
    state: &str,
    (width, height): (u32, u32),
) -> (Value, Vec<&'static str>) {
    let mut boxes = Vec::new();
    let mut missing = Vec::new();
    for (id, key) in MEASURED {
        match rect_of(rt, key) {
            Some([x, y, w, h]) => boxes.push(json!({"id": id, "x": x, "y": y, "w": w, "h": h})),
            None => missing.push(id),
        }
    }
    let frame = json!({
        "board": BOARD,
        "state": state,
        "width": width,
        "height": height,
        "scale": 1,
        "boxes": boxes,
    });
    (frame, missing)
}

/// Checks that the window words the delivery deadline in Madrid's calendar: a
/// picture drawn in another zone would word it differently.
pub(crate) fn assert_madrid(rt: &Runtime<App>) {
    let offset = Zone::Local
        .at(DELIVER_BY)
        .map(|at| at.offset().fix().local_minus_utc());
    assert_eq!(
        offset,
        Some(3_600),
        "pictures are drawn in Madrid's calendar: run them with TZ=Europe/Madrid"
    );
    assert!(
        top_of(rt, MADRID_NOTE).is_some(),
        "the delivery note doesn't read {MADRID_NOTE:?}"
    );
}

/// Draws `drawing` at each size, checks the window's state and what stands in
/// sight, and writes the picture and its frame when this run writes them.
fn draw(drawing: &Drawing) {
    let folder = picture_folder();
    let reply = served(drawing.case);
    let rows = reply["result"]["grant"]["card"]["rows"]
        .as_array()
        .expect("the served card's rows")
        .len();
    for (width, height) in SIZES {
        let state = format!("{}-{width}", drawing.name);
        let mut rt = window_of((width as f32, height as f32));
        // One renderer for the window's whole life, from its first frame,
        // so every glyph it has uploaded is still there for the picture.
        let mut pictures = folder.as_ref().map(|_| Pictures::sized(width, height));
        let mut capture = |rt: &mut Runtime<App>| pictures.as_mut().map(|p| p.capture(rt));
        capture(&mut rt);
        let card = consent::card_from_bytes(&serde_json::to_vec(&reply).unwrap())
            .unwrap_or_else(|error| panic!("{state}: the served card doesn't read: {error}"));
        assert!(
            card.grant_review().is_some(),
            "{state}: the served card has no checked review"
        );
        assert_eq!(
            reply["result"]["createdAtMs"].as_i64(),
            Some(AT),
            "{state}: the window's clock"
        );
        let title = card.title.clone();
        rt.update(move |s, _| show(s, card));
        settle(&mut rt, 3);
        capture(&mut rt);
        if drawing.details {
            // Details stands at the end of the body; it opens as a press
            // in sight opens it.
            to_end(&mut rt);
            assert!(
                whole_in_body(&rt, view::DETAILS),
                "{state}: Details is out of sight"
            );
            let details = keyed(&rt, view::DETAILS).rect;
            click(&mut rt, details);
            settle(&mut rt, 2);
        }
        if drawing.end {
            to_end(&mut rt);
        }
        capture(&mut rt);

        assert_eq!(
            keyed(&rt, view::TITLE).label.as_deref(),
            Some(title.as_str()),
            "{state}: the title"
        );
        assert_eq!(
            keyed(&rt, view::DETAILS).expanded,
            Some(drawing.details),
            "{state}: whether Details is open"
        );
        for index in 0..2 {
            assert!(
                rect_of(&rt, &view::choice_key(index)).is_some(),
                "{state}: the study's answer {} is not drawn",
                index + 1
            );
        }
        if drawing.end {
            let last = if drawing.details {
                view::detail_key(rows - 1)
            } else {
                view::DETAILS.to_owned()
            };
            assert!(scrolled(&rt) > 0., "{state}: the body did not scroll");
            assert!(
                whole_in_body(&rt, &last),
                "{state}: {last} is not in sight at the body's end"
            );
        } else {
            assert!(
                scrolled(&rt).abs() < 0.5,
                "{state}: the body is not at its top"
            );
            assert!(
                whole_in_body(&rt, &view::row_key(0)),
                "{state}: the first row is not in sight"
            );
        }

        let (frame, missing) = frame(&rt, &state, (width, height));
        if let Some(folder) = &folder {
            assert_madrid(&rt);
            // The picture after a frame with nothing new, so every glyph
            // the last change brought is already uploaded.
            capture(&mut rt);
            let rgba = capture(&mut rt).expect("a renderer while drawing pictures");
            write(folder, &state, (width, height), &rgba, &frame);
        }
        assert!(
            missing.is_empty(),
            "{state}: no native measurement of {missing:?}"
        );
    }
}

/// Writes the picture `rgba` and its frame as JSON.
fn write(folder: &Path, state: &str, (width, height): (u32, u32), rgba: &[u8], frame: &Value) {
    let board = folder.join(BOARD);
    std::fs::create_dir_all(&board).expect("the pictures' folder");
    write_png(&board.join(format!("{state}.png")), width, height, rgba).expect("the picture");
    std::fs::write(
        board.join(format!("{state}.json")),
        serde_json::to_vec_pretty(frame).expect("the frame as JSON"),
    )
    .expect("the frame");
}

#[test]
fn the_first_rows_of_the_37_permission_card_at_each_size() {
    draw(&FIRST);
}

#[test]
fn the_end_of_the_37_permission_card_with_details_folded_at_each_size() {
    draw(&LAST);
}

#[test]
fn the_two_row_card_at_each_size() {
    draw(&MIXED);
}

#[test]
fn the_two_row_card_with_details_open_at_its_end_at_each_size() {
    draw(&DETAILS);
}

#[test]
fn the_one_repository_card_at_each_size() {
    draw(&ONE);
}
