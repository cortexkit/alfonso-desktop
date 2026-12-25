use std::time::Duration;

use serde_json::json;
use subc_client_rs::CallError;

use super::*;
use crate::wire::Op;
use crate::wire::asks::send_outcome;

/// How a try that failed with `error` comes back.
fn outcome(error: CallError) -> Refused {
    send_outcome(Op::CoreAskClarify, Err(error)).unwrap_err()
}

/// Prefrontal's refusal `code`, of the class `class`, that asks for
/// `retry_after_ms` when it names a wait.
fn refusal(code: &str, class: &str, retry_after_ms: Option<u64>) -> CallError {
    CallError::Module(
        serde_json::from_value(json!({
            "code": code,
            "message": "no",
            "detail": { "class": class, "retryAfterMs": retry_after_ms },
        }))
        .unwrap(),
    )
}

fn busy(retry_after_ms: Option<u64>) -> Refused {
    outcome(refusal("store_busy", "transient", retry_after_ms))
}

fn lost() -> Refused {
    outcome(CallError::OutcomeUnknown("lost reply".into()))
}

/// A question whose first try came back with `refused`.
fn after(refused: &Refused) -> Unsent {
    let mut question = Unsent::sent();
    question.failed(refused);
    question
}

#[test]
fn a_question_that_was_not_taken_goes_again_as_a_room_post_does() {
    let mut question = Unsent::sent();
    assert_eq!(question.due(0.), Due::Never, "the first try is on its way");
    question.failed(&no_connection());
    assert_eq!(question.due(10.), Due::At(15.));
    assert_eq!(question.due(14.9), Due::At(15.));
    assert_eq!(question.due(15.), Due::Now);
    question.goes_by_itself();
    assert_eq!(question.due(60.), Due::Never, "two tries at once");
    // Each try's wait starts when it came back.
    question.failed(&no_connection());
    assert_eq!(question.due(61.), Due::At(66.));
    // The link came back, or the person did.
    question.go_now();
    assert_eq!(question.due(61.), Due::Now);

    for (asked, waits) in [(None, 5.), (Some(2_000), 30.), (Some(41_000), 41.)] {
        assert_eq!(
            after(&busy(asked)).due(0.),
            Due::At(waits),
            "asked for {asked:?} ms"
        );
    }
}

/// Only a try that certainly took nothing is followed by another one by
/// itself, whatever time passes and whatever comes back.
#[test]
fn a_question_that_may_have_arrived_never_goes_by_itself() {
    let mut question = after(&no_connection());
    assert!(question.certainly_not_taken());
    question.goes_by_itself();
    question.failed(&lost());
    assert_eq!(question.due(0.), Due::Never);
    assert!(!question.certainly_not_taken());
    question.go_now();
    assert_eq!(question.due(f64::MAX), Due::Never);

    // A press sends it again. A try that took nothing says nothing about the
    // one whose answer was lost.
    for refused in [no_connection(), busy(None)] {
        question.pressed();
        question.failed(&refused);
        assert_eq!(question.due(0.), Due::Never);
        question.go_now();
        assert_eq!(question.due(f64::MAX), Due::Never);
        assert_eq!(question.line(None).unwrap().words, MAY_HAVE_BEEN_SENT);
    }

    // A refusal waits for the person, too.
    let mut question = after(&outcome(refusal("ask_too_long", "permanent", None)));
    question.go_now();
    assert_eq!(question.due(f64::MAX), Due::Never);
}

/// A reply this app can't read doesn't say that the question wasn't taken.
#[test]
fn an_unreadable_answer_to_a_question_counts_as_lost() {
    let refused = send_outcome(Op::CoreAskClarify, Ok(b"not json".to_vec())).unwrap_err();
    assert_eq!(
        after(&refused).line(None).unwrap().words,
        MAY_HAVE_BEEN_SENT
    );
}

#[test]
fn the_line_says_what_happened_and_what_a_press_does() {
    let words = |refused: &Refused, computer| {
        let line = after(refused).line(computer).unwrap();
        (line.words, line.send)
    };
    assert_eq!(Unsent::sent().line(None), None, "a line before any answer");
    assert_eq!(
        words(&no_connection(), None),
        (
            "Not sent yet: Alfonso has no connection to CortexKit. It goes out as soon as it \
             can."
                .into(),
            "Try now"
        )
    );
    assert_eq!(
        words(&no_connection(), Some("Studio")).0,
        "Not sent yet: Studio can\u{2019}t be reached. It goes out as soon as it can."
    );
    for computer in [None, Some("Studio")] {
        assert_eq!(
            words(&busy(None), computer).0,
            "Not sent yet: Agent Coordination is starting or busy. It goes out as soon as it \
             can."
        );
    }
    let mut refused = Refused::new("This ask does not take photos.");
    refused.answered = true;
    assert_eq!(
        words(&refused, None),
        (
            "Not sent: This ask does not take photos.".into(),
            "Try again"
        )
    );
    assert_eq!(
        words(&lost(), None),
        (
            "No answer came back, so it may have been sent.".into(),
            "Send again"
        )
    );
    // The line stays through the next try, until that try's own answer.
    let mut question = after(&busy(None));
    let line = question.line(None);
    question.pressed();
    assert_eq!(question.line(None), line);
    assert_eq!(resend_wait(None), Duration::from_secs(5));
}
