use super::*;
use crate::wire::agent_details::PersonaSource;

fn ws<'a>(id: &'a str, reports_to: Option<&'a str>) -> Member<'a> {
    Member {
        id,
        name: id,
        seat: Seat::Workspace(Some("Bakehouse")),
        reports_to: reports_to.map(|head| (head, head)),
    }
}

fn project<'a>(id: &'a str, project: &'a str, reports_to: Option<&'a str>) -> Member<'a> {
    Member {
        id,
        name: id,
        seat: Seat::Project(project),
        reports_to: reports_to.map(|head| (head, head)),
    }
}

/// Juno reports to the person; Clio and Mira to Juno; under Clio two
/// project heads and a workspace head, Mira, with a report of her own.
fn fleet() -> Vec<Member<'static>> {
    vec![
        ws("Juno", None),
        ws("Clio", Some("Juno")),
        project("Celia", "home-energy", Some("Clio")),
        project("Alma", "prefrontal", Some("Clio")),
        ws("Mira", Some("Clio")),
        project("Olive", "order-emails", Some("Mira")),
        ws("Leo", None),
        project("Stella", "bakery-kitchen", None),
        Member {
            id: "DOCS",
            name: "DOCS",
            seat: Seat::Other,
            reports_to: None,
        },
    ]
}

#[test]
fn place_runs_from_you_down_the_chain_to_this_alfonso_then_its_reports() {
    let members = fleet();
    assert_eq!(
        place("Clio", &members),
        vec![
            PlaceLine::You { change: false },
            PlaceLine::Above {
                id: "Juno",
                name: "Juno",
                words: Some("Workspace head of Bakehouse".into()),
                depth: 1,
                change: true,
                known: true,
            },
            PlaceLine::This {
                name: "Clio",
                words: "This Fonso · Workspace head of Bakehouse".into(),
                depth: 2,
            },
            // Workspace heads first, then project heads, each by name.
            PlaceLine::Report {
                id: "Mira",
                name: "Mira",
                words: Some("Workspace head of Bakehouse".into()),
                depth: 3,
                more: 1,
            },
            PlaceLine::Report {
                id: "Alma",
                name: "Alma",
                words: Some("Head of prefrontal".into()),
                depth: 3,
                more: 0,
            },
            PlaceLine::Report {
                id: "Celia",
                name: "Celia",
                words: Some("Head of home-energy".into()),
                depth: 3,
                more: 0,
            },
        ]
    );
}

#[test]
fn a_deeper_alfonso_has_each_head_above_it_and_change_only_on_the_line_above() {
    let members = fleet();
    let lines = place("Olive", &members);
    let above: Vec<_> = lines
        .iter()
        .filter_map(|line| match line {
            PlaceLine::Above {
                name,
                depth,
                change,
                ..
            } => Some((*name, *depth, *change)),
            _ => None,
        })
        .collect();
    assert_eq!(
        above,
        [("Juno", 1, false), ("Clio", 2, false), ("Mira", 3, true)]
    );
    assert_eq!(lines[0], PlaceLine::You { change: false });
    assert_eq!(
        lines.last(),
        Some(&PlaceLine::This {
            name: "Olive",
            words: "This Fonso · Head of order-emails".into(),
            depth: 4,
        })
    );
}

#[test]
fn a_top_level_head_with_reports_has_change_on_you() {
    let members = fleet();
    let lines = place("Juno", &members);
    assert_eq!(lines[0], PlaceLine::You { change: true });
    assert_eq!(
        lines[1],
        PlaceLine::This {
            name: "Juno",
            words: "This Fonso · Workspace head of Bakehouse".into(),
            depth: 1,
        }
    );
    // Clio has three reports of its own: Mira, Alma and Celia.
    assert_eq!(
        lines[2..].to_vec(),
        vec![PlaceLine::Report {
            id: "Clio",
            name: "Clio",
            words: Some("Workspace head of Bakehouse".into()),
            depth: 2,
            more: 3,
        }]
    );
    assert_eq!(more_words(3), "+ 3");
}

#[test]
fn an_alfonso_with_no_head_above_and_no_reports_has_no_place_row() {
    let members = fleet();
    for alone in ["Leo", "Stella", "DOCS", "not-held"] {
        assert_eq!(place(alone, &members), Vec::new(), "{alone}");
    }
}

#[test]
fn a_head_this_computer_doesnt_hold_ends_the_chain_by_its_link_name_without_you() {
    let members = vec![Member {
        id: "Clio",
        name: "Clio",
        seat: Seat::Workspace(None),
        reports_to: Some(("agent_far", "Faraway")),
    }];
    assert_eq!(
        place("Clio", &members),
        vec![
            PlaceLine::Above {
                id: "agent_far",
                name: "Faraway",
                words: None,
                depth: 0,
                change: true,
                known: false,
            },
            PlaceLine::This {
                name: "Clio",
                words: "This Fonso · A workspace head".into(),
                depth: 1,
            },
        ]
    );
}

#[test]
fn a_loop_in_the_links_ends_the_chain_where_it_closes() {
    let members = vec![ws("A", Some("B")), ws("B", Some("A"))];
    let lines = place("A", &members);
    assert!(
        !lines
            .iter()
            .any(|line| matches!(line, PlaceLine::You { .. }))
    );
    assert!(matches!(
        lines[0],
        PlaceLine::Above {
            id: "B",
            depth: 0,
            change: true,
            ..
        }
    ));
}

#[test]
fn a_workspace_page_lists_each_top_head_with_its_reports_under_it() {
    let members = fleet();
    let lines: Vec<_> = workspace_lines(&members)
        .into_iter()
        .map(|line| (line.name, line.depth, line.top))
        .collect();
    assert_eq!(
        lines,
        [
            ("Juno", 0, true),
            ("Clio", 1, false),
            ("Mira", 2, false),
            ("Olive", 3, false),
            ("Alma", 2, false),
            ("Celia", 2, false),
            ("Leo", 0, true),
        ]
    );
}

#[test]
fn a_workspace_page_still_lists_a_head_whose_supervisor_it_doesnt_list_or_a_loop() {
    let members = vec![
        ws("Ada", Some("elsewhere")),
        ws("A", Some("B")),
        ws("B", Some("A")),
    ];
    let lines: Vec<_> = workspace_lines(&members)
        .into_iter()
        .map(|line| (line.name, line.depth, line.top))
        .collect();
    assert_eq!(lines, [("Ada", 0, false), ("A", 0, false), ("B", 1, false)]);
}

#[test]
fn a_workspace_head_line_names_its_persona_and_says_when_it_reports_to_you() {
    let persona = |source| Persona {
        id: "p".into(),
        title: "Alfonso".into(),
        source,
    };
    assert_eq!(head_words(None, true), "— · reports to you");
    assert_eq!(head_words(None, false), "—");
    assert_eq!(
        head_words(Some(&persona(PersonaSource::Builtin)), true),
        "Alfonso · Built in · reports to you"
    );
    assert_eq!(
        head_words(
            Some(&persona(PersonaSource::Catalog {
                package: "@cortexkit/engineering-lead".into(),
                version: "1.2.0".into(),
            })),
            false
        ),
        "Alfonso · @cortexkit/engineering-lead 1.2.0"
    );
    assert_eq!(
        head_words(Some(&persona(PersonaSource::Unknown)), false),
        "Alfonso"
    );
}

/// Prefrontal's sampled fleet rows: a workspace head of Ocean Lab, and
/// another that reports to it.
#[test]
fn the_sampled_fleet_rows_place_a_head_under_the_head_it_reports_to() {
    use crate::wire::residence::Residence;
    let sample: serde_json::Value =
        serde_json::from_str(fixture!("hire-app-v1/samples.json")).unwrap();
    let rows: Vec<Residence> = sample["fleet-hired-agents"]["reply"]["result"]["agents"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| serde_json::from_value(row.clone()).unwrap())
        .collect();
    let members: Vec<Member<'_>> = rows
        .iter()
        .filter(|row| row.seat.as_deref() == Some("workspace_head"))
        .map(|row| Member {
            id: &row.agent_id,
            name: &row.agent_id,
            seat: Seat::Workspace(
                row.workspace
                    .as_ref()
                    .and_then(|space| space.name.as_deref()),
            ),
            reports_to: row
                .reporting
                .reports_to
                .as_ref()
                .map(|link| (link.agent_id.as_str(), link.name.as_str())),
        })
        .collect();
    let lines = place("agent_00000011", &members);
    assert_eq!(lines[0], PlaceLine::You { change: false });
    assert_eq!(
        lines[1],
        PlaceLine::Above {
            id: "agent_00000003",
            name: "agent_00000003",
            words: Some("Workspace head of Ocean Lab".into()),
            depth: 1,
            change: true,
            known: true,
        }
    );
    let head = place("agent_00000003", &members);
    assert_eq!(head[0], PlaceLine::You { change: true });
    assert!(matches!(
        head.last(),
        Some(PlaceLine::Report {
            id: "agent_00000011",
            more: 0,
            ..
        })
    ));
}

#[test]
fn a_head_may_go_under_any_workspace_head_of_its_workspace_but_those_under_it() {
    let members = fleet();
    let heads: Vec<_> = members
        .iter()
        .copied()
        .filter(|member| matches!(member.seat, Seat::Workspace(_)))
        .collect();
    let names = |this: &str| -> Vec<&str> {
        supervisor_choices(this, &heads, &members)
            .iter()
            .map(|head| head.name)
            .collect()
    };
    // Juno has every other workspace head under it but Leo.
    assert_eq!(names("Juno"), ["Leo"]);
    // Clio can't go under Mira, who reports to it, or itself.
    assert_eq!(names("Clio"), ["Juno", "Leo"]);
    // A project head may go under any workspace head.
    assert_eq!(names("Olive"), ["Clio", "Juno", "Leo", "Mira"]);
}

/// Prefrontal's tagged samples of `agent.set_supervisor`, as the app's
/// connection hands them over.
fn served(name: &str) -> Result<SupervisorSet, Failure> {
    let samples: serde_json::Value =
        serde_json::from_str(fixture!("agent-supervisor-app-v1/samples.json")).unwrap();
    let reply = &samples[name]["reply"];
    crate::wire::reporting::set_supervisor_reply(if reply.get("code").is_some() {
        Err(subc_client_rs::CallError::Module(
            serde_json::from_value(reply.clone()).unwrap(),
        ))
    } else {
        Ok(serde_json::to_vec(reply).unwrap())
    })
}

#[test]
fn a_change_waits_on_the_computers_check_then_says_how_it_ended() {
    let mut change = SupervisorChange::default();
    assert_eq!(change.notice(), None);
    let (operation, request) = change
        .request(
            "agent_2020202020202020",
            Some("agent_1010101010101010"),
            || "set".into(),
        )
        .unwrap();
    assert_eq!(operation.kind, "agent.set_supervisor");
    change.start(request.clone());
    assert!(
        change
            .request("agent_2020202020202020", None, || "k".into())
            .is_none(),
        "one change at a time"
    );
    assert_eq!(
        change.notice(),
        Some(("Verify it\u{2019}s you to continue.", false))
    );
    assert!(change.finish(&request, served("set-declined")));
    assert_eq!(
        change.notice(),
        Some((
            "Verifying it\u{2019}s you didn\u{2019}t complete, so nothing was changed.",
            true
        ))
    );
    // A declined check doesn't answer the next try: it goes under a new key.
    let (_, again) = change
        .request(
            "agent_2020202020202020",
            Some("agent_1010101010101010"),
            || "next".into(),
        )
        .unwrap();
    assert_eq!(again.params()["request_key"], "next");
    change.start(again.clone());
    assert!(!change.finish(&request, served("set")), "not the one sent");
    assert!(change.finish(&again, served("set")));
    assert_eq!(change.notice(), None);
}

#[test]
fn a_change_with_no_answer_goes_again_under_its_own_key() {
    let mut change = SupervisorChange::default();
    let (_, first) = change.request("a", None, || "first".into()).unwrap();
    change.start(first.clone());
    assert!(change.finish(&first, Err(Failure::Unanswered)));
    assert_eq!(
        change.notice(),
        Some(("The change may not have been made.", true))
    );
    let (_, again) = change.request("a", None, || "second".into()).unwrap();
    assert_eq!(again, first, "the same change, under the same key");
    // A change to somewhere else is a new one.
    let (_, other) = change.request("a", Some("b"), || "third".into()).unwrap();
    assert_eq!(other.params()["request_key"], "third");
}

#[test]
fn each_sampled_refusal_has_plain_words() {
    for (name, words) in [
        (
            "invalid-supervisor",
            "It can't report to that Fonso: it reports only to a workspace head in its own \
             workspace.",
        ),
        (
            "cycle",
            "It can't report to that Fonso: that would make a loop in who reports to whom.",
        ),
        (
            "set-declined",
            "Verifying it\u{2019}s you didn\u{2019}t complete, so nothing was changed.",
        ),
        (
            "confirmation-unavailable",
            crate::wire::projects::presence_words("operator_presence_unavailable").unwrap(),
        ),
        (
            "supervisor-field-required",
            "The details of this change weren't accepted.",
        ),
        (
            "spoof-refused",
            "Only the Alfonso app on this computer can change whom a Fonso reports to.",
        ),
    ] {
        assert_eq!(change_refusal(&served(name).unwrap_err()), words, "{name}");
    }
}

#[test]
fn an_unsent_change_says_so_unless_an_earlier_one_may_have_arrived() {
    for (first, words) in [
        (Failure::Unsent, NOT_SENT),
        (Failure::Unanswered, UNANSWERED),
    ] {
        let mut change = SupervisorChange::default();
        for failure in [first, Failure::Unsent] {
            let (_, request) = change.request("a", None, || "key".into()).unwrap();
            change.start(request.clone());
            assert!(change.finish(&request, Err(failure)));
            assert_eq!(change.notice(), Some((words, true)));
        }
    }
}
