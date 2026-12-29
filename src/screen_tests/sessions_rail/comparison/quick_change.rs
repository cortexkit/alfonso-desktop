//! Writes pictures and part boxes of the sheet that changes a computer's three
//! personas, in the form `crates/design-check` compares, for comparing with
//! reference pictures which aren't in this repository, over the form as
//! `quick_form.rs` draws it. Written by hand, on a computer with a graphics device:
//!
//! `QUICK_PERSONAS_DESIGN_OUT=<folder> cargo test -p alfonso-desktop --lib -- \
//!  --ignored capture_quick_change`
//!
//! writes `<folder>/quick-personas/<state>-<width>.png` and `.json` for the states
//! `change` (the sheet as it opens), `pending` (Reviewer put in Code and web's
//! place, not saved) and `mine` (that saved, and Reviewer picked), at 980, 1280 and
//! 1728 points wide; and, for looking at, further states: `sheet-refused` (a save
//! refused for one of the three), `sheet-unconfirmed` (one nothing confirmed, and
//! the three read again), `sheet-unread` (they couldn't be, with Check again),
//! `sheet-missing` (one of the saved three isn't installed, and two are the same)
//! and `sheet-long` (long words in every name).
//!
//! What the sheet shows is sample data made up for these tests, as in the form
//! under it, never recorded data. Reviewer goes in the draft by the step the list
//! Replace… opens takes ([`saves::choose`]); `quick_replace.rs` draws that list.

use alfonso_core::panes::quick_sessions::{OpenDraftId, STARTERS};

use super::quick_form::{REVIEW, boxes as form_boxes, form_page, personas, typed};
use super::quick_personas::{SIZES, write_state};
use super::*;
use crate::dialog::SURFACE;
use crate::rail::quick_form::persona_key;
use crate::rail::quick_personas::{
    AGAIN, CANCEL, EXPLAINS, LINE, RESTORE, about_key, replace_key, row_key,
};
use crate::screen_tests::sessions_rail::chat::{drawn_text, settle_gate};
use crate::source::quick_sessions::forms;
use crate::source::quick_sessions::saves::{self, SAVE};
use crate::state::FIRST;

pub(super) const REVIEWER: &str = "@example/session-reviewer";
pub(super) const RELEASE_EDITOR: &str = "@example/session-release-editor";
const REVIEWER_ABOUT: &str =
    "Checks my changes against the project guidelines. Reads files without editing them.";
pub(super) const SENTENCE: &str =
    "A persona named by someone who wanted every one of its parts in its name";

/// The three sample personas with the person's own two among those to choose from.
pub(super) fn with_own() -> Value {
    let mut read = personas(false);
    let candidates = read["result"]["candidates"].as_array_mut().unwrap();
    for (persona, title, description) in [
        (REVIEWER, "Reviewer", REVIEWER_ABOUT),
        (
            RELEASE_EDITOR,
            "Release editor",
            "Turns my notes into a short changelog. Reads project files and checks links.",
        ),
    ] {
        candidates.push(
            json!({"persona": persona, "title": title, "description": description,
                "version": "1.0.0", "eligible": true}),
        );
    }
    read
}

/// The same with Reviewer as the third of the three.
fn with_reviewer() -> Value {
    let mut read = with_own();
    read["result"]["slots"][2] = json!({"persona": REVIEWER, "title": "Reviewer",
        "description": REVIEWER_ABOUT, "version": "1.0.0", "state": "ready"});
    read
}

/// Reads `read` as the form's computer's personas.
fn reads(rig: &mut Rig, id: OpenDraftId, read: Value) {
    let script = rig.service().script.clone();
    let before = script.persona_reads();
    script.always("session.personas", read);
    rig.rt.update(move |s, _| forms::read_again(s, id));
    rig.until("the personas read", |rig| {
        script.persona_reads() > before
            && forms::slots(&rig.rt.state, id).is_some_and(|(_, now)| now)
    });
    rig.settle();
}

/// The sample form with its third persona picked and its message typed, under the
/// sheet; then `draw`.
pub(super) fn sheet_page(size: (u32, u32), read: Value, draw: impl FnOnce(&mut Rig, OpenDraftId)) {
    form_page(size, false, |rig, id| {
        click_key(&mut rig.rt, &persona_key(2));
        typed(rig, id, REVIEW);
        reads(rig, id, read);
        rig.rt.update(move |s, tx| saves::open(s, id, tx));
        settle(&mut rig.rt, 3);
        draw(rig, id);
    });
}

pub(super) fn puts(rig: &mut Rig, at: usize, selector: &'static str) {
    rig.rt
        .update(move |s, _| assert!(saves::choose(s, FIRST, at, selector)));
    settle(&mut rig.rt, 2);
}

fn save(rig: &mut Rig) {
    settle_gate(&mut rig.rt);
    click_key(&mut rig.rt, SAVE);
}

fn until_says(rig: &mut Rig, words: &str) {
    rig.until(words, |rig| drawn_text(&rig.rt, words));
    rig.settle();
}

/// The boxes of the form under the sheet and of the sheet, each with the key of the
/// element drawn for it.
fn boxes() -> Vec<(String, String)> {
    // Measures the form over the state `web`.
    let mut boxes = form_boxes("web");
    boxes.extend(
        [
            (".sheet#0", SURFACE),
            (".flat#4", CANCEL),
            (".flat#5", SAVE),
        ]
        .map(|(id, key)| (id.to_owned(), key.to_owned())),
    );
    for at in 0..3 {
        boxes.push((format!(".flat#{}", at + 1), replace_key(at)));
        boxes.push((format!(".person-entry#{at}"), row_key(at)));
        boxes.push((format!(".purpose#{at}"), about_key(at)));
    }
    boxes
}

pub(super) fn write(
    out: &std::path::Path,
    rig: &mut Rig,
    state: &str,
    size: (u32, u32),
    boxes: &[(String, String)],
) {
    let boxes: Vec<(&str, &str)> = boxes
        .iter()
        .map(|(id, key)| (id.as_str(), key.as_str()))
        .collect();
    write_state(
        out,
        &mut rig.rt,
        &format!("{state}-{}", size.0),
        size,
        &boxes,
    );
}

/// Refuses the third of the three of the next save, as not installed.
fn refuse_third(rig: &Rig) {
    rig.service().script.queue_refused(
        "session.set_personas",
        json!({"code": "persona_not_installed", "message": "Not installed.",
            "detail": {"slot": 2}}),
    );
}

/// An answer that is no receipt: it confirms nothing.
fn answer_nothing(rig: &Rig) {
    rig.service()
        .script
        .queue_made("session.set_personas", json!({"result": {}}));
}

#[test]
#[ignore = "writes quick-personas comparison pictures and needs an off-screen GPU"]
fn capture_quick_change() {
    let out = std::path::PathBuf::from(
        std::env::var_os("QUICK_PERSONAS_DESIGN_OUT").expect("set QUICK_PERSONAS_DESIGN_OUT"),
    );
    let boxes = boxes();
    for size in SIZES {
        // Each picture is of a window of its own: a second one of the same
        // window would be drawn without the letters of the first.
        sheet_page(size, with_own(), |rig, _| {
            write(&out, rig, "change", size, &boxes);
        });
        sheet_page(size, with_own(), |rig, _| {
            puts(rig, 2, REVIEWER);
            write(&out, rig, "pending", size, &boxes);
        });
        sheet_page(size, with_own(), |rig, _| {
            puts(rig, 2, REVIEWER);
            rig.service().script.queue_made(
                "session.set_personas",
                json!({"result": {"slots": with_reviewer()["result"]["slots"]}}),
            );
            save(rig);
            rig.until("the sheet closed", |rig| {
                element(&rig.rt, SURFACE).is_none()
            });
            click_key(&mut rig.rt, &persona_key(2));
            rig.rt.update(|_, tx| tx.blur());
            assert!(drawn_text(&rig.rt, REVIEWER_ABOUT));
            write(&out, rig, "mine", size, &form_boxes("web"));
        });
        let looks: &[(String, String)] = &[
            (".sheet#0".into(), SURFACE.into()),
            (".alert#0".into(), LINE.into()),
        ];
        sheet_page(size, with_own(), |rig, _| {
            puts(rig, 2, REVIEWER);
            refuse_third(rig);
            save(rig);
            until_says(
                rig,
                "Reviewer isn\u{2019}t installed on this computer. Replace it and save again.",
            );
            write(&out, rig, "sheet-refused", size, looks);
        });
        sheet_page(size, with_own(), |rig, _| {
            puts(rig, 2, REVIEWER);
            answer_nothing(rig);
            save(rig);
            until_says(
                rig,
                "This computer didn\u{2019}t confirm the change. These are its three personas now.",
            );
            write(&out, rig, "sheet-unconfirmed", size, looks);
        });
        sheet_page(size, with_own(), |rig, _| {
            puts(rig, 2, REVIEWER);
            answer_nothing(rig);
            let script = rig.service().script.clone();
            script.always("session.personas", json!({"result": {}}));
            save(rig);
            rig.until("Check again", |rig| element(&rig.rt, AGAIN).is_some());
            rig.settle();
            write(&out, rig, "sheet-unread", size, looks);
        });
        let mut missing = with_own();
        missing["result"]["slots"][0] = json!({"persona": "@example/session-gone",
            "title": "Release editor", "description": "", "state": "not_installed"});
        sheet_page(size, missing, |rig, _| {
            puts(rig, 1, STARTERS[2]);
            write(&out, rig, "sheet-missing", size, looks);
        });
        sheet_page(size, long_read(), |rig, _| {
            puts(rig, 2, REVIEWER);
            refuse_third(rig);
            save(rig);
            rig.until("the refusal said", |rig| element(&rig.rt, LINE).is_some());
            write(&out, rig, "sheet-long", size, looks);
        });
    }
}

/// The sample personas with long words in every name and description.
pub(super) fn long_read() -> Value {
    let mut read = with_own();
    for list in ["slots", "candidates"] {
        for persona in read["result"][list].as_array_mut().unwrap() {
            persona["title"] = json!(SENTENCE);
            persona["description"] = json!(
                "Reads, searches and edits files in the project folder, runs commands, and says \
                 at every step what it is about to do, why, and what it will do after that."
            );
        }
    }
    read
}

/// At the three window sizes the sheet stands at its expected place, as it opens
/// and with Reviewer in its draft, and shows every word whole. When what Code is
/// for takes a second line, the sheet is that much taller.
#[test]
fn the_sheet_stands_at_its_expected_places() {
    // The sheet's left edge at each width, the middle of the window's height
    // it stands about, and its height with one line for each persona.
    let frames = [(223., 320.), (373., 400.), (597., 540.)];
    let (height, line) = (380.3, 17.);
    for (size, (left, middle)) in SIZES.into_iter().zip(frames) {
        sheet_page(size, with_own(), |rig, _| {
            // Expected line counts of the first and the last persona in each state.
            for (state, drawn) in [("change", [1, 1]), ("pending", [1, 2])] {
                if state == "pending" {
                    puts(rig, 2, REVIEWER);
                }
                let rect =
                    |key: &str| rect_of(&rig.rt, key).unwrap_or_else(|| panic!("{key} drawn"));
                let stands = |key: &str, wanted: [f32; 4]| {
                    let rect = rect(key);
                    assert!(
                        rect.iter().zip(wanted).all(|(a, b)| (a - b).abs() <= 1.),
                        "{key} in {state} at {size:?}: {rect:?}, the frame has {wanted:?}"
                    );
                };
                let lines = [0, 1, 2].map(|at| (rect(&about_key(at))[3] / line).round() as usize);
                assert_eq!([lines[0], lines[2]], drawn, "{state} at {size:?}");
                assert!([1, 2].contains(&lines[1]), "{state}: {lines:?}");
                let more = |lines: usize| (lines - 1) as f32 * line;
                let height = height + lines.into_iter().map(more).sum::<f32>();
                let top = middle - height / 2.;
                stands(SURFACE, [left, top, 534., height]);
                let mut y = top + 117.2;
                for (at, lines) in lines.into_iter().enumerate() {
                    let high = 63.7 + more(lines);
                    stands(&row_key(at), [left + 22., y, 490., high]);
                    stands(
                        &about_key(at),
                        [left + 22., y + 34.7, 393.6, line + more(lines)],
                    );
                    let button = y + (high - 27.) / 2.;
                    stands(&replace_key(at), [left + 429.6, button, 82.4, 28.]);
                    y += high;
                }
                let foot = top + height - 42.;
                stands(CANCEL, [left + 389.6, foot, 62.9, 28.]);
                stands(SAVE, [left + 462.5, foot, 52.5, 28.]);
                for words in [
                    "Change personas",
                    EXPLAINS,
                    "Restore starters",
                    "Cancel",
                    "Save",
                ] {
                    assert!(drawn_text(&rig.rt, words), "{words:?} not drawn");
                }
                let badge = drawn_text(&rig.rt, "Replaces Code and web");
                assert_eq!(badge, state == "pending");
                assert!(cut(rig).is_empty(), "{state} {size:?}: {:?}", cut(rig));
            }
        });
    }
}

/// The words cut short inside the sheet.
pub(super) fn cut(rig: &Rig) -> Vec<String> {
    let sheet = rect_of(&rig.rt, SURFACE).expect("the sheet");
    rig.rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.text_cut && inside(e.rect, sheet))
        .filter_map(|e| e.text)
        .collect()
}

fn inside([x, y, w, h]: [f32; 4], [ox, oy, ow, oh]: [f32; 4]) -> bool {
    x >= ox - 0.5 && y >= oy - 0.5 && x + w <= ox + ow + 0.5 && y + h <= oy + oh + 0.5
}

/// Long names give way beside what they replace, and nothing in the sheet
/// pushes its buttons out.
#[test]
fn long_names_give_way_inside_the_sheet() {
    for size in SIZES {
        sheet_page(size, long_read(), |rig, _| {
            puts(rig, 2, REVIEWER);
            refuse_third(rig);
            save(rig);
            rig.until("the refusal said", |rig| element(&rig.rt, LINE).is_some());
            let sheet = rect_of(&rig.rt, SURFACE).expect("the sheet");
            assert!(sheet[1] >= 0. && sheet[1] + sheet[3] <= size.1 as f32);
            for key in (0..3)
                .flat_map(|at| [row_key(at), about_key(at), replace_key(at)])
                .chain([LINE, RESTORE, CANCEL, SAVE].map(str::to_owned))
            {
                let rect = rect_of(&rig.rt, &key).unwrap_or_else(|| panic!("{key} drawn"));
                assert!(
                    rect[0] >= sheet[0] && rect[0] + rect[2] <= sheet[0] + sheet[2],
                    "{key} at {size:?} leaves the sheet: {rect:?}, {sheet:?}"
                );
            }
            for at in 0..3 {
                assert_eq!(rect_of(&rig.rt, &replace_key(at)).unwrap()[3], 28.);
            }
        });
    }
}
