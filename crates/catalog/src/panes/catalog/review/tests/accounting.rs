//! Whether a review accounts for everything it changes, and is this
//! opening's: the outside publisher's recorded review, and copies of the
//! recorded reviews with one thing deleted, changed or added.

use super::*;
use crate::wire::projects::review::PackageRef;

const BOARD_TIDY: &str = "@example/flow-board-tidy";
const REMIND_AT: &str = "@example/flow-remind-at";
const CTO: &str = "@example/persona-cto";
const ALPHA: &str = "@cortexkit/alpha-skill";
const HELLO: &str = "@example/hello-skill";

/// The CTO review with `change` made to it.
fn cto(change: impl FnOnce(&mut Value)) -> Reviewed {
    changed("cto-pair.json", "prepare-cto", change)
}

/// Checks that `reviewed` is held back by `blocker`, says `words` for it,
/// and sends no apply.
fn assert_blocked(reviewed: &Reviewed, blocker: Blocker, words: &str) {
    assert!(
        blocked(reviewed, &blocker),
        "{blocker:?} not in {:?}",
        reviewed.assessment().blockers
    );
    assert_eq!(blocker.words(), words);
    assert!(!reviewed.assessment().approvable());
    assert_eq!(applies(reviewed), 0);
}

#[test]
fn an_outside_publishers_dependency_accounted_for_can_be_approved() {
    let reviewed = reviewed("outside-publisher.json", "prepare");
    let assessment = reviewed.assessment();
    assert_eq!(assessment.blockers, []);
    // Only the package the service certifies is CortexKit's; its
    // dependency keeps its own publisher.
    let origins: Vec<_> = assessment
        .packages
        .iter()
        .map(|line| (line.name.as_str(), line.origin.clone()))
        .collect();
    assert_eq!(
        origins,
        [
            (
                ALPHA,
                Origin {
                    scope: "@cortexkit".into(),
                    first_party: true
                }
            ),
            (
                HELLO,
                Origin {
                    scope: "@example".into(),
                    first_party: false
                }
            ),
        ]
    );
    assert_eq!(
        assessment.outside,
        [Outside {
            scope: "@example".into(),
            package: HELLO.into(),
            version: "1.0.0".into(),
        }]
    );
    assert_eq!(NOT_OURS, "Not published by CortexKit");
    // Approving it is one apply, which is where the computer's own check
    // happens; preparing asked nobody.
    assert_eq!(applies(&reviewed), 1);
    assert_eq!(
        opened("outside-publisher.json", "prepare")
            .prepare(None)
            .op(),
        Op::CatalogReviewPrepare
    );
}

#[test]
fn certification_as_cortexkits_own_is_never_inherited() {
    // The root alone loses its mark: the dependency doesn't take it from
    // anywhere, and now both are outside.
    let reviewed = changed("outside-publisher.json", "prepare", |review| {
        review["packages"][0]["publisher"]
            .as_object_mut()
            .unwrap()
            .remove("first_party");
    });
    let outside: Vec<_> = reviewed
        .assessment()
        .outside
        .iter()
        .map(|outside| outside.package.as_str())
        .collect();
    assert_eq!(outside, [ALPHA, HELLO]);
    assert_eq!(applies(&reviewed), 1);
}

#[test]
fn each_fleet_status_has_its_words_and_any_other_holds_approval() {
    let reviewed = changed("outside-publisher.json", "prepare", |review| {
        review["packages"][1]["status"] = json!("removed");
    });
    let words: Vec<_> = reviewed
        .assessment()
        .packages
        .iter()
        .map(|line| line.change.as_ref().map(FleetChange::words))
        .collect();
    assert_eq!(words, [Some("Added".into()), Some("Removed".into())]);
    assert_eq!(FleetChange::AlreadyInstalled.words(), "Already installed");

    let reviewed = changed("outside-publisher.json", "prepare", |review| {
        review["packages"][1]["status"] = json!("retired");
    });
    assert_blocked(
        &reviewed,
        Blocker::UnknownStatus {
            package: HELLO.into(),
            status: "retired".into(),
        },
        NOT_CHECKED,
    );
    assert_eq!(reviewed.assessment().line(HELLO).unwrap().change, None);
}

#[test]
fn a_review_the_service_calls_incomplete_cant_be_approved() {
    let reviewed = reviewed("states.json", "prepare-without-flow-consumer");
    assert_blocked(&reviewed, Blocker::Incomplete, NOT_CHECKED);
    assert_blocked(
        &reviewed,
        Blocker::Uncovered {
            package: BOARD_TIDY.into(),
            version: "1.0.0".into(),
        },
        NOT_CHECKED,
    );
}

#[test]
fn a_package_fact_or_script_deleted_from_the_review_holds_approval() {
    // remind-at's fleet row: its fact covers a package the review doesn't
    // list.
    let reviewed = cto(|review| {
        review["packages"].as_array_mut().unwrap().remove(1);
    });
    assert_blocked(
        &reviewed,
        Blocker::Unlisted {
            package: REMIND_AT.into(),
            version: "1.0.0".into(),
        },
        NOT_CHECKED,
    );

    // remind-at's fact: the package it adds is covered by nothing, and its
    // script by no flow.
    let reviewed = cto(|review| {
        review["sections"][0]["facts"]
            .as_array_mut()
            .unwrap()
            .remove(1);
    });
    assert_blocked(
        &reviewed,
        Blocker::Uncovered {
            package: REMIND_AT.into(),
            version: "1.0.0".into(),
        },
        NOT_CHECKED,
    );
    assert_blocked(
        &reviewed,
        Blocker::Script {
            source_ref: source_ref("<source-2>"),
            fault: ScriptFault::Unused,
        },
        MISMATCH,
    );

    // remind-at's script: its flow names one the review doesn't declare,
    // and its disclosure never opens.
    let mut reviewed = cto(|review| {
        review["sources"].as_array_mut().unwrap().remove(1);
    });
    assert_blocked(
        &reviewed,
        Blocker::Script {
            source_ref: source_ref("<source-2>"),
            fault: ScriptFault::Undeclared,
        },
        MISMATCH,
    );
    assert_eq!(reviewed.open_script(&source_ref("<source-2>")), None);

    // The persona's report: the persona it adds is covered by nothing.
    let reviewed = cto(|review| {
        review["sections"].as_array_mut().unwrap().remove(1);
    });
    assert_blocked(
        &reviewed,
        Blocker::Uncovered {
            package: CTO.into(),
            version: "1.0.0".into(),
        },
        NOT_CHECKED,
    );

    // A flow's script handle: the app's reader refuses the review.
    let mut json = answer("cto-pair.json", "prepare-cto");
    json["result"]["sections"][0]["facts"][1]["flow"]["source"]
        .as_object_mut()
        .unwrap()
        .remove("source_ref");
    assert!(matches!(
        review_reply(
            Op::CatalogReviewPrepare,
            Ok(serde_json::to_vec(&json).unwrap())
        ),
        Reply::Unreadable(Failure::Malformed(_))
    ));
}

#[test]
fn a_changed_version_holds_approval() {
    // A fact at another version covers a package the review doesn't list,
    // and leaves the one it does uncovered.
    let reviewed = cto(|review| {
        review["sections"][0]["facts"][1]["version"] = json!("1.0.1");
    });
    assert_blocked(
        &reviewed,
        Blocker::Unlisted {
            package: REMIND_AT.into(),
            version: "1.0.1".into(),
        },
        NOT_CHECKED,
    );
    assert_blocked(
        &reviewed,
        Blocker::Uncovered {
            package: REMIND_AT.into(),
            version: "1.0.0".into(),
        },
        NOT_CHECKED,
    );

    // A script declared for another version than its flow.
    let reviewed = cto(|review| review["sources"][1]["version"] = json!("1.0.1"));
    assert_blocked(
        &reviewed,
        Blocker::Script {
            source_ref: source_ref("<source-2>"),
            fault: ScriptFault::Disagrees,
        },
        MISMATCH,
    );

    // A report covering the persona at another version.
    let reviewed = cto(|review| {
        review["sections"][1]["packages"][0]["version"] = json!("1.0.1");
    });
    assert_blocked(
        &reviewed,
        Blocker::Unlisted {
            package: CTO.into(),
            version: "1.0.1".into(),
        },
        NOT_CHECKED,
    );

    // The persona itself at another version than the one chosen.
    let reviewed = cto(|review| review["packages"][2]["version"] = json!("1.0.1"));
    assert_blocked(
        &reviewed,
        Blocker::NotThisOpening(Binding::Version),
        NOT_CHECKED,
    );
}

#[test]
fn a_script_declared_otherwise_than_its_flow_names_it_holds_approval() {
    for (member, value) in [
        ("sha256", json!("0".repeat(64))),
        ("bytes", json!(76)),
        ("language", json!("python")),
        ("package", json!(BOARD_TIDY)),
    ] {
        let mut reviewed = cto(|review| review["sources"][1][member] = value);
        assert_blocked(
            &reviewed,
            Blocker::Script {
                source_ref: source_ref("<source-2>"),
                fault: ScriptFault::Disagrees,
            },
            MISMATCH,
        );
        assert_eq!(reviewed.open_script(&source_ref("<source-2>")), None);
    }

    // One script named by two flows, or declared twice.
    let reviewed = cto(|review| {
        review["sections"][0]["facts"][1]["flow"]["source"] =
            review["sections"][0]["facts"][0]["flow"]["source"].clone();
    });
    assert_blocked(
        &reviewed,
        Blocker::Script {
            source_ref: source_ref("<source-1>"),
            fault: ScriptFault::Shared,
        },
        MISMATCH,
    );
    let reviewed = cto(|review| {
        let again = review["sources"][1].clone();
        review["sources"].as_array_mut().unwrap().push(again);
    });
    assert_blocked(
        &reviewed,
        Blocker::Script {
            source_ref: source_ref("<source-2>"),
            fault: ScriptFault::DeclaredTwice,
        },
        MISMATCH,
    );
}

#[test]
fn a_malformed_section_holds_approval() {
    // A section with facts and text both: the app's reader refuses it.
    let mut json = answer("cto-pair.json", "prepare-cto");
    json["result"]["sections"][0]["text"] = json!("Adds two flows.");
    assert!(matches!(
        review_reply(
            Op::CatalogReviewPrepare,
            Ok(serde_json::to_vec(&json).unwrap())
        ),
        Reply::Unreadable(Failure::Malformed(_))
    ));

    let basal = || Blocker::MalformedSection("basal".into());
    let prefrontal = || Blocker::MalformedSection("prefrontal".into());
    let empty_facts = cto(|review| {
        review["sections"][0]["facts"] = json!([]);
    });
    assert_blocked(&empty_facts, basal(), NOT_CHECKED);
    let empty_report = cto(|review| review["sections"][1]["packages"] = json!([]));
    assert_blocked(&empty_report, prefrontal(), NOT_CHECKED);
    let twice = cto(|review| {
        let again = review["sections"][1].clone();
        review["sections"].as_array_mut().unwrap().push(again);
    });
    assert_blocked(&twice, prefrontal(), NOT_CHECKED);
    let two_flows = cto(|review| {
        let again = review["sections"][0]["facts"][1].clone();
        review["sections"][0]["facts"]
            .as_array_mut()
            .unwrap()
            .push(again);
    });
    assert_blocked(&two_flows, basal(), NOT_CHECKED);
}

#[test]
fn a_fact_of_a_shape_no_recording_shows_holds_approval() {
    let unrecognized = || Blocker::UnrecognizedFact {
        package: REMIND_AT.into(),
        version: "1.0.0".into(),
    };
    let reviewed = cto(|review| {
        review["sections"][0]["facts"][1] = json!({
            "package": REMIND_AT,
            "version": "1.0.0",
            "status": "added",
            "schedule": {"every": "day"},
        });
    });
    assert_blocked(&reviewed, unrecognized(), NOT_CHECKED);
    let reviewed = cto(|review| {
        review["sections"][0]["facts"][1]["flow"]["extra"] =
            json!([{"label": "Needs", "value": "A calendar"}]);
    });
    assert_blocked(&reviewed, unrecognized(), NOT_CHECKED);
    // Its card still shows what is known, beside the reason.
    assert_eq!(reviewed.assessment().cards().count(), 2);
}

#[test]
fn a_choice_the_app_cant_offer_shows_no_card_link_and_sends_no_apply() {
    // Each copy of the recorded review with lists to pick from changes one
    // list so that the app can't offer it as the recordings show lists.
    type Edit = fn(&mut Value);
    let cases: [(&str, Edit); 6] = [
        ("a kind no recording shows", |review| {
            review["picks"]["sections"][1]["kind"] = json!("budget");
        }),
        ("another package", |review| {
            review["picks"]["sections"][1]["package"] = json!("@example/other");
        }),
        ("another version", |review| {
            review["picks"]["sections"][1]["version"] = json!("0.9.0");
        }),
        ("an ability list naming no module", |review| {
            review["picks"]["sections"][1]["kind"] = json!("ability");
        }),
        ("an option named twice", |review| {
            review["picks"]["sections"][1]["options"][1]["id"] = json!("room-planning");
        }),
        ("more to pick than it offers", |review| {
            review["picks"]["sections"][1]["min"] = json!(3);
            review["picks"]["sections"][1]["max"] = json!(3);
        }),
    ];
    for (case, change) in cases {
        let mut reviewed = changed("sections.json", "app-install-with-picks", change);
        assert_blocked(&reviewed, Blocker::Choice("digest".into()), NEEDS_CARD);
        assert_eq!(NEEDS_CARD, "This choice needs an approval card.");
        // Nothing of the review can be picked, so nothing the person does
        // makes it approvable.
        assert!(reviewed.assessment().picks.is_empty(), "{case}");
        assert!(!reviewed.toggle_pick("calendar", "cal-personal"), "{case}");
        assert!(!reviewed.toggle_pick("digest", "room-updates"), "{case}");
        assert_eq!(applies(&reviewed), 0, "{case}");
    }
}

#[test]
fn plugins_abilities_and_memory_packs_are_kinds_the_recordings_show() {
    for (case, package) in [
        (
            "app-plugin-reviewed-zero",
            "@cortexkit/plugin-reviewed-zero",
        ),
        ("app-ability", "@cortexkit/ability-install-check"),
        ("app-memory-pack", "@example/memory-project-pack"),
    ] {
        let reviewed = reviewed("sections.json", case);
        assert_eq!(reviewed.assessment().blockers, [], "{case}");
        assert_eq!(reviewed.opening().package, package);
        assert_eq!(applies(&reviewed), 1, "{case}");
    }
}

#[test]
fn a_package_of_a_kind_no_recording_shows_holds_approval() {
    let reviewed = changed("outside-publisher.json", "prepare", |review| {
        review["packages"][1]["kind"] = json!("widget");
    });
    assert_blocked(
        &reviewed,
        Blocker::UnknownKind {
            package: HELLO.into(),
            kind: "widget".into(),
        },
        NOT_CHECKED,
    );
}

#[test]
fn a_package_named_twice_or_a_missing_root_holds_approval() {
    let reviewed = changed("outside-publisher.json", "prepare", |review| {
        let again = review["packages"][1].clone();
        review["packages"].as_array_mut().unwrap().push(again);
    });
    assert_blocked(&reviewed, Blocker::Ambiguous(HELLO.into()), NOT_CHECKED);

    let reviewed = changed("outside-publisher.json", "prepare", |review| {
        review["packages"].as_array_mut().unwrap().remove(0);
        review["sections"][0]["packages"] = json!([{"package": HELLO, "version": "1.0.0"}]);
    });
    assert_blocked(&reviewed, Blocker::Ambiguous(ALPHA.into()), NOT_CHECKED);

    let reviewed = changed("outside-publisher.json", "prepare", |review| {
        review["subject"]["kind"] = json!("flow");
    });
    assert_blocked(&reviewed, Blocker::Ambiguous(ALPHA.into()), NOT_CHECKED);
}

#[test]
fn a_local_approval_never_answers_a_fleet_change_for_the_same_release() {
    let reply = answer("approve-here.json", "phone-prepare");
    for operation in [Operation::Add, Operation::Update] {
        let opening = Opening {
            route: ROUTE.into(),
            operation,
            package: CTO.into(),
            version: "1.0.0".into(),
            id: OPENING,
        };
        let reviewed = Reviewed::new(opening, &here(), decoded(&reply));
        assert_blocked(
            &reviewed,
            Blocker::NotThisOpening(Binding::Operation),
            NOT_CHECKED,
        );
    }
}

#[test]
fn a_review_of_an_already_installed_root_isnt_this_openings_add() {
    let reviewed = changed("outside-publisher.json", "prepare", |review| {
        review["packages"][0]["status"] = json!("present");
    });
    assert_blocked(
        &reviewed,
        Blocker::NotThisOpening(Binding::Operation),
        NOT_CHECKED,
    );
}

#[test]
fn a_review_from_another_connection_or_for_another_opening_change_or_package_isnt_approvable() {
    let review = || decoded(&answer("cto-pair.json", "prepare-cto"));
    let opening = || opened("cto-pair.json", "prepare-cto");
    let receiver = Reviewed::new(
        opening(),
        &Answered {
            route: "workshop".into(),
            opening: OPENING,
        },
        review(),
    );
    assert_blocked(
        &receiver,
        Blocker::NotThisOpening(Binding::Receiver),
        NOT_CHECKED,
    );
    let earlier = Reviewed::new(
        opening(),
        &Answered {
            route: ROUTE.into(),
            opening: OPENING - 1,
        },
        review(),
    );
    assert_blocked(
        &earlier,
        Blocker::NotThisOpening(Binding::Opening),
        NOT_CHECKED,
    );
    for (change, binding) in [
        (
            (|opening: &mut Opening| opening.operation = Operation::Update) as fn(&mut Opening),
            Binding::Operation,
        ),
        (
            |opening| opening.package = "@example/persona-cfo".into(),
            Binding::Package,
        ),
        (|opening| opening.version = "1.0.1".into(), Binding::Version),
    ] {
        let mut chosen = opening();
        change(&mut chosen);
        let reviewed = Reviewed::new(chosen, &here(), review());
        assert_blocked(&reviewed, Blocker::NotThisOpening(binding), NOT_CHECKED);
    }
    // A review whose own subject is another package.
    let reviewed = cto(|review| review["subject"]["name"] = json!("@example/persona-cfo"));
    assert_blocked(
        &reviewed,
        Blocker::NotThisOpening(Binding::Package),
        NOT_CHECKED,
    );
}

#[test]
fn a_hiring_proposals_review_is_read_but_never_approved_here() {
    let json = answer("hire.json", "app-reads-proposal-review");
    let opening = Opening {
        route: ROUTE.into(),
        operation: Operation::Add,
        package: CTO.into(),
        version: "1.0.0".into(),
        id: OPENING,
    };
    let reviewed = Reviewed::new(opening, &here(), decoded(&json));
    assert_blocked(&reviewed, Blocker::Proposal, PROPOSAL);
    assert_eq!(reviewed.assessment().cards().count(), 2);
}

#[test]
fn a_plain_skill_review_can_be_approved() {
    let reviewed = reviewed("plain-skill.json", "phone-prepare-skill");
    assert_eq!(reviewed.assessment().blockers, []);
    let [Part::Report { packages, .. }] = reviewed.assessment().parts.as_slice() else {
        panic!("{:?}", reviewed.assessment().parts);
    };
    assert_eq!(
        packages,
        &[PackageRef {
            package: HELLO.into(),
            version: "1.0.0".into()
        }]
    );
    assert_eq!(applies(&reviewed), 1);
}
