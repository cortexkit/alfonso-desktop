use std::cell::RefCell;

use alfonso_core::panes::persona_editor::save::{CHECK_AGAIN, Stage};

use super::*;
use crate::dialog::persona_editor::ACTION_KEY;
use crate::dialog::persona_save::{check_again, check_again_as_drawn, check_offer, source};
use crate::source::agent_dialogs::Reply;

const STATUS: Op = Op::CorePersonaRequestStatus;
const SAVE: Op = Op::CorePersonaSave;

struct Windows {
    rt: Runtime<App>,
    sent: Sent,
    first: WindowId,
    second: WindowId,
    original: u64,
    blocked: u64,
}

fn not_recorded() -> Result<Value, CallError> {
    Ok(json!({"result": {"state": "not_recorded"}}))
}

fn confirmed() -> Result<Value, CallError> {
    Ok(super::super::done(&receipt()))
}

/// Land only the replies already queued. A lookup started by a lost write
/// lands in a separate pass, like an answer arriving on the next poll.
fn land(s: &mut App) {
    for reply in std::mem::take(&mut s.data.agent_dialogs.replies) {
        if let Reply::PersonaSave(reply) = reply {
            source::landed(s, *reply);
        } else {
            s.data.agent_dialogs.replies.push(reply);
        }
    }
}

fn stage(rt: &Runtime<App>, window: WindowId) -> Option<&Stage> {
    match &step_in(rt, window)?.view {
        View::Write { stage, .. } => Some(stage),
        _ => None,
    }
}

fn receipt_calls(sent: &Sent) -> Vec<Op> {
    ops(sent)
        .into_iter()
        .filter(|op| matches!(*op, SAVE | STATUS))
        .collect()
}

fn unresolved(extra: Vec<Result<Value, CallError>>) -> Windows {
    let mut rt = scene("persona-editor-changes", SIZE);
    let first = window(&rt);
    let second = second_window(&mut rt);
    let original = serial(&rt);
    let sent: Sent = Rc::default();
    let calls = sent.clone();
    let mut answers: std::collections::VecDeque<_> = [Err(lost()), not_recorded()]
        .into_iter()
        .chain(extra)
        .collect();
    rt.update(move |s, _| {
        settle_gates(s);
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            calls.borrow_mut().push((op, params));
            let answer = match op {
                SAVE | STATUS => answers.pop_front().unwrap_or_else(not_recorded),
                Op::CorePersonaList => Ok(list(false)),
                Op::CorePersonaRead => Ok(reviewer_read()),
                _ => Err(lost()),
            };
            answer.map(|reply| serde_json::to_vec(&reply).unwrap())
        }));
    });
    rt.set_window_key(None);
    rt.update(move |s, tx| {
        save_as_drawn(s, first, original, tx);
        land(s);
        land(s);
        let token = edit_reviewer_in(s, second, None);
        type_sentence(s, second, token, SECOND_SENTENCE);
        open_review(s, second, token);
    });
    assert_eq!(receipt_calls(&sent), [SAVE, STATUS]);
    assert!(matches!(stage(&rt, first), Some(Stage::Unknown(_))));
    let other = step_in(&rt, second).expect("the second editor has a blocked step");
    assert!(
        matches!(other.view, View::Blocked { .. }),
        "{}",
        shown(Some(other))
    );
    let blocked = other.serial();
    Windows {
        rt,
        sent,
        first,
        second,
        original,
        blocked,
    }
}

#[test]
fn a_blocked_offers_press_cannot_check_a_later_unresolved_save() {
    let Windows {
        mut rt,
        sent,
        first,
        second,
        original,
        blocked,
    } = unresolved(vec![
        confirmed(),
        Err(lost()),
        not_recorded(),
        not_recorded(),
    ]);
    let offered = check_offer(&step_in(&rt, second).unwrap().view)
        .unwrap()
        .clone();
    rt.update(move |s, _| {
        check_again_as_drawn(s, first, original);
        land(s);
        land(s);
    });
    assert!(
        here_free(&rt)
            && matches!(
                step_in(&rt, first).map(|step| &step.view),
                Some(View::Saved(_))
            )
    );
    assert!(matches!(stage(&rt, second), Some(Stage::Made)));

    let newer = Rc::new(RefCell::new(None));
    let serial = newer.clone();
    rt.update(move |s, _| {
        s.close_dialog(first);
        let token = edit_reviewer_in(s, first, None);
        type_sentence(s, first, token, LATE_SENTENCE);
        open_review(s, first, token);
        let Some(Dialog::PersonaSave(review)) = s.windows.get(first).dialog.as_ref() else {
            panic!("the newer review is open");
        };
        *serial.borrow_mut() = Some(review.serial());
    });
    let newer = newer.borrow().unwrap();
    rt.update(move |s, tx| {
        settle_gates(s);
        save_as_drawn(s, first, newer, tx);
        land(s);
        land(s);
    });
    assert_eq!(receipt_calls(&sent), [SAVE, STATUS, STATUS, SAVE, STATUS]);
    assert!(!here_free(&rt));
    rt.update(move |s, _| {
        check_again(s, second, blocked, &offered);
        land(s);
    });
    assert_eq!(
        receipt_calls(&sent),
        [SAVE, STATUS, STATUS, SAVE, STATUS],
        "an old offer must not read the newer write"
    );
    assert!(instructions_in(&rt, second).ends_with(SECOND_SENTENCE));
}

#[test]
fn a_confirmation_from_the_second_window_also_releases_the_first_windows_offer() {
    let Windows {
        mut rt,
        sent,
        first,
        second,
        blocked,
        ..
    } = unresolved(vec![confirmed()]);
    let token = editor_token(&rt);
    rt.set_window_key(Some(B));
    rt.update(move |s, _| {
        type_sentence(s, first, token, LATE_SENTENCE);
        check_again_as_drawn(s, second, blocked);
    });
    settle(&mut rt, 4);
    assert!(here_free(&rt));
    assert!(
        step_in(&rt, first).is_none(),
        "the other window's receipt settles the original step: {}",
        shown(step_in(&rt, first))
    );
    assert!(matches!(stage(&rt, second), Some(Stage::Made)));
    assert!(instructions_in(&rt, first).ends_with(LATE_SENTENCE));
    assert!(instructions_in(&rt, second).ends_with(SECOND_SENTENCE));
    assert_eq!(receipt_calls(&sent), [SAVE, STATUS, STATUS]);
}

#[test]
fn two_windows_share_an_unconfirmed_check_and_both_can_check_again() {
    let Windows {
        mut rt,
        sent,
        first,
        second,
        original,
        blocked,
    } = unresolved(vec![not_recorded(), not_recorded()]);
    rt.update(move |s, _| {
        check_again_as_drawn(s, first, original);
        check_again_as_drawn(s, second, blocked);
        land(s);
    });
    assert!(
        matches!(stage(&rt, first), Some(Stage::Unknown(_))),
        "the first step must stop waiting: {}",
        shown(step_in(&rt, first))
    );
    assert!(matches!(stage(&rt, second), Some(Stage::Unknown(_))));
    assert_eq!(
        receipt_calls(&sent),
        [SAVE, STATUS, STATUS],
        "both steps share one lookup"
    );
    assert!(!here_free(&rt));
}

#[test]
fn two_windows_share_confirmation_without_closing_the_cover_or_newer_text() {
    let Windows {
        mut rt,
        sent,
        first,
        second,
        original,
        blocked,
    } = unresolved(vec![confirmed(), confirmed()]);
    let token = editor_token(&rt);
    rt.update(move |s, _| {
        check_again_as_drawn(s, first, original);
        check_again_as_drawn(s, second, blocked);
        s.cover_with_reader(first, Dialog::SettingsProtection("lock".into()), None);
        type_sentence(s, first, token, LATE_SENTENCE);
        land(s);
        land(s);
    });
    assert!(matches!(
        rt.state.windows.get(first).dialog.as_ref(),
        Some(Dialog::SettingsProtection(_))
    ));
    assert!(here_free(&rt));
    assert!(matches!(stage(&rt, second), Some(Stage::Made)));
    rt.update(move |s, _| s.close_dialog(first));
    settle(&mut rt, 4);
    assert!(
        step_in(&rt, first).is_none(),
        "the now-visible save step must close: {}",
        shown(step_in(&rt, first))
    );
    assert!(instructions_in(&rt, first).ends_with(LATE_SENTENCE));
    assert!(instructions_in(&rt, second).ends_with(SECOND_SENTENCE));
    assert_eq!(
        receipt_calls(&sent),
        [SAVE, STATUS, STATUS],
        "both steps share one lookup"
    );
    assert_eq!(
        reads(&sent),
        [
            vec![STATUS, STATUS],
            LIST_AND_READ.to_vec(),
            LIST_AND_READ.to_vec()
        ]
        .concat()
    );
}

// --- A write that never arrived --------------------------------------------------------

const NOT_SAVED: &str =
    "The changes didn\u{2019}t arrive, so nothing was saved. You can save them again.";
const NOT_CREATED: &str =
    "The persona didn\u{2019}t arrive, so nothing was created. You can try again.";
const NOT_DELETED: &str =
    "The request didn\u{2019}t arrive, so nothing was deleted. You can try again.";

/// A service that keeps nothing of a lost write; each write takes the next
/// of `answers`.
fn keeping_nothing(rt: &mut Runtime<App>, answers: Vec<Result<Value, CallError>>) -> Sent {
    let sent: Sent = Rc::default();
    let calls = sent.clone();
    let mut answers: std::collections::VecDeque<_> = answers.into();
    rt.update(move |s, _| {
        settle_gates(s);
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            calls.borrow_mut().push((op, params));
            let answer = match op {
                Op::CorePersonaList => Ok(list(false)),
                Op::CorePersonaRead => Ok(reviewer_read()),
                STATUS => not_recorded(),
                SAVE | Op::CorePersonaDelete => answers.pop_front().unwrap_or_else(|| Err(lost())),
                _ => Err(lost()),
            };
            answer.map(|reply| serde_json::to_vec(&reply).unwrap())
        }));
    });
    let _ = crate::gate::take_authorized();
    sent
}

fn sent_writes(sent: &Sent) -> Vec<(Op, Value)> {
    sent.borrow()
        .iter()
        .filter(|(op, _)| matches!(*op, SAVE | Op::CorePersonaDelete))
        .cloned()
        .collect()
}

/// Over the connection the save went out over nobody knows; once this
/// computer is connected again the step finds out by itself. The editor under
/// it keeps its text, and Save is an ordinary new press.
#[test]
fn a_save_that_never_arrived_says_so_after_a_reconnect_and_can_be_pressed_again() {
    let mut rt = scene("persona-editor-changes", SIZE);
    let sent = keeping_nothing(&mut rt, vec![Err(lost()), Ok(receipt())]);
    let (window, serial) = (window(&rt), serial(&rt));
    press(&mut rt, &key(serial, "save"));
    settle(&mut rt, 4);
    assert!(matches!(stage(&rt, window), Some(Stage::Unknown(_))));
    assert!(!here_free(&rt));
    assert!(super::super::shows(&rt, CHECK_AGAIN));

    reconnect(&mut rt);
    settle(&mut rt, 6);
    assert!(super::super::shows(&rt, NOT_SAVED), "{}", shown(step(&rt)));
    assert!(!super::super::shows(&rt, CHECK_AGAIN));
    assert!(here_free(&rt));
    assert_eq!(receipt_calls(&sent), [SAVE, STATUS, STATUS]);
    settle(&mut rt, 6);
    assert_eq!(
        receipt_calls(&sent),
        [SAVE, STATUS, STATUS],
        "nothing is sent by itself, and nothing looked up over and over"
    );

    press(&mut rt, &key(serial, "close"));
    settle(&mut rt, 4);
    assert!(step(&rt).is_none());
    assert!(instructions_in(&rt, window).ends_with(ADDED_SENTENCE));
    press(&mut rt, ACTION_KEY);
    settle(&mut rt, 4);
    assert!(reviewing(step(&rt)), "{}", shown(step(&rt)));
    let again = super::super::serial(&rt);
    press(&mut rt, &key(again, "save"));
    settle(&mut rt, 6);
    let writes = sent_writes(&sent);
    assert_eq!(writes.len(), 2);
    assert_eq!(writes[0].1["prompt"], writes[1].1["prompt"]);
    assert_ne!(writes[0].1["request_key"], writes[1].1["request_key"]);
    assert_eq!(crate::gate::take_authorized().len(), 2, "one press each");
    assert!(here_free(&rt) && !editor_open(&rt), "the save was made");
}

#[test]
fn a_new_persona_and_a_deletion_that_never_arrived_say_so() {
    let mut rt = new_persona();
    let sent = keeping_nothing(&mut rt, vec![Err(lost())]);
    let (window, token) = (window(&rt), editor_token(&rt));
    rt.update(move |s, tx| main_pressed_as_drawn(s, window, token, tx));
    settle(&mut rt, 4);
    reconnect(&mut rt);
    settle(&mut rt, 6);
    assert!(
        super::super::shows(&rt, NOT_CREATED),
        "{}",
        shown(step(&rt))
    );
    assert!(here_free(&rt) && editor_open(&rt));
    assert_eq!(sent_writes(&sent).len(), 1);

    let mut rt = scene("persona-editor-delete", SIZE);
    let sent = keeping_nothing(&mut rt, vec![Err(lost())]);
    let delete = super::super::delete_control(&rt);
    press(&mut rt, &delete);
    settle(&mut rt, 4);
    reconnect(&mut rt);
    settle(&mut rt, 6);
    assert!(
        super::super::shows(&rt, NOT_DELETED),
        "{}",
        shown(step(&rt))
    );
    assert!(here_free(&rt));
    assert_eq!(sent_writes(&sent).len(), 1);
}

/// With its step closed the save has nothing to show, and still must not
/// keep every later one from going.
#[test]
fn a_lost_save_whose_step_was_closed_is_looked_up_after_a_reconnect() {
    let mut rt = scene("persona-editor-changes", SIZE);
    let sent = keeping_nothing(&mut rt, vec![Err(lost())]);
    let (window, serial) = (window(&rt), serial(&rt));
    rt.update(move |s, tx| {
        save_as_drawn(s, window, serial, tx);
        s.close_dialog(window);
    });
    settle(&mut rt, 4);
    assert!(!here_free(&rt) && step(&rt).is_none());
    reconnect(&mut rt);
    settle(&mut rt, 6);
    assert!(here_free(&rt));
    assert!(step(&rt).is_none() && editor_open(&rt));
    assert!(instructions_in(&rt, window).ends_with(ADDED_SENTENCE));
    assert_eq!(receipt_calls(&sent), [SAVE, STATUS, STATUS]);
}

#[test]
fn a_save_that_never_arrived_lets_the_other_window_go_on() {
    let Windows {
        mut rt,
        sent,
        first,
        second,
        ..
    } = unresolved(vec![]);
    reconnect(&mut rt);
    settle(&mut rt, 6);
    assert!(here_free(&rt));
    assert_eq!(stage(&rt, first), Some(&Stage::NotMade));
    assert!(
        matches!(
            step_in(&rt, second).map(|step| &step.view),
            Some(View::Write {
                stage: Stage::NotMade,
                earlier: true,
                ..
            })
        ),
        "{}",
        shown(step_in(&rt, second))
    );
    assert!(instructions_in(&rt, first).ends_with(ADDED_SENTENCE));
    assert!(instructions_in(&rt, second).ends_with(SECOND_SENTENCE));
    assert_eq!(receipt_calls(&sent), [SAVE, STATUS, STATUS]);
}
