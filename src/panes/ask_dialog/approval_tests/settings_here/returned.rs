use super::*;

fn listed(s: &mut App, records: Value) {
    let body = serde_json::to_vec(&json!({"result":{"records":records}})).unwrap();
    let watch = consent::WatchDelivery::listed_for_tests(&[&body], None).unwrap();
    s.data.apply_approvals_here(watch, Some(EPOCH));
    s.model.asks = crate::source::model(&s.data, s.model.now).asks;
}

#[test]
fn accepted_settings_approval_returns_with_a_spoken_note_and_needs_its_own_press() {
    let mut w = window(CheckOutcome::Approved, true, None);
    let old = w.id.clone();
    let before = w.rt.state.app_clock_ms();
    let accepted_at = before + 120_000;
    let next_at = accepted_at + 45_000;
    let mut now = served(before);
    now["elicitationId"] = old.clone().into();

    w.rt.update(|s, _| {
        let body = json!({
            "op":"config.watch", "event":"resync", "stamped":true, "modules":[{
                "module_id":"example-module", "display_name":"Example module",
                "status":"pending_proposal", "gated":true,
                "active_generation":1, "approved_generation":1,
                "schema_digest":format!("sha256:{}", "ab".repeat(32)),
                "pending_plan":now["configPlan"]["plan_digest"]
            }]
        });
        let watch = alfonso_core::wire::settings::decode_watch(&serde_json::to_vec(&body).unwrap())
            .unwrap()
            .unwrap();
        crate::source::settings_waiting::take_watch(&mut s.data, watch);
    });
    crate::screen_tests::read_card(&mut w.rt);
    hit(&mut w.rt, &send::option_key(APPROVE), 0.);
    w.check();
    assert_eq!(w.sent.borrow().len(), 1);
    w.rt.update(|s, _| {
        s.test_clock = Some(Rc::new(std::cell::Cell::new(accepted_at)));
    });
    w.answer(AnswerDelivery::Settled(consent::Answered::Taken));
    assert!(!w.open_dialog());
    assert!(super::super::super::settings_card::returned_line(&w.rt.state, &old, true).is_none());

    w.rt.update(|s, _| listed(s, json!([])));
    assert!(!w.rt.state.data.approvals.cards.contains_key(&old));
    const NEXT: &str = "settings-request-again";
    now["elicitationId"] = NEXT.into();
    now["createdAtMs"] = next_at.into();
    now["expiresAtMs"] = (next_at + 240_000).into();
    now["configPlan"]["plan_digest"] = format!("sha256:{}", "cd".repeat(32)).into();
    now["configPlan"]["base_revision"] = "104".into();
    w.rt.update(|s, _| {
        s.test_clock.as_ref().unwrap().set(next_at);
        s.model.now = next_at;
        listed(s, json!([now]));
    });
    open_in_dialog(&mut w.rt, NEXT);

    let time = w.rt.state.zone().at(accepted_at).unwrap();
    let line = format!(
        "You approved this at {}, but it couldn’t be applied. Approve it again, or decline it.",
        time.format("%H:%M")
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while !w.says(&line) {
        assert!(
            std::time::Instant::now() < deadline,
            "the returned card's note"
        );
        w.rt.frame(0.01);
    }
    assert!(top_of(&w.rt, &line).unwrap() < rect_of(&w.rt, &send::option_key(APPROVE)).unwrap()[1]);
    assert!(w.rt.accessibility_tree().nodes.iter().any(|(_, node)| {
        node.role() == rune::accesskit::Role::Dialog
            && node.description().is_some_and(|text| text.contains(&line))
    }));
    assert_eq!((w.planned(), w.sent.borrow().len()), (0, 1));
    crate::screen_tests::read_card(&mut w.rt);
    w.rt.frame(1.);
    hit(&mut w.rt, &send::option_key(APPROVE), 0.);
    w.check();
    let sent = w.sent.borrow();
    assert_eq!(sent.len(), 2);
    assert_eq!(params(&sent[1])["elicitationId"], NEXT);
}
