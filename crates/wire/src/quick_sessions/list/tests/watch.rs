use super::*;

#[test]
fn activity_notices_relist_once_per_scope_and_replace_old_activity() {
    use crate::wire::quick_sessions::Activity;

    let (mut s, owner, consumer, watch) = start(None);
    let (first, _) = take(&mut s, &owner, None);
    let mut a = row(COMPUTER, "P", "a");
    let b = row(COMPUTER, "P", "b");
    end(&mut s, &first, [a.clone(), b.clone()]);

    for (version, word, time, expected) in [
        (1, "working", 100, Activity::Working),
        (2, "idle", 200, Activity::Idle),
    ] {
        notice(
            &mut s,
            &watch,
            json!({"version": version, "changed": ["a", "b"]}),
        );
        assert_eq!(s.list_demand().count(), 1);
        let (page, _) = take(&mut s, &owner, None);
        a["activity"] = json!(word);
        a["last_activity_at_ms"] = json!(time);
        end(&mut s, &page, [a.clone(), b.clone()]);
        assert_eq!(s.list_demand().count(), 0);
        let a = s.projection(consumer).find(|row| row.id == "a").unwrap();
        assert_eq!(
            (a.activity, a.last_activity_at_ms),
            (Some(expected), Some(time))
        );
    }

    refresh(&mut s, &watch, 3);
    let (page, _) = take(&mut s, &owner, None);
    a.as_object_mut().unwrap().remove("activity");
    end(&mut s, &page, [a, b]);
    let a = s.projection(consumer).find(|row| row.id == "a").unwrap();
    assert_eq!((a.activity, a.last_activity_at_ms), (None, Some(200)));
}

#[test]
fn quick_session_error_mark_uses_the_list_and_not_the_model_receipt() {
    let (mut s, owner, _, watch) = start(None);
    let (first, _) = take(&mut s, &owner, None);
    let mut a = row(COMPUTER, "P", "a");
    let address = key(&owner, "a");
    end(&mut s, &first, [a.clone()]);

    refresh(&mut s, &watch, 1);
    let (page, _) = take(&mut s, &owner, None);
    assert!(s.observe_model(&owner, serde_json::from_value(a.clone()).unwrap()));
    a["last_turn_failed"] = json!({
        "at_ms": 100, "code": "provider_code", "message": "provider message", "in_a_row": 1,
    });
    end(&mut s, &page, [a.clone()]);
    assert_eq!(
        s.row(&address)
            .unwrap()
            .last_turn_failed
            .as_ref()
            .unwrap()
            .at_ms,
        100
    );

    a.as_object_mut().unwrap().remove("last_turn_failed");
    assert!(s.observe_model(&owner, serde_json::from_value(a.clone()).unwrap()));
    assert!(s.row(&address).unwrap().last_turn_failed.is_some());

    refresh(&mut s, &watch, 2);
    let (page, _) = take(&mut s, &owner, None);
    end(&mut s, &page, [a]);
    assert!(s.row(&address).unwrap().last_turn_failed.is_none());
}

#[test]
fn one_subscription_only_while_held_and_usable() {
    let owner = OwnerKey::new(COMPUTER);
    let mut s = Sessions::new(2);
    s.connect(&owner, generation(1));
    assert_eq!(s.subscribe_demand().count(), 0);
    let p = s.acquire(&owner, Some("P".into()));
    let q = s.acquire(&owner, Some("Q".into()));
    let first = s.subscribe_demand().next().unwrap();
    assert_eq!(
        s.subscribe_demand().collect::<Vec<_>>().as_slice(),
        std::slice::from_ref(&first)
    );
    assert_eq!(first.generation(), generation(1));
    s.link_lost(&owner, generation(1));
    assert!(s.take_subscribe(&first).is_none());
    s.connect(&owner, generation(1));
    assert_eq!(s.subscribe_demand().count(), 0);
    s.connect(&owner, generation(2));
    s.link_lost(&owner, generation(1));
    assert_eq!(s.subscribe_demand().count(), 1);
    assert!(s.take_subscribe(&first).is_none());
    let current = subscribe(&mut s, &owner);
    assert_eq!(current.generation(), generation(2));
    assert_eq!(s.subscribe_demand().count(), 0);
    s.release(p);
    assert!(s.is_current_watch(&current));
    s.release(q);
    assert!(!s.is_current_watch(&current));
    s.watch_ended(&current);
    assert_eq!(s.subscribe_demand().count(), 0);
    assert_eq!(s.list_demand().count(), 0);
}

#[test]
fn watch_ends_and_malformed_first_frames_withdraw_all_page_demand() {
    let owner = OwnerKey::new(COMPUTER);
    let mut s = Sessions::new(2);
    let consumer = s.acquire(&owner, None);
    let other = s.acquire(&owner, Some("Q".into()));
    s.connect(&owner, generation(1));
    // Both subscription refusals arrive as an end before the first notice.
    for _ in 0..2 {
        let w = subscribe(&mut s, &owner);
        s.watch_ended(&w);
        s.watch_ended(&w);
        assert_eq!(s.subscribe_demand().count(), 1);
        assert_eq!(s.list_demand().count(), 0);
        assert_eq!(s.status(consumer), Some(ScopeStatus::NotYetRead));
    }
    for body in [
        json!({"version": 0, "deleted": ["keep"]}),
        json!({"changed": []}),
    ] {
        let w = subscribe(&mut s, &owner);
        notice(&mut s, &w, body);
        assert!(!s.is_current_watch(&w));
        assert_eq!(s.subscribe_demand().count(), 1);
        assert_eq!(s.list_demand().count(), 0);
        assert!(s.take_retired().is_empty());
    }
    let w = subscribe(&mut s, &owner);
    assert_eq!(s.list_demand().count(), 0);
    baseline(&mut s, &w, 0);
    assert_eq!(s.list_demand().count(), 2);
    let selected = selected_row(&mut s, &owner, consumer, None);
    refresh(&mut s, &w, 1);
    let (page, _) = take(&mut s, &owner, None);
    cursor(&mut s, &page, json!("next"));
    let (continuation, _) = take(&mut s, &owner, None);
    s.watch_ended(&w);
    assert_eq!(s.list_demand().count(), 0);
    assert_eq!(s.subscribe_demand().count(), 1);
    assert_eq!(s.status(consumer), Some(ScopeStatus::Stale));
    assert_eq!(s.status(other), Some(ScopeStatus::NotYetRead));
    let replacement = subscribe(&mut s, &owner);
    assert_ne!(replacement, w);
    assert_eq!(replacement.generation(), w.generation());
    let late =
        json!({"result":{"sessions":[row(COMPUTER, "P", "too-late")], "next_cursor":"ignore"}});
    assert!(reply(&mut s, &continuation, &late).is_none());
    assert_eq!(s.list_demand().count(), 0);
    notice(&mut s, &w, json!({"version": 2, "deleted": ["keep"]}));
    s.watch_ended(&w);
    assert_eq!(ids(&s, consumer), ["keep"]);
    assert_eq!(s.selection(consumer), Some(&selected));
    assert!(s.take_retired().is_empty());
    baseline(&mut s, &replacement, 2);
    assert_eq!(s.status(consumer), Some(ScopeStatus::Stale));
    assert_eq!(s.list_demand().count(), 2);
}

#[test]
fn loss_itself_fences_pages_and_notices_and_reconnect_can_prove_absence() {
    let (mut s, owner, consumer, watch) = start(None);
    let selected = selected_row(&mut s, &owner, consumer, None);
    refresh(&mut s, &watch, 1);
    let (pending, _) = take(&mut s, &owner, None);
    s.link_lost(&owner, generation(1));
    assert!(reply(&mut s, &pending, &json!({"result": {"sessions": []}})).is_none());
    notice(&mut s, &watch, json!({"version": 2, "deleted": ["keep"]}));
    s.watch_ended(&watch);
    assert_eq!(s.subscribe_demand().count(), 0);
    assert_eq!(s.list_demand().count(), 0);
    assert_eq!(s.status(consumer), Some(ScopeStatus::Stale));
    assert_eq!(s.selection(consumer), Some(&selected));
    assert!(s.take_retired().is_empty());
    s.connect(&owner, generation(2));
    let reconnect = subscribe(&mut s, &owner);
    baseline(&mut s, &reconnect, 10);
    let (relist, _) = take(&mut s, &owner, None);
    assert_eq!(s.status(consumer), Some(ScopeStatus::Stale));
    assert!(s.list_reply(&pending, Err(&refusal())).is_none());
    end(&mut s, &relist, []);
    assert_eq!(s.status(consumer), Some(ScopeStatus::Complete));
    assert_eq!(
        s.take_retired(),
        [Retired {
            key: selected.clone(),
            cause: RetirementCause::ConfirmedAbsence
        }]
    );
    assert!(s.selection(consumer).is_none());
    assert!(s.chat_scope(&selected).is_none());
}

#[test]
fn gaps_duplicates_decreases_and_keyless_frames_reset_the_version_comparison() {
    for (first, missed, next, keyless) in [
        (0, 2, 3, false),
        (5, 3, 4, false),
        (5, 5, 6, false),
        (0, 1, 2, true),
    ] {
        let owner = OwnerKey::new(COMPUTER);
        let mut s = Sessions::new(2);
        let view = s.acquire(&owner, None);
        s.connect(&owner, generation(1));
        let watch = subscribe(&mut s, &owner);
        baseline(&mut s, &watch, first);
        let (initial, _) = take(&mut s, &owner, None);
        let body = if keyless {
            json!({"version": missed})
        } else {
            json!({"version": missed, "changed": ["a"]})
        };
        notice(&mut s, &watch, body);
        end(&mut s, &initial, []);
        assert_eq!(s.status(view), Some(ScopeStatus::IncompleteOrFailed));
        assert_eq!(s.list_demand().count(), 1);
        let (relist, _) = take(&mut s, &owner, None);
        // A normally numbered deletion alone must not dirty or refresh the read.
        notice(
            &mut s,
            &watch,
            json!({"version": next, "deleted": ["unseen"]}),
        );
        end(&mut s, &relist, []);
        assert_eq!(s.status(view), Some(ScopeStatus::Complete));
        assert_eq!(s.list_demand().count(), 0);
        assert_eq!(
            s.take_retired(),
            [Retired {
                key: key(&owner, "unseen"),
                cause: RetirementCause::WatchDeletion
            }]
        );
    }
}

#[test]
fn malformed_frames_cannot_delete_and_only_one_follow_up_survives() {
    let (mut s, owner, consumer, watch) = start(None);
    let selected = selected_row(&mut s, &owner, consumer, None);
    refresh(&mut s, &watch, 1);
    let (first, _) = take(&mut s, &owner, None);
    cursor(&mut s, &first, json!("next"));
    let (second, _) = take(&mut s, &owner, None);
    notice(&mut s, &watch, json!({"deleted": ["keep"]}));
    notice(
        &mut s,
        &watch,
        json!({"version": 2, "deleted": ["keep"], "changed": null}),
    );
    notice(&mut s, &watch, json!({"version": 3}));
    refresh(&mut s, &watch, 4);
    assert_eq!(s.status(consumer), Some(ScopeStatus::Complete));
    end(&mut s, &second, []);
    assert_eq!(s.status(consumer), Some(ScopeStatus::IncompleteOrFailed));
    assert_eq!(ids(&s, consumer), ["keep"]);
    assert_eq!(s.selection(consumer), Some(&selected));
    assert!(s.take_retired().is_empty());
    assert_eq!(s.list_demand().count(), 1);
    let (follow_up, _) = take(&mut s, &owner, None);
    end(&mut s, &follow_up, [row(COMPUTER, "P", "keep")]);
    assert_eq!(s.status(consumer), Some(ScopeStatus::Complete));
    assert_eq!(s.list_demand().count(), 0);
}

#[test]
fn a_missed_deleted_notice_retires_its_ids_but_does_not_prove_other_absence() {
    let (mut s, owner, consumer, watch) = start(None);
    let selected = selected_row(&mut s, &owner, consumer, None);
    // Replace the watch so the missed deletion is the first notice after baseline 0.
    s.watch_ended(&watch);
    let watch = subscribe(&mut s, &owner);
    baseline(&mut s, &watch, 0);
    let (first, _) = take(&mut s, &owner, None);
    cursor(&mut s, &first, json!("next"));
    let (last, _) = take(&mut s, &owner, None);
    notice(
        &mut s,
        &watch,
        json!({"version": 2, "deleted": ["qs_chat", "qs_chat"]}),
    );
    end(&mut s, &last, [row(COMPUTER, "P", "qs_chat")]);
    assert_eq!(
        s.take_retired(),
        [Retired {
            key: key(&owner, "qs_chat"),
            cause: RetirementCause::WatchDeletion
        }]
    );
    assert_eq!(ids(&s, consumer), ["keep"]);
    assert_eq!(s.selection(consumer), Some(&selected));
    assert_eq!(s.status(consumer), Some(ScopeStatus::IncompleteOrFailed));
    assert_eq!(s.list_demand().count(), 1);
}
