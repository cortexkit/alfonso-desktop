use super::*;

#[test]
fn recorded_pages_keep_all_three_rows_in_both_enumerations() {
    let project = Some("proj_example");
    let (mut s, owner, consumer, watch) = start(project);
    let selected = key(&owner, "qs_chat");
    for pass in 0..2 {
        for name in ["list.json", "list-final-page.json"] {
            let recording = session_recording(name);
            assert_eq!(s.list_demand().count(), 1);
            let (page, request) = take(&mut s, &owner, project);
            assert_eq!(request.params(), &recording["request"]["params"]);
            let report = reply(&mut s, &page, &recording["reply"]).unwrap();
            assert!(
                report.fault.is_none() && report.rejected.is_empty() && report.dropped.is_empty()
            );
        }
        assert_eq!(ids(&s, consumer), ["qs_chat", "qs_code", "qs_code_web"]);
        assert_eq!(s.status(consumer), Some(ScopeStatus::Complete));
        assert_eq!(s.list_demand().count(), 0);
        assert!(s.take_retired().is_empty());
        if pass == 0 {
            assert!(s.select(consumer, Some(selected.clone())));
            notice(
                &mut s,
                &watch,
                session_recording("watch.json")["notices"][1].clone(),
            );
        } else {
            assert_eq!(s.selection(consumer), Some(&selected));
        }
    }
}

#[test]
fn page_one_replays_cannot_release_page_two_or_purge() {
    let (mut s, owner, consumer, _) = start(None);
    let (first, _) = take(&mut s, &owner, None);
    reply(
        &mut s,
        &first,
        &json!({"result": {"sessions": [row(COMPUTER, "P", "first")], "next_cursor": " A+/= "}}),
    )
    .unwrap();
    let (second, request) = take(&mut s, &owner, None);
    assert_ne!(first, second);
    assert_eq!(request.params(), &json!({"limit": 2, "cursor": " A+/= "}));
    let replay =
        json!({"result": {"sessions": [row(COMPUTER, "P", "replay")], "next_cursor": "another"}});
    assert!(reply(&mut s, &first, &replay).is_none());
    assert!(s.list_reply(&first, Err(&refusal())).is_none());
    assert_eq!(s.list_demand().count(), 0);
    assert_eq!(ids(&s, consumer), ["first"]);
    assert_eq!(s.status(consumer), Some(ScopeStatus::NotYetRead));
    end(&mut s, &second, [row(COMPUTER, "P", "second")]);
    assert_eq!(ids(&s, consumer), ["first", "second"]);
    assert_eq!(s.status(consumer), Some(ScopeStatus::Complete));
    assert!(s.take_retired().is_empty());
}

#[test]
fn release_and_reacquire_leave_other_consumers_and_new_tickets_intact() {
    let (mut s, owner, all, watch) = start(None);
    let p = s.acquire(&owner, Some("P".into()));
    let other_p = s.acquire(&owner, Some("P".into()));
    assert_eq!(s.list_demand().count(), 2);
    let old_offer = demand(&s, &owner, Some("P"));
    let (original, _) = s.take_list(&old_offer).unwrap();
    s.release(p);
    assert!(s.is_current_watch(&watch));
    assert_eq!(s.status(other_p), Some(ScopeStatus::NotYetRead));
    cursor(&mut s, &original, json!("old continuation"));
    let old_next = demand(&s, &owner, Some("P"));
    let (pending, _) = s.take_list(&old_next).unwrap();
    s.release(other_p);
    let new_p = s.acquire(&owner, Some("P".into()));
    assert!(s.take_list(&old_offer).is_none());
    assert!(s.take_list(&old_next).is_none());
    let (new, request) = take(&mut s, &owner, Some("P"));
    assert_eq!(request.params(), &json!({"limit": 2, "project_id": "P"}));
    assert!(
        reply(
            &mut s,
            &pending,
            &json!({"result": {"sessions":[row(COMPUTER, "P", "late")], "next_cursor":"ignore"}})
        )
        .is_none()
    );
    assert!(s.list_reply(&pending, Err(&refusal())).is_none());
    assert_eq!(s.list_demand().count(), 1);
    assert_eq!(s.list_demand().next().unwrap().project_id(), None);
    assert!(s.chat_scope(&key(&owner, "late")).is_none());
    end(&mut s, &new, [row(COMPUTER, "P", "new")]);
    assert_eq!(ids(&s, new_p), ["new"]);
    assert_eq!(ids(&s, all), ["new"]);
    assert!(s.take_retired().is_empty());
    assert!(s.status(p).is_none());
}

#[test]
fn malformed_cursors_and_repeated_cursors_never_prove_absence() {
    let examples = [
        (vec![Value::Null], ListFault::MalformedCursor),
        (vec![json!(" \n")], ListFault::MalformedCursor),
        (vec![json!(1)], ListFault::MalformedCursor),
        (vec![json!("A"), json!("A")], ListFault::RepeatedCursor),
        (
            vec![json!("A"), json!("B"), json!("A")],
            ListFault::RepeatedCursor,
        ),
    ];
    for (cursors, fault) in examples {
        let (mut s, owner, consumer, watch) = start(None);
        let selected = selected_row(&mut s, &owner, consumer, None);
        refresh(&mut s, &watch, 1);
        let count = cursors.len();
        for (index, next) in cursors.into_iter().enumerate() {
            let (ticket, _) = take(&mut s, &owner, None);
            let report = cursor(&mut s, &ticket, next);
            assert_eq!(
                report.fault.as_ref(),
                (index + 1 == count).then_some(&fault)
            );
        }
        assert_eq!(s.status(consumer), Some(ScopeStatus::IncompleteOrFailed));
        assert_eq!(s.list_demand().count(), 0);
        assert_eq!(s.selection(consumer), Some(&selected));
        assert_eq!(ids(&s, consumer), ["keep"]);
        assert!(s.take_retired().is_empty());
    }
}

#[test]
fn malformed_results_and_failed_continuations_keep_rows() {
    for body in [
        Ok(json!({"result": {}})),
        Ok(json!([{"sessions": []}])),
        Ok(json!({"sessions": []})),
        Err(refusal()),
        Err(CallError::OutcomeUnknown("lost reply".into())),
    ] {
        let (mut s, owner, consumer, watch) = start(None);
        let selected = selected_row(&mut s, &owner, consumer, None);
        refresh(&mut s, &watch, 1);
        let (ticket, _) = take(&mut s, &owner, None);
        reply(
            &mut s,
            &ticket,
            &json!({"result": {"sessions": [row(COMPUTER, "Q", "new")], "next_cursor": "next"}}),
        )
        .unwrap();
        let (continuation, _) = take(&mut s, &owner, None);
        let report = match body {
            Ok(body) => reply(&mut s, &continuation, &body).unwrap(),
            Err(error) => s.list_reply(&continuation, Err(&error)).unwrap(),
        };
        assert!(matches!(report.fault, Some(ListFault::Call(_))));
        assert_eq!(s.status(consumer), Some(ScopeStatus::IncompleteOrFailed));
        assert_eq!(s.selection(consumer), Some(&selected));
        assert_eq!(ids(&s, consumer), ["keep", "new"]);
        assert_eq!(s.list_demand().count(), 0);
        assert!(s.take_retired().is_empty());
    }
}

#[test]
fn every_scope_status_is_distinct_with_zero_rows() {
    let (mut s, owner, consumer, watch) = start(None);
    assert_eq!(s.status(consumer), Some(ScopeStatus::NotYetRead));
    let (first, _) = take(&mut s, &owner, None);
    refresh(&mut s, &watch, 2);
    end(&mut s, &first, []);
    assert_eq!(s.status(consumer), Some(ScopeStatus::IncompleteOrFailed));
    assert_eq!(s.list_demand().count(), 1);
    let (clean, _) = take(&mut s, &owner, None);
    end(&mut s, &clean, []);
    assert_eq!(s.status(consumer), Some(ScopeStatus::Complete));
    refresh(&mut s, &watch, 3);
    assert_eq!(s.status(consumer), Some(ScopeStatus::Complete));
    let (refreshing, _) = take(&mut s, &owner, None);
    s.watch_ended(&watch);
    assert_eq!(s.status(consumer), Some(ScopeStatus::Stale));
    let w = subscribe(&mut s, &owner);
    assert_eq!(s.list_demand().count(), 0);
    assert!(reply(&mut s, &refreshing, &json!({"result":{"sessions":[]}})).is_none());
    baseline(&mut s, &w, 0);
    let (current, _) = take(&mut s, &owner, None);
    assert_eq!(s.status(consumer), Some(ScopeStatus::Stale));
    end(&mut s, &current, []);
    assert_eq!(s.status(consumer), Some(ScopeStatus::Complete));
    assert!(ids(&s, consumer).is_empty());
    assert!(s.take_retired().is_empty());
}
