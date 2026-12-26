use super::*;

#[test]
fn one_watch_serves_project_and_whole_owner_projections() {
    let (mut s, owner, all, watch) = start(None);
    let p = s.acquire(&owner, Some("P".into()));
    let extra_p = s.acquire(&owner, Some("P".into()));
    let q = s.acquire(&owner, Some("Q".into()));
    assert_eq!(s.subscribe_demand().count(), 0);
    assert_eq!(s.list_demand().count(), 3);
    let (initial, _) = take(&mut s, &owner, None);
    end(
        &mut s,
        &initial,
        [row(COMPUTER, "P", "p"), row(COMPUTER, "Q", "q")],
    );
    for (project, id) in [("P", "p"), ("Q", "q")] {
        let (ticket, _) = take(&mut s, &owner, Some(project));
        end(&mut s, &ticket, [row(COMPUTER, project, id)]);
    }
    let p_key = key(&owner, "p");
    let q_key = key(&owner, "q");
    assert!(s.select(p, Some(p_key.clone())));
    assert!(s.select(q, Some(q_key.clone())));
    assert!(!s.select(q, Some(p_key.clone())));
    refresh(&mut s, &watch, 1);
    assert_eq!(s.list_demand().count(), 3);
    s.release(extra_p);
    assert_eq!(s.list_demand().count(), 3);
    let (empty_p, _) = take(&mut s, &owner, Some("P"));
    end(&mut s, &empty_p, []);
    assert_eq!(s.list_demand().count(), 2);
    assert!(ids(&s, p).is_empty());
    assert_eq!(ids(&s, q), ["q"]);
    assert_eq!(ids(&s, all), ["q"]);
    assert!(s.selection(p).is_none());
    assert_eq!(s.selection(q), Some(&q_key));
    assert_eq!(
        s.take_retired(),
        [Retired {
            key: p_key,
            cause: RetirementCause::ConfirmedAbsence
        }]
    );
}

#[test]
fn clean_absence_does_not_remove_rows_observed_by_an_overlapping_scope() {
    let (mut s, owner, all, watch) = start(None);
    let (initial, _) = take(&mut s, &owner, None);
    end(
        &mut s,
        &initial,
        [
            row(COMPUTER, "P", "known"),
            row(COMPUTER, "Q", "unobserved"),
        ],
    );
    let selected = key(&owner, "known");
    assert!(s.select(all, Some(selected.clone())));
    refresh(&mut s, &watch, 1);
    let (older, _) = take(&mut s, &owner, None);
    let p = s.acquire(&owner, Some("P".into()));
    let (newer, _) = take(&mut s, &owner, Some("P"));
    end(
        &mut s,
        &newer,
        [row(COMPUTER, "P", "known"), row(COMPUTER, "P", "new")],
    );
    end(&mut s, &older, []);
    assert_eq!(ids(&s, all), ["known", "new"]);
    assert_eq!(ids(&s, p), ["known", "new"]);
    assert_eq!(s.selection(all), Some(&selected));
    assert_eq!(
        s.take_retired(),
        [Retired {
            key: key(&owner, "unobserved"),
            cause: RetirementCause::ConfirmedAbsence
        }]
    );
}

#[test]
fn even_an_older_issued_observation_delivered_mid_sequence_guards_purge() {
    let (mut s, owner, all, watch) = start(None);
    let known = selected_row(&mut s, &owner, all, None);
    s.acquire(&owner, Some("P".into()));
    let (older, _) = take(&mut s, &owner, Some("P"));
    refresh(&mut s, &watch, 1);
    let (newer, _) = take(&mut s, &owner, None);
    end(&mut s, &older, [row(COMPUTER, "P", "keep")]);
    end(&mut s, &newer, []);
    assert_eq!(ids(&s, all), ["keep"]);
    assert_eq!(s.selection(all), Some(&known));
    assert!(s.take_retired().is_empty());
}

#[test]
fn normal_changes_guard_purge_and_normal_deletions_retire_once_without_dirtying() {
    let (mut s, owner, consumer, watch) = start(None);
    let (first, _) = take(&mut s, &owner, None);
    end(
        &mut s,
        &first,
        [
            row(COMPUTER, "P", "change"),
            row(COMPUTER, "P", "delete"),
            row(COMPUTER, "P", "absent"),
        ],
    );
    let changed = key(&owner, "change");
    assert!(s.select(consumer, Some(changed.clone())));
    refresh(&mut s, &watch, 1);
    let (next, _) = take(&mut s, &owner, None);
    cursor(&mut s, &next, json!("A"));
    notice(&mut s, &watch, json!({"version": 2, "changed": ["change"]}));
    let (last, _) = take(&mut s, &owner, None);
    notice(
        &mut s,
        &watch,
        json!({"version": 3, "deleted": ["delete", "delete"]}),
    );
    end(&mut s, &last, [row(COMPUTER, "P", "delete")]);
    assert_eq!(ids(&s, consumer), ["change"]);
    assert_eq!(s.selection(consumer), Some(&changed));
    assert_eq!(s.status(consumer), Some(ScopeStatus::Complete));
    assert_eq!(
        s.take_retired(),
        [
            Retired {
                key: key(&owner, "delete"),
                cause: RetirementCause::WatchDeletion
            },
            Retired {
                key: key(&owner, "absent"),
                cause: RetirementCause::ConfirmedAbsence
            },
        ]
    );
    assert_eq!(s.list_demand().count(), 1);
}

#[test]
fn invalid_duplicate_and_wrong_owner_rows_leave_siblings_and_prior_bindings_intact() {
    let (mut s, owner, consumer, watch) = start(Some("P"));
    let selected = selected_row(&mut s, &owner, consumer, Some("P"));
    refresh(&mut s, &watch, 1);
    let (first, _) = take(&mut s, &owner, Some("P"));
    let mut blank_chat = row(COMPUTER, "P", "blank-chat");
    blank_chat["session"] = json!(" \n");
    let mut missing = row(COMPUTER, "P", "missing");
    missing.as_object_mut().unwrap().remove("harness");
    let body = json!({"result": {"next_cursor": "A", "sessions": [
        row(COMPUTER, "P", "sibling"), row("wrong-owner", "P", "wrong"),
        row(COMPUTER, "P", " \t"), blank_chat, missing,
    ]}});
    let report = reply(&mut s, &first, &body).unwrap();
    assert_eq!(
        report
            .dropped
            .iter()
            .map(|error| error.index)
            .collect::<Vec<_>>(),
        [2, 3, 4]
    );
    assert_eq!(
        report.rejected,
        [RejectedRow {
            id: "wrong".into(),
            reason: RowRejection::WrongOwner
        }]
    );
    let (last, _) = take(&mut s, &owner, Some("P"));
    let report = end(
        &mut s,
        &last,
        [row(COMPUTER, "P", "sibling"), row(COMPUTER, "P", "second")],
    );
    assert_eq!(
        report.rejected,
        [RejectedRow {
            id: "sibling".into(),
            reason: RowRejection::DuplicateId
        }]
    );
    assert_eq!(s.status(consumer), Some(ScopeStatus::IncompleteOrFailed));
    assert_eq!(ids(&s, consumer), ["keep", "second", "sibling"]);
    assert_eq!(s.selection(consumer), Some(&selected));
    assert!(s.chat_scope(&key(&owner, "blank-chat")).is_none());
    assert!(s.take_retired().is_empty());
}

#[test]
fn out_of_filter_rows_are_quarantined_without_purging_the_requested_project() {
    let (mut s, owner, consumer, watch) = start(Some("P"));
    let selected = selected_row(&mut s, &owner, consumer, Some("P"));
    refresh(&mut s, &watch, 1);
    let (ticket, _) = take(&mut s, &owner, Some("P"));
    let report = end(
        &mut s,
        &ticket,
        [row(COMPUTER, "Q", "stray"), row(COMPUTER, "P", "sibling")],
    );
    assert_eq!(
        report.rejected,
        [RejectedRow {
            id: "stray".into(),
            reason: RowRejection::OutsideProject
        }]
    );
    assert!(s.row(&key(&owner, "stray")).is_none());
    assert_eq!(ids(&s, consumer), ["keep", "sibling"]);
    assert_eq!(s.selection(consumer), Some(&selected));
    assert_eq!(s.status(consumer), Some(ScopeStatus::IncompleteOrFailed));
    assert!(s.take_retired().is_empty());
}

#[test]
fn each_immutable_field_contradiction_keeps_the_known_row_and_navigation() {
    let changes = [
        ("/session", json!("other-chat")),
        ("/runner", json!("other-runner")),
        ("/harness", json!("other-harness")),
        ("/project_id", json!("other-project")),
        ("/folder", json!("/Other")),
        ("/open_request_key", json!("other-key")),
        ("/created_at_ms", json!(1)),
        ("/persona", json!("@example/other")),
        ("/persona_version", json!("other-version")),
        ("/persona_incarnation", json!("opaque-other")),
    ];
    for (field, value) in changes {
        let (mut s, owner, consumer, watch) = start(None);
        let selected = selected_row(&mut s, &owner, consumer, None);
        let before = s.row(&selected).unwrap().clone();
        let addr = s.chat_scope(&selected).unwrap();
        let address = (
            addr.runner.to_owned(),
            addr.harness.to_owned(),
            addr.session.to_owned(),
        );
        refresh(&mut s, &watch, 1);
        let (current, _) = take(&mut s, &owner, None);
        let mut bad = row(COMPUTER, "P", "keep");
        *bad.pointer_mut(field).unwrap() = value;
        let report = end(&mut s, &current, [bad, row(COMPUTER, "Q", "sibling")]);
        assert_eq!(
            report.rejected,
            [RejectedRow {
                id: "keep".into(),
                reason: RowRejection::ChangedEvidence
            }],
            "{field}"
        );
        assert_eq!(s.row(&selected), Some(&before), "{field}");
        let addr = s.chat_scope(&selected).unwrap();
        assert_eq!(
            (addr.runner, addr.harness, addr.session),
            (address.0.as_str(), address.1.as_str(), address.2.as_str())
        );
        assert_eq!(s.selection(consumer), Some(&selected));
        assert_eq!(ids(&s, consumer), ["keep", "sibling"]);
        assert_eq!(s.status(consumer), Some(ScopeStatus::IncompleteOrFailed));
        assert!(s.take_retired().is_empty());
    }
}

/// The person can change the model of a session, in this app or another, so a
/// row with another model is the same session: it stays proved, which is what
/// lets anything be read of the chat or sent to it.
#[test]
fn a_changed_model_is_taken_and_leaves_the_row_proved() {
    use crate::wire::quick_chat::QuickChatKey;
    for (member, value) in [
        ("provider", json!("other-provider")),
        ("model", json!("other-model")),
        ("variant", json!("high")),
        ("service_tier", json!("fast")),
    ] {
        let (mut s, owner, consumer, watch) = start(None);
        let selected = selected_row(&mut s, &owner, consumer, None);
        let chat = QuickChatKey::of_row(s.row(&selected).unwrap());
        refresh(&mut s, &watch, 1);
        let (page, _) = take(&mut s, &owner, None);
        let mut changed = row(COMPUTER, "P", "keep");
        changed["model"][member] = value;
        let report = end(&mut s, &page, [changed.clone()]);
        assert!(report.rejected.is_empty(), "{member}: {report:?}");
        assert_eq!(
            serde_json::to_value(&s.row(&selected).unwrap().model).unwrap(),
            changed["model"],
            "{member}"
        );
        assert!(s.proves(&selected, &chat), "{member}");
        assert_eq!(s.status(consumer), Some(ScopeStatus::Complete));
    }
}

#[test]
fn latest_issued_display_fields_win_in_either_arrival_order_and_standard_tier_agrees() {
    for newer_first in [false, true] {
        let (mut s, owner, all, watch) = start(None);
        let selected = selected_row(&mut s, &owner, all, None);
        refresh(&mut s, &watch, 1);
        let (older, _) = take(&mut s, &owner, None);
        let p = s.acquire(&owner, Some("P".into()));
        let (newer, _) = take(&mut s, &owner, Some("P"));
        let mut old_row = row(COMPUTER, "P", "keep");
        old_row["title"] = json!("Earlier");
        old_row["computer"]["name"] = json!("Earlier Name");
        let mut new_row = row(COMPUTER, "P", "keep");
        new_row["title"] = json!("Later");
        new_row["computer"]["name"] = json!("Later Name");
        new_row["model"]["service_tier"] = json!("standard");
        let results = [(older, old_row), (newer, new_row)];
        let order = if newer_first { [1, 0] } else { [0, 1] };
        for i in order {
            let (ticket, row) = &results[i];
            assert!(end(&mut s, ticket, [row.clone()]).rejected.is_empty());
        }
        let stored = s.row(&selected).unwrap();
        assert_eq!(stored.title.as_deref(), Some("Later"));
        assert_eq!(stored.computer.name, "Later Name");
        assert_eq!(s.status(p), Some(ScopeStatus::Complete));
        assert_eq!(s.status(all), Some(ScopeStatus::Complete));
        assert_eq!(s.selection(all), Some(&selected));
        assert!(s.take_retired().is_empty());
    }
}

#[test]
fn retired_rows_are_still_checked_against_evidence_and_never_resurrect() {
    let (mut s, owner, consumer, watch) = start(None);
    let selected = selected_row(&mut s, &owner, consumer, None);
    notice(
        &mut s,
        &watch,
        json!({"version": 1, "deleted": ["keep", "never-seen"]}),
    );
    assert_eq!(
        s.take_retired(),
        ["keep", "never-seen"].map(|id| Retired {
            key: key(&owner, id),
            cause: RetirementCause::WatchDeletion,
        })
    );
    refresh(&mut s, &watch, 2);
    let (page, _) = take(&mut s, &owner, None);
    let report = end(
        &mut s,
        &page,
        [row(COMPUTER, "P", "keep"), row(COMPUTER, "P", "never-seen")],
    );
    assert!(report.rejected.is_empty());
    assert_eq!(s.status(consumer), Some(ScopeStatus::Complete));
    assert!(s.selection(consumer).is_none());
    assert!(s.row(&selected).is_none());
    refresh(&mut s, &watch, 3);
    let (page, _) = take(&mut s, &owner, None);
    let report = end(
        &mut s,
        &page,
        [row(COMPUTER, "Q", "keep"), row(COMPUTER, "Q", "never-seen")],
    );
    assert_eq!(
        report.rejected,
        [RejectedRow {
            id: "keep".into(),
            reason: RowRejection::ChangedEvidence
        }]
    );
    assert_eq!(s.status(consumer), Some(ScopeStatus::IncompleteOrFailed));
    assert!(ids(&s, consumer).is_empty());
    assert!(s.take_retired().is_empty());
}

#[test]
fn every_malformed_private_row_blocks_absence_without_discarding_siblings() {
    let private = recording("session-personas-v1.3", "set-private.json");
    let selector = private["request"]["params"]["personas"][0]
        .as_str()
        .unwrap();
    let (_, digest) = selector.split_once('@').unwrap();
    let mut cases = vec![
        ("persona_version", json!("")),
        ("persona_version", json!("version")),
        ("persona_incarnation", json!("")),
        ("persona_incarnation", json!("opaque")),
    ];
    for bad in [
        "local:persona-slug".into(),
        format!("local:persona-slug@{}", &digest[1..]),
        format!("local:persona-slug@a{digest}"),
        format!("local:persona-slug@{}", digest.to_uppercase()),
        format!("local:persona-slug@g{}", &digest[1..]),
        format!("local:slug@{digest}"),
        format!("local:persona-slug@a@{digest}"),
    ] {
        cases.push(("persona", json!(bad)));
    }
    for slug in [
        "Upper".to_owned(),
        "with_under".into(),
        "a--b".into(),
        "-a".into(),
        "a-".into(),
        "".into(),
        "a".repeat(115),
    ] {
        cases.push(("persona", json!(format!("local:persona-{slug}@{digest}"))));
    }
    let mut valid = row(COMPUTER, "P", "private");
    valid["persona"] = json!(selector);
    valid["persona_version"] = json!(digest);
    valid["persona_incarnation"] = json!(digest);
    for (field, invalid) in cases {
        let (mut s, owner, consumer, watch) = start(None);
        let selected = selected_row(&mut s, &owner, consumer, None);
        refresh(&mut s, &watch, 1);
        let (ticket, _) = take(&mut s, &owner, None);
        let mut malformed = valid.clone();
        malformed["id"] = json!("bad");
        malformed[field] = invalid;
        let report = end(&mut s, &ticket, [malformed, valid.clone()]);
        assert_eq!(report.dropped.len(), 1, "{field}");
        assert!(report.rejected.is_empty());
        assert_eq!(ids(&s, consumer), ["keep", "private"]);
        assert_eq!(s.row(&key(&owner, "private")).unwrap().persona, selector);
        assert_eq!(s.selection(consumer), Some(&selected));
        assert_eq!(s.status(consumer), Some(ScopeStatus::IncompleteOrFailed));
        assert!(s.take_retired().is_empty());
    }
    let (mut s, owner, consumer, _) = start(None);
    let (ticket, _) = take(&mut s, &owner, None);
    let rows = [1, 114].map(|n| {
        let mut row = valid.clone();
        row["id"] = json!(format!("length-{n}"));
        row["persona"] = json!(format!("local:persona-{}@{digest}", "a".repeat(n)));
        row
    });
    assert!(end(&mut s, &ticket, rows).dropped.is_empty());
    assert_eq!(s.status(consumer), Some(ScopeStatus::Complete));
    assert_eq!(ids(&s, consumer), ["length-1", "length-114"]);
}

#[test]
fn rail_orders_by_owner_then_id_on_ties_and_activity_does_not_cross_owners() {
    let a = OwnerKey::new("A");
    let b = OwnerKey::new("B");
    let mut s = Sessions::new(2);
    let view_b = s.acquire(&b, None);
    let view_a = s.acquire(&a, None);
    let same_a = key(&a, "same");
    let same_b = key(&b, "same");
    for owner in [&b, &a] {
        s.connect(owner, generation(1));
        let watch = subscribe(&mut s, owner);
        baseline(&mut s, &watch, 0);
        let (ticket, _) = take(&mut s, owner, None);
        let mut same = row(owner.as_str(), "P", "same");
        same["created_at_ms"] = json!(10);
        plain_title(&mut same);
        let mut later = row(owner.as_str(), "P", "later");
        later["created_at_ms"] = json!(20);
        later.as_object_mut().unwrap().remove("title");
        end(&mut s, &ticket, [same, later]);
    }
    assert!(s.select(view_a, Some(same_a.clone())));
    assert!(s.select(view_b, Some(same_b.clone())));
    let (chat_a, chat_b) = (
        s.chat_scope(&same_a).unwrap(),
        s.chat_scope(&same_b).unwrap(),
    );
    assert_eq!(
        (chat_a.runner, chat_a.harness, chat_a.session),
        (chat_b.runner, chat_b.harness, chat_b.session)
    );
    assert_ne!(chat_a, chat_b);
    let visible = [view_b, view_a, view_b];
    let rail = s.rail(&visible, |_| Some(1), |_| None);
    assert_eq!(
        rail.iter().map(|r| r.key.clone()).collect::<Vec<_>>(),
        [
            key(&a, "later"),
            key(&b, "later"),
            same_a.clone(),
            same_b.clone()
        ]
    );
    let rail = s.rail(
        &visible,
        |key| (key == &same_b).then_some(21),
        |_| Some("First message".into()),
    );
    assert_eq!(
        rail.iter().map(|r| r.key.clone()).collect::<Vec<_>>(),
        [
            same_b.clone(),
            key(&a, "later"),
            key(&b, "later"),
            same_a.clone()
        ]
    );
    assert_eq!(rail[0].label, RailLabel::Title("Same title"));
    assert_eq!(
        rail[1].label,
        RailLabel::FirstMessage("First message".into())
    );
    let rail = s.rail(&visible, |_| Some(20), |_| None);
    assert_eq!(
        rail.iter().map(|r| r.key.clone()).collect::<Vec<_>>(),
        [
            key(&a, "later"),
            same_a.clone(),
            key(&b, "later"),
            same_b.clone()
        ]
    );
    assert_eq!(
        rail[0].label,
        RailLabel::Fallback {
            folder: "/Projects/Example",
            computer: "Example Computer",
            created_at_ms: 20
        }
    );
    assert_eq!(s.list_demand().count(), 0);
    assert_eq!(s.subscribe_demand().count(), 0);
    s.link_lost(&a, generation(1));
    s.connect(&a, generation(2));
    let watch = subscribe(&mut s, &a);
    baseline(&mut s, &watch, 0);
    notice(&mut s, &watch, json!({"version": 1, "deleted": ["same"]}));
    assert_eq!(
        s.take_retired(),
        [Retired {
            key: same_a,
            cause: RetirementCause::WatchDeletion
        }]
    );
    assert!(s.selection(view_a).is_none());
    assert_eq!(s.selection(view_b), Some(&same_b));
}

fn plain_title(row: &mut Value) {
    row["title"] = json!("Same title");
}
