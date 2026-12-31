use super::*;
use crate::clock::Zone;
use crate::wire::consent::served_time::Clock;

fn send(rules: &mut Rules) -> (Value, Card, AnswerRequest) {
    let (served, registration) = sample();
    let card = read(&served);
    let on = current(&card, &registration);
    let job = press(rules, &on);
    let request = rules.signed(&on, job.run(&recorded())).unwrap();
    (served, card, request)
}

fn newer(mut served: Value) -> Value {
    served["elicitationId"] = "another-request".into();
    served["createdAtMs"] = (NOW + 45_000).into();
    served["configPlan"]["plan_digest"] = format!("sha256:{}", "cd".repeat(32)).into();
    served["configPlan"]["base_revision"] = "104".into();
    served
}

fn hint(
    rules: &Rules,
    card: &Card,
    computer: Option<&str>,
    now: i64,
    here: bool,
) -> Option<String> {
    Accepted::line(
        rules.accepted(),
        card,
        computer,
        Clock::default(),
        now,
        Zone::Utc,
        here,
    )
}

#[test]
fn a_new_digest_and_old_value_do_not_make_it_a_different_change() {
    let mut rules = Rules::default();
    let (served, card, request) = send(&mut rules);
    let mut next = newer(served);
    next["configPlan"]["changes"][0]["old"] = "a different old value".into();
    let next = read(&next);
    assert!(hint(&rules, &next, None, next.created_at, true).is_none());
    rules.answered(&request, NOW, true);
    assert!(hint(&rules, &card, None, NOW, true).is_none());
    let mut older = next.clone();
    older.created_at = NOW - 1;
    assert!(hint(&rules, &older, None, NOW, true).is_none());
    assert_eq!(
        hint(&rules, &next, None, next.created_at, true).as_deref(),
        Some(
            "You approved this at 06:00, but it couldn’t be applied. Approve it again, or decline it."
        )
    );
    assert_eq!(
        hint(&rules, &next, None, next.created_at, false).as_deref(),
        Some("You approved this at 06:00, but it couldn’t be applied.")
    );
    let mut next_round = card.clone();
    next_round.round += 1;
    assert!(hint(&rules, &next_round, None, NOW + 1, true).is_some());
    assert!(
        hint(
            &rules,
            &next,
            Some("another-computer"),
            next.created_at,
            true
        )
        .is_none()
    );
    assert!(hint(&rules, &next, None, NOW + 600_000, true).is_none());
}

#[test]
fn a_different_new_value_does_not_get_the_hint_even_under_the_same_digest() {
    let mut rules = Rules::default();
    let (served, _, request) = send(&mut rules);
    rules.answered(&request, NOW, true);
    let mut next = newer(served.clone());
    next["configPlan"]["plan_digest"] = served["configPlan"]["plan_digest"].clone();
    next["configPlan"]["changes"][0]["new"] = "a different new value".into();
    let next = read(&next);
    assert!(hint(&rules, &next, None, next.created_at, true).is_none());
}

#[test]
fn an_extra_change_is_different_but_a_different_order_is_not() {
    let mut rules = Rules::default();
    let (served, card, request) = send(&mut rules);
    rules.answered(&request, NOW, true);
    let mut next = newer(served);
    let changes = next["configPlan"]["changes"].as_array_mut().unwrap();
    let mut extra = changes[0].clone();
    extra["path"] = "/some/other/field".into();
    changes.push(extra);
    let second = read(&next);
    assert!(hint(&rules, &second, None, second.created_at, true).is_none());

    let original = Round {
        computer: None,
        card: card.id,
        round: card.round,
        created_at: card.created_at,
    };
    rules.remember(original, Proposed::filed(&second, true).unwrap(), NOW);
    next["configPlan"]["changes"]
        .as_array_mut()
        .unwrap()
        .reverse();
    let reversed = read(&next);
    assert!(hint(&rules, &reversed, None, reversed.created_at, true).is_some());
}

#[test]
fn neither_a_decline_nor_a_lost_reply_is_an_accepted_approval() {
    let mut rules = Rules::default();
    let (served, card, request) = send(&mut rules);
    let decline = AnswerRequest::new(&card, "decline", vec![]).unwrap();
    let next = read(&newer(served));
    rules.answered(&decline, NOW, true);
    assert!(hint(&rules, &next, None, next.created_at, true).is_none());
    rules.answered(&request, NOW, false);
    assert!(hint(&rules, &next, None, next.created_at, true).is_none());
}

#[test]
fn the_local_watch_must_empty_after_showing_that_plan() {
    for reply_first in [false, true] {
        let mut rules = Rules::default();
        let (served, card, request) = send(&mut rules);
        let next = read(&newer(served));
        let digest = card.plan.as_ref().unwrap().listed_digest().unwrap();
        if reply_first {
            rules.answered(&request, NOW, true);
        }
        // An empty watch for other changes doesn't end this one.
        assert!(!rules.observe_watch(true, |_| false));
        assert!(!rules.observe_watch(false, |heard| heard == digest));
        // The waiting plan may now have a different digest.
        assert!(!rules.observe_watch(false, |_| false));
        if reply_first {
            assert!(hint(&rules, &next, None, next.created_at, true).is_some());
        }
        rules.observe_watch(true, |_| false);
        if !reply_first {
            rules.answered(&request, NOW, true);
        }
        rules.observe_watch(false, |heard| heard == digest);
        assert!(hint(&rules, &next, None, next.created_at, true).is_none());
    }
}

#[test]
fn a_local_watch_never_ends_a_paired_approval() {
    let mut rules = Rules::default();
    let (served, card, _) = send(&mut rules);
    let next = read(&newer(served));
    let round = Round {
        computer: Some("studio".into()),
        card: card.id.clone(),
        round: card.round,
        created_at: card.created_at,
    };
    rules.remember(round, Proposed::filed(&card, false).unwrap(), NOW);
    assert!(!rules.observe_watch(false, |_| true));
    assert!(!rules.observe_watch(true, |_| true));
    assert!(hint(&rules, &next, Some("studio"), next.created_at, true).is_some());
    assert!(hint(&rules, &next, None, next.created_at, true).is_none());
    assert!(hint(&rules, &next, Some("studio"), NOW + 600_000, true).is_none());
}

#[test]
fn only_a_yes_to_the_same_change_replaces_the_time() {
    let mut rules = Rules::default();
    let (served, _, request) = send(&mut rules);
    rules.answered(&request, NOW, true);
    let next_record = newer(served);
    let next = read(&next_record);
    let round = |card: &Card| Round {
        computer: None,
        card: card.id.clone(),
        round: card.round,
        created_at: card.created_at,
    };
    let mut other_record = next_record.clone();
    other_record["elicitationId"] = "an-unrelated-change".into();
    other_record["configPlan"]["changes"][0]["new"] = "a different new value".into();
    let other = read(&other_record);
    rules.remember(
        round(&other),
        Proposed::filed(&other, true).unwrap(),
        NOW + 60_000,
    );
    assert!(hint(&rules, &next, None, NOW + 60_000, true).is_some());

    rules.remember(
        round(&next),
        Proposed::filed(&next, true).unwrap(),
        NOW + 120_000,
    );
    assert!(hint(&rules, &next, None, NOW + 120_000, true).is_none());
    let mut again = next;
    again.round += 1;
    assert!(
        hint(&rules, &again, None, NOW + 120_000, true)
            .unwrap()
            .contains("06:02")
    );
}

#[test]
fn hidden_new_values_and_unshown_sections_must_be_marked_the_same_way() {
    let mut before = served();
    let hidden = |digit: &str| {
        json!({
            "kind": "redacted", "redacted": true, "digest": format!("sha256:{}", digit.repeat(64))
        })
    };
    before["configPlan"]["changes"][0]["new"] = hidden("a");
    let mut after = newer(before.clone());
    let key = |value: &Value| {
        read(value)
            .plan
            .unwrap()
            .change_key()
            .expect("the visible changes")
    };
    assert!(key(&before) == key(&after));
    after["configPlan"]["changes"][0]["new"] = hidden("b");
    assert!(key(&before) != key(&after));
    after["configPlan"]["changes"][0]["new"] = hidden("a");
    after["configPlan"]["other_sections"] = json!({"not_shown": ["safety_level", "files"]});
    assert!(key(&before) != key(&after));
    before["configPlan"]["other_sections"] = json!({"not_shown": ["files", "safety_level"]});
    assert!(key(&before) == key(&after));
    after["configPlan"]["other_sections"] = json!({"not_shown": ["files"]});
    assert!(key(&before) != key(&after));
}
