use super::*;

fn report(work_not_confirmed: bool, probe: u64, exited: Option<u64>) -> Option<Report> {
    Some(Report {
        work_not_confirmed,
        probed: Some(probe),
        exited,
    })
}

#[test]
fn computers_shared_permissions_invalidates_old_presses_and_replaced_processes() {
    let mut held = Held::default();
    let health = report(true, 10, None);
    held.observe(None, health);
    assert!(held.card().is_none());
    held.observe(Some(3), health);
    let first = held.review().unwrap();
    assert!(!held.observe(Some(3), report(true, 11, None)));
    assert_eq!(held.review(), Some(first));
    held.observe(Some(3), report(false, 12, None));
    held.observe(Some(3), report(true, 13, None));
    assert!(!held.begin(first));
    let in_flight = held.review().unwrap();
    assert!(held.begin(in_flight));
    held.observe(Some(3), report(true, 15, Some(14)));
    held.answered(in_flight, Ok(Answer::Allowed(vec!["Old phone".into()])), 16);
    assert!(matches!(held.card(), Some(Card::Paused(None))));
    assert!(!held.begin(in_flight));
    let after_exit = held.review().unwrap();
    held.observe(None, health);
    held.observe(Some(4), health);
    assert!(!held.begin(after_exit));
    assert_ne!(held.review().unwrap().operation(), after_exit.operation());
}

#[test]
fn computers_shared_permissions_lost_reply_waits_for_a_new_probe() {
    let mut held = Held::default();
    held.observe(Some(3), report(true, 10, None));
    let review = held.review().unwrap();
    assert!(held.begin(review));
    assert!(!held.begin(review));
    held.answered(review, Err(Failure::Lost), 20);
    held.observe(Some(3), report(true, 20, None));
    assert!(held.review().is_none());
    held.observe(Some(3), None);
    assert!(held.review().is_none());
    held.observe(Some(3), report(true, 21, None));
    assert!(held.review().is_some());
    held.observe(Some(3), report(false, 22, None));
    assert!(held.card().is_none());
}

#[test]
fn computers_shared_permissions_hides_the_old_pause_after_a_known_yes_or_no_op() {
    for (answer, has_names) in [
        (
            Answer::Allowed(vec!["Pocket".into(), "Unnamed device".into()]),
            true,
        ),
        (Answer::Allowed(vec![]), false),
        (Answer::NothingToConfirm, false),
    ] {
        let mut held = Held::default();
        let paused = report(true, 10, None);
        held.observe(Some(3), paused);
        let review = held.review().unwrap();
        assert!(held.begin(review));
        held.answered(review, Ok(answer), 12);
        held.observe(Some(3), paused);
        assert!(held.review().is_none());
        if has_names {
            let Some(Card::Allowed(names)) = held.card() else {
                panic!("the names are missing")
            };
            assert_eq!(
                pair_again(names),
                "These devices belong to the old account. Pair them again once they’re in this one: Pocket, a device without a name."
            );
            held.observe(Some(3), None);
            assert!(matches!(held.card(), Some(Card::Allowed(_))));
            held.done();
        }
        held.observe(Some(3), paused);
        assert!(
            held.card().is_none(),
            "the old warning must stay gone after Done"
        );
        held.observe(Some(3), report(false, 14, None));
        assert!(held.card().is_none());
        held.observe(Some(3), report(true, 16, None));
        assert!(held.review().is_some());
    }
}

#[test]
fn computers_shared_permissions_keeps_the_approved_refusal_words() {
    for (failure, text) in [
        (Failure::Declined, "Nothing changed."),
        (
            Failure::Unavailable,
            "This computer can’t ask you to verify it’s you right now. Nothing changed.",
        ),
    ] {
        let mut held = Held::default();
        held.observe(Some(3), report(true, 10, None));
        let review = held.review().unwrap();
        assert!(held.begin(review));
        held.answered(review, Err(failure), 20);
        assert!(matches!(held.card(), Some(Card::Paused(Some(line))) if line == text));
        assert!(held.begin(review));
    }
}
