use super::*;
use crate::wire::head_model::Selection;

fn waiting() -> Outbox {
    let mut pending = outbox(SendState::Taken);
    pending.sent[0].steer = true;
    pending.sent[0].into_turn = true;
    let row = person(
        "c-1",
        1,
        "refused",
        json!({"reason":"error","runnerCode":"account_limit_exhausted","endedAtMs":T0,"retryAfterMs":900_000}),
    );
    settle(&mut pending, &whole(vec![row]));
    pending
}

#[test]
fn a_replacement_keeps_its_identity_through_a_crash_and_is_never_promoted() {
    let mut pending = waiting();
    let first = pending.get("c-1").unwrap();
    let target = Selection::plain("provider-b", "model-b");
    let new = pending.replace_quota(&first, &target, T0 + 1).unwrap();
    assert_ne!(new, "c-1");
    assert!(pending.replace_quota(&first, &target, T0 + 2).is_none());
    let mut after = reopened(&pending);
    assert_eq!(after.sent[0].replacing(), Some("c-1"));
    assert!(!after.sent[0].steer && !after.sent[0].into_turn);
    assert!(matches!(state(&after), SendState::Unknown(_)));
    let absent = whole(vec![]);
    let asked = asks(&after, &absent);
    assert_eq!(asked, std::slice::from_ref(&new));
    after.asked(&asked);
    after.never_seen(&asked);
    assert!(go(&mut after).is_empty());
    assert_eq!(after.retry(&new), Some(new.clone()));
    assert_eq!(after.sent[0].replacement, pending.sent[0].replacement);
    after.ready(&new);
    assert_eq!(go(&mut after), std::slice::from_ref(&new));
    after.set_state(&new, SendState::Taken);
    assert!(after.begin_promote(&new).is_none());
    assert_eq!(after.sent[0].replacing(), Some("c-1"));
    let latest = whole(vec![person(&new, 2, "unknown", json!({}))]);
    settle(&mut after, &latest);
    assert_eq!(state(&after), SendState::Unconfirmed);
    assert!(after.sent[0].replacing().is_none());
    assert!(after.retry(&new).is_none());
}

#[test]
fn only_the_reviewed_message_can_be_replaced_and_only_in_its_original_chat() {
    let mut pending = waiting();
    let first = pending.get("c-1").unwrap();
    let target = Selection::plain("provider-b", "model-b");
    pending.sent[0].text.push('!');
    assert!(pending.replace_quota(&first, &target, T0).is_none());
    pending.sent[0] = first.clone();
    let id = pending.replace_quota(&first, &target, T0).unwrap();
    pending.unreached(&id, "offline".into());
    let other = (HARNESS.into(), "another-session".into());
    let list = whole(vec![person(&id, 1, "refused", json!({}))]);
    let home = Home {
        agent: "a",
        chat: &other,
        runner: None,
        computer: None,
        binding: None,
    };
    assert!(!pending.follow(&home, &list));
    assert!(pending.retry_at(&id, None, None, &other, None).is_none());
    assert!(
        pending
            .retry_at(
                &id,
                Some("paired"),
                Some(2),
                &(HARNESS.into(), SESSION.into()),
                None
            )
            .is_none()
    );
}
