use serde_json::{Value, json};

use super::*;
use crate::wire::projects::update_check::installed_reply;

const AVAILABLE: &str =
    include_str!("../../../../../../../fixtures/catalog-installed-v1/update-available.json");
const CHECK: &str =
    include_str!("../../../../../../../fixtures/catalog-installed-v1/update-check.json");

#[test]
fn the_recorded_dependency_offer_does_not_survive_an_incompatible_release() {
    let responses = fixture!("catalog-installed-v1/dependency-updates.json");
    let fits = Projection::from_read(
        recorded(responses, "flow-patch-fits"),
        stamp(1),
        Freshness::Current,
    );
    let patch = choice(&fits, "@example/flow-board");
    assert_eq!(patch.to, "1.0.1");
    assert_eq!(patch.approval_here, Some(ApprovalHere::Needed));
    assert!(row(&fits, "@example/persona-board").choice().is_none());
    let excluded = Projection::from_read(
        recorded(responses, "flow-major-excluded"),
        stamp(2),
        Freshness::Current,
    );
    assert_eq!(excluded.rows().len(), 2);
    assert_eq!(
        excluded.coverage(),
        Coverage::Complete {
            checked_at_ms: 600700
        }
    );
    assert!(excluded.rows().iter().all(|r| r.choice().is_none()));
    assert!(!excluded.revalidate(patch));
}

#[test]
fn a_dependency_can_take_a_compatible_patch_without_changing_its_parent() {
    let name = "@example/flow-board";
    let mut flow = root(name, "flow");
    flow.as_object_mut().unwrap().remove("selected");
    flow["update"] = json!({"version":"1.0.1", "approval_here":"needed"});
    let mut persona = root("@example/persona-board", "persona");
    persona.as_object_mut().unwrap().remove("update");
    let fits = project(vec![flow.clone(), persona.clone()]);
    let patch = choice(&fits, name);
    assert_eq!(patch.to, "1.0.1");
    assert_eq!(patch.approval_here, Some(ApprovalHere::Needed));
    assert!(fits.rows()[1].choice().is_none());

    flow.as_object_mut().unwrap().remove("update");
    let excluded = project(vec![flow, persona]);
    assert!(excluded.rows().iter().all(|r| r.choice().is_none()));
    assert!(!excluded.revalidate(patch));
    assert_eq!(
        excluded.coverage(),
        Coverage::Complete { checked_at_ms: 700 }
    );
}

fn stamp(accepted_read: u64) -> DiscoveryStamp {
    DiscoveryStamp {
        generation: 1,
        target: "local-computer".into(),
        accepted_read,
    }
}

fn snapshot(reply: &Value) -> Snapshot {
    installed_reply(&serde_json::to_vec(reply).unwrap()).unwrap()
}

fn synthetic_snapshot(result: Value) -> Snapshot {
    snapshot(&json!({"result": result}))
}

fn recorded(recording: &str, case: &str) -> Snapshot {
    let recordings: Vec<Value> = serde_json::from_str(recording).unwrap();
    let record = recordings
        .iter()
        .find(|record| record["case"] == case)
        .unwrap();
    snapshot(&record["reply"])
}

fn reported(rows: Vec<Value>) -> Snapshot {
    synthetic_snapshot(
        json!({"packages": rows, "updates": {"checked_at_ms": 700, "complete": true}}),
    )
}

fn project(rows: Vec<Value>) -> Projection {
    Projection::from_read(reported(rows), stamp(1), Freshness::Current)
}

fn root(name: &str, kind: &str) -> Value {
    json!({
        "name": name, "kind": kind, "version": "1.0.0", "here": "active",
        "pinned": true, "selected": true, "publisher": {"scope": "@example"},
        "used_by": {"agents": [], "projects": []}, "update": {"version": "2.0.0"},
    })
}

fn row<'a>(projection: &'a Projection, package: &str) -> &'a Row {
    projection
        .rows()
        .iter()
        .find(|row| row.inventory.name.as_deref() == Some(package))
        .unwrap()
}

fn choice<'a>(projection: &'a Projection, package: &str) -> &'a Choice {
    row(projection, package).choice().unwrap()
}

#[test]
fn recorded_offers_keep_inventory_order_and_replace_or_remove_the_old_choice() {
    use ApprovalHere::Needed;
    let before = Projection::from_read(
        recorded(AVAILABLE, "before-poll"),
        stamp(1),
        Freshness::Current,
    );
    assert_eq!(before.coverage(), Coverage::Unknown);
    assert!(
        before
            .rows()
            .iter()
            .all(|row| row.inventory.offer.is_none())
    );

    // Older inventories included offers before they reported coverage.
    // Preserve the rows but never treat these as a completed check.
    let checked = |case, sequence| {
        let mut read = recorded(AVAILABLE, case);
        let unchecked = Projection::from_read(read.clone(), stamp(sequence), Freshness::Current);
        assert_eq!(unchecked.coverage(), Coverage::Unknown);
        assert!(unchecked.rows().iter().all(|row| row.choice().is_none()));
        read.status = Status::Reported {
            checked_at_ms: sequence,
            complete: true,
        };
        read
    };
    let verified =
        Projection::from_read(checked("verified-updates", 2), stamp(2), Freshness::Current);
    let choices: Vec<_> = verified
        .rows()
        .iter()
        .filter_map(|row| {
            let choice = row.choice()?;
            Some((
                choice.package.as_str(),
                choice.kind,
                choice.from.as_str(),
                choice.to.as_str(),
                row.inventory.approval_here,
                choice.approval_here,
            ))
        })
        .collect();
    assert_eq!(
        choices,
        [
            (
                "@cortexkit/maintained",
                Kind::Skill,
                "1.0.0",
                "2.0.0",
                None,
                None
            ),
            (
                "@example/approved-update",
                Kind::Skill,
                "1.0.0",
                "2.0.0",
                Some(Needed),
                None
            ),
            (
                "@example/available-fallback",
                Kind::Skill,
                "1.0.0",
                "2.0.0",
                Some(Needed),
                Some(Needed)
            ),
            (
                "@example/brings-dependency",
                Kind::Plugin,
                "1.0.0",
                "2.0.0",
                Some(Needed),
                Some(Needed)
            ),
            (
                "@example/maintained",
                Kind::Skill,
                "1.0.0",
                "2.0.0",
                Some(Needed),
                Some(Needed)
            ),
        ]
    );
    let original = choice(&verified, "@example/maintained");
    assert_eq!(verified.coverage(), Coverage::Complete { checked_at_ms: 2 });
    assert!(verified.revalidate(original));

    let newer = Projection::from_read(checked("newer-release", 3), stamp(3), Freshness::Current);
    let replacement = choice(&newer, "@example/maintained");
    assert_eq!((&*replacement.from, &*replacement.to), ("1.0.0", "3.0.0"));
    assert!(!newer.revalidate(original));
    assert!(newer.revalidate(replacement));

    let unreadable = Projection::from_read(
        checked("registry-unreadable", 4),
        stamp(4),
        Freshness::Current,
    );
    assert!(!unreadable.revalidate(replacement));
    let lost = row(&unreadable, "@example/maintained");
    assert_eq!(lost.inventory.version.as_deref(), Some("1.0.0"));
    assert!(lost.inventory.offer.is_none());
    for view in [&before, &verified, &newer, &unreadable] {
        for package in [
            "@example/keeps-dependency",
            "@example/shared-dependency",
            "@example/locked-conflict",
        ] {
            assert!(row(view, package).inventory.offer.is_none(), "{package}");
        }
    }
}

#[test]
fn recorded_coverage_is_independent_of_offers_and_replaced_at_the_same_time() {
    let first = Projection::from_read(
        recorded(CHECK, "complete-with-offer"),
        stamp(1),
        Freshness::Current,
    );
    let changed = Projection::from_read(
        recorded(CHECK, "root-added-after-check"),
        stamp(2),
        Freshness::Current,
    );
    assert_eq!(first.coverage(), Coverage::Complete { checked_at_ms: 700 });
    assert_eq!(
        changed.coverage(),
        Coverage::Incomplete { checked_at_ms: 700 }
    );
    let kept = choice(&changed, "@cortexkit/maintained");
    assert_eq!(kept.to, "2.0.0");
    assert!(changed.revalidate(kept));
    assert!(!changed.revalidate(choice(&first, "@cortexkit/maintained")));

    let empty = Projection::from_read(
        recorded(CHECK, "complete-no-offer"),
        stamp(3),
        Freshness::Current,
    );
    assert_eq!(
        empty.coverage(),
        Coverage::Complete {
            checked_at_ms: 600700
        }
    );
    assert!(empty.rows().iter().all(|row| row.inventory.offer.is_none()));

    let partial = Projection::from_read(
        recorded(CHECK, "incomplete-with-offer"),
        stamp(4),
        Freshness::Current,
    );
    assert_eq!(
        partial.coverage(),
        Coverage::Incomplete {
            checked_at_ms: 1200700
        }
    );
    assert_eq!(partial.failures().len(), 4);
    assert_eq!(partial.failures()[0].reason.as_deref(), Some("unreachable"));
    assert_eq!(partial.failures()[3].scope.as_deref(), Some("@retired"));
    assert_eq!(choice(&partial, "@cortexkit/maintained").to, "2.0.0");
}

#[test]
fn an_explicitly_chosen_dependency_keeps_its_choice_beside_an_older_unpinned_copy() {
    let mut selected = root("@example/root", "flow");
    selected["required_by"] = json!(["@example/parent"]);
    let mut previous = selected.clone();
    previous["version"] = json!("0.9.0");
    previous["pinned"] = json!(false);
    for field in ["required_by", "selected", "update"] {
        previous.as_object_mut().unwrap().remove(field);
    }
    for rows in [
        vec![previous.clone(), selected.clone()],
        vec![selected, previous],
    ] {
        let projection = project(rows);
        assert_eq!(
            projection.coverage(),
            Coverage::Complete { checked_at_ms: 700 }
        );
        let choices: Vec<_> = projection.rows().iter().filter_map(Row::choice).collect();
        assert_eq!(choices.len(), 1);
        assert_eq!((&*choices[0].from, &*choices[0].to), ("1.0.0", "2.0.0"));
    }
}

#[test]
fn offer_approval_is_independent_of_the_installed_marker_and_versions_are_not_ranked() {
    let mut package = root("@example/package", "skill");
    package["version"] = json!("3.0.0");
    package["title"] = json!("Signed Project Memory");
    package["update"]["approval_here"] = json!("needed");
    let projection = project(vec![package]);
    let projected = &projection.rows()[0];
    let choice = projected.choice().unwrap();
    assert_eq!(choice.kind, Kind::Skill);
    assert_eq!((&*choice.from, &*choice.to), ("3.0.0", "2.0.0"));
    assert_eq!(choice.approval_here, Some(ApprovalHere::Needed));
    assert_eq!(projected.inventory.approval_here, None);
    assert_eq!(
        projected.label().as_deref(),
        Some("Signed Project Memory · @example")
    );
}

#[test]
fn a_rejected_same_name_pin_still_blocks_the_choice_but_not_unrelated_offers() {
    let mut rejected = root("@example/conflict", "skill");
    rejected["version"] = json!("0.9.0");
    rejected["approval_here"] = Value::Null;
    let projection = project(vec![
        root("@example/conflict", "skill"),
        rejected,
        root("@example/unrelated", "persona"),
    ]);
    let rows = projection.rows();
    assert!(rows[1].inventory.installed.is_none());
    assert_eq!(rows[1].inventory.pinned, Some(true));
    assert_eq!(rows[1].inventory.selected, Some(true));
    assert!(
        rows[0].choice().is_none(),
        "a rejected same-name pin still conflicts with the readable pin"
    );
    assert!(rows[1].choice().is_none());
    for row in rows {
        assert_eq!(row.inventory.offer.as_ref().unwrap().version, "2.0.0");
    }
    assert_eq!(
        choice(&projection, "@example/unrelated").kind,
        Kind::Persona
    );
    assert_eq!(
        projection.coverage(),
        Coverage::Incomplete { checked_at_ms: 700 }
    );
}

#[test]
fn ambiguous_groups_cannot_select_even_when_only_one_offer_decodes() {
    let name = "@example/ambiguous";
    let selected = root(name, "skill");
    let mut previous = root(name, "skill");
    previous["version"] = json!("0.9.0");
    previous["pinned"] = json!(false);
    previous.as_object_mut().unwrap().remove("selected");
    previous.as_object_mut().unwrap().remove("update");

    let mut second_pin = root(name, "skill");
    second_pin["version"] = json!("0.9.0");
    second_pin["update"] = json!({"version": false});
    let mut different_kind = previous.clone();
    different_kind["kind"] = json!("flow");
    let mut duplicate_version = previous.clone();
    duplicate_version["version"] = json!("1.0.0");
    let mut third = previous.clone();
    third["version"] = json!("0.8.0");

    for (case, mut group) in [
        ("two pins", vec![second_pin]),
        ("differing kind", vec![different_kind]),
        ("duplicate version", vec![duplicate_version]),
        ("three rows", vec![previous, third]),
    ] {
        group.insert(0, selected.clone());
        group.push(root("@example/unrelated", "skill"));
        let projection = project(group);
        assert_eq!(
            projection.coverage(),
            Coverage::Incomplete { checked_at_ms: 700 },
            "{case}"
        );
        assert!(
            projection
                .rows()
                .iter()
                .filter(|row| row.inventory.name.as_deref() == Some(name))
                .all(|row| row.choice().is_none()),
            "{case}"
        );
        assert_eq!(
            row(&projection, name)
                .inventory
                .offer
                .as_ref()
                .unwrap()
                .version,
            "2.0.0",
            "{case}"
        );
        assert_eq!(
            choice(&projection, "@example/unrelated").to,
            "2.0.0",
            "{case}"
        );
    }
}

#[test]
fn pinned_dependencies_use_verified_offers_but_not_ambiguous_or_removed_rows() {
    let name = "@example/not-chosen";
    let mut unknown_graph = root(name, "skill");
    unknown_graph.as_object_mut().unwrap().remove("selected");
    let mut dependent = unknown_graph.clone();
    dependent["required_by"] = json!(["@example/parent"]);
    let mut removing = unknown_graph.clone();
    removing["pinned"] = json!(false);
    let mut unclear = root(name, "skill");
    unclear.as_object_mut().unwrap().remove("here");

    let mut invalid = unknown_graph.clone();
    invalid["selected"] = json!(false);
    for row_value in [unknown_graph, dependent] {
        let projection = project(vec![row_value, root("@example/unrelated", "skill")]);
        assert_eq!(choice(&projection, name).to, "2.0.0");
        assert_eq!(
            projection.coverage(),
            Coverage::Complete { checked_at_ms: 700 }
        );
        assert_eq!(choice(&projection, "@example/unrelated").to, "2.0.0");
    }
    for row_value in [invalid, removing, unclear] {
        let projection = project(vec![row_value, root("@example/unrelated", "skill")]);
        let projected = row(&projection, name);
        assert!(projected.inventory.installed.is_some());
        assert!(projected.inventory.offer.is_some());
        assert!(projected.choice().is_none());
        assert_eq!(
            projection.coverage(),
            Coverage::Incomplete { checked_at_ms: 700 }
        );
        assert_eq!(choice(&projection, "@example/unrelated").to, "2.0.0");
    }
}

#[test]
fn malformed_offers_remain_visible_as_rows_without_hiding_unaffected_offers() {
    for update in [
        Value::Null,
        json!({"version": "1.0.0"}),
        json!({"version": "2.0.0", "approval_here": null}),
    ] {
        let mut malformed = root("@example/malformed", "skill");
        malformed["update"] = update;
        let projection = project(vec![malformed, root("@example/unrelated", "skill")]);
        assert_eq!(
            projection.coverage(),
            Coverage::Incomplete { checked_at_ms: 700 }
        );
        let malformed = row(&projection, "@example/malformed");
        assert!(malformed.inventory.installed.is_some());
        assert!(malformed.inventory.offer_invalid);
        assert!(malformed.inventory.offer.is_none());
        assert!(malformed.choice().is_none());
        assert_eq!(choice(&projection, "@example/unrelated").to, "2.0.0");
    }
}

#[test]
fn all_known_pack_roles_can_open_review_and_unknown_kinds_downgrade_coverage() {
    let mut rows = vec![];
    for role in [Some("base"), Some("agent"), Some("project"), None] {
        let name = format!("@example/{}", role.unwrap_or("unknown-role"));
        let mut pack = root(&name, "memory-profile");
        if let Some(role) = role {
            pack["memory_profile"] =
                json!({"role": role, "serves": [], "default_for": [], "summary": "Fixture"});
        }
        rows.push(pack);
    }
    let reviewable = [
        ("skill", Kind::Skill),
        ("flow", Kind::Flow),
        ("persona", Kind::Persona),
        ("plugin", Kind::Plugin),
        ("ability", Kind::Ability),
    ];
    for (kind, _) in reviewable {
        rows.push(root(&format!("@example/{kind}"), kind));
    }

    let known = project(rows.clone());
    assert_eq!(known.coverage(), Coverage::Complete { checked_at_ms: 700 });
    for role in ["base", "agent", "project"] {
        let memory = row(&known, &format!("@example/{role}"));
        assert_eq!(memory.inventory.offer.as_ref().unwrap().version, "2.0.0");
        let choice = memory.choice().unwrap();
        assert_eq!(choice.to, "2.0.0");
        assert_eq!(choice.package, format!("@example/{role}"));
        assert!(known.revalidate(choice));
    }
    let missing = row(&known, "@example/unknown-role");
    assert_eq!(missing.inventory.offer.as_ref().unwrap().version, "2.0.0");
    assert!(missing.choice().is_none());
    for (kind, choice_kind) in reviewable {
        assert_eq!(
            choice(&known, &format!("@example/{kind}")).kind,
            choice_kind
        );
    }

    rows.push(root("@example/unknown", "future-kind"));
    let unknown = project(rows);
    assert_eq!(
        unknown.coverage(),
        Coverage::Incomplete { checked_at_ms: 700 }
    );
    assert_eq!(choice(&unknown, "@example/ability").kind, Kind::Ability);
    let display = row(&unknown, "@example/unknown");
    assert_eq!(display.inventory.kind.as_deref(), Some("future-kind"));
    assert_eq!(display.inventory.offer.as_ref().unwrap().version, "2.0.0");
    assert!(display.choice().is_none());
}

#[test]
fn unclassified_packs_stay_display_only_and_only_current_pins_count_for_coverage() {
    let name = "@example/memory";
    let mut unknown_graph = root(name, "memory-profile");
    unknown_graph.as_object_mut().unwrap().remove("selected");
    let mut dependency = unknown_graph.clone();
    dependency["required_by"] = json!(["@example/parent"]);
    let mut removing = unknown_graph.clone();
    removing["pinned"] = json!(false);
    let mut previous = removing.clone();
    previous["version"] = json!("0.9.0");
    let mut selected = root(name, "memory-profile");
    selected.as_object_mut().unwrap().remove("update");

    let mut coverage = Vec::new();
    for (placement, offer_row, current_pin) in [
        ("unknown graph", unknown_graph, None),
        ("dependency", dependency, None),
        ("removing", removing, None),
        ("previous copy", previous, Some(selected)),
    ] {
        let mut rows = vec![offer_row, root("@example/unrelated", "skill")];
        rows.extend(current_pin);
        let projection = project(rows);
        let offered = row(&projection, name);
        assert!(offered.inventory.installed.is_some(), "{placement}");
        assert_eq!(offered.inventory.offer.as_ref().unwrap().version, "2.0.0");
        assert!(offered.choice().is_none(), "{placement}");
        assert_eq!(choice(&projection, "@example/unrelated").to, "2.0.0");
        coverage.push((placement, projection.coverage()));
    }

    let incomplete = Coverage::Incomplete { checked_at_ms: 700 };
    assert_eq!(
        coverage,
        [
            ("unknown graph", Coverage::Complete { checked_at_ms: 700 }),
            ("dependency", Coverage::Complete { checked_at_ms: 700 }),
            ("removing", incomplete),
            ("previous copy", incomplete),
        ],
        "every memory offer must belong to the current pin"
    );
}

#[test]
fn revalidation_requires_every_offer_field_and_the_latest_accepted_read_stamp() {
    let name = "@example/package";
    let inventory = reported(vec![root(name, "skill")]);
    let first = Projection::from_read(inventory.clone(), stamp(1), Freshness::Current);
    let latest = Projection::from_read(inventory, stamp(2), Freshness::Current);
    let current = choice(&latest, name).clone();
    assert_eq!(latest.stamp(), &stamp(2));
    assert!(
        !latest.revalidate(choice(&first, name)),
        "a byte-identical reread still replaces the stamp"
    );
    assert!(latest.revalidate(&current));
    for (field, changed) in [
        (
            "package",
            Choice {
                package: "@example/another".into(),
                ..current.clone()
            },
        ),
        (
            "kind",
            Choice {
                kind: Kind::Flow,
                ..current.clone()
            },
        ),
        (
            "installed version",
            Choice {
                from: "0.9.0".into(),
                ..current.clone()
            },
        ),
        (
            "offered version",
            Choice {
                to: "3.0.0".into(),
                ..current.clone()
            },
        ),
        (
            "offer approval",
            Choice {
                approval_here: Some(ApprovalHere::Needed),
                ..current.clone()
            },
        ),
        (
            "generation",
            Choice {
                stamp: DiscoveryStamp {
                    generation: 2,
                    ..current.stamp.clone()
                },
                ..current.clone()
            },
        ),
        (
            "target",
            Choice {
                stamp: DiscoveryStamp {
                    target: "another-computer".into(),
                    ..current.stamp.clone()
                },
                ..current.clone()
            },
        ),
    ] {
        assert!(!latest.revalidate(&changed), "matched the wrong {field}");
    }
}

#[test]
fn invalidation_and_refusal_keep_the_offer_but_revoke_the_choice() {
    let name = "@example/package";
    let mut projection = project(vec![root(name, "flow")]);
    let old = choice(&projection, name).clone();
    assert!(projection.revalidate(&old));

    // Invalidation keeps the previous inventory while a reread is pending or refused.
    for _ in 0..2 {
        projection.invalidate();
        assert_eq!(projection.coverage(), Coverage::Unknown);
        assert_eq!(projection.stamp(), &stamp(1));
        assert_eq!(
            row(&projection, name)
                .inventory
                .offer
                .as_ref()
                .unwrap()
                .version,
            "2.0.0"
        );
        assert!(row(&projection, name).choice().is_none());
        assert!(!projection.revalidate(&old));
    }

    projection = Projection::from_read(
        reported(vec![root(name, "flow")]),
        stamp(2),
        Freshness::Current,
    );
    assert!(projection.revalidate(choice(&projection, name)));
    assert!(!projection.revalidate(&old));
}

#[test]
fn unverified_reads_replace_rows_without_making_their_offers_current() {
    let name = "@example/package";
    let original = project(vec![root(name, "skill")]);
    let mut package = root(name, "skill");
    package["update"]["version"] = json!("3.0.0");
    for (case, input, freshness) in [
        (
            "regressed",
            json!({"packages": [package], "updates": {"checked_at_ms": 600, "complete": true}}),
            Freshness::Unverified,
        ),
        (
            "disappeared",
            json!({"packages": [package]}),
            Freshness::Unverified,
        ),
        (
            "invalid",
            json!({"packages": [package], "updates": null}),
            Freshness::Current,
        ),
    ] {
        let projection = Projection::from_read(synthetic_snapshot(input), stamp(2), freshness);
        assert_eq!(projection.coverage(), Coverage::Unknown, "{case}");
        assert_eq!(projection.stamp(), &stamp(2), "{case}");
        assert_eq!(
            row(&projection, name)
                .inventory
                .offer
                .as_ref()
                .unwrap()
                .version,
            "3.0.0",
            "{case}"
        );
        assert!(row(&projection, name).choice().is_none(), "{case}");
        assert!(!projection.revalidate(choice(&original, name)), "{case}");
    }
    let verified = Projection::from_read(reported(vec![package]), stamp(3), Freshness::Current);
    assert_eq!(
        verified.coverage(),
        Coverage::Complete { checked_at_ms: 700 }
    );
    assert_eq!(choice(&verified, name).to, "3.0.0");
}

/// Why an offer would or would not install on its own is read beside the
/// offer. Whatever it says, or however it is malformed, the offer, both
/// approval markers, the choice and coverage stay those of the same offer
/// without it. Every shape that is not a known reason, a waiting period or
/// `automatic: true` alone reads as needing a person, never as eligible.
#[test]
fn automatic_metadata_never_changes_the_offer_its_choice_or_coverage() {
    use crate::wire::projects::automatic::Eligibility::{
        self, After, Eligible, NeedsPerson as Malformed,
    };

    let name = "@example/package";
    let mut control = root(name, "skill");
    control["update"]["approval_here"] = json!("needed");
    let base = project(vec![control.clone()]);
    let want = &base.rows()[0];
    assert_eq!(want.inventory.eligibility, Some(Eligibility::Unclassified));
    assert!(want.choice().is_some(), "the control offer can be chosen");
    assert_eq!(base.coverage(), Coverage::Complete { checked_at_ms: 700 });

    let reasons = [
        ("major", Eligibility::Major),
        ("publisher", Eligibility::Publisher),
        ("asks", Eligibility::Access),
        ("picks", Eligibility::Choices),
        ("needs", Eligibility::Connection),
        ("removes", Eligibility::Removal),
        ("tried", Eligibility::Tried),
        ("review_incomplete", Eligibility::Incomplete),
    ];
    let too_new = After;
    let mut cases = vec![
        (json!({"automatic": true}), Eligible),
        (
            json!({"manual_reason": "too_new", "automatic_after_ms": 0}),
            too_new(0),
        ),
        (
            json!({"manual_reason": "too_new", "automatic_after_ms": 100}),
            too_new(100),
        ),
        (
            json!({"manual_reason": "too_new", "automatic_after_ms": i64::MAX}),
            too_new(i64::MAX),
        ),
        // A reason this app doesn't know still waits for a person.
        (json!({"manual_reason": "later"}), Malformed),
        // Malformed: `automatic` is only ever true, and alone.
        (json!({"automatic": false}), Malformed),
        (json!({"automatic": "true"}), Malformed),
        (json!({"automatic": null}), Malformed),
        (json!({"automatic": 1}), Malformed),
        (
            json!({"automatic": true, "manual_reason": "major"}),
            Malformed,
        ),
        (
            json!({"automatic": true, "manual_reason": "later"}),
            Malformed,
        ),
        (json!({"automatic": true, "manual_reason": null}), Malformed),
        (json!({"automatic": true, "manual_reason": 7}), Malformed),
        (
            json!({"automatic": true, "automatic_after_ms": 100}),
            Malformed,
        ),
        (
            json!({"automatic": false, "manual_reason": "major"}),
            Malformed,
        ),
        // Malformed: a reason is a word.
        (json!({"manual_reason": null}), Malformed),
        (json!({"manual_reason": 7}), Malformed),
        (json!({"manual_reason": true}), Malformed),
        (json!({"manual_reason": ""}), Malformed),
        (json!({"manual_reason": "  "}), Malformed),
        // Malformed: only a waiting period has an end.
        (json!({"manual_reason": "too_new"}), Malformed),
        (
            json!({"manual_reason": "too_new", "automatic_after_ms": null}),
            Malformed,
        ),
        (
            json!({"manual_reason": "too_new", "automatic_after_ms": -1}),
            Malformed,
        ),
        (
            json!({"manual_reason": "too_new", "automatic_after_ms": 1.5}),
            Malformed,
        ),
        (
            json!({"manual_reason": "too_new", "automatic_after_ms": "100"}),
            Malformed,
        ),
        (
            json!({"manual_reason": "too_new", "automatic_after_ms": 9_223_372_036_854_775_808_u64}),
            Malformed,
        ),
        (
            json!({"manual_reason": "later", "automatic_after_ms": 100}),
            Malformed,
        ),
        (json!({"automatic_after_ms": 100}), Malformed),
    ];
    for (reason, expected) in reasons {
        cases.push((json!({ "manual_reason": reason }), expected));
        cases.push((
            json!({ "manual_reason": reason, "automatic_after_ms": 100 }),
            Malformed,
        ));
    }

    for (fields, expected) in cases {
        let mut package = control.clone();
        for (key, value) in fields.as_object().unwrap() {
            package["update"][key] = value.clone();
        }
        let projection = project(vec![package]);
        let got = &projection.rows()[0];
        assert_eq!(got.inventory.eligibility, Some(expected), "{fields}");
        assert_eq!(got.inventory.offer, want.inventory.offer, "{fields}");
        assert_eq!(
            got.inventory.approval_here, want.inventory.approval_here,
            "{fields}"
        );
        assert_eq!(
            got.inventory.offer_invalid, want.inventory.offer_invalid,
            "{fields}"
        );
        assert_eq!(got.choice(), want.choice(), "{fields}");
        assert_eq!(projection.coverage(), base.coverage(), "{fields}");
    }
}

/// The switch is shared by every computer and never decides which offers
/// are current or chosen.
#[test]
fn the_automatic_updates_switch_leaves_the_projection_unchanged() {
    let rows = json!([root("@example/package", "skill")]);
    let updates = json!({"checked_at_ms": 700, "complete": true});
    let without = Projection::from_read(
        synthetic_snapshot(json!({"packages": rows, "updates": updates})),
        stamp(1),
        Freshness::Current,
    );
    for switch in [
        json!({"log_position": 0, "on": false}),
        json!({"changed_at_ms": 100, "changed_on": "a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0", "log_position": 7, "on": true}),
        json!({"log_position": 0, "on": true}),
    ] {
        let snapshot = synthetic_snapshot(
            json!({"packages": rows, "updates": updates, "auto_updates": switch}),
        );
        assert_eq!(
            Projection::from_read(snapshot, stamp(1), Freshness::Current),
            without,
            "{switch}"
        );
    }
}
