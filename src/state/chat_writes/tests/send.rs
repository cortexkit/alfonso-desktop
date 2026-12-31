//! Send on the draft, and Return in the message box.

use super::*;
use alfonso_core::drafts::Draft;
use alfonso_core::panes::chat_files::{send_operation, send_with_wake};

const NOW: &str = "Send the chat message now";

fn operation() -> Operation {
    send_operation(SESSION, WORDS, &[])
}

/// Presses Send, or Return in the message box, by `by`.
fn press(rt: &mut Runtime<App>, agent: &str, by: By) {
    match by {
        By::Pointer | By::Assistive => tap(rt, by, "send"),
        By::Physical | By::Logical => {
            focus_box(rt, agent);
            enter(rt, by);
        }
    }
}

fn draft(rt: &Runtime<App>, agent: &str) -> String {
    rt.state.composer(agent).unwrap().draft.message()
}

/// Everything a send would change is as it was: the words in the box and
/// as the drafts file keeps them (`saved`), no message waiting or handed
/// over, no wake asked for and nothing through the gate.
fn untouched(rt: &Runtime<App>, agent: &str, saved: Option<&Draft>) {
    assert_eq!(draft(rt, agent), WORDS, "the draft left the box");
    assert_eq!(rt.state.drafts.get(agent), saved, "the drafts file changed");
    assert!(rt.state.data.outbox.for_agent(agent).next().is_none());
    assert!(sends(rt).is_empty(), "a message was handed over");
    assert!(rt.state.chat_send_operations.is_empty());
    assert!(rt.state.chat_wakes.is_empty(), "a wake started");
    assert!(crate::gate::take_attempted().is_empty());
    assert!(crate::gate::take_authorized().is_empty());
}

/// The draft went once, with `operation` through the gate.
fn sent_once(rt: &Runtime<App>, agent: &str, operation: Operation) {
    assert_eq!(sends(rt).len(), 1, "one message goes");
    assert_eq!(sends(rt)[0].text, WORDS);
    assert_eq!(
        rt.state.chat_send_operations,
        std::slice::from_ref(&operation)
    );
    assert_eq!(crate::gate::take_authorized(), [operation]);
    assert_eq!(draft(rt, agent), "", "the words stayed in the box");
}

/// A screen reader's press on Send, waiting for its check.
fn waiting() -> (Runtime<App>, String, Option<Draft>) {
    let (mut rt, agent) = chat();
    let saved = rt.state.drafts.get(&agent).cloned();
    press(&mut rt, &agent, By::Assistive);
    assert_eq!(asked(&mut rt), [(NOW.to_owned(), false)]);
    untouched(&rt, &agent, saved.as_ref());
    (rt, agent, saved)
}

/// A fresh press from the person's pointer still sends the draft once.
fn fresh_press_sends(rt: &mut Runtime<App>, agent: &str) {
    settle(rt, 2);
    let before = sends(rt).len();
    press(rt, agent, By::Pointer);
    assert_eq!(sends(rt).len(), before + 1, "a fresh press sent nothing");
    assert_eq!(draft(rt, agent), "");
}

#[test]
fn the_persons_own_pointer_and_keys_send_at_once_without_a_check() {
    for by in DIRECT {
        let (mut rt, agent) = chat();
        press(&mut rt, &agent, by);
        assert!(asked(&mut rt).is_empty(), "{by:?} asked the computer");
        assert_eq!(admitted(&mut rt), [Press::Direct], "{by:?}");
        sent_once(&rt, &agent, operation());
    }
}

#[test]
fn screen_reader_feedback_reports_only_outbox_results_without_the_draft() {
    use outbox::SendState;
    for (state, words) in [
        (SendState::Taken, "Message sent"),
        (SendState::NotSent("refused".into()), "Message not sent"),
        (
            SendState::Unknown("lost".into()),
            "Alfonso can’t tell whether the message was sent",
        ),
    ] {
        let (mut rt, agent) = chat();
        rt.update(|s, tx| crate::gate::focus(s, true, tx));
        rt.frame(DWELL.as_secs_f64() + 0.1);
        press(&mut rt, &agent, By::Assistive);
        assert!(confirm(&mut rt));
        let id = sends(&rt)[0].id.clone();
        assert_eq!(checks(&mut rt).announced, Vec::<String>::new());
        rt.update(|s, _| {
            s.data
                .outbox
                .sent
                .iter_mut()
                .find(|sent| sent.id == id)
                .unwrap()
                .state = SendState::Held
        });
        settle(&mut rt, 3);
        assert_eq!(checks(&mut rt).announced, ["Message waiting to be sent"]);
        rt.update(|s, _| {
            s.data
                .outbox
                .sent
                .iter_mut()
                .find(|sent| sent.id == id)
                .unwrap()
                .state = state
        });
        for _ in 0..60 {
            rt.frame(1. / 60.);
            if checks(&mut rt).announced.len() >= 2 {
                break;
            }
        }
        assert_eq!(
            checks(&mut rt).announced,
            ["Message waiting to be sent", words]
        );
    }
}

#[test]
fn screen_reader_feedback_returns_to_the_box_only_after_the_draft_leaves() {
    for (confirmed, moved) in [(true, false), (false, false), (true, true)] {
        let (mut rt, agent) = chat();
        rt.update(|s, _| s.voice.here = Some(crate::voice::scenes::here()));
        settle(&mut rt, 4);
        assert!(labelled(&rt, "Record a voice message").is_some());
        let pane = rt.state.shown_chat_panes(crate::state::FIRST)[0].0;
        let box_key = crate::chat::composer::words_key(pane, &agent);
        let elsewhere = "chat-detail-open";
        assert!(rt.accessibility_action("send", Action::Focus, None));
        settle(&mut rt, 3);
        press(&mut rt, &agent, By::Assistive);
        assert_eq!(asked(&mut rt), [(NOW.to_owned(), false)]);
        if moved {
            assert!(rt.accessibility_action(elsewhere, Action::Focus, None));
            settle(&mut rt, 3);
            assert!(
                rt.elements()
                    .iter()
                    .any(|e| !e.exiting && e.focused && e.key.as_deref() == Some(elsewhere))
            );
        }
        assert!(if confirmed {
            confirm(&mut rt)
        } else {
            answer(&mut rt, declined())
        });
        assert_eq!(draft(&rt, &agent), if confirmed { "" } else { WORDS });
        let key = if moved {
            elsewhere
        } else if confirmed {
            &box_key
        } else {
            "send"
        };
        let mut within = false;
        rt.update(|_, tx| within = tx.focus_within(key));
        assert!(
            within,
            "expected focus at {key}; focused elements: {:?}",
            rt.elements()
                .into_iter()
                .filter(|e| !e.exiting && e.focused)
                .map(|e| (e.key, e.label))
                .collect::<Vec<_>>()
        );
    }
}

#[test]
fn a_screen_reader_or_a_bare_key_sends_once_after_one_confirmed_check() {
    for by in CHECKED {
        let (mut rt, agent) = chat();
        let saved = rt.state.drafts.get(&agent).cloned();
        press(&mut rt, &agent, by);
        assert_eq!(asked(&mut rt), [(NOW.to_owned(), false)], "{by:?}");
        assert!(admitted(&mut rt).is_empty());
        untouched(&rt, &agent, saved.as_ref());
        assert!(confirm(&mut rt), "{by:?}: the check stopped waiting");
        assert_eq!(admitted(&mut rt), [Press::Assistive], "{by:?}");
        sent_once(&rt, &agent, operation());
        assert_eq!(asked(&mut rt).len(), 1, "{by:?} asked again");
    }
}

#[test]
fn a_repeated_key_an_unsettled_window_and_a_looking_window_neither_ask_nor_send() {
    for case in ["repeat", "unsettled", "looks only"] {
        for by in [By::Pointer, By::Assistive] {
            let (mut rt, agent) = chat();
            let saved = rt.state.drafts.get(&agent).cloned();
            match case {
                "repeat" => {
                    focus_box(&mut rt, &agent);
                    repeated_return(&mut rt);
                }
                "unsettled" => {
                    rt.update(|s, _| s.windows.first_mut().gate.unsettle());
                    press(&mut rt, &agent, by);
                }
                _ => {
                    rt.update(|s, _| s.windows.first_mut().gate.look_only());
                    press(&mut rt, &agent, by);
                }
            }
            assert!(asked(&mut rt).is_empty(), "{case} {by:?} asked");
            assert!(admitted(&mut rt).is_empty(), "{case} {by:?}");
            untouched(&rt, &agent, saved.as_ref());
            if case == "repeat" {
                fresh_press_sends(&mut rt, &agent);
            }
        }
    }
}

#[test]
fn an_unconfirmed_send_is_announced_when_the_password_prompt_gives_back_focus() {
    let (mut rt, agent, saved) = waiting();
    rt.update(|s, tx| crate::gate::focus(s, false, tx));
    // The confirmation call failed. A deliberate Cancel, in contrast,
    // returns a decline and has its own notice.
    checks(&mut rt).asks[0].lose();
    settle(&mut rt, 3);
    rt.frame(8.);
    assert!(checks(&mut rt).spoken.is_empty());
    untouched(&rt, &agent, saved.as_ref());
    rt.update(|s, tx| crate::gate::focus(s, true, tx));
    rt.frame(DWELL.as_secs_f64() + 0.1);
    settle(&mut rt, 3);
    let lines = &checks(&mut rt).spoken;
    assert_eq!(lines.len(), 1);
    assert_eq!(
        lines[0].1,
        "Message not sent. The computer didn’t confirm the request."
    );
    untouched(&rt, &agent, saved.as_ref());
    fresh_press_sends(&mut rt, &agent);
}

#[test]
fn a_declined_lost_superseded_or_departed_check_sends_nothing() {
    for case in ["declined", "lost", "own press", "left the page"] {
        let (mut rt, agent, saved) = waiting();
        match case {
            "declined" => assert!(answer(&mut rt, declined())),
            "lost" => {
                checks(&mut rt).asks[0].lose();
                settle(&mut rt, 3);
            }
            "own press" => {
                // The person's own press goes at once and ends the check.
                press(&mut rt, &agent, By::Pointer);
                assert_eq!(admitted(&mut rt), [Press::Direct]);
                sent_once(&rt, &agent, operation());
                assert!(!confirm(&mut rt), "the check still waited");
                assert_eq!(sends(&rt).len(), 1, "the old check sent again");
                assert_eq!(admitted(&mut rt), [Press::Direct]);
                continue;
            }
            _ => {
                rt.update(|s, _| s.windows.first_mut().leave_view());
                ended_before_the_answer(&mut rt);
            }
        }
        assert!(admitted(&mut rt).is_empty(), "{case}");
        untouched(&rt, &agent, saved.as_ref());
        fresh_press_sends(&mut rt, &agent);
    }
}

/// A file staged beside the words.
pub(super) fn notes() -> alfonso_core::attachments::Staged {
    alfonso_core::attachments::Staged {
        name: "notes.txt".into(),
        mime: "text/plain".into(),
        bytes: std::sync::Arc::from(&b"field notes"[..]),
    }
}

#[test]
fn a_draft_changed_and_put_back_cancels_its_check() {
    for case in [
        "retyped here",
        "set from elsewhere",
        "file added and removed",
    ] {
        let (mut rt, agent, saved) = waiting();
        let id = agent.clone();
        rt.update(move |s, _| match case {
            // Two edits, each passed on as the field's change handler does.
            "retyped here" => {
                s.chat_draft(crate::state::FIRST, &id).clear();
                s.chat_draft(crate::state::FIRST, &id).insert(WORDS);
            }
            "set from elsewhere" => {
                let other = |text: &str| Draft {
                    text: text.into(),
                    quotes: Vec::new(),
                };
                s.set_chat_draft(&id, other("Other words"));
                s.set_chat_draft(&id, other(WORDS));
            }
            _ => {
                s.composer_mut(&id)
                    .unwrap()
                    .files_mut()
                    .staged
                    .push(notes());
                s.composer_mut(&id).unwrap().files_mut().staged.clear();
            }
        });
        ended_before_the_answer(&mut rt);
        assert!(admitted(&mut rt).is_empty(), "{case}");
        untouched(&rt, &agent, saved.as_ref());
        fresh_press_sends(&mut rt, &agent);
    }
}

#[test]
fn a_draft_changed_after_the_answer_is_not_sent_by_it() {
    let (mut rt, agent, saved) = waiting();
    let id = agent.clone();
    assert!(confirm_away(&mut rt, move |s| {
        s.chat_draft(crate::state::FIRST, &id).clear();
        s.chat_draft(crate::state::FIRST, &id).insert(WORDS);
    }));
    assert!(admitted(&mut rt).is_empty());
    untouched(&rt, &agent, saved.as_ref());
    fresh_press_sends(&mut rt, &agent);
}

#[test]
fn a_draft_with_a_file_names_it_and_sends_both_once_confirmed() {
    let (mut rt, agent) = chat();
    let id = agent.clone();
    rt.update(move |s, _| {
        s.composer_mut(&id)
            .unwrap()
            .files_mut()
            .staged
            .push(notes())
    });
    settle(&mut rt, 2);
    press(&mut rt, &agent, By::Assistive);
    assert_eq!(asked(&mut rt), [(NOW.to_owned(), false)]);
    assert!(sends(&rt).is_empty());
    assert_eq!(rt.state.composer(&agent).unwrap().files.staged, [notes()]);
    assert!(confirm(&mut rt));
    let operation = send_operation(SESSION, WORDS, &[notes()]);
    assert_eq!(operation.choice, format!("{WORDS}\n[notes.txt]"));
    sent_once(&rt, &agent, operation);
    assert_eq!(sends(&rt)[0].files, [notes()]);
    assert!(rt.state.composer(&agent).unwrap().files.staged.is_empty());
}

#[test]
fn sending_after_this_turn_says_so_and_queues_the_message() {
    let (mut rt, agent) = chat();
    rt.update(|s, _| running(s));
    settle(&mut rt, 3);
    tap(&mut rt, By::Assistive, "send-after-turn");
    assert_eq!(
        asked(&mut rt),
        [("Send the chat message after this turn".to_owned(), false)]
    );
    assert!(sends(&rt).is_empty());
    assert!(confirm(&mut rt));
    assert_eq!(sends(&rt).len(), 1);
    assert!(!sends(&rt)[0].steer, "the message went into the turn");
    assert_eq!(draft(&rt, &agent), "");

    // A press on Send there adds the message to the turn.
    let (mut rt, _) = chat();
    rt.update(|s, _| running(s));
    settle(&mut rt, 3);
    tap(&mut rt, By::Assistive, "send");
    assert_eq!(asked(&mut rt), [(NOW.to_owned(), false)]);
    assert!(confirm(&mut rt));
    assert!(sends(&rt)[0].steer);
}

#[test]
fn a_pointer_held_on_send_while_the_draft_changes_sends_nothing_on_release() {
    for action in ["send", "send-after-turn"] {
        for changed in [false, true] {
            let (mut rt, agent) = chat();
            rt.update(move |s, _| {
                if action == "send-after-turn" {
                    running(s);
                }
            });
            settle(&mut rt, 3);
            let [x, y, w, h] = rect_of(&rt, action).expect("the control is drawn");
            let (x, y) = (x + w / 2., y + h / 2.);
            rt.pointer_move(x, y);
            rt.pointer_down(x, y);
            rt.frame(0.);
            let id = agent.clone();
            rt.update(move |s, _| {
                if changed {
                    // Another window's edit reaches the shared draft.
                    s.set_chat_draft(
                        &id,
                        Draft {
                            text: "New words".into(),
                            quotes: Vec::new(),
                        },
                    );
                }
            });
            settle(&mut rt, 2);
            assert!(rect_of(&rt, action).is_some(), "{action}");
            rt.pointer_up(x, y);
            rt.frame(0.);
            settle(&mut rt, 2);
            assert!(asked(&mut rt).is_empty(), "{action}");
            if !changed {
                // A redraw of the same draft keeps the press.
                assert_eq!(sends(&rt).len(), 1, "{action}: the held press was lost");
                assert_eq!(sends(&rt)[0].text, WORDS);
                continue;
            }
            assert!(
                sends(&rt).is_empty(),
                "{action}: the old press sent new words"
            );
            assert!(crate::gate::take_authorized().is_empty());
            assert_eq!(draft(&rt, &agent), "New words");
            let rect = rect_of(&rt, action).expect("the control is drawn");
            click(&mut rt, rect);
            settle(&mut rt, 2);
            assert_eq!(sends(&rt).len(), 1, "{action}: a fresh press sent nothing");
            assert_eq!(sends(&rt)[0].text, "New words");
        }
    }
}

#[test]
fn a_send_held_across_a_runner_change_cannot_go_to_the_replacement() {
    use alfonso_core::wire::{SnapshotEvent, sessions};

    for action in ["send", "send-after-turn"] {
        for replacement in ["runner-a", "runner-b"] {
            let (mut rt, agent) = chat();
            let watch = |s: &mut App, runner: &str| {
                let sessions = vec![sessions::Row {
                    harness: HARNESS.into(),
                    session: SESSION.into(),
                    runner: Some(runner.into()),
                    liveness: Some("active".into()),
                    registered_at_ms: Some(12),
                    role: None,
                }];
                s.data.apply_context_sessions(
                    &agent,
                    SnapshotEvent::Notice(
                        sessions::Notice::Resync {
                            sessions: Some(sessions),
                        },
                        Vec::new(),
                    ),
                );
                assert_eq!(
                    s.data.chat_runner(&agent, &chat_key()).as_deref(),
                    Some(runner)
                );
            };
            rt.update(|s, _| {
                watch(s, "runner-a");
                if action == "send-after-turn" {
                    running(s);
                }
            });
            settle(&mut rt, 3);
            let saved = rt.state.drafts.get(&agent).cloned();
            let [x, y, w, h] = rect_of(&rt, action).unwrap();
            let (x, y) = (x + w / 2., y + h / 2.);
            rt.pointer_move(x, y);
            rt.pointer_down(x, y);
            rt.frame(0.);
            rt.update(|s, _| watch(s, replacement));
            settle(&mut rt, 3);
            rt.pointer_up(x, y);
            settle(&mut rt, 2);
            assert!(asked(&mut rt).is_empty());
            if replacement != "runner-a" {
                assert!(
                    sends(&rt).is_empty(),
                    "{action}: the replacement runner got the original press"
                );
                untouched(&rt, &agent, saved.as_ref());
                let button = rect_of(&rt, action).unwrap();
                click(&mut rt, button);
            }
            assert_eq!(sends(&rt).len(), 1);
            assert_eq!(sends(&rt)[0].runner(), Some(replacement));
            assert_eq!(sends(&rt)[0].text, WORDS);
        }
    }
}

#[test]
fn the_turn_ending_and_starting_again_cancels_a_check_to_send_after_it() {
    let (mut rt, agent) = chat();
    rt.update(|s, _| running(s));
    settle(&mut rt, 3);
    let saved = rt.state.drafts.get(&agent).cloned();
    tap(&mut rt, By::Assistive, "send-after-turn");
    let key = chat_key();
    rt.update(move |s, _| {
        arrive(s, |s| s.data.chat_works(&key, false));
        arrive(s, |s| s.data.chat_works(&key, true));
    });
    ended_before_the_answer(&mut rt);
    untouched(&rt, &agent, saved.as_ref());
}

#[test]
fn a_destination_or_wake_changed_and_put_back_in_one_drain_cancels_the_check() {
    for case in ["session", "sleep"] {
        let (mut rt, agent, saved) = waiting();
        let id = agent.clone();
        rt.update(move |s, _| {
            let row = s.data.residences.rows.get(&id).unwrap().clone();
            arrive(s, |s| {
                let changed = s.data.residences.rows.get_mut(&id).unwrap();
                if case == "session" {
                    changed.residence.as_mut().unwrap().session = Some("ses_other".into());
                } else {
                    changed.dnd_layers = vec![sleep()];
                }
            });
            arrive(s, |s| {
                s.data.residences.rows.insert(id.clone(), row);
            });
        });
        ended_before_the_answer(&mut rt);
        untouched(&rt, &agent, saved.as_ref());
        fresh_press_sends(&mut rt, &agent);
    }
}

#[test]
fn unrelated_or_identical_arrivals_leave_the_check_to_send_once() {
    let (mut rt, agent, _) = waiting();
    let id = agent.clone();
    rt.update(move |s, _| {
        let other = s
            .data
            .residences
            .rows
            .keys()
            .find(|row| **row != id)
            .cloned();
        arrive(s, |s| {
            let row = s.data.residences.rows.remove(&id).unwrap();
            s.data.residences.rows.insert(id.clone(), row);
        });
        arrive(s, |s| {
            let another = (HARNESS.into(), "ses_another_chat".into());
            s.data
                .hold_chat_page(&another, &serde_json::json!({"messages": []}));
        });
        if let Some(other) = other {
            arrive(s, |s| {
                s.data.residences.rows.get_mut(&other).unwrap().dnd_layers = vec![sleep()];
            });
        }
    });
    rt.frame(0.);
    assert!(
        !checks(&mut rt).asks[0].closed(),
        "an unrelated change ended it"
    );
    assert!(confirm(&mut rt));
    assert_eq!(admitted(&mut rt), [Press::Assistive]);
    sent_once(&rt, &agent, operation());
}

#[test]
fn a_send_that_wakes_says_so_and_starts_its_wake_only_when_it_goes() {
    let (mut rt, agent) = chat();
    let wakes = Wakes::default();
    asleep(&mut rt, &agent, &wakes);
    let saved = rt.state.drafts.get(&agent).cloned();
    press(&mut rt, &agent, By::Assistive);
    assert_eq!(
        asked(&mut rt),
        [(
            "Wake the selected Fonso and send the chat message now".to_owned(),
            false
        )]
    );
    untouched(&rt, &agent, saved.as_ref());
    assert!(wakes.borrow().is_empty(), "the check started a wake");
    // Longer than a wake waits for its answer: the wait starts when the
    // message goes, not when the check opened.
    rt.frame(4.);
    assert!(confirm(&mut rt));
    assert_eq!(wakes.borrow().len(), 1, "one wake goes with the message");
    assert_eq!(
        rt.state.chat_wakes.len(),
        1,
        "the message waits for its wake"
    );
    assert!(sends(&rt).is_empty(), "the message went before its wake");
    let woken = send_with_wake(operation(), &agent);
    assert_eq!(crate::gate::take_authorized(), std::slice::from_ref(&woken));
    assert_eq!(rt.state.chat_send_operations, [woken]);
    assert_eq!(draft(&rt, &agent), "");
}

#[test]
fn the_persons_own_press_wakes_and_sends_at_once_without_a_check() {
    let (mut rt, agent) = chat();
    let wakes = Wakes::default();
    asleep(&mut rt, &agent, &wakes);
    press(&mut rt, &agent, By::Pointer);
    assert!(asked(&mut rt).is_empty());
    assert_eq!(wakes.borrow().len(), 1);
    assert_eq!(
        crate::gate::take_authorized(),
        [send_with_wake(operation(), &agent)]
    );
}
