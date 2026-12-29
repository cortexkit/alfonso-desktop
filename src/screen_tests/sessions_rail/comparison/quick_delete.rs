//! Writes pictures and part boxes of deleting a quick session, in the form
//! `crates/design-check` compares, for comparing with reference pictures which
//! aren't in this repository, over the sample chat as `quick_chat.rs` draws it.
//! Written by hand, on a computer with a graphics device:
//!
//! `QUICK_PERSONAS_DESIGN_OUT=<folder> cargo test -p alfonso-desktop --lib -- \
//!  --ignored capture_quick_delete`
//!
//! writes `<folder>/quick-personas/<state>-<width>.png` and `.json` for the states
//! `actions` (the session's actions open) and `delete` (the sheet that asks), at
//! 980, 1280 and 1728 points wide; and, for looking at, further states:
//! `unanswered` (the sheet once nobody can tell how the delete ended), `refused`
//! (once the computer refused), `deleted` (the page of a session deleted elsewhere,
//! with a kept draft) and `long` (an unanswered delete with long words in every
//! name).
//!
//! The reference pictures draw the chat on a page of its own. Here it stands in the
//! window's ordinary Chat pane instead, so its own boxes stand elsewhere, and two
//! of theirs (the page's head and column) aren't there. Only the sheet and the
//! actions' size are compared with them.

use super::quick_chat::{TITLE, chat_boxes, chat_page};
use super::quick_personas::{SIZES, write_state};
use super::*;
use crate::chat::quick::MORE;
use crate::chat::quick_deleted::{BOX, NOTICE};
use crate::dialog::SURFACE;
use crate::rail::panel::{FIRST_LINE, PANEL};
use crate::rail::quick_delete::{CANCEL, EXPLAINS, OUTCOME};
use crate::screen_tests::sessions_rail::chat::{drawn_text, settle_gate, type_words};
use crate::source::quick_sessions::deletes::CONFIRM;

/// The sheet's measured boxes.
const SHEET: [(&str, &str); 3] = [
    (".sheet#0", SURFACE),
    (".flat#1", CANCEL),
    (".flat#2", CONFIRM),
];

/// Opens the sample session's delete sheet, as a person does.
fn ask(rig: &mut Rig) {
    click_key(&mut rig.rt, MORE);
    click_key(&mut rig.rt, FIRST_LINE);
    settle(&mut rig.rt, 3);
}

#[test]
#[ignore = "writes quick-personas comparison pictures and needs an off-screen GPU"]
fn capture_quick_delete() {
    let out = std::path::PathBuf::from(
        std::env::var_os("QUICK_PERSONAS_DESIGN_OUT").expect("set QUICK_PERSONAS_DESIGN_OUT"),
    );
    for size in SIZES {
        let width = size.0;
        chat_page(size, false, false, |rig, _, _| {
            click_key(&mut rig.rt, MORE);
            over_chat(
                &out,
                rig,
                &format!("actions-{width}"),
                size,
                &[(".actions#0", PANEL)],
            );
        });
        chat_page(size, false, false, |rig, _, _| {
            ask(rig);
            over_chat(&out, rig, &format!("delete-{width}"), size, &SHEET);
        });
        long_words(&out, size);
        for refused in [false, true] {
            chat_page(size, false, false, |rig, _, recorder| {
                ask(rig);
                if refused {
                    recorder
                        .script
                        .queue_refusal("session.delete", "host_unavailable");
                } else {
                    recorder.lose_next("session.delete");
                }
                settle_gate(&mut rig.rt);
                click_key(&mut rig.rt, CONFIRM);
                rig.until("the outcome said", |rig| {
                    element(&rig.rt, OUTCOME).is_some()
                });
                write_state(
                    &out,
                    &mut rig.rt,
                    &format!("{}-{width}", if refused { "refused" } else { "unanswered" }),
                    size,
                    &[(".sheet#0", SURFACE), (".alert#0", OUTCOME)],
                );
            });
        }
        chat_page(size, false, false, |rig, chat, recorder| {
            type_words(&mut rig.rt, chat, "Keep this for the next chat.");
            rig.rt.update(|_, tx| tx.blur());
            recorder.notice(&json!({"version": 1, "deleted": ["windows"]}));
            rig.until("the notice", |rig| element(&rig.rt, NOTICE).is_some());
            write_state(
                &out,
                &mut rig.rt,
                &format!("deleted-{width}"),
                size,
                &[(".alert#0", NOTICE), (".composer#0", BOX)],
            );
        });
    }
}

/// Writes `state` with the chat's own boxes, which `more` stands over.
fn over_chat(
    out: &std::path::Path,
    rig: &mut Rig,
    state: &str,
    size: (u32, u32),
    more: &[(&str, &str)],
) {
    let chat = chat_boxes(&rig.rt);
    let mut boxes: Vec<(&str, &str)> = chat.iter().map(|(id, key)| (*id, key.as_str())).collect();
    boxes.push((".arrow#0", crate::source::quick_sessions::chats::send::SEND));
    boxes.extend(more);
    write_state(out, &mut rig.rt, state, size, &boxes);
}

/// The sheet, in a window of `size`, of a session whose title, computer and
/// folder all have long names, once its delete went unanswered: each name
/// gives way or wraps inside its place.
fn long_words(out: &std::path::Path, size: (u32, u32)) {
    use crate::screen_tests::sessions_rail::chat::connected;
    let mut rig = connected((size.0 as f32, size.1 as f32));
    let a = rig.pair("fa", A);
    let name = "The build computer in the far corner of the workshop, third shelf from the top";
    let row = session(
        &rig,
        (A, name),
        "long",
        Some(
            "Why did the Windows check of the path components fail again after every one of the \
             tests was changed to compare them by the file they point to and not by their words?",
        ),
        "/Users/me/Work/Projects/a-folder-with-a-name-as-long-as-anyone-would-ever-give-one-folder",
        3,
    );
    a.script.set_rows(vec![row]);
    rig.until("the row listed", |rig| rig.rows(1, A) == ["long"]);
    rig.ready_paired(A, &a);
    click_row(&mut rig.rt, A, "long");
    a.lose_next("session.delete");
    ask(&mut rig);
    settle_gate(&mut rig.rt);
    click_key(&mut rig.rt, CONFIRM);
    rig.until("the outcome said", |rig| {
        element(&rig.rt, OUTCOME).is_some()
    });
    let state = format!("long-{}", size.0);
    write_state(out, &mut rig.rt, &state, size, &SHEET);
}

/// At the three window sizes the sheet stands at its expected place, names the
/// sample session and shows every word whole. The actions keep their size, and hang
/// from their button in the pane's header as the chat's detail panel does from its
/// own.
#[test]
fn the_sheet_and_the_actions_stand_at_their_expected_places() {
    // The actions' width and height at every width.
    let actions = [151.3, 40.7];
    // The sheet, Cancel and Delete session boxes at each width.
    let frames: [[[f32; 4]; 3]; 3] = [
        [
            [249., 182.1, 482., 275.8],
            [533.1, 415.9, 62.9, 28.],
            [606., 415.9, 106., 28.],
        ],
        [
            [399., 262.1, 482., 275.8],
            [683.1, 495.9, 62.9, 28.],
            [756., 495.9, 106., 28.],
        ],
        [
            [623., 402.1, 482., 275.8],
            [907.1, 635.9, 62.9, 28.],
            [980., 635.9, 106., 28.],
        ],
    ];
    for (size, [sheet, cancel, confirm]) in SIZES.into_iter().zip(frames) {
        chat_page(size, false, false, |rig, _, _| {
            let stands = |rig: &Rig, key: &str, wanted: [f32; 4]| {
                let rect = rect_of(&rig.rt, key).unwrap_or_else(|| panic!("{key} drawn"));
                assert!(
                    rect.iter().zip(wanted).all(|(a, b)| (a - b).abs() <= 1.),
                    "{key} at {size:?}: {rect:?}, the frame has {wanted:?}"
                );
            };
            click_key(&mut rig.rt, MORE);
            settle(&mut rig.rt, 3);
            let [x, y, w, h] = rect_of(&rig.rt, MORE).expect("the actions' button");
            let [wide, high] = actions;
            stands(rig, PANEL, [x + w - wide, y + h + 4., wide, high]);
            click_key(&mut rig.rt, FIRST_LINE);
            settle(&mut rig.rt, 3);
            stands(rig, SURFACE, sheet);
            stands(rig, CANCEL, cancel);
            stands(rig, CONFIRM, confirm);
            for words in [
                "Quick session",
                "Delete this session?",
                TITLE,
                "Studio \u{b7} bakery-orders \u{b7} Code",
                EXPLAINS,
                "Cancel",
                "Delete session",
            ] {
                assert!(drawn_text(&rig.rt, words), "{words:?} not drawn");
            }
            let surface = rect_of(&rig.rt, SURFACE).unwrap();
            let inside = |[x, y, w, h]: [f32; 4]| {
                x >= surface[0]
                    && y >= surface[1]
                    && x + w <= surface[0] + surface[2]
                    && y + h <= surface[1] + surface[3]
            };
            let cut: Vec<_> = rig
                .rt
                .elements()
                .into_iter()
                .filter(|e| !e.exiting && e.text_cut && inside(e.rect))
                .filter_map(|e| e.text)
                .collect();
            assert!(cut.is_empty(), "{size:?}: cut short: {cut:?}");
        });
    }
}
