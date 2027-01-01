use std::{cell::RefCell, rc::Rc, sync::Arc, time::Duration};

use alfonso_core::gate::Gate;
use alfonso_core::model::Source;
use alfonso_core::wire::consent::{
    AnswerDelivery, AnswerRequest, Answered, sandbox_escape as escape,
};
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

use super::{Dialog, sandbox_scenes};
use crate::screen_tests::{click, labelled, read_card, rect_of, top_of, window_of};
use crate::source::ApprovalReply;
use crate::state::App;

const RUN: &str = "option-1";
const DECLINE: &str = "option-2";
const CONFIRM: &str = "Verify it\u{2019}s you…";
const REFUSED: &str = "Verifying it’s you didn’t complete, so the command didn’t run.";
type Wire = Rc<RefCell<Vec<Arc<AnswerRequest>>>>;

fn wait(rt: &mut Runtime<App>, expected: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..30 {
        rt.frame(1. / 60.);
        if expected(rt) {
            return;
        }
    }
    panic!("the command approval did not reach the expected state");
}

fn window(lookalike: bool) -> (Runtime<App>, Wire) {
    let mut rt = window_of((900., 700.));
    let wire = Wire::default();
    let output = wire.clone();
    rt.update(move |s, _| {
        let now = crate::screen_tests::approval_time();
        s.model.now = now;
        sandbox_scenes::install(s, &sandbox_scenes::vector(now, lookalike));
        s.model.source = Source::Live;
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        *s.windows.first_mut().window_active = true;
        s.panes.ask_dialog.approval_wire = Some(Box::new(move |request| {
            output.borrow_mut().push(request.clone());
            None
        }));
    });
    wait(&mut rt, |rt| rect_of(rt, "sandbox-command").is_some());
    let _ = crate::gate::take_attempted();
    let _ = crate::gate::take_authorized();
    (rt, wire)
}

fn hit(rt: &mut Runtime<App>, key: &str) {
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("{key} not drawn"));
    click(rt, rect);
}

#[test]
fn sandbox_accessibility_answer_sends_once_and_announces_the_service_result() {
    use crate::source::screen_reader::played;
    for (control, label, accepted) in [
        (RUN, escape::Choice::RunOnce.label(), true),
        (DECLINE, escape::Choice::Decline.label(), true),
        (RUN, escape::Choice::RunOnce.label(), false),
    ] {
        let (mut rt, wire) = window(false);
        played::begin(&mut rt);
        read_card(&mut rt);
        played::activate(&mut rt, control);
        let asks = usize::from(control != DECLINE);
        assert_eq!(played::questions(&rt).len(), asks);
        if asks == 1 {
            assert!(wire.borrow().is_empty());
            played::answer(&mut rt, true);
        }
        assert_eq!(played::questions(&rt).len(), asks);
        assert!(!played::says_to_press_again(&rt));
        wait(&mut rt, |_| wire.borrow().len() == 1);
        assert_eq!(wire.borrow().len(), 1);
        let request = wire.borrow()[0].clone();
        const REFUSAL: &str = "The computer stopped accepting this request.";
        let result = if accepted {
            Answered::Taken
        } else {
            Answered::Closed(REFUSAL.into())
        };
        rt.update(move |s, _| {
            s.data.approval_replies.push(ApprovalReply {
                request,
                result: AnswerDelivery::Settled(result),
            })
        });
        let speech = if accepted {
            format!("Answered: {label}.")
        } else {
            REFUSAL.into()
        };
        wait(&mut rt, |rt| played::announced(rt, &speech));
        assert_eq!(wire.borrow().len(), 1);
        assert_eq!(rt.state.windows.first().dialog.is_none(), accepted);
    }
}

#[test]
fn sandbox_approval_reports_the_key_and_pointer_answers_after_the_dialog_closes() {
    use crate::source::screen_reader::{feedback, played};
    for (by_key, close_first) in [(true, true), (false, false)] {
        let (mut rt, wire) = window(false);
        played::begin(&mut rt);
        if by_key {
            super::approval_tests::return_keys::physical_number(&mut rt, '2');
        } else {
            hit(&mut rt, DECLINE);
        }
        wait(&mut rt, |_| wire.borrow().len() == 1);
        let request = wire.borrow()[0].clone();
        rt.update(move |s, _| {
            if close_first {
                s.close_dialog(s.windows.first_id());
            }
            s.data.approval_replies.push(ApprovalReply {
                request,
                result: AnswerDelivery::Settled(Answered::Taken),
            });
        });
        let taken = feedback::answered(escape::Choice::Decline.label());
        wait(&mut rt, |rt| played::announced(rt, &taken));
        rt.frame(1.2);
        let spoken = &rt.state.screen_reader.recorded.as_ref().unwrap().announced;
        assert_eq!(spoken.iter().filter(|words| **words == taken).count(), 1);
        assert!(
            !spoken.iter().any(|words| words == feedback::ANSWER_WAITING),
            "{spoken:?}"
        );
    }
}

#[test]
fn sandbox_approval_waits_to_refocus_and_announces_only_the_check_refusal() {
    use crate::source::screen_reader::{feedback, played};
    use rune::accesskit::Role;
    let (mut rt, wire) = window(false);
    played::begin(&mut rt);
    let described = |rt: &Runtime<App>| {
        rt.accessibility_tree()
            .nodes
            .into_iter()
            .find_map(|(_, node)| {
                (node.role() == Role::Dialog)
                    .then(|| node.description().map(str::to_owned))
                    .flatten()
            })
    };
    let original = described(&rt).expect("the open command has a description");
    run(&mut rt);
    wait(&mut rt, |_| wire.borrow().len() == 1);
    rt.window_focus(false);
    rt.frame(0.1);
    rt.window_focus(true);
    rt.frame(0.1);
    assert!(
        described(&rt).is_none(),
        "the approval must not become the accessible dialog behind the check"
    );
    assert!(!played::announced(&rt, feedback::ANSWER_WAITING));
    rt.frame(1.1);
    wait(&mut rt, |rt| {
        played::announced(rt, feedback::ANSWER_WAITING)
    });
    let request = wire.borrow()[0].clone();
    rt.update(move |s, _| {
        s.data.approval_replies.push(ApprovalReply {
            request,
            result: AnswerDelivery::CommandCheckRefused,
        });
    });
    wait(&mut rt, |rt| played::announced(rt, REFUSED));
    assert_eq!(described(&rt).as_deref(), Some(original.as_str()));
    assert!(top_of(&rt, REFUSED).is_some());
    rt.frame(0.2);
    let spoken = &rt.state.screen_reader.recorded.as_ref().unwrap().announced;
    assert_eq!(
        spoken
            .iter()
            .filter(|words| words.as_str() == REFUSED)
            .count(),
        1
    );
    let tree = rt.accessibility_tree();
    assert!(
        tree.nodes
            .iter()
            .any(|(id, node)| *id == tree.focus && node.role() == Role::Dialog)
    );
}

#[test]
fn sandbox_accessibility_check_does_not_send_a_changed_card() {
    use crate::source::screen_reader::played;
    let (mut rt, wire) = window(false);
    played::begin(&mut rt);
    read_card(&mut rt);
    played::activate(&mut rt, RUN);
    assert_eq!(played::questions(&rt).len(), 1);
    rt.update(|s, _| {
        let id = s.data.approvals.cards.keys().next().unwrap().clone();
        s.data
            .approvals
            .cards
            .get_mut(&id)
            .unwrap()
            .title
            .push_str(" (changed)");
    });
    wait(&mut rt, |rt| {
        played::announced(rt, "This request changed. Read it again.")
    });
    assert!(wire.borrow().is_empty());
    assert!(crate::gate::take_authorized().is_empty());
}

/// Reads the card to its end, which an answer that runs the command waits
/// for, and presses Run once.
fn run(rt: &mut Runtime<App>) {
    read_card(rt);
    hit(rt, RUN);
}

fn key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

#[test]
fn silence_line_on_a_sandbox_card_replaces_its_fixed_default() {
    const WORDS: &str = "The command waits for an explicit answer and does not run on its own.";
    let mut rt = window_of((900., 700.));
    rt.update(|s, _| {
        let mut record = sandbox_scenes::vector(s.model.now, false);
        record["noAnswer"] = json!(WORDS);
        sandbox_scenes::install(s, &record);
    });
    wait(&mut rt, |rt| rect_of(rt, "sandbox-command").is_some());
    assert!(
        top_of(&rt, WORDS).is_some(),
        "the sandbox footer must show the served silence line"
    );
    assert!(top_of(&rt, "If you don’t answer: Don’t run").is_none());
}

/// The note of a command that wasn't read whole stands right under it, in the
/// words it came with, before the Fonso's own.
#[test]
fn the_note_on_a_partly_read_command_stands_under_the_command() {
    let mut rt = window_of((900., 900.));
    let mut note = String::new();
    let mut reason = String::new();
    rt.update(|s, _| {
        let record = sandbox_scenes::partly_read(s.model.now);
        note = record["commandNote"].as_str().unwrap().to_owned();
        reason = record["sandboxEscape"]["reason"]
            .as_str()
            .unwrap()
            .to_owned();
        sandbox_scenes::install(s, &record);
    });
    wait(&mut rt, |rt| rect_of(rt, "sandbox-command").is_some());
    let command = rect_of(&rt, "sandbox-command").unwrap();
    let shown = top_of(&rt, &note).expect("the note is shown as it came");
    assert!(shown >= command[1] + command[3], "under the command");
    assert!(shown < top_of(&rt, &reason).unwrap(), "before the reason");
}

/// A card whose Fonso gave no reason has no heading over nothing.
#[test]
fn a_command_without_a_reason_shows_no_heading_for_the_fonsos_words() {
    const HEADING: &str = "Fonso\u{2019}s words";
    for (reason, headed) in [("The file lies outside the project", true), ("", false)] {
        let mut rt = window_of((900., 700.));
        rt.update(|s, _| {
            let mut record = sandbox_scenes::vector(s.model.now, false);
            record["sandboxEscape"]["reason"] = json!(reason);
            sandbox_scenes::install(s, &record);
        });
        wait(&mut rt, |rt| rect_of(rt, "sandbox-command").is_some());
        let drawn = rt.elements();
        let has = |words: &str| {
            let words = words.to_uppercase();
            drawn
                .iter()
                .filter_map(|el| el.text.as_deref())
                .any(|text| text.to_uppercase() == words)
        };
        assert_eq!(has(HEADING), headed, "{reason:?}");
        assert!(has("Your answer"), "the headings are drawn in this form");
    }
}

#[test]
fn quick_session_command_has_two_choices_even_in_a_window_that_supports_always() {
    let mut rt = window_of((980., 640.));
    let wire = Wire::default();
    let output = wire.clone();
    rt.update(move |s, _| {
        let now = crate::screen_tests::approval_time();
        s.model.now = now;
        let mut sample: Value = serde_json::from_slice(include_bytes!(
            "../../../fixtures/session-cards-v1/sandbox-desktop-get-reply.json"
        ))
        .unwrap();
        // Move only the sample clock, keeping its ten-minute lifetime.
        sample["result"]["createdAtMs"] = json!(now);
        sample["result"]["expiresAtMs"] = json!(now + 600_000);
        sandbox_scenes::install(s, &sample["result"]);
        s.model.source = Source::Live;
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.panes.ask_dialog.approval_wire = Some(Box::new(move |request| {
            output.borrow_mut().push(request.clone());
            None
        }));
    });
    wait(&mut rt, |rt| {
        rect_of(rt, RUN).is_some() && rect_of(rt, DECLINE).is_some()
    });
    assert!(rect_of(&rt, "option-3").is_none());
    assert!(rect_of(&rt, "sandbox-worktrees").is_none());
    let _ = crate::gate::take_attempted();
    let _ = crate::gate::take_authorized();
    key(&mut rt, Key::Text("3".into()));
    assert!(wire.borrow().is_empty());
    run(&mut rt);
    assert_eq!(wire.borrow().len(), 1);
    assert_answer(&wire.borrow()[0], "run_once", "Run once");
}

#[test]
fn sandbox_escape_one_press_sends_run_once_with_the_long_deadline() {
    let (mut rt, wire) = window(false);
    run(&mut rt);
    let requests = wire.borrow();
    assert_eq!(requests.len(), 1, "one Run once press must send one answer");
    let request = &requests[0];
    assert_answer(request, "run_once", "Run once");
    assert!(request.timeout() >= Duration::from_secs(300));
}

fn assert_answer(request: &AnswerRequest, choice: &str, label: &str) {
    assert_answer_body(request, choice);
    assert_gate_operation(&super::approval::operation(request.id(), label));
}

fn assert_answer_body(request: &AnswerRequest, choice: &str) {
    let body: Value = serde_json::from_slice(request.body()).unwrap();
    assert_eq!(
        body,
        json!({
            "method": "consent.answer",
            "params": {
                "choiceId": choice,
                "clientFeatures": ["option-group", "sandbox-escape-approval"],
                "elicitationId": request.id(),
            },
        })
    );
}

fn assert_gate_operation(operation: &alfonso_core::gate::Operation) {
    assert_eq!(
        crate::gate::take_attempted(),
        std::slice::from_ref(operation)
    );
    assert_eq!(
        crate::gate::take_authorized(),
        std::slice::from_ref(operation)
    );
}

#[test]
fn sandbox_escape_decline_sends_at_once_with_the_normal_deadline() {
    let (mut rt, wire) = window(false);
    hit(&mut rt, DECLINE);
    let requests = wire.borrow();
    assert_eq!(requests.len(), 1);
    assert_answer(&requests[0], "decline", "Don't run");
    assert_eq!(requests[0].timeout(), Duration::from_secs(20));
    assert!(top_of(&rt, CONFIRM).is_none());
}

#[test]
fn sandbox_escape_waits_for_the_computer_and_blocks_both_answers_even_after_reopening() {
    let (mut rt, wire) = window(false);
    run(&mut rt);
    assert_waiting(&mut rt);
    key(&mut rt, Key::Escape);
    wait(&mut rt, |rt| rt.state.windows.first().dialog.is_none());
    let id = wire.borrow()[0].id().to_string();
    rt.update(move |s, _| {
        assert!(super::open(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &id
        ))
    });
    assert_waiting(&mut rt);

    for (button, digit) in [(RUN, "1"), (DECLINE, "2")] {
        hit(&mut rt, button);
        key(&mut rt, Key::Text(digit.into()));
    }
    assert_eq!(wire.borrow().len(), 1);
    assert_eq!(crate::gate::take_attempted().len(), 1);
}

/// How far down `words` are drawn for somebody to see. The card keeps the room
/// of the line about the check with that line's own, hidden words.
pub(super) fn seen(rt: &Runtime<App>, words: &str) -> Option<f32> {
    rt.elements()
        .into_iter()
        .find(|element| {
            element.text.as_deref() == Some(words) && !element.exiting && element.opacity > 0.
        })
        .map(|element| element.rect[1])
}

#[test]
fn the_answers_keep_their_places_while_the_computer_checks_and_after_it_says_no() {
    let (mut rt, wire) = window(false);
    let line = super::approval::sandbox::computer_check();
    let places =
        |rt: &Runtime<App>| [RUN, DECLINE, "approval-no-answer"].map(|key| rect_of(rt, key));
    read_card(&mut rt);
    rt.frame(1.);
    let before = places(&rt);
    assert!(before.iter().all(Option::is_some));
    assert_eq!(seen(&rt, line), None, "nothing is checked yet");

    hit(&mut rt, RUN);
    assert_waiting(&mut rt);
    assert_eq!(places(&rt), before, "the answers moved as the check began");

    deliver(&mut rt, &wire, AnswerDelivery::CommandCheckRefused);
    wait(&mut rt, |rt| seen(rt, REFUSED).is_some());
    assert_eq!(seen(&rt, line), None, "the check is over");
    assert_eq!(places(&rt), before, "the answers moved as the check ended");
}

fn assert_waiting(rt: &mut Runtime<App>) {
    let line = super::approval::sandbox::computer_check();
    wait(rt, |rt| {
        top_of(rt, CONFIRM).is_some() && seen(rt, line).is_some()
    });
    assert!(seen(rt, line).unwrap() > top_of(rt, "Don't run").unwrap());
    assert!(labelled(rt, "Verify it\u{2019}s you…, 1").is_none());
    assert!(labelled(rt, "Don't run, 2").is_none());
}

#[test]
fn sandbox_escape_lookalike_offers_only_decline() {
    let (mut rt, wire) = window(true);
    assert!(rect_of(&rt, RUN).is_none());
    assert!(rect_of(&rt, DECLINE).is_some());
    assert!(top_of(&rt, escape::CANNOT_SHOW).is_some());
    assert!(top_of(&rt, "Underlined characters can look like other characters.").is_some());
    key(&mut rt, Key::Text("1".into()));
    assert!(wire.borrow().is_empty());
    hit(&mut rt, DECLINE);
    assert_eq!(
        wire.borrow()
            .iter()
            .map(|request| request.choice())
            .collect::<Vec<_>>(),
        ["decline"]
    );
}

#[test]
fn sandbox_escape_a_failed_computer_check_leaves_both_answers_available() {
    let (mut rt, wire) = window(false);
    run(&mut rt);
    deliver(&mut rt, &wire, AnswerDelivery::CommandCheckRefused);
    wait(&mut rt, |rt| top_of(rt, REFUSED).is_some());
    assert!(matches!(
        &*rt.state.windows.first().dialog,
        Some(Dialog::Ask(_))
    ));
    assert!(top_of(&rt, REFUSED).unwrap() > top_of(&rt, "Don't run").unwrap());
    assert!(labelled(&rt, &spoken("Run once", 1)).is_some());
    assert!(labelled(&rt, "Don't run, 2").is_some());
    assert_eq!(
        wire.borrow().len(),
        1,
        "a refusal must not retry the answer"
    );
    key(&mut rt, Key::Text("1".into()));
    assert_eq!(wire.borrow().len(), 2, "a new press can retry the answer");
}

#[test]
fn sandbox_escape_a_peer_build_refusal_leaves_only_decline() {
    use crate::source::screen_reader::played;

    for (by_key, by_reader) in [(false, false), (true, false), (false, true)] {
        let (mut rt, wire) = window(false);
        played::begin(&mut rt);
        run(&mut rt);
        assert_answer(&wire.borrow()[0], "run_once", "Run once");
        deliver(&mut rt, &wire, AnswerDelivery::CommandNotHere);
        wait(&mut rt, |rt| top_of(rt, escape::NOT_HERE).is_some());
        assert!(rect_of(&rt, "sandbox-command").is_some());
        assert!(rect_of(&rt, RUN).is_none());
        assert!(rect_of(&rt, DECLINE).is_some());
        let label = escape::Choice::Decline.label();
        assert!(labelled(&rt, &format!("{label}, 2")).is_some());
        super::approval_tests::return_keys::physical_number(&mut rt, '1');
        assert_eq!(wire.borrow().len(), 1, "no answer without a Decline press");
        assert!(crate::gate::take_attempted().is_empty());

        if by_reader {
            played::activate(&mut rt, DECLINE);
            assert!(played::questions(&rt).is_empty());
        } else if by_key {
            super::approval_tests::return_keys::physical_number(&mut rt, '2');
        } else {
            hit(&mut rt, DECLINE);
        }
        wait(&mut rt, |_| wire.borrow().len() == 2);
        let request = wire.borrow()[1].clone();
        if by_reader {
            let card = &rt.state.data.approvals.cards[request.id()];
            let decline = card.decline_once("decline", card.id.clone(), 0).unwrap();
            assert_answer_body(&request, "decline");
            assert_gate_operation(decline.operation());
        } else {
            assert_answer(&request, "decline", label);
        }
        rt.update(move |s, _| {
            s.data.approval_replies.push(ApprovalReply {
                request,
                result: AnswerDelivery::Settled(Answered::Taken),
            });
        });
        wait(&mut rt, |rt| rt.state.windows.first().dialog.is_none());
        assert_eq!(wire.borrow().len(), 2);
    }
}

fn deliver(rt: &mut Runtime<App>, wire: &Wire, result: AnswerDelivery) {
    let request = wire.borrow()[0].clone();
    rt.update(move |s, _| {
        s.data
            .approval_replies
            .push(ApprovalReply { request, result })
    });
}

/// An answer's spoken label on this computer's command card: its words,
/// then the check its press runs, then its key.
pub(super) fn spoken(label: &str, key: usize) -> String {
    use alfonso_core::panes::computer_check::{badge, badge_spoken};
    format!("{label}, {}, {key}", badge_spoken(badge()))
}
