use alfonso_core::panes::details_dialog::mail::{self as rules, Answer};
use rune::Runtime;

use super::*;
use crate::dialog::details::tests::{default_reply, press, show, text, turn_to, window};
use crate::dialog::persona_config::{
    ability_key, one_list_scenes::mail_limit as scene, plugin_key,
};
use crate::screen_tests::settle;
use crate::source::mail::Call;

fn wait(rt: &mut Runtime<App>, ready: impl Fn(&Runtime<App>) -> bool) {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while !ready(rt) {
        assert!(
            std::time::Instant::now() < end,
            "mail review did not reach the expected state"
        );
        settle(rt, 1);
    }
}

fn take(rt: &mut Runtime<App>) -> Vec<Call> {
    let mut calls = Vec::new();
    rt.update(|s, _| calls = s.data.mail.take_requests());
    calls
}

fn prepare(rt: &mut Runtime<App>, agent: &str) -> Call {
    let mut calls = take(rt)
        .into_iter()
        .filter(|call| matches!(call.request, Request::Prepare(_)));
    let call = calls
        .next()
        .expect("one shared prepare for the pressed switch");
    assert_eq!(call.request, Request::Prepare(request(agent)));
    assert!(calls.next().is_none());
    call
}

fn answer(rt: &mut Runtime<App>, call: &Call, answer: Answer) {
    rt.update(|s, tx| mail::reply(s, call.ticket, answer, tx));
}

fn setup() -> (Runtime<App>, String) {
    let (mut rt, agent, calls) = window();
    rt.update(|s, _| {
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            if op == alfonso_core::wire::Op::AbilityAccessChoices {
                return Ok(br#"{"outcome":"unknown_operation"}"#.to_vec());
            }
            default_reply(&calls, op, params)
        }));
    });
    show(&mut rt, &agent);
    turn_to(&mut rt, Part::Abilities);
    rt.update(|s, _| scene::hold(s, &agent, false));
    wait(&mut rt, |rt| text(rt, "Only assigned mail."));
    (rt, agent)
}

#[test]
fn persona_config_mail_both_switches_open_one_review_and_assigned_opens_mail() {
    let (mut rt, agent) = setup();
    for key in [plugin_key(GMAIL, "check"), ability_key(APPLE_MAIL, "check")] {
        press(&mut rt, &key);
        wait(&mut rt, |rt| {
            question(&rt.state, crate::state::FIRST).is_some()
        });
        let call = prepare(&mut rt, &agent);
        answer(
            &mut rt,
            &call,
            Answer::Prepared(Box::new(Err(Refusal::AssignmentsPresent(vec![
                "billing@example.com".into(),
            ])))),
        );
        wait(&mut rt, |rt| text(rt, "Unassign it first."));
        assert!(crate::gate::take_authorized().is_empty());
        if key == plugin_key(GMAIL, "check") {
            press(&mut rt, "mail-limit-cancel");
        } else {
            press(&mut rt, FINAL);
        }
        wait(&mut rt, |rt| {
            question(&rt.state, crate::state::FIRST).is_none()
        });
    }
    wait(&mut rt, |rt| text(rt, rules::ASSIGN_ADDRESS));
    assert!(
        !take(&mut rt)
            .iter()
            .any(|call| matches!(call.request, Request::Commit(_)))
    );
}

#[test]
fn persona_config_mail_lost_answer_is_read_and_stale_review_opens_again() {
    let (mut rt, agent) = setup();
    press(&mut rt, &plugin_key(GMAIL, "check"));
    wait(&mut rt, |rt| {
        question(&rt.state, crate::state::FIRST).is_some()
    });
    let call = prepare(&mut rt, &agent);
    let unknown = include_bytes!("../../../../fixtures/apple-mail-access-lift/unknown.json");
    answer(
        &mut rt,
        &call,
        Answer::Prepared(Box::new(Ok(scene::prepared(&agent, unknown)))),
    );
    wait(&mut rt, |rt| text(rt, "It can’t be checked right now."));
    press(&mut rt, FINAL);
    wait(&mut rt, |rt| text(rt, "Waiting for confirmation…"));
    let mut commits = take(&mut rt)
        .into_iter()
        .filter(|call| matches!(call.request, Request::Commit(_)));
    let commit = commits.next().expect("the press sent its reviewed change");
    assert!(commits.next().is_none());
    let Request::Commit(sent) = &commit.request else {
        unreachable!()
    };
    assert_eq!(sent.review.id, "sample-review");
    assert_eq!(sent.review.digest, "sample-digest");
    let gated = crate::gate::take_authorized();
    assert_eq!(gated.len(), 1);
    assert_eq!(gated[0].kind, "desktop.mail_review");
    assert!(gated[0].choice.starts_with("lift\n"));
    answer(&mut rt, &commit, Answer::Commit(Outcome::Unknown));
    wait(&mut rt, |rt| text(rt, rules::UNCERTAIN));
    settle(&mut rt, 1);
    let calls = take(&mut rt);
    assert!(
        !calls
            .iter()
            .any(|call| matches!(call.request, Request::Commit(_)))
    );
    assert!(calls.iter().any(|call| matches!(&call.request, Request::Result { request_id } if request_id == &sent.request_id)));
    rt.update(|s, _| crate::test_support::gate_later(s, 120.05));
    crate::screen_tests::let_pass(&mut rt, 120.05);
    wait(&mut rt, |rt| text(rt, rules::RESULT_UNKNOWN));
    assert!(!text(&rt, rules::UNCERTAIN));
    // The list may still show what the lost answer would have said.
    let calls = take(&mut rt);
    assert!(matches!(
        calls.as_slice(),
        [call] if matches!(call.request, Request::Overview { .. })
    ));
    press(&mut rt, "mail-limit-check-result");
    let calls = take(&mut rt);
    let [result] = calls.as_slice() else {
        panic!("expected one lookup")
    };
    assert!(
        matches!(&result.request, Request::Result { request_id } if request_id == &sent.request_id)
    );
    answer(
        &mut rt,
        result,
        Answer::Result(Outcome::NotDone(Some(Refusal::Changed))),
    );
    wait(&mut rt, |rt| {
        question(&rt.state, crate::state::FIRST)
            .is_some_and(|question| matches!(question.step, Step::Reading { .. }))
    });
    let fresh = prepare(&mut rt, &agent);
    assert_ne!(fresh.ticket, call.ticket);
    assert!(crate::gate::take_authorized().is_empty());
    answer(
        &mut rt,
        &fresh,
        Answer::Prepared(Box::new(Err(Refusal::NotRestricted))),
    );
    wait(&mut rt, |rt| {
        question(&rt.state, crate::state::FIRST).is_none()
    });
    assert!(
        !take(&mut rt)
            .iter()
            .any(|call| matches!(call.request, Request::Commit(_)))
    );
}
