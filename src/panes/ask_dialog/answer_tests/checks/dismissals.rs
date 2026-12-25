//! Dismiss goes as the checked dismissal, naming the revision of the
//! question the person saw when they pressed. Each reply here is the one
//! Agent Coordination recorded, read the way a live reply is read.

use alfonso_core::wire::Op;
use subc_client_rs::CallError;

use super::versions::revise;
use super::*;

/// The recorded reply in `name` of the checked Dismiss samples.
fn recorded(name: &str) -> Result<Option<Vec<ThreadEntry>>, Refused> {
    recorded_as(Op::CoreAskDismissChecked, name)
}

/// The same reply, read as the reply to `op`.
fn recorded_as(op: Op, name: &str) -> Result<Option<Vec<ThreadEntry>>, Refused> {
    let path = format!(
        "{}/fixtures/ask-dismiss-checked-v1/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    let exchange: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let reply = serde_json::to_vec(&exchange["reply"]).unwrap();
    asks::send_outcome(op, Ok(reply))
}

/// What a computer whose Agent Coordination predates the checked Dismiss
/// answers it.
fn older() -> Result<Option<Vec<ThreadEntry>>, Refused> {
    let error = serde_json::from_value(serde_json::json!({
        "code": "unknown_method",
        "message": "unknown method 'ask.resolve_user_ask_checked'",
    }))
    .unwrap();
    asks::send_outcome(Op::CoreAskDismissChecked, Err(CallError::Module(error)))
}

const THIS_COMPUTER_NEEDS: &str = "This computer needs an update before it can dismiss this \
                                   question safely. The question stays open.";

/// Dismiss's two presses from the person's own keyboard.
fn dismiss_twice(rt: &mut Runtime<App>) {
    physical(rt, Key::Text("d".into()));
    physical(rt, Key::Text("d".into()));
}

/// The one request sent, which must be the checked Dismiss of `id` at
/// `revision`.
fn assert_dismissed_at(wire: &Shared, id: &str, revision: u64) {
    let requests = sent(wire);
    assert_eq!(requests.len(), 1, "{requests:?}");
    assert_eq!(ops(wire), [Op::CoreAskDismissChecked]);
    let at = requests[0]["at"].as_i64().expect("a time");
    assert_eq!(requests[0], asks::checked_dismiss_params(id, revision, at));
}

#[test]
fn dismiss_on_a_question_never_edited_names_revision_one() {
    let (mut rt, wire) = live(
        AskScene::Plain,
        vec![recorded("dismiss-never-edited-at-1.json")],
    );
    let id = opened(&rt).unwrap();
    dismiss_twice(&mut rt);
    assert_dismissed_at(&wire, &id, 1);
    assert!(opened(&rt).is_none(), "the dialog stayed open");
    assert!(!listed(&rt, &id));
}

#[test]
fn dismiss_after_a_revision_names_revision_two() {
    let (mut rt, wire) = live(AskScene::Plain, vec![recorded("dismiss-revised-at-2.json")]);
    let id = opened(&rt).unwrap();
    revise(&mut rt, &id, 2);
    dismiss_twice(&mut rt);
    assert_dismissed_at(&wire, &id, 2);
    assert!(opened(&rt).is_none(), "the dialog stayed open");
}

/// A Dismiss of a question the agent changed since is refused as revised:
/// the dialog stays open on the current question, nothing goes again by
/// itself, and only a fresh press dismisses it, at the new revision.
#[test]
fn a_stale_dismiss_keeps_the_question_until_a_fresh_press_on_the_new_revision() {
    let stale = recorded("dismiss-stale-refused.json");
    let reason = stale.clone().unwrap_err().reason;
    assert_eq!(reason, asks::REVISED);
    let (mut rt, wire) = live(
        AskScene::Plain,
        vec![stale, recorded("dismiss-revised-at-2.json")],
    );
    let id = opened(&rt).unwrap();
    dismiss_twice(&mut rt);
    assert_dismissed_at(&wire, &id, 1);
    assert_eq!(opened(&rt).as_deref(), Some(id.as_str()));
    assert!(top_of(&rt, &reason).is_some(), "the refusal doesn't show");
    // The watch brings the question as the agent now asks it.
    revise(&mut rt, &id, 2);
    pass(&mut rt, 3.);
    assert_eq!(sent(&wire).len(), 1, "a refused Dismiss went again");
    assert!(top_of(&rt, "Use the plan in revision 2?").is_some());
    assert!(listed(&rt, &id));
    dismiss_twice(&mut rt);
    let requests = sent(&wire);
    assert_eq!(requests.len(), 2);
    assert_eq!(ops(&wire), [Op::CoreAskDismissChecked; 2]);
    assert_eq!(requests[1]["expectedRevision"], 2);
    assert!(opened(&rt).is_none());
}

/// This computer's Agent Coordination predates the checked Dismiss: one
/// request goes, the unchecked one is never sent in its place, and the
/// dialog stays open saying why.
#[test]
fn this_computer_too_old_to_check_a_dismiss_keeps_the_question_and_says_so() {
    let (mut rt, wire) = live(AskScene::Plain, vec![older()]);
    let id = opened(&rt).unwrap();
    dismiss_twice(&mut rt);
    assert_dismissed_at(&wire, &id, 1);
    assert!(
        top_of(&rt, THIS_COMPUTER_NEEDS).is_some(),
        "no reason shows"
    );
    pass(&mut rt, 3.);
    assert_dismissed_at(&wire, &id, 1);
    assert_eq!(opened(&rt).as_deref(), Some(id.as_str()));
    assert!(listed(&rt, &id));
}

/// An answer refused because the question was updated says so once, in the
/// sentence a Dismiss says too.
#[test]
fn a_stale_answer_says_that_the_question_was_updated() {
    let stale = recorded_as(Op::CoreAskAnswer, "dismiss-stale-refused.json");
    let reason = stale.clone().unwrap_err().reason;
    assert_eq!(reason, asks::REVISED);
    let (mut rt, wire) = live(AskScene::Plain, vec![stale]);
    physical(&mut rt, Key::Text("1".into()));
    physical(&mut rt, Key::Text("1".into()));
    assert_eq!(sent(&wire).len(), 1);
    assert_eq!(ops(&wire), [Op::CoreAskAnswer]);
    assert!(
        top_of(&rt, &reason).is_some(),
        "the answer's refusal doesn't show"
    );
}
