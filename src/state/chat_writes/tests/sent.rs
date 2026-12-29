//! Try again on a message that didn't go, and Send now on one waiting
//! behind the running turn.

use super::*;
use alfonso_core::panes::chat_files::{send_operation, send_with_wake};
use alfonso_core::wire::outbox::{Promote, SendState};

use crate::holder::pane_key;
use crate::screen_tests::chat_area;

const RETRIED: &str = "Words that may not have arrived";
const RETRY: &str = "Retry the selected chat message";
const PROMOTE: &str = "Send the selected queued message now";

/// Puts a message the person sent to `agent`'s chat, under `session`, in
/// the outbox as `state`, and shows it at the chat's end. Its id.
fn outgoing(rt: &mut Runtime<App>, agent: &str, session: &str, state: SendState) -> String {
    let (agent, session) = (agent.to_owned(), session.to_owned());
    let id = std::rc::Rc::new(std::cell::RefCell::new(String::new()));
    let kept = id.clone();
    rt.update(move |s, tx| {
        let key = (HARNESS.to_owned(), session);
        let mut sent = outbox::new_sent(
            &agent,
            &key,
            RETRIED.into(),
            Vec::new(),
            s.model.now,
            false,
            None,
        );
        sent.state = state;
        kept.replace(sent.id.clone());
        s.data.outbox.sent.push(sent);
        s.show_sent();
        tx.scroll_to_bottom_instant(chat_area(s, 2));
    });
    settle(rt, 3);
    id.take()
}

fn held(rt: &Runtime<App>, id: &str) -> outbox::Sent {
    rt.state.data.outbox.get(id).expect("the message is held")
}

/// Brings the chat's ring to the control `target`, with the arrow keys.
fn ring_to(rt: &mut Runtime<App>, agent: &str, target: &str) {
    rt.update(|_, tx| tx.focus(pane_key(2), false));
    rt.frame(0.);
    let ringed = |rt: &Runtime<App>| {
        rt.state
            .chat_reader(crate::state::FIRST, 2, agent)
            .and_then(|chat| chat.ringed())
            .map(str::to_owned)
    };
    for _ in 0..16 {
        if ringed(rt).as_deref() == Some(target) {
            return;
        }
        rt.key(KeyEvent {
            key: Key::Up,
            mods: Mods::default(),
        });
        rt.frame(0.);
    }
    assert_eq!(
        ringed(rt).as_deref(),
        Some(target),
        "the ring never got there"
    );
}

/// Presses the control `target` under a message by `by`: a pointer or a
/// screen reader on the control itself, a key from the chat's ring.
fn press(rt: &mut Runtime<App>, agent: &str, target: &str, by: By) {
    match by {
        By::Pointer | By::Assistive => tap(rt, by, target),
        By::Physical | By::Logical => {
            ring_to(rt, agent, target);
            enter(rt, by);
        }
    }
}

/// Nothing a retry or a promotion would change has: the message is as
/// `before`, the draft still in the box, nothing handed over or through
/// the gate, and no wake.
fn untouched(rt: &Runtime<App>, agent: &str, before: &outbox::Sent) {
    assert_eq!(held(rt, &before.id), *before, "the message changed");
    assert_eq!(rt.state.composer(agent).unwrap().draft.message(), WORDS);
    assert!(sends(rt).is_empty(), "a message was handed over");
    assert!(promotions(rt).is_empty(), "a promotion was handed over");
    assert!(rt.state.chat_send_operations.is_empty());
    assert!(rt.state.chat_wakes.is_empty(), "a wake started");
    assert!(crate::gate::take_attempted().is_empty());
    assert!(crate::gate::take_authorized().is_empty());
}

/// The message went again once, under its own id, to `session`.
fn retried_once(rt: &Runtime<App>, id: &str, session: &str) {
    let operation = send_operation(session, RETRIED, &[]);
    assert_eq!(sends(rt).len(), 1, "one try goes");
    assert_eq!(sends(rt)[0].id, id);
    assert_eq!(sends(rt)[0].session, session);
    assert_eq!(
        rt.state.chat_send_operations,
        std::slice::from_ref(&operation)
    );
    assert_eq!(crate::gate::take_authorized(), [operation]);
    assert_eq!(
        rt.state
            .composer(&sends(rt)[0].agent)
            .unwrap()
            .draft
            .message(),
        WORDS
    );
}

/// A message whose answer was lost, with Try again under it.
fn lost() -> (Runtime<App>, String, String) {
    let (mut rt, agent) = chat();
    let id = outgoing(
        &mut rt,
        &agent,
        SESSION,
        SendState::Unknown("no answer".into()),
    );
    assert!(
        rect_of(&rt, &format!("sent-retry-{id}")).is_some(),
        "Try again is drawn"
    );
    crate::gate::take_attempted();
    (rt, agent, id)
}

#[test]
fn the_persons_own_retry_goes_at_once_under_the_same_id() {
    for by in DIRECT {
        let (mut rt, agent, id) = lost();
        press(&mut rt, &agent, &format!("sent-retry-{id}"), by);
        assert!(asked(&mut rt).is_empty(), "{by:?} asked the computer");
        assert_eq!(admitted(&mut rt), [Press::Direct], "{by:?}");
        retried_once(&rt, &id, SESSION);
    }
}

/// Only the runner that a message went to can tell that it has it already, so
/// a message that may have arrived offers no Send again on another one, nor
/// while nobody knows which one it is. It stays to be deleted.
#[test]
fn a_message_that_may_have_arrived_offers_send_again_only_on_its_own_runner() {
    use alfonso_core::wire::{SnapshotEvent, sessions};

    let (mut rt, agent, id) = lost();
    let who = agent.clone();
    let watch = move |rt: &mut Runtime<App>, runner: Option<&str>| {
        let rows = runner.map(|runner| {
            vec![sessions::Row {
                harness: HARNESS.into(),
                session: SESSION.into(),
                runner: Some(runner.into()),
                liveness: Some("active".into()),
                registered_at_ms: Some(12),
                role: None,
            }]
        });
        rt.update(|s, _| {
            let notice = sessions::Notice::Resync { sessions: rows };
            let event = SnapshotEvent::Notice(notice, Vec::new());
            s.data.apply_context_sessions(&who, event);
            s.show_sent();
        });
        settle(rt, 3);
    };
    let says = |rt: &Runtime<App>, words: &str| crate::screen_tests::top_of(rt, words).is_some();
    let changed = "This Fonso\u{2019}s chat has changed since you sent this.";
    let offers = |rt: &Runtime<App>, does: &str| {
        let control = format!("sent-{does}-{id}");
        rect_of(rt, &control).is_some()
    };

    watch(&mut rt, Some("runner-a"));
    let message = id.clone();
    rt.update(move |s, _| {
        let mut sent = s.data.outbox.sent.iter_mut();
        let sent = sent.find(|sent| sent.id == message).unwrap();
        *sent = sent.clone().with_runner(Some("runner-a"));
        s.show_sent();
    });
    settle(&mut rt, 3);
    assert!(offers(&rt, "retry") && !says(&rt, changed));

    watch(&mut rt, Some("runner-b"));
    assert!(!offers(&rt, "retry"), "Send again would do nothing");
    assert!(offers(&rt, "delete"));
    assert!(says(&rt, changed), "nothing says why");

    // The list of sessions is read again: nobody knows the runner.
    watch(&mut rt, None);
    assert!(!offers(&rt, "retry") && offers(&rt, "delete"));
    assert!(!says(&rt, changed), "that isn't known");

    watch(&mut rt, Some("runner-a"));
    press(&mut rt, &agent, &format!("sent-retry-{id}"), By::Pointer);
    retried_once(&rt, &id, SESSION);
}

#[test]
fn a_checked_retry_changes_nothing_until_its_check_is_confirmed() {
    for by in CHECKED {
        let (mut rt, agent, id) = lost();
        let before = held(&rt, &id);
        press(&mut rt, &agent, &format!("sent-retry-{id}"), by);
        assert_eq!(asked(&mut rt), [(RETRY.to_owned(), false)], "{by:?}");
        assert!(admitted(&mut rt).is_empty());
        untouched(&rt, &agent, &before);
        assert!(confirm(&mut rt), "{by:?}: the check stopped waiting");
        assert_eq!(admitted(&mut rt), [Press::Assistive], "{by:?}");
        retried_once(&rt, &id, SESSION);
    }
}

#[test]
fn a_retry_or_send_now_in_an_unsettled_or_looking_window_neither_asks_nor_sends() {
    for (action, case) in [
        ("retry", "unsettled"),
        ("retry", "looks only"),
        ("send-now", "unsettled"),
        ("send-now", "looks only"),
    ] {
        for by in [By::Pointer, By::Assistive] {
            let (mut rt, agent, id) = if action == "retry" { lost() } else { queued() };
            let before = held(&rt, &id);
            rt.update(move |s, _| {
                let gate = &mut s.windows.first_mut().gate;
                if case == "unsettled" {
                    gate.unsettle();
                } else {
                    gate.look_only();
                }
            });
            press(&mut rt, &agent, &format!("sent-{action}-{id}"), by);
            assert!(asked(&mut rt).is_empty(), "{action} {case} {by:?} asked");
            assert!(admitted(&mut rt).is_empty());
            untouched(&rt, &agent, &before);
        }
    }
}

#[test]
fn a_moved_message_is_retried_in_the_chat_shown_now() {
    let (mut rt, agent) = chat();
    let id = outgoing(&mut rt, &agent, "ses_before_move", SendState::Moving);
    let before = held(&rt, &id);
    press(&mut rt, &agent, &format!("sent-retry-{id}"), By::Assistive);
    assert_eq!(asked(&mut rt), [(RETRY.to_owned(), false)]);
    untouched(&rt, &agent, &before);
    assert!(confirm(&mut rt));
    retried_once(&rt, &id, SESSION);
}

#[test]
fn a_moved_messages_retry_ends_when_the_chat_moves_and_comes_back() {
    let (mut rt, agent) = chat();
    let id = outgoing(&mut rt, &agent, "ses_before_move", SendState::Moving);
    let before = held(&rt, &id);
    press(&mut rt, &agent, &format!("sent-retry-{id}"), By::Assistive);
    let who = agent.clone();
    rt.update(move |s, _| {
        let row = s.data.residences.rows.get(&who).unwrap().clone();
        arrive(s, |s| {
            let moved = s.data.residences.rows.get_mut(&who).unwrap();
            moved.residence.as_mut().unwrap().session = Some("ses_elsewhere".into());
        });
        arrive(s, |s| {
            s.data.residences.rows.insert(who.clone(), row);
        });
    });
    ended_before_the_answer(&mut rt);
    untouched(&rt, &agent, &before);
    press(&mut rt, &agent, &format!("sent-retry-{id}"), By::Pointer);
    retried_once(&rt, &id, SESSION);
}

#[test]
fn a_matching_replacement_or_the_persons_own_retry_ends_the_check() {
    for case in ["replaced", "replaced after the answer", "own press"] {
        let (mut rt, agent, id) = lost();
        let before = held(&rt, &id);
        let control = format!("sent-retry-{id}");
        press(&mut rt, &agent, &control, By::Assistive);
        // The same words under the same id, sent a moment later.
        let replace = {
            let id = id.clone();
            move |s: &mut App| {
                let sent = s.data.outbox.sent.iter_mut().find(|sent| sent.id == id);
                sent.unwrap().at += 1;
            }
        };
        match case {
            "replaced" => {
                rt.update(move |s, _| arrive(s, replace));
                ended_before_the_answer(&mut rt);
            }
            "replaced after the answer" => assert!(confirm_away(&mut rt, replace)),
            _ => {
                press(&mut rt, &agent, &control, By::Pointer);
                assert_eq!(admitted(&mut rt), [Press::Direct]);
                retried_once(&rt, &id, SESSION);
                assert!(!confirm(&mut rt), "the check still waited");
                assert_eq!(sends(&rt).len(), 1, "the old check sent again");
                continue;
            }
        }
        assert!(admitted(&mut rt).is_empty(), "{case}");
        let mut replaced = before.clone();
        replaced.at += 1;
        untouched(&rt, &agent, &replaced);
    }
}

#[test]
fn another_message_arriving_leaves_the_retry_to_go_once() {
    let (mut rt, agent, id) = lost();
    press(&mut rt, &agent, &format!("sent-retry-{id}"), By::Assistive);
    let who = agent.clone();
    rt.update(move |s, _| {
        arrive(s, |s| {
            let key = (HARNESS.to_owned(), SESSION.to_owned());
            let other = outbox::new_sent(
                &who,
                &key,
                "Another message".into(),
                Vec::new(),
                s.model.now,
                false,
                None,
            );
            s.data.outbox.sent.push(other);
        });
    });
    rt.frame(0.);
    assert!(
        !checks(&mut rt).asks[0].closed(),
        "another message ended it"
    );
    assert!(confirm(&mut rt));
    retried_once(&rt, &id, SESSION);
}

/// A message the runner holds behind the running turn, with Send now under
/// it, and the runner listing it as one it can move.
fn queued() -> (Runtime<App>, String, String) {
    let (mut rt, agent) = chat();
    rt.update(|s, _| running(s));
    let id = outgoing(&mut rt, &agent, SESSION, SendState::Taken);
    let entry = queue_entry(&id);
    rt.update(move |s, tx| {
        s.data.chat_waits(&chat_key(), &[entry]);
        tx.scroll_to_bottom_instant(chat_area(s, 2));
    });
    settle(&mut rt, 3);
    assert!(
        rect_of(&rt, &format!("sent-send-now-{id}")).is_some(),
        "Send now is drawn"
    );
    crate::gate::take_attempted();
    (rt, agent, id)
}

/// The runner's queue entry for message `id`, from the recorded page.
fn queue_entry(id: &str) -> alfonso_core::wire::transcript::QueuedSend {
    let mut entry = crate::chat::scenes::queued(include_bytes!(
        "../../../../fixtures/phone-reader-send-held-v1/06-page-taken.json"
    ));
    entry.client_message_id = id.to_owned();
    entry
}

fn promote_operation(id: &str) -> Operation {
    Operation {
        kind: "session.promote_send",
        target: SESSION.into(),
        choice: id.into(),
    }
}

fn offer_withdrawal(s: &mut App, offer: bool) {
    s.data.chat_says(
        &chat_key(),
        serde_json::json!({"sender": {
            "modes": ["steer"], "promote": true, "takeBack": offer
        }}),
    );
}

#[test]
fn waiting_edit_and_delete_require_the_current_sender_and_cannot_fall_back_to_local_actions() {
    for action in ["edit", "delete"] {
        let (mut rt, agent, id) = queued();
        let button = format!("sent-{action}-waiting-{id}");
        assert!(rect_of(&rt, &button).is_none());
        rt.update(|s, _| offer_withdrawal(s, true));
        settle(&mut rt, 3);
        assert!(rect_of(&rt, &button).is_some());
        let before = held(&rt, &id);
        press(&mut rt, &agent, &button, By::Assistive);
        assert_eq!(asked(&mut rt).len(), 1);
        rt.update(|s, _| arrive(s, |s| offer_withdrawal(s, false)));
        ended_before_the_answer(&mut rt);
        untouched(&rt, &agent, &before);
        assert!(!rt.state.withdrawals.busy(&agent, &id));
    }
}

#[test]
fn waiting_edit_keeps_the_files_and_draft_untouched_until_the_chat_decides() {
    for (action, delivered, file_only) in [
        ("edit", true, false),
        ("edit", false, false),
        ("edit", false, true),
        ("delete", false, false),
    ] {
        let (mut rt, agent, id) = queued();
        let dir = std::env::temp_dir().join(format!("alfonso-withdraw-{}", outbox::new_id()));
        std::fs::create_dir(&dir).unwrap();
        let folder = dir.clone();
        let message = id.clone();
        rt.update(move |s, _| {
            *s.drafts = crate::drafts::DraftsFile::open(Some(&folder));
            let sent = s
                .data
                .outbox
                .sent
                .iter_mut()
                .find(|sent| sent.id == message)
                .unwrap();
            sent.files.push(super::send::notes());
            if file_only {
                sent.text.clear();
            }
            *sent = sent
                .clone()
                .with_uploads_for_test(vec![outbox::Upload::NotDone]);
            offer_withdrawal(s, true);
        });
        settle(&mut rt, 3);
        let button = format!("sent-{action}-waiting-{id}");
        press(&mut rt, &agent, &button, By::Pointer);
        assert_eq!(
            crate::gate::take_authorized(),
            [alfonso_core::panes::chat_files::take_back_operation(
                SESSION, &id
            )]
        );
        assert!(rt.state.withdrawals.busy(&agent, &id));
        assert!(rect_of(&rt, &format!("sent-send-now-{id}")).is_none());
        assert_eq!(rt.state.composer(&agent).unwrap().draft.message(), WORDS);
        assert!(rt.state.composer(&agent).unwrap().files.staged.is_empty());
        assert!(rect_of(&rt, "unstage-0").is_none());
        let who = agent.clone();
        rt.update(move |s, _| s.chat_draft(crate::state::FIRST, &who).insert(" later"));
        // The text in the open box is already drawn before the file returns.
        // A redraw driven only by new words must not make this test pass.
        settle(&mut rt, 3);
        assert_eq!(
            rt.state.composer(&agent).unwrap().draft.message(),
            format!("{WORDS} later")
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !rt.state.withdrawals.answer_for_test(&id, delivered) {
            assert!(
                std::time::Instant::now() < deadline,
                "no withdrawal after saving"
            );
            rt.frame(0.01);
        }
        while rt.state.withdrawals.busy(&agent, &id) {
            assert!(
                std::time::Instant::now() < deadline,
                "the withdrawal never ended"
            );
            rt.frame(0.01);
        }
        settle(&mut rt, 3);
        let box_now = rt.state.composer(&agent).unwrap();
        if action == "edit" && !delivered {
            assert_eq!(
                box_now.draft.message(),
                if file_only {
                    format!("{WORDS} later")
                } else {
                    format!("{RETRIED}\n\n{WORDS} later")
                }
            );
            assert_eq!(box_now.files.staged, [super::send::notes()]);
            assert!(
                rect_of(&rt, "unstage-0").is_some(),
                "the open box must show the returned file"
            );
        } else {
            assert_eq!(box_now.draft.message(), format!("{WORDS} later"));
            assert!(box_now.files.staged.is_empty());
            assert!(rect_of(&rt, "unstage-0").is_none());
        }
        assert_eq!(rt.state.data.outbox.get(&id).is_some(), delivered);
        assert!(sends(&rt).is_empty());
        drop(rt);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

/// The message was moved into the turn once, with `operation`.
fn promoted_once(rt: &Runtime<App>, id: &str, operation: Operation) {
    assert_eq!(promotions(rt).len(), 1, "one promotion goes");
    assert_eq!(promotions(rt)[0].0, operation);
    assert_eq!(crate::gate::take_authorized(), [operation]);
    assert!(matches!(held(rt, id).promote, Promote::Moving(_)));
    assert!(sends(rt).is_empty());
}

#[test]
fn the_persons_own_send_now_goes_at_once() {
    for by in DIRECT {
        let (mut rt, agent, id) = queued();
        press(&mut rt, &agent, &format!("sent-send-now-{id}"), by);
        assert!(asked(&mut rt).is_empty(), "{by:?} asked the computer");
        assert_eq!(admitted(&mut rt), [Press::Direct], "{by:?}");
        promoted_once(&rt, &id, promote_operation(&id));
    }
}

#[test]
fn a_checked_send_now_changes_nothing_until_its_check_is_confirmed() {
    for by in CHECKED {
        let (mut rt, agent, id) = queued();
        let before = held(&rt, &id);
        press(&mut rt, &agent, &format!("sent-send-now-{id}"), by);
        assert_eq!(asked(&mut rt), [(PROMOTE.to_owned(), false)], "{by:?}");
        assert!(admitted(&mut rt).is_empty());
        untouched(&rt, &agent, &before);
        assert!(confirm(&mut rt), "{by:?}: the check stopped waiting");
        assert_eq!(admitted(&mut rt), [Press::Assistive], "{by:?}");
        promoted_once(&rt, &id, promote_operation(&id));
    }
}

#[test]
fn a_drawn_send_now_does_not_act_after_the_runner_withdraws_the_offer() {
    use crate::chat::items::Does;
    for withdraw in [false, true] {
        let (mut rt, agent, id) = queued();
        let before = held(&rt, &id);
        let who = agent.clone();
        let shown = rt.state.data.chat_at(&who);
        let entry = id.clone();
        rt.update(move |s, tx| {
            if withdraw {
                s.data.chat_waits(&chat_key(), &[]);
            }
            s.sent_act(
                2,
                &who,
                &entry,
                (Does::SendNow, false, &shown),
                &format!("sent-send-now-{entry}"),
                tx,
            );
        });
        untouched(&rt, &agent, &before);
        if withdraw {
            assert!(
                asked(&mut rt).is_empty(),
                "asked to promote a message the runner no longer offers"
            );
        } else {
            assert_eq!(asked(&mut rt), [(PROMOTE.to_owned(), false)]);
            assert!(confirm(&mut rt));
            promoted_once(&rt, &id, promote_operation(&id));
        }
    }
}

#[test]
fn send_now_ends_when_its_message_or_queue_entry_is_replaced_while_waiting() {
    for case in ["message", "queue entry"] {
        let (mut rt, agent, id) = queued();
        let before = held(&rt, &id);
        let control = format!("sent-send-now-{id}");
        press(&mut rt, &agent, &control, By::Assistive);
        let changed = id.clone();
        rt.update(move |s, _| {
            if case == "message" {
                let replaced = s
                    .data
                    .outbox
                    .sent
                    .iter()
                    .position(|sent| sent.id == changed);
                let mut copy = s.data.outbox.sent.remove(replaced.unwrap());
                copy.promote = Promote::Failed {
                    reason: "not moved".into(),
                    request: None,
                    again: true,
                };
                arrive(s, |s| s.data.outbox.sent.push(copy));
                arrive(s, |s| {
                    let at = s
                        .data
                        .outbox
                        .sent
                        .iter()
                        .position(|sent| sent.id == changed);
                    s.data.outbox.sent[at.unwrap()].promote = Promote::Not;
                });
            } else {
                let key = chat_key();
                arrive(s, |s| s.data.chat_waits(&key, &[]));
                arrive(s, |s| s.data.chat_waits(&key, &[queue_entry(&changed)]));
            }
        });
        ended_before_the_answer(&mut rt);
        untouched(&rt, &agent, &before);
        settle(&mut rt, 2);
        press(&mut rt, &agent, &control, By::Pointer);
        promoted_once(&rt, &id, promote_operation(&id));
    }
}

#[test]
fn send_now_drawn_before_the_runner_withdrew_the_message_asks_nothing_and_sends_nothing() {
    use crate::chat::items::Does;
    let (mut rt, agent, id) = queued();
    let (who, message) = (agent.clone(), id.clone());
    rt.update(move |s, tx| {
        let shown = s.data.chat_at(&who);
        s.data.chat_waits(&chat_key(), &[]);
        s.sent_act(
            2,
            &who,
            &message,
            (Does::SendNow, false, &shown),
            &format!("sent-send-now-{message}"),
            tx,
        );
    });
    settle(&mut rt, 2);
    assert!(
        asked(&mut rt).is_empty(),
        "asked to promote a message the runner no longer offers"
    );
    assert!(admitted(&mut rt).is_empty());
    // The message no longer waits: it is on its way into the chat, which has it.
    assert!(rt.state.data.outbox.get(&id).is_none());
    let chat = rt.state.data.held_chat_list(&chat_key()).unwrap();
    assert!(chat.held().entry(&id).is_some(), "the message is gone");
}

#[test]
fn a_send_now_that_wakes_says_so_and_wakes_only_once_confirmed() {
    let (mut rt, agent, id) = queued();
    let wakes = Wakes::default();
    asleep(&mut rt, &agent, &wakes);
    let before = held(&rt, &id);
    press(
        &mut rt,
        &agent,
        &format!("sent-send-now-{id}"),
        By::Assistive,
    );
    assert_eq!(
        asked(&mut rt),
        [(
            "Wake the selected Fonso and send the selected queued message now".to_owned(),
            false
        )]
    );
    untouched(&rt, &agent, &before);
    assert!(wakes.borrow().is_empty(), "the check started a wake");
    assert!(confirm(&mut rt));
    assert_eq!(wakes.borrow().len(), 1);
    assert_eq!(
        rt.state.chat_wakes.len(),
        1,
        "the promotion waits for its wake"
    );
    assert_eq!(
        crate::gate::take_authorized(),
        [send_with_wake(promote_operation(&id), &agent)]
    );
}

#[test]
fn a_retry_that_wakes_says_so() {
    let (mut rt, agent, id) = lost();
    let wakes = Wakes::default();
    asleep(&mut rt, &agent, &wakes);
    press(&mut rt, &agent, &format!("sent-retry-{id}"), By::Assistive);
    assert_eq!(
        asked(&mut rt),
        [(
            "Wake the selected Fonso and retry the selected chat message".to_owned(),
            false
        )]
    );
    assert!(wakes.borrow().is_empty());
    assert!(confirm(&mut rt));
    assert_eq!(wakes.borrow().len(), 1);
}

/// A message refused because Claude Code was missing, once it is there:
/// Send again sends its words one time, as a new message, and nothing went
/// before that press.
#[test]
fn send_again_after_an_installation_sends_the_words_once_under_a_new_id() {
    use alfonso_core::wire::outbox::NeedsProgram;
    for by in DIRECT {
        let (mut rt, agent) = chat();
        rt.update(|s, _| {
            crate::dialog::harness_program::scenes::programs(
                s,
                crate::dialog::harness_program::scenes::READY,
            );
        });
        let id = outgoing(
            &mut rt,
            &agent,
            SESSION,
            SendState::NeedsProgram(NeedsProgram {
                switched_off: false,
                broken: false,
                reason: None,
            }),
        );
        rt.update({
            let id = id.clone();
            move |s, _| {
                s.data.outbox.sent.last_mut().unwrap().harness = "claude-code".into();
                crate::source::harness_programs::scene_checked(s, &id);
            }
        });
        settle(&mut rt, 3);
        assert!(sends(&rt).is_empty(), "{by:?}: it went by itself");
        press(&mut rt, &agent, &format!("sent-retry-{id}"), by);
        let sent = sends(&rt);
        assert_eq!(sent.len(), 1, "{by:?}: one message goes");
        assert_ne!(sent[0].id, id, "the first id was refused for good");
        assert_eq!(sent[0].text, RETRIED);
        assert!(rt.state.data.outbox.get(&id).is_none());
    }
}
