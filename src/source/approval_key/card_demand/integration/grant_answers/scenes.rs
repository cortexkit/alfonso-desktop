//! Pictures of a permission review in each state the grant driver draws,
//! every one reached through the driver over a paired computer's recorded
//! link, as in the tests beside this one. Without a folder to draw into,
//! each state is still reached and its footer checked.
//!
//! Run with `ALFONSO_GRANT_STATE_PICTURES` naming a folder: each state is written
//! there as `<state>.png`, for looking at, never as a baseline. Two further states
//! are also written as `{BOARD}/first-980.png` and `{BOARD}/one-1280.png`, each
//! beside a frame (`.json`) in the shape `crates/design-check` reads, for comparing
//! with reference pictures which aren't in this repository. Those reference
//! pictures show times in Madrid, so that comparison sets `TZ=Europe/Madrid`.

use std::path::PathBuf;

use alfonso_approval_key::CheckOutcome;
use rune::render::write_png;
use subc_client_rs::AppConfirmScreenReaderOutcome as Outcome;

use super::assisted::{answer, checking, unproved_decline_key};
use super::lost::{GET, lose_answers, still_pending};
use super::served::{Case, idle, list_of, list_reply, settle_gate, unknown_payload};
use super::signing::{approved_here, prompt};
use super::*;
use crate::scene_clock::Clock;
use crate::screen_tests::gpu::Pictures;

/// The folder these pictures are written into.
const BOARD: &str = "grant-groups";
const BODY: &str = "approval-card-scroll";
const FOOT: &str = "approval-foot";
const HEAD: &str = "permission-head";
const DETAILS: &str = "permission-details";

fn folder() -> Option<PathBuf> {
    std::env::var_os("ALFONSO_GRANT_STATE_PICTURES").map(PathBuf::from)
}

fn wall() -> i64 {
    NOW
}

/// A window of `size` paired with computer A, whose calendar is the
/// computer's own, as a person's window is.
pub(super) fn window(size: (u32, u32)) -> (Window, Arc<Recorder>) {
    let mut w = Window::over(window_of((size.0 as f32, size.1 as f32)));
    let a = paired(&w.approval);
    w.rt.update(|s, _| {
        links(s, &a, None);
        s.clock = Clock::new(false, wall);
    });
    w.until("ordinary paired status", |s| settled(s, A));
    (w, a)
}

/// The served one-repository card from fixtures/grant-card-v2.3, reviewed
/// with its Decline drawn and a gate ready for a press.
fn reviewing_in(size: (u32, u32)) -> (Window, Arc<Recorder>) {
    let (mut w, a) = window(size);
    w.list(Some(A), &[ID]);
    w.open(ID);
    w.until("Decline offered", |s| {
        drawn(s).is_some_and(|d| d.decline.is_some())
    });
    settle_gate(&mut w);
    (w, a)
}

fn both(s: &App) -> bool {
    drawn(s).is_some_and(|d| d.allow.is_some() && d.decline.is_some())
}

/// Waits for the review to draw `what`, and checks the footer's words.
#[track_caller]
fn shows(w: &mut Window, what: Status) {
    w.until(what.words(), |s| {
        drawn(s).is_some_and(|d| d.status == Some(what))
    });
    idle(w);
    assert_eq!(status(w).as_deref(), Some(what.words()));
}

/// Writes the window as it stands to `name` in the pictures folder, if
/// this run draws pictures. A window's text is handed to the first renderer
/// that draws it, so a window drawn more than once keeps its renderer in
/// `pictures` from its first picture on. The first capture takes what the
/// window's text needs; the second, after a frame with nothing new, is the
/// one kept.
pub(super) fn shoot(
    w: &mut Window,
    pictures: &mut Option<Pictures>,
    (width, height): (u32, u32),
    name: &str,
) -> Option<PathBuf> {
    let folder = folder()?;
    let pictures = pictures.get_or_insert_with(|| Pictures::sized(width, height));
    pictures.capture(&mut w.rt);
    w.rt.frame(0.);
    let rgba = pictures.capture(&mut w.rt);
    let path = folder.join(format!("{name}.png"));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    write_png(&path, width, height, &rgba).expect("the picture");
    Some(path)
}

#[test]
fn each_answering_state_is_drawn_with_its_footer() {
    let size = (1280, 800);

    // Both answers.
    let (mut w, _a) = reviewing_in(size);
    w.until("both answers", both);
    idle(&mut w);
    assert_eq!(status(&w), None, "two answers need no footer words");
    shoot(&mut w, &mut None, size, "two-choice");

    // Decline alone, for a permission of a kind this app doesn't know.
    let mut record = Case::Migration.record();
    unknown_payload(&mut record);
    let (mut w, _a) = window(size);
    let mut id = String::new();
    w.rt.update(|s, _| id = list_reply(s, Some(A), &list_of(&record)));
    w.open(&id);
    shows(&mut w, Status::DeclineOnly);
    shoot(&mut w, &mut None, size, "decline-only");

    // A screen reader's press waits for the computer check, rows drawn.
    let (mut w, _a) = reviewing_in(size);
    checking(&mut w, None);
    unproved_decline_key(&mut w);
    shows(&mut w, Status::Waiting);
    assert!(rect_of(&w.rt, "permission-answer-2").is_some());
    shoot(&mut w, &mut None, size, "waiting-check");
    answer(
        &mut w,
        0,
        Outcome::Declined {
            reason: "the person said no".into(),
            retry_after_ms: None,
        },
    );

    // An Allow waits for the signature prompt, with no rows.
    let (mut w, a) = reviewing_in(size);
    w.until("both answers", both);
    let held = prompt(&mut w);
    a.reply_when(ANSWER, json!({}), approved_here());
    press(&mut w, "permission-answer-1");
    w.until("the key store’s check", |_| held.asked() == 1);
    shows(&mut w, Status::Waiting);
    assert!(rect_of(&w.rt, "permission-answer-1").is_none());
    shoot(&mut w, &mut None, size, "waiting-signature");
    held.answer(CheckOutcome::CancelledOrDeclined);

    // Sending, and the same answer still out when the review is opened
    // again: busy, with nothing to press.
    let (mut w, a) = reviewing_in(size);
    let mut sending = None;
    a.reply_when(ANSWER, json!({}), declined_here());
    let release = a.pause_reply(ANSWER);
    press(&mut w, "permission-answer-2");
    shows(&mut w, Status::Sending);
    shoot(&mut w, &mut sending, size, "sending");
    w.close();
    w.open(ID);
    shows(&mut w, Status::Sending);
    assert!(rect_of(&w.rt, "permission-answer-2").is_none());
    shoot(&mut w, &mut sending, size, "busy");
    let _ = release.send(());

    // Not sent, with fresh rows.
    let (mut w, a) = reviewing_in(size);
    a.answer_when(
        ANSWER,
        json!({}),
        Err(PairedError::NotSent(PairedFailure::CannotBeReached)),
    );
    press(&mut w, "permission-answer-2");
    shows(&mut w, Status::NotSent);
    assert!(rect_of(&w.rt, "permission-answer-2").is_some());
    shoot(&mut w, &mut None, size, "not-sent");

    // Refused.
    let (mut w, a) = reviewing_in(size);
    a.refuse_when(
        ANSWER,
        json!({}),
        br#"{"code":"elicitation_invalid_answer","message":"no"}"#,
    );
    press(&mut w, "permission-answer-2");
    shows(&mut w, Status::Refused);
    shoot(&mut w, &mut None, size, "refused");

    // A lost answer, its card read under way.
    let (mut w, a) = reviewing_in(size);
    lose_answers(&a);
    a.reply_when(GET, json!({}), still_pending());
    let release = a.pause_reply(GET);
    press(&mut w, "permission-answer-2");
    shows(&mut w, Status::Checking);
    shoot(&mut w, &mut None, size, "checking");
    let _ = release.send(());

    // A lost answer whose card read failed: Check again.
    let (mut w, a) = reviewing_in(size);
    lose_answers(&a);
    press(&mut w, "permission-answer-2");
    shows(&mut w, Status::Unconfirmed);
    assert!(rect_of(&w.rt, "permission-check-again").is_some());
    shoot(&mut w, &mut None, size, "unconfirmed");

    // A lost answer the card read found final: settled, nothing to press.
    let (mut w, a) = reviewing_in(size);
    lose_answers(&a);
    let mut record = card(ID);
    record["state"] = json!("answered");
    record["answeredChoiceId"] = json!("decline");
    record["answeredAtMs"] = json!(NOW);
    record["answeredDevice"] = json!(TEST_DEVICE_FINGERPRINT);
    a.reply_when(
        GET,
        json!({}),
        serde_json::to_vec(&json!({"result": record})).unwrap(),
    );
    press(&mut w, "permission-answer-2");
    w.until("the answer settled", |s| {
        s.data.approval_keys.grant_phase(A, ID)
            == Some(alfonso_core::grant_approval::SlotPhase::Settled)
    });
    w.close();
    w.list(Some(A), &[ID]);
    w.open(ID);
    shows(&mut w, Status::Settled);
    shoot(&mut w, &mut None, size, "settled");
}

/// Where the measured parts stand, in window points, as `crates/design-check` reads
/// a frame.
fn frame(w: &Window, state: &str, (width, height): (u32, u32)) -> Value {
    let boxes: Vec<Value> = [
        ("dialog", crate::dialog::SURFACE),
        ("head", HEAD),
        ("body", BODY),
        ("answers", FOOT),
    ]
    .into_iter()
    .map(|(id, key)| {
        let [x, y, across, high] =
            rect_of(&w.rt, key).unwrap_or_else(|| panic!("{state}: {key} drawn"));
        json!({"id": id, "x": x, "y": y, "w": across, "h": high})
    })
    .collect();
    json!({
        "board": BOARD,
        "state": state,
        "width": width,
        "height": height,
        "scale": 1,
        "boxes": boxes,
    })
}

/// Whether `key` is drawn whole inside the review's scrolling body.
fn whole_in_body(w: &Window, key: &str) -> bool {
    let (Some([_, top, _, high]), Some([_, body_top, _, body_high])) =
        (rect_of(&w.rt, key), rect_of(&w.rt, BODY))
    else {
        return false;
    };
    top >= body_top - 0.5 && top + high <= body_top + body_high + 0.5
}

/// Draws the two answers of the served card `case` of fixtures/grant-card-
/// v2.3 at `size` through the grant driver, checks that both answers and
/// the first row are in sight, and writes the picture with its frame. Gives
/// the window with the renderer that drew it, for later pictures of it.
fn two_choice(case: usize, size: (u32, u32), state: &str) -> (Window, Option<Pictures>) {
    let mut pictures = None;
    let (mut w, _a) = window(size);
    let vectors: Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/grant-card-v2.3/cases.json"
    ))
    .unwrap();
    let record = vectors["cases"][case]["get"]["reply"]["result"].clone();
    let mut id = String::new();
    w.rt.update(|s, _| id = list_reply(s, Some(A), &list_of(&record)));
    w.open(&id);
    settle_gate(&mut w);
    w.until("both answers", both);
    idle(&mut w);
    for answer in ["permission-answer-1", "permission-answer-2"] {
        let [_, y, _, h] = rect_of(&w.rt, answer).unwrap_or_else(|| panic!("{state}: {answer}"));
        assert!(
            y + h <= size.1 as f32 + 0.5,
            "{state}: {answer} below the window"
        );
    }
    assert!(
        whole_in_body(&w, "permission-row-0"),
        "{state}: the first row in sight"
    );
    let frame = frame(&w, state, size);
    if let Some(path) = shoot(&mut w, &mut pictures, size, &format!("{BOARD}/{state}")) {
        std::fs::write(
            path.with_extension("json"),
            serde_json::to_vec_pretty(&frame).unwrap(),
        )
        .unwrap();
    }
    (w, pictures)
}

#[test]
fn the_two_answers_and_the_long_list_draw_at_980_by_640() {
    two_choice(2, (1280, 800), "one-1280");
    let (mut w, mut pictures) = two_choice(0, (980, 640), "first-980");
    // The 37-row card builds only the rows near sight.
    let built =
        w.rt.elements()
            .into_iter()
            .filter(|e| {
                !e.exiting
                    && e.key
                        .as_deref()
                        .is_some_and(|k| k.starts_with("permission-row-"))
            })
            .count();
    assert!(built < 37, "{built} rows built at the top of a 37-row card");
    // Scrolled to its end, the body shows Details whole, and both answers
    // stay where they were.
    let answers = rect_of(&w.rt, "permission-answer-1");
    for _ in 0..20 {
        let before = w.rt.scroll_offset_f64(BODY).unwrap().1;
        w.rt.update(|_, tx| tx.scroll_to_bottom_instant(BODY));
        for _ in 0..3 {
            w.rt.frame(0.);
        }
        if (w.rt.scroll_offset_f64(BODY).unwrap().1 - before).abs() < 0.5 {
            break;
        }
    }
    assert!(
        w.rt.scroll_offset_f64(BODY).unwrap().1 > 0.,
        "the body scrolled"
    );
    assert!(whole_in_body(&w, DETAILS), "Details in sight at the end");
    assert_eq!(rect_of(&w.rt, "permission-answer-1"), answers);
    assert!(both(w.state()), "scrolling keeps both answers");
    shoot(&mut w, &mut pictures, (980, 640), "first-980-end");
}
