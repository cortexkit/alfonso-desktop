//! The version that matters at the service is the listed revision, not
//! the local number used to retire a held click.

use super::*;

pub(super) fn revise(rt: &mut Runtime<App>, id: &str, revision: u64) {
    rt.update(|s, _| {
        change_row(s, id, |row| row.revision = revision);
        change_ask(s, id, |ask| {
            ask.q = format!("Use the plan in revision {revision}?")
        });
    });
    settle(rt, 3);
}

fn check_send(act: Act) {
    for how in [Pointer, PhysicalKey, Reader] {
        let (mut rt, wire, pressing) = ready(act);
        revise(&mut rt, &pressing.id, 17);
        if how == Reader {
            open_check(&mut rt, act);
            assert!(sent(&wire).is_empty());
            assert!(answer_check(&mut rt, 0, confirmed()));
            until(&mut rt, "the checked send", |_| !sent(&wire).is_empty());
        } else {
            press_act(&mut rt, act, how);
        }
        let requests = sent(&wire);
        assert_eq!(requests.len(), 1, "{act:?} by {how:?}");
        assert_eq!(requests[0]["requestID"], pressing.id);
        assert_eq!(requests[0]["expectedRevision"], 17, "{act:?} by {how:?}");
    }
}

#[test]
fn an_option_names_the_revision_shown() {
    check_send(Choice);
}

#[test]
fn a_written_answer_names_the_revision_shown() {
    check_send(OwnWords);
}

#[test]
fn an_unanswered_send_keeps_its_original_revision_on_retry() {
    let (mut rt, wire, pressing) = ready(AnswerAgain);
    let original = sent(&wire)[0].clone();
    revise(&mut rt, &pressing.id, 42);
    press_act(&mut rt, AnswerAgain, Pointer);
    assert_eq!(sent(&wire), [original.clone(), original.clone()]);
    assert_eq!(original["expectedRevision"], 1);
}

fn conflict_then_fresh_press(act: Act) {
    let revised = Refused {
        revised: true,
        answered: true,
        ..Refused::new("This question changed while you were answering.")
    };
    let (mut rt, wire) = live(act.scene(), vec![Err(revised), Ok(None)]);
    let id = opened(&rt).unwrap();
    write(&mut rt, ANSWER, WORDS);
    revise(&mut rt, &id, 6);
    press_act(&mut rt, act, Pointer);
    assert_eq!(sent(&wire).len(), 1);
    assert!(top_of(&rt, "This question changed while you were answering.").is_some());
    revise(&mut rt, &id, 7);
    pass(&mut rt, 3.);
    assert_eq!(sent(&wire).len(), 1);
    assert_eq!(opened(&rt).as_deref(), Some(id.as_str()));
    assert_eq!(rt.state.panes.ask_dialog.written(&id, ANSWER), WORDS);
    assert!(top_of(&rt, "Use the plan in revision 7?").is_some());
    press_act(&mut rt, act, Pointer);
    let requests = sent(&wire);
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0]["expectedRevision"], 6);
    assert_eq!(requests[1]["expectedRevision"], 7);
    assert!(opened(&rt).is_none());
}

#[test]
fn a_conflict_keeps_the_draft_until_a_fresh_press_on_the_new_question() {
    conflict_then_fresh_press(OwnWords);
}
