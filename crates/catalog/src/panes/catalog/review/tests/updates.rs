//! The fleet row identifies the update. A flow needs a separate comparison
//! from Automations, even when the visible changes are empty.

use super::*;

const BOARD_TIDY: &str = "@example/flow-board-tidy";

#[test]
fn script_and_notification_disclosures_are_not_proof_of_unchanged_access() {
    let review = changed("states.json", "prepare-update", |r| {
        let flow = &mut r["sections"][0]["facts"][0]["flow"];
        flow["extra"] = json!([{"label":"Notifies", "value":"Wakes a Fonso in its audience"}]);
        flow["update"]["changes"] = json!("Adds four reminders.");
        flow["update"]["rows"] = json!([{"label":"Script", "change":"changed", "before":null, "after":"New version. The source view shows it."}]);
    });
    assert_eq!(
        review.assessment().blockers,
        [Blocker::AccessUnchecked(BOARD_TIDY.into())]
    );
    assert_eq!(applies(&review), 0);
    let blocks = present::blocks(&review, Operation::Update, Noun::Flow);
    let view = blocks
        .iter()
        .find_map(|block| match block {
            present::Block::Flow(view) => Some(view),
            _ => None,
        })
        .unwrap();
    assert!(view.comparable);
    assert!(blocks.iter().any(
        |block| matches!(block, present::Block::Callout(note) if note.label == ACCESS_UNCHECKED)
    ));
    assert_eq!(
        view.facts
            .iter()
            .skip(2)
            .map(|row| (row.label, row.words.as_str()))
            .collect::<Vec<_>>(),
        [
            ("Notifies", "Wakes a Fonso in its audience"),
            ("Author’s note", "Adds four reminders."),
            ("Script", "New version. The source view shows it."),
            ("Permissions", "The change in access could not be verified."),
        ]
    );
}

#[test]
fn additional_facts_cannot_mask_an_unknown_decision_or_a_missing_comparison() {
    for row in [
        json!({"label":"Notifies", "value":"Fonsos", "grant":true}),
        json!({"label":"Settings", "value":"\u{200b}"}),
        json!({"label":"Unknown", "value":"Fonsos"}),
        json!({"label":"Settings"}),
    ] {
        let review = changed("cto-pair.json", "prepare-cto", |r| {
            r["sections"][0]["facts"][1]["flow"]["extra"] = json!([row]);
        });
        assert!(
            review
                .assessment()
                .blockers
                .iter()
                .any(|b| matches!(b, Blocker::UnrecognizedFact { .. }))
        );
        assert_eq!(applies(&review), 0);
    }
    access_unchecked(|r| {
        let flow = &mut r["sections"][0]["facts"][0]["flow"];
        flow["extra"] = json!([{"label":"Notifies", "value":"Fonsos"}]);
        flow.as_object_mut().unwrap().remove("update");
    });
}

/// The recorded update reviews, by recording and case.
const UPDATES: [(&str, &str); 3] = [
    ("states.json", "prepare-update"),
    ("states.json", "replace-update"),
    ("phone.json", "phone-prepare-board-tidy-update"),
];

#[test]
fn flow_updates_can_be_approved_only_after_a_positive_comparison() {
    for (name, case) in UPDATES {
        let reviewed = compared_flow(name, case);
        let assessment = reviewed.assessment();
        assert_eq!(assessment.blockers, [], "{name}: {case}");
        let root = assessment.line(BOARD_TIDY).unwrap();
        assert_eq!(
            root.change,
            Some(FleetChange::Updated {
                from: "1.0.0".into()
            })
        );
        assert_eq!(root.change.as_ref().unwrap().words(), "Updated from 1.0.0");
        // The flow's module calls it `added`, and counts its own revision
        // from 1; neither is the fleet's word, and neither is compared.
        let fact = match &reviewed.review().sections[0].body {
            crate::wire::projects::review::SectionBody::Facts(facts) => &facts[0],
            other => panic!("{other:?}"),
        };
        assert_eq!(fact.status.as_deref(), Some("added"));
        let card = assessment.cards().next().unwrap();
        assert_eq!(card.change, root.change);
        assert_eq!(card.access, Some(Access::NoChange));
        assert_eq!(assessment.used_by_total, Some(0));
        assert_eq!(assessment.comparable.len(), 1);
        assert_eq!(applies(&reviewed), 1, "{name}: {case}");
    }
}

#[test]
fn a_plain_package_update_can_be_approved() {
    let reviewed = reviewed("compare.json", "prepare-update");
    assert_eq!(reviewed.assessment().blockers, []);
    assert_eq!(reviewed.assessment().cards().count(), 0);
    assert_eq!(applies(&reviewed), 1);
}

/// The recorded update reviews with `change` made to each: read-only,
/// saying what changes in access couldn't be checked, and never showing the
/// flow as changing nothing.
fn access_unchecked(change: impl Fn(&mut Value)) {
    for (name, case) in UPDATES {
        let reviewed = changed(name, case, |r| {
            with_flow_comparison(r);
            change(r)
        });
        assert!(
            blocked(&reviewed, &Blocker::AccessUnchecked(BOARD_TIDY.into())),
            "{name}: {case}: {:?}",
            reviewed.assessment().blockers
        );
        assert_eq!(
            Blocker::AccessUnchecked(BOARD_TIDY.into()).words(),
            ACCESS_UNCHECKED
        );
        let card = reviewed.assessment().cards().next().unwrap();
        assert_eq!(card.access, Some(Access::Unchecked), "{name}: {case}");
        assert_eq!(applies(&reviewed), 0, "{name}: {case}");
    }
}

#[test]
fn an_update_with_an_unrecognized_use_cant_be_approved() {
    access_unchecked(|review| {
        review["update"]["used_by"] = json!([{"agent_id": "agent_5f00000000000001"}]);
        review["update"]["used_by_total"] = json!(1);
    });
}

#[test]
fn the_service_caps_the_names_not_the_use_count_or_the_access_review() {
    for route in ["app", "phone"] {
        for (case, count) in [("two-users", 2), ("clipped-users", 257)] {
            let mut reviewed = compared_flow("in-use.json", &format!("{route}-prepare-{case}"));
            let assessment = reviewed.assessment();
            let update = reviewed.review().update.as_ref().unwrap();
            assert_eq!(update.used_by.len(), count.min(256) as usize);
            assert_eq!(update.truncated, count == 257);
            assert_eq!(assessment.used_by_total, Some(count));
            assert_eq!(assessment.blockers, [], "{route}: {case}");
            assert_eq!(
                assessment.cards().next().unwrap().access,
                Some(Access::NoChange)
            );
            assert_eq!(applies(&reviewed), 1);
            if count == 257 {
                let name = format!("{route}-compare-{case}");
                let asked = reviewed.open_comparison(BOARD_TIDY).unwrap();
                assert_eq!(body(&asked.request), request("in-use.json", &name));
                reviewed.comparison_answered(
                    &here(),
                    asked.ticket,
                    compare_reply(result("in-use.json", &name)),
                );
                let Disclosure::Shown(diff) = reviewed.comparison(BOARD_TIDY) else {
                    panic!("missing comparison")
                };
                assert_eq!(diff.used_by_total, 257);
                assert!(diff.truncated && diff.uses_truncated);
                assert_eq!(applies(&reviewed), 1);
            }
        }
    }
}

#[test]
fn an_inconsistent_use_list_never_authorizes_an_update() {
    for fault in [
        "wrong package",
        "duplicate",
        "extra",
        "unrecognized",
        "short",
    ] {
        let reviewed = changed("in-use.json", "app-prepare-two-users", |review| {
            with_flow_comparison(review);
            let rows = &mut review["update"]["used_by"];
            match fault {
                "wrong package" => rows[0]["package"] = json!("@example/not-changed"),
                "duplicate" => rows[1] = rows[0].clone(),
                "extra" => rows[0]["user"]["choice"] = json!(true),
                "unrecognized" => rows[0]["detach"] = json!("new-kind"),
                "short" => {
                    rows.as_array_mut().unwrap().pop();
                }
                _ => unreachable!(),
            }
        });
        assert!(
            blocked(&reviewed, &Blocker::AccessUnchecked(BOARD_TIDY.into())),
            "{fault}"
        );
        assert_eq!(applies(&reviewed), 0);
    }
}

#[test]
fn an_update_whose_uses_are_cut_short_or_miscounted_cant_be_approved() {
    access_unchecked(|review| review["update"]["truncated"] = json!(true));
    access_unchecked(|review| review["update"]["used_by_total"] = json!(3));
}

#[test]
fn an_update_whose_flow_lists_access_changes_cant_be_approved() {
    access_unchecked(|review| {
        review["sections"][0]["facts"][0]["flow"]["update"]["rows"] =
            json!([{"label": "Can change", "before": "Nothing", "after": "Releases room"}]);
    });
    access_unchecked(|review| {
        review["sections"][0]["facts"][0]["flow"]["update"]["changes"] =
            json!({"can_change": ["Releases room"]});
    });
}

#[test]
fn an_update_missing_its_access_facts_cant_be_approved() {
    access_unchecked(|review| {
        review["sections"][0]["facts"][0]["flow"]
            .as_object_mut()
            .unwrap()
            .remove("update");
    });
    access_unchecked(|review| {
        review.as_object_mut().unwrap().remove("update");
    });
}

#[test]
fn an_update_review_answering_an_add_isnt_this_openings() {
    let mut opening = opened("states.json", "prepare-update");
    opening.operation = Operation::Add;
    let reviewed = Reviewed::new(
        opening,
        &here(),
        decoded(&answer("states.json", "prepare-update")),
    );
    assert!(blocked(
        &reviewed,
        &Blocker::NotThisOpening(Binding::Operation)
    ));
    assert_eq!(applies(&reviewed), 0);
}

#[test]
fn an_update_whose_versions_contradict_its_status_cant_be_approved() {
    for change in [
        // No version it moves from.
        (|review: &mut Value| {
            review["packages"][0]
                .as_object_mut()
                .unwrap()
                .remove("from_version");
        }) as fn(&mut Value),
        // From the version it moves to.
        |review| review["packages"][0]["from_version"] = json!("2.0.0"),
    ] {
        let reviewed = changed("states.json", "prepare-update", change);
        assert!(blocked(&reviewed, &Blocker::Versions(BOARD_TIDY.into())));
        assert_eq!(reviewed.assessment().line(BOARD_TIDY).unwrap().change, None);
        assert_eq!(applies(&reviewed), 0);
    }
    // An added package naming a version it moves from.
    let reviewed = changed("cto-pair.json", "prepare-cto", |review| {
        review["packages"][1]["from_version"] = json!("0.9.0");
    });
    assert!(blocked(
        &reviewed,
        &Blocker::Versions("@example/flow-remind-at".into())
    ));
    assert_eq!(applies(&reviewed), 0);
}
