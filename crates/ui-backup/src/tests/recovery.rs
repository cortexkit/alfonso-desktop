//! The Recovery card in a window with no screen: each of its states drawn with
//! its words and its button, the move sent once per press through the input
//! gate and followed by one read of the overview, Open Sign-ins & keys, and the
//! head of an account out of credit.

use alfonso_core::panes::backup::recovery::{
    CANNOT_CHECK, CANNOT_RECOVER, DECLINED, MOVE, NO_KEY, NO_KEY_LOCAL, OPEN_SIGN_INS, READY,
    SET_UP, sealed,
};
use alfonso_core::wire::backup::recovery_move_operation;

use super::*;

const WAITING: &str =
    "Moving them to your recovery key waits for Example peer to update CortexKit.";

/// The Recovery card's scene `state`, drawn.
fn card(state: &str) -> Runtime<App> {
    let mut rt = window_of((1400., 900.));
    let state = state.to_owned();
    rt.update(move |s, _| scenes::recovery(s, &state));
    until(&mut rt, |rt| boxed(rt, "recovery").is_some());
    rt
}

/// The v5 ready sample's overview with its move in `state`, waiting for
/// `names`, as engram answers the overview read after a move. No sample
/// records these two states.
fn overview_with_move(state: &str, names: Value) -> Answer {
    let mut reply: Value =
        serde_json::from_slice(&scenes::v5_reply("overview-recovery-move-ready")).unwrap();
    reply["result"]["recoveryMove"] = json!({"state": state, "waitingFor": names});
    Ok(serde_json::to_vec(&reply).unwrap())
}

fn refused(code: &str) -> Answer {
    Err(CallError::Module(subc_protocol::ErrorBody {
        code: code.into(),
        message: String::new(),
        detail: Some(json!({})),
    }))
}

fn press(rt: &mut Runtime<App>, id: &str) {
    let at = boxed(rt, id).unwrap_or_else(|| panic!("{id} is drawn"));
    click(rt, at);
    settle(rt, 3);
}

/// A short split pane can put Recovery below the fold. Scrolling the right
/// column brings its button into view without moving Restore points.
#[test]
fn a_short_backup_window_scrolls_to_the_recovery_button() {
    let mut rt = window_of((1400., 340.));
    rt.update(|s, _| scenes::recovery(s, "moving"));
    until(&mut rt, |rt| boxed(rt, "button:recovery-move").is_some());
    let rect = |name| rect_of(&rt, name).unwrap();
    let [x, y, w, height] = rect("backup-1-side");
    let bottom = y + height;
    let points = boxed(&rt, "points").unwrap();
    let before = boxed(&rt, "button:recovery-move").unwrap();
    assert!(
        before[1] + before[3] > bottom,
        "the example must need scrolling"
    );
    let to_scroll = before[1] + before[3] - bottom + 12.;
    rt.wheel_event(rune::WheelEvent::new(0., -to_scroll).at(x + w * 0.5, y + height * 0.5));
    for _ in 0..60 {
        rt.frame(1. / 60.);
        if boxed(&rt, "button:recovery-move")
            .is_some_and(|[_, top, _, h]| top >= y && top + h <= bottom)
        {
            break;
        }
    }
    let [_, top, _, h] = boxed(&rt, "button:recovery-move").unwrap();
    assert!(
        top >= y && top + h <= bottom,
        "Recovery is at {top}..{}, outside {y}..{bottom}",
        top + h
    );
    assert_eq!(boxed(&rt, "points"), Some(points));
}

#[test]
fn backup_recovery_each_state_draws_its_words_and_button() {
    let rt = scene("rest");
    assert_shows(&rt, &["Recovery", &sealed()]);
    assert_eq!(boxed(&rt, "button:recovery-move"), None);
    assert_eq!(boxed(&rt, "button:open-sign-ins"), None);

    let rt = card("ready");
    assert_shows(&rt, &[READY, MOVE]);
    assert!(labelled(&rt, MOVE).is_some(), "Move has a spoken label");
    assert_eq!(boxed(&rt, "button:open-sign-ins"), None);
    assert!(!shows(&rt, DECLINED));
    let ready = [boxed(&rt, "recovery"), boxed(&rt, "button:recovery-move")];

    let rt = card("waiting");
    assert_shows(&rt, &[WAITING]);
    assert_eq!(boxed(&rt, "button:recovery-move"), None);

    let rt = card("declined");
    assert_shows(&rt, &[READY, MOVE, DECLINED]);
    assert_boxes(&rt, &["button:recovery-move"]);

    let rt = card("none");
    assert_shows(&rt, &[NO_KEY, OPEN_SIGN_INS]);
    assert!(labelled(&rt, OPEN_SIGN_INS).is_some());
    assert_eq!(boxed(&rt, "button:recovery-move"), None);

    let rt = card("none-local");
    assert_shows(&rt, &[NO_KEY_LOCAL, OPEN_SIGN_INS]);
    assert_eq!(boxed(&rt, "button:recovery-move"), None);

    let rt = card("moving");
    assert_shows(&rt, &[READY, MOVE]);
    assert!(!shows(&rt, alfonso_core::panes::backup::WAITING_FOR_CHECK));
    assert_eq!(
        [boxed(&rt, "recovery"), boxed(&rt, "button:recovery-move")],
        ready,
    );
    assert_eq!(
        rt.elements()
            .iter()
            .filter(|e| {
                !e.exiting
                    && e.label.as_deref() == Some(alfonso_core::panes::backup::WAITING_FOR_CHECK)
            })
            .count(),
        1
    );

    let rt = card("refused");
    assert_shows(
        &rt,
        &[
            READY,
            "This computer is already moving them. Wait for its check to finish.",
        ],
    );
}

#[test]
fn backup_recovery_follows_the_vault_without_reopening_the_page() {
    use alfonso_core::sign_ins::key_import::words::{OLD_WORDS, WORDS_SOURCE};
    use support::recovery::{answer_status, hold_status, import_target, status_requested};

    let engram = Engram::default();
    engram.watch("overview");
    let mut rt = window_of((1400., 900.));
    rt.update(|s, _| hold_status(s));
    show(&mut rt, &engram);
    until(&mut rt, |rt| {
        boxed(rt, "recovery").is_some() && status_requested(&rt.state)
    });
    assert!(!shows(&rt, &sealed()));
    assert!(!shows(&rt, CANNOT_RECOVER));
    assert!(!shows(&rt, CANNOT_CHECK));
    rt.update(|s, tx| answer_status(s, tx, refused("store_error")));
    until(&mut rt, |rt| shows(rt, CANNOT_CHECK));
    press(&mut rt, "button:retry-recovery-key");
    until(&mut rt, |rt| status_requested(&rt.state));
    rt.update(|s, tx| answer_status(s, tx, Ok(scenes::NO_VAULT_KEY.into())));
    until(&mut rt, |rt| shows(rt, CANNOT_RECOVER));
    assert!(labelled(&rt, SET_UP).is_some());

    rt.update(|s, _| s.pin_sample_time(scenes::NOW + 60_000));
    until(&mut rt, |rt| status_requested(&rt.state));
    rt.update(|s, tx| {
        answer_status(
            s,
            tx,
            Ok(include_bytes!(
                "../../../../fixtures/recovery-status-desktop-v1/status.this-computer-differs.json"
            )
            .to_vec()),
        );
    });
    press(&mut rt, "button:setup-recovery-key");
    until(&mut rt, |rt| {
        shows(rt, OLD_WORDS) && shows(rt, WORDS_SOURCE)
    });
    let target = import_target(&rt.state, FIRST).unwrap();
    assert_eq!(target.expect_id, "98eb754175c8f03265af4994858466a0");
    assert!(!target.joining);

    rt.update(|s, _| s.pin_sample_time(scenes::NOW + 120_000));
    until(&mut rt, |rt| status_requested(&rt.state));
    // The import answer publishes the new key before the read that went out
    // during the import returns with the previous one.
    rt.update(|s, _| area::sample_vault_recovery(s, scenes::MATCHING_VAULT_KEY));
    until(&mut rt, |rt| shows(rt, &sealed()));
    rt.update(|s, tx| answer_status(s, tx, Ok(scenes::NO_VAULT_KEY.into())));
    settle(&mut rt, 2);
    assert!(shows(&rt, &sealed()));
    assert!(!shows(&rt, CANNOT_RECOVER));
    assert_eq!(
        rt.state.view_of(FIRST).template_name(),
        alfonso_core::panes::backup::TITLE
    );
}

#[test]
fn backup_recovery_move_goes_out_once_through_the_gate_and_reads_the_overview_again() {
    let engram = Engram::default();
    engram.watch("overview-recovery-move-ready");
    let mut rt = live(&engram);
    until(&mut rt, |rt| boxed(rt, "button:recovery-move").is_some());
    // engram records no answer to a move; it answers `moved: true`. The
    // overview read after it is the v5 sample sealed with the recovery key.
    engram.answer(Ok(
        serde_json::to_vec(&json!({"result": {"moved": true}})).unwrap()
    ));
    engram.answer(Ok(scenes::v5_reply("overview")));
    rt.update(|s, _| area::sample_vault_recovery(s, scenes::MATCHING_VAULT_KEY));
    take_authorized();
    press(&mut rt, "button:recovery-move");
    until(&mut rt, |rt| shows(rt, &sealed()));
    settle(&mut rt, 5);
    assert_eq!(engram.sent(Op::BackupRecoveryMove), [json!({})]);
    assert_eq!(take_authorized(), vec![recovery_move_operation()]);
    assert_eq!(engram.sent(Op::BackupOverview), [json!({})]);
    assert_eq!(boxed(&rt, "button:recovery-move"), None);
}

#[test]
fn backup_recovery_a_declined_check_reads_declined_and_one_not_ready_reads_waiting() {
    use alfonso_desktop::source::backup::{hold_test_reply, release_test_reply};
    use alfonso_desktop::test_support::waiting;

    let engram = Engram::default();
    engram.watch("overview-recovery-move-ready");
    let mut rt = live(&engram);
    until(&mut rt, |rt| boxed(rt, "button:recovery-move").is_some());
    engram.answer(refused("operator_declined"));
    engram.answer(overview_with_move("declined", json!([])));
    let control = format!("backup-{}-recovery", pane(&rt));
    rt.update(|s, _| hold_test_reply(s, Op::BackupRecoveryMove));
    let seen = waiting::observe(
        &mut rt,
        &control,
        |_| engram.sent(Op::BackupRecoveryMove).len() == 1,
        |rt| rt.update(|s, _| release_test_reply(s)),
        |rt| shows(rt, DECLINED),
    );
    assert!(
        seen.while_waiting().is_empty(),
        "{:?}",
        seen.while_waiting()
    );
    assert_eq!(seen.focus_problem(), None);
    settle(&mut rt, 5);
    assert_shows(&rt, &[READY, DECLINED]);
    assert_eq!(engram.sent(Op::BackupRecoveryMove).len(), 1);
    assert_eq!(engram.sent(Op::BackupOverview).len(), 1);
    // The person presses again, a second later on the window's clock and the
    // gate's so it isn't a double click; another computer hasn't updated yet.
    engram.answer(refused("readers_not_ready"));
    engram.answer(overview_with_move("waiting", json!(["Example peer"])));
    rt.update(|s, _| gate_later(s, 1.));
    rt.frame(1.);
    press(&mut rt, "button:recovery-move");
    until(&mut rt, |rt| shows(rt, WAITING));
    settle(&mut rt, 5);
    assert_eq!(boxed(&rt, "button:recovery-move"), None);
    assert!(!shows(&rt, DECLINED));
    // One move per press, and nothing sent again on its own.
    assert_eq!(engram.sent(Op::BackupRecoveryMove).len(), 2);
    assert_eq!(engram.sent(Op::BackupOverview).len(), 2);
}

#[test]
fn backup_recovery_a_look_only_window_moves_nothing() {
    let engram = Engram::default();
    engram.watch("overview-recovery-move-ready");
    engram.answer(Ok(
        serde_json::to_vec(&json!({"result": {"moved": true}})).unwrap()
    ));
    let mut rt = live(&engram);
    rt.update(|s, _| gate_of(s, FIRST).look_only());
    until(&mut rt, |rt| boxed(rt, "button:recovery-move").is_some());
    press(&mut rt, "button:recovery-move");
    assert!(engram.sent(Op::BackupRecoveryMove).is_empty());
    assert!(engram.sent(Op::BackupOverview).is_empty());
}

#[test]
fn backup_recovery_open_sign_ins_shows_the_recovery_key_strip_there() {
    let engram = Engram::default();
    engram.watch("overview-local-only");
    let mut rt = live(&engram);
    until(&mut rt, |rt| boxed(rt, "button:open-sign-ins").is_some());
    assert_shows(&rt, &[NO_KEY_LOCAL]);
    press(&mut rt, "button:open-sign-ins");
    until(&mut rt, |rt| {
        rt.state.view_of(FIRST).template_name() == support::SIGN_INS
    });
    // Opening the page writes nothing.
    assert!(engram.sent(Op::BackupRecoveryMove).is_empty());
}

#[test]
fn backup_out_of_credit_shows_the_red_dot_and_engrams_sentence_in_the_amber_notice() {
    let rt = card("out-of-credit");
    let sentence = "Cloud backup is paused: add credit to your CortexKit account. Your backups are deleted on 2030-02-20 unless credit is added.";
    assert_shows(
        &rt,
        &["Not backing up \u{b7} last backup today at 08:00", sentence],
    );
    let palette = &rt.state.palette;
    let head = boxed(&rt, "head").unwrap();
    let inside = |rect: [f32; 4], of: [f32; 4]| {
        rect[0] >= of[0]
            && rect[1] >= of[1]
            && rect[0] + rect[2] <= of[0] + of[2]
            && rect[1] + rect[3] <= of[1] + of[3]
    };
    let dot = rt.elements().into_iter().any(|el| {
        !el.exiting
            && inside(el.rect, head)
            && (el.rect[2] - 8.).abs() < 0.5
            && (el.rect[3] - 8.).abs() < 0.5
            && el.fill == palette.danger
    });
    assert!(dot, "the head's dot is red");
    let notice = rt
        .elements()
        .into_iter()
        .find(|el| el.test_id.as_deref() == Some("notice") && !el.exiting)
        .expect("engram's sentence stands in the notice");
    assert_eq!(notice.fill, palette.warn.alpha(0.08));
    let sentence_at = rt
        .elements()
        .into_iter()
        .find(|el| el.text.as_deref() == Some(sentence) && !el.exiting)
        .unwrap()
        .rect;
    assert!(inside(sentence_at, notice.rect));
    // The notice offers nothing to press: billing has no page to add credit.
    let pressable_inside = rt
        .elements()
        .into_iter()
        .any(|el| !el.exiting && el.focusable && inside(el.rect, notice.rect));
    assert!(!pressable_inside);
    // Backups can still be paused from the head.
    assert_boxes(&rt, &["button:pause"]);
}
