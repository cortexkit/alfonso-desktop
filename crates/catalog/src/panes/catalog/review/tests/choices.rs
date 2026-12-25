//! What the review asks of the person besides approving, replayed on the
//! recorded plugin, ability, memory pack and pick reviews of
//! `sections.json`: the lists to pick from, which go out with the approval
//! exactly as picked, a plugin's service and address, the sign-ins it
//! needs, which never hold approval, and an update that moves a plugin to
//! another address.

use super::lifetime::{absent, current, keys, press, shown};
use super::*;
use crate::wire::projects::review::{AccessChange, ConnectRef, Tools};

const FILE: &str = "sections.json";

#[test]
fn the_recorded_empty_answer_is_not_the_absence_of_a_question() {
    use crate::wire::projects::review::{Code, Refusal, apply_reply};
    for (name, key, invalid) in [
        ("connectorless", "connectorless", &["empty-selections"][..]),
        (
            "picks-empty",
            "picks-empty-array",
            &["empty-object", "omitted"][..],
        ),
    ] {
        let file = format!("plugin-{name}.json");
        let prefix = format!("phone-{name}");
        let rows: Vec<Value> = serde_json::from_str(super::file(&file)).unwrap();
        assert_eq!(rows.len(), 3 + invalid.len());
        let sample = reviewed(&file, &format!("{prefix}-prepare"));
        let checked = sample.assessment();
        assert!(
            checked.blockers.is_empty(),
            "{name}: {:?}",
            checked.blockers
        );
        let status = answer(&file, &format!("{prefix}-plexus-card-status"));
        let status = &status["result"];
        assert_eq!(status["state"], "approved");
        let sent = sample.approval().unwrap().request(key);
        let sent_body = body(&sent);
        let case = format!("{prefix}-apply");
        assert_eq!(sent_body, request(&file, &case));
        let params = &serde_json::from_str::<Value>(&sent_body).unwrap()["params"];
        if name == "connectorless" {
            assert!(checked.connections.is_empty());
            assert!(checked.picks.is_empty());
            assert!(checked.plugins().next().unwrap().connector.is_none());
            assert!(params.get("selections").is_none());
            assert!(status.get("selections").is_none());
            assert_eq!(status["subject"]["name"], "@cortexkit/plugin-skills-only");
        } else {
            assert_eq!(checked.picks.len(), 1);
            assert_eq!(params["selections"], json!({"alfonsos":[]}));
            assert_eq!(status["selections"]["plexus"], params["selections"]);
            assert_eq!(status["subject"]["name"], "@cortexkit/plugin-linear");
        }
        let Reply::Read(applied) = apply_reply(result(&file, &case)) else {
            panic!("{case} was not accepted")
        };
        assert_eq!(applied.generation, 7);
        for bad in invalid {
            let case = format!("{prefix}-apply-{bad}");
            let invalid: Value = serde_json::from_str(&request(&file, &case)).unwrap();
            assert_ne!(
                params.get("selections"),
                invalid["params"].get("selections")
            );
            let refusal = apply_reply(result(&file, &case));
            assert!(
                matches!(&refusal, Reply::Refused(Refusal::Code(Code::Unrecognized(code))) if code == "pick_invalid"),
                "{refusal:?}"
            );
        }
    }
}

#[test]
fn the_recorded_linear_review_sends_exactly_the_approved_ids() {
    use crate::wire::projects::review::{Code, Refusal, apply_reply};
    let file = "plugin-picks.json";
    for (name, count) in [("published-linear-with-picks", 2), ("linear-with-picks", 1)] {
        let mut sample = reviewed(file, &format!("{name}-prepare"));
        assert_eq!(sample.assessment().blockers, [], "{name}");
        assert_eq!(sample.assessment().picks.len(), 1);
        let case = format!("{name}-apply");
        let status = answer(file, &format!("{name}-plexus-card-status"));
        let selections = &status["result"]["selections"]["plexus"];
        let ids = selections["alfonsos"].as_array().unwrap();
        assert_eq!(ids.len(), count);
        assert!(!sample.toggle_pick("alfonsos", "agent_000000000000ffff"));
        assert!(sample.picked().is_empty());
        for id in ids {
            pick(&mut sample, "alfonsos", id.as_str().unwrap());
        }
        let req = sample.approval().unwrap().request(name);
        assert_eq!(req.op(), Op::CatalogReviewApply);
        assert_eq!(body(&req), request(file, &case));
        let Reply::Read(applied) = apply_reply(result(file, &case)) else {
            panic!("{name} was not accepted")
        };
        assert_eq!(applied.generation, 7);
    }
    let refusal = apply_reply(result(file, "published-linear-with-picks-apply-invalid"));
    assert!(
        matches!(&refusal, Reply::Refused(Refusal::Code(Code::Unrecognized(code))) if code == "pick_invalid"),
        "{refusal:?}"
    );
}

fn offered_by_server(edit: impl FnOnce(&mut Value)) -> Reviewed {
    changed(
        "plugin-picks.json",
        "published-linear-with-picks-prepare",
        |review| {
            assert_eq!(review["sections"][0]["facts"][0]["choices"], json!([]));
            assert_eq!(
                review["picks"]["sections"][0]["options"]
                    .as_array()
                    .unwrap()
                    .len(),
                2
            );
            edit(review);
        },
    )
}

#[test]
fn the_published_server_can_offer_two_alfonsos_with_no_duplicate_choices() {
    let mut sample = offered_by_server(|_| {});
    assert_eq!(sample.assessment().blockers, []);
    assert_eq!(sample.assessment().picks.len(), 1);
    assert!(sample.picked().is_empty());
    assert!(sample.approval().unwrap().selections.unwrap()["alfonsos"].is_empty());
    let sent: Value =
        serde_json::from_str(&body(&sample.approval().unwrap().request("none"))).unwrap();
    assert_eq!(sent["params"]["selections"], json!({"alfonsos":[]}));
    assert!(!sample.toggle_pick("alfonsos", "unlisted"));
    pick(&mut sample, "alfonsos", "agent_0000000000000002");
    assert_eq!(
        sample.approval().unwrap().selections.unwrap()["alfonsos"],
        ["agent_0000000000000002"]
    );
    pick(&mut sample, "alfonsos", "agent_0000000000000001");
    assert_eq!(
        sample.approval().unwrap().selections.unwrap()["alfonsos"],
        ["agent_0000000000000002", "agent_0000000000000001"]
    );
    pick(&mut sample, "alfonsos", "agent_0000000000000002");
    assert_eq!(
        sample.approval().unwrap().selections.unwrap()["alfonsos"],
        ["agent_0000000000000001"]
    );
}

#[test]
fn only_the_matching_plugin_can_offer_access_to_alfonsos() {
    let edits: &[fn(&mut Value)] = &[
        |r| r["sections"][0]["facts"][0]["connector"] = Value::Null,
        |r| r["sections"][0]["module_id"] = json!("basal"),
        |r| r["picks"]["sections"][0]["kind"] = json!("destination"),
        |r| r["picks"]["sections"][0]["key"] = json!("others"),
        |r| r["picks"]["sections"][0]["provider_module"] = json!("plexus"),
        |r| r["picks"]["sections"][0]["version"] = json!("2.3.5"),
        |r| r["picks"]["sections"][0]["package"] = json!("@example/not-listed"),
        |r| r["picks"]["sections"][0]["min"] = json!(1),
        |r| r["picks"]["sections"][0]["max"] = json!(3),
        |r| r["picks"]["sections"][0]["options"][1]["label"] = json!("  "),
        |r| r["picks"]["sections"][0]["options"][1]["label"] = json!(" Ada (Engineering) "),
        |r| r["picks"]["sections"][0]["options"][1]["id"] = json!("agent_0000000000000001"),
    ];
    for (i, edit) in edits.iter().enumerate() {
        let mut sample = offered_by_server(edit);
        assert!(sample.assessment().picks.is_empty(), "edit {i}");
        assert!(
            !sample.toggle_pick("alfonsos", "agent_0000000000000001"),
            "edit {i}"
        );
        assert_eq!(applies(&sample), 0, "edit {i}");
    }
}

/// Picks `id` of the list `list`, checking that it changed the picks.
fn pick(reviewed: &mut Reviewed, list: &str, id: &str) {
    assert!(reviewed.toggle_pick(list, id), "{list}: {id}");
}

#[test]
fn the_recorded_picks_go_out_exactly_as_picked_on_each_route() {
    for side in ["app", "phone"] {
        let case = format!("{side}-install-with-picks");
        let mut reviewed = reviewed(FILE, &case);
        assert_eq!(reviewed.assessment().blockers, [], "{case}");
        let lists: Vec<(&str, &str, u32, u32)> = reviewed
            .assessment()
            .picks
            .iter()
            .map(|pick| (pick.key.as_str(), pick.kind.as_str(), pick.min, pick.max))
            .collect();
        assert_eq!(
            lists,
            [
                ("calendar", "ability", 1, 3),
                ("digest", "destination", 1, 1)
            ]
        );
        // Nothing picked yet: Install waits.
        assert_eq!(applies(&reviewed), 0, "{case}");
        pick(&mut reviewed, "calendar", "cal-personal");
        assert_eq!(applies(&reviewed), 0, "{case}: one list still short");
        pick(&mut reviewed, "calendar", "also-bound");
        pick(&mut reviewed, "digest", "room-updates");
        let approval = reviewed.approval().expect("approvable once picked");
        let apply = approval.request("install-with-picks");
        assert_eq!(
            body(&apply),
            request(FILE, &format!("{side}-apply-with-selections")),
            "{case}"
        );
    }
}

/// The Fonsos an update's list starts with stand first in it. Ticking and
/// unticking moves nothing, and a search keeps the same order.
#[test]
fn a_list_of_fonsos_keeps_those_ticked_at_the_opening_first() {
    let mut reviewed = changed(
        "plugin-update-picks-preselected.json",
        "phone-plugin-update-picks-preselected-one_of_three-prepare",
        |json| {
            let list = &mut json["picks"]["sections"][0];
            list["preselected"] = json!(["agent_0000000000000003"]);
        },
    );
    let order = |reviewed: &Reviewed, query: &str| -> Vec<(String, bool)> {
        let lists = super::super::picks::shown(&reviewed.assessment().picks, reviewed.picked());
        let (shown, _) = super::super::picks::matching(&lists[0].sections[0], query);
        shown
            .into_iter()
            .map(|option| (option.id.to_owned(), option.picked))
            .collect()
    };
    let row = |id: u8, picked| (format!("agent_{id:016}"), picked);
    assert_eq!(
        order(&reviewed, ""),
        [row(3, true), row(2, false), row(1, false)]
    );
    pick(&mut reviewed, "alfonsos", "agent_0000000000000001");
    pick(&mut reviewed, "alfonsos", "agent_0000000000000003");
    assert_eq!(
        order(&reviewed, ""),
        [row(3, false), row(2, false), row(1, true)]
    );
    assert_eq!(order(&reviewed, "a"), order(&reviewed, ""));
    assert_eq!(order(&reviewed, "ada"), [row(2, false), row(1, true)]);
}

#[test]
fn a_pick_beyond_a_lists_counts_or_outside_it_changes_nothing() {
    let mut reviewed = reviewed(FILE, "app-install-with-picks");
    pick(&mut reviewed, "digest", "room-planning");
    // A list that takes one moves its pick rather than adding a second.
    pick(&mut reviewed, "digest", "room-updates");
    assert_eq!(reviewed.picked()["digest"], ["room-updates"]);
    assert!(!reviewed.toggle_pick("digest", "room-elsewhere"));
    assert!(!reviewed.toggle_pick("budget", "cal-personal"));
    for id in ["cal-personal", "also-bound", "cal-shared"] {
        pick(&mut reviewed, "calendar", id);
    }
    assert_eq!(reviewed.picked()["calendar"].len(), 3);
    // Unpicking takes it out again; with none left the list is short.
    for id in ["cal-personal", "also-bound", "cal-shared"] {
        pick(&mut reviewed, "calendar", id);
    }
    assert_eq!(applies(&reviewed), 0);
}

#[test]
fn an_update_with_lists_to_pick_from_is_approved_only_once_picked() {
    for side in ["app", "phone"] {
        let case = format!("{side}-update-with-picks");
        let mut reviewed = compared_flow(FILE, &case);
        assert_eq!(reviewed.assessment().blockers, [], "{case}");
        assert_eq!(applies(&reviewed), 0, "{case}");
        pick(&mut reviewed, "calendar", "cal-shared");
        pick(&mut reviewed, "digest", "room-planning");
        let approval = reviewed.approval().unwrap();
        let selections = approval.selections.as_ref().unwrap();
        assert_eq!(selections["calendar"], ["cal-shared"]);
        assert_eq!(selections["digest"], ["room-planning"]);
    }
}

#[test]
fn changing_a_pick_refuses_the_press_drawn_before_and_keeps_the_review() {
    let mut attempts = Attempts::default();
    let mut dialog = shown(
        FILE,
        "app-install-with-picks",
        result(FILE, "app-install-with-picks"),
        &attempts,
        "install-with-picks",
    );
    let installed = absent();
    let now = current(&installed, 1);
    let mut keys = keys(&[]);
    for (list, id) in [
        ("calendar", "cal-personal"),
        ("calendar", "also-bound"),
        ("digest", "room-planning"),
    ] {
        assert!(dialog.toggle_pick(list, id, &attempts, &mut keys));
    }
    let drawn = dialog.drawn(&attempts, &now);
    assert!(drawn.tuple().is_some());
    // The person changes the room after the frame drew Install.
    assert!(dialog.toggle_pick("digest", "room-updates", &attempts, &mut keys));
    assert_eq!(
        dialog.dispatch(&drawn, &now, &mut attempts, |_| true),
        Err(Held::Stale)
    );
    assert!(dialog.reviewed().is_some(), "the review stays");
    // The next frame draws the new pick, and its press sends exactly it.
    let sent = press(&mut dialog, &mut attempts, &now).unwrap();
    assert_eq!(
        String::from_utf8(sent.request.body()).unwrap(),
        request(FILE, "app-apply-with-selections")
    );
}

#[test]
fn two_approvals_differing_only_in_what_was_picked_pass_the_gate_apart() {
    let tuple = |picked: &[(&str, &[&str])]| Tuple {
        route: ROUTE.into(),
        operation: Operation::Add,
        package: "@example/flow-board-tidy".into(),
        version: "1.0.0".into(),
        review_id: ReviewId::try_from("<review-6>".to_owned()).unwrap(),
        review_digest: ReviewDigest::try_from("<review-digest-6>".to_owned()).unwrap(),
        selections: Selections::picked(
            picked
                .iter()
                .map(|(list, ids)| {
                    (
                        (*list).to_owned(),
                        ids.iter().map(|id| (*id).to_owned()).collect(),
                    )
                })
                .collect(),
        ),
        request_key: "key".into(),
    };
    let one = tuple(&[("calendar", &["a", "b"]), ("digest", &["c"])]);
    let other = tuple(&[("calendar", &["a"]), ("digest", &["b", "c"])]);
    let order = tuple(&[("calendar", &["b", "a"]), ("digest", &["c"])]);
    assert_ne!(one.operation(), other.operation());
    assert_ne!(one.operation(), order.operation());
    let none = Tuple {
        selections: Selections::none(),
        ..one.clone()
    };
    assert_ne!(one.operation(), none.operation());
}

#[test]
fn a_plugin_without_a_connection_omits_selections_and_cannot_offer_a_sign_in() {
    let no_connection = |review: &mut Value| {
        review["sections"][0]["facts"][0]["connector"] = Value::Null;
    };
    for side in ["app", "phone"] {
        let case = format!("{side}-plugin-reviewed-zero");
        let plain = changed(FILE, &case, no_connection);
        assert!(plain.assessment().blockers.is_empty());
        assert!(plain.assessment().connections.is_empty());
        assert!(plain.assessment().picks.is_empty());
        let card = plain.assessment().plugins().next().unwrap();
        assert!(card.connector.is_none() && card.needs.is_empty());
        let apply = plain.approval().unwrap().request("plain");
        let sent: Value = serde_json::from_str(&body(&apply)).unwrap();
        assert_eq!(sent["method"], Op::CatalogReviewApply.name());
        assert!(
            sent["params"]
                .as_object()
                .unwrap()
                .get("selections")
                .is_none()
        );
        for contradictory in ["plugin-from-server", "plugin-update-url"] {
            let blocked = changed(FILE, &format!("{side}-{contradictory}"), no_connection);
            assert!(blocked.assessment().connections.is_empty());
            assert_eq!(applies(&blocked), 0);
        }
        let missing = changed(FILE, &case, |review| {
            review["sections"][0]["facts"][0]
                .as_object_mut()
                .unwrap()
                .remove("connector");
        });
        assert_eq!(applies(&missing), 0);
    }
}

#[test]
fn a_plugin_shows_its_service_its_address_and_its_counts_as_given() {
    for side in ["app", "phone"] {
        let zero = reviewed(FILE, &format!("{side}-plugin-reviewed-zero"));
        assert_eq!(zero.assessment().blockers, []);
        let card = zero.assessment().plugins().next().unwrap();
        let server = card.connector.as_ref().unwrap();
        assert_eq!(
            (
                server.name.as_str(),
                server.url.as_str(),
                server.reads,
                server.writes
            ),
            ("Linear", "https://mcp.linear.app/mcp", Some(2), Some(0))
        );
        assert_eq!((card.access.clone(), card.needs.len()), (None, 0));
        assert_eq!(card.change, Some(FleetChange::Added));
        assert_eq!(applies(&zero), 1);

        // A server that lists its tools once connected gives no counts: they
        // are unknown, not zero. Its sign-in is information and never holds
        // approval.
        let listed = reviewed(FILE, &format!("{side}-plugin-from-server"));
        assert_eq!(listed.assessment().blockers, []);
        let card = listed.assessment().plugins().next().unwrap();
        let server = card.connector.as_ref().unwrap();
        assert_eq!(
            (server.tools.clone(), server.reads, server.writes),
            (Tools::FromServer, None, None)
        );
        let need = &listed.assessment().connections[0];
        assert_eq!(card.needs, std::slice::from_ref(need));
        assert_eq!(
            (
                need.provider.as_str(),
                need.resource.as_deref(),
                &need.connect_ref
            ),
            (
                "mcp",
                Some("https://Mcp.example.com/Team-A/mcp"),
                &ConnectRef::try_from(connect_ref(side).to_owned()).unwrap()
            )
        );
        assert_eq!(applies(&listed), 1);
    }
}

#[test]
fn a_service_address_must_match_both_mcp_sign_in_addresses() {
    for side in ["app", "phone"] {
        let case = format!("{side}-plugin-from-server");
        let good = reviewed(FILE, &case);
        assert_eq!(good.assessment().connections.len(), 1);
        assert_eq!(applies(&good), 1);
        let bad = changed(FILE, &case, |review| {
            let fact = &review["sections"][0]["facts"][0];
            assert_eq!(review["needs"][0]["resource"], fact["needs"][0]["resource"]);
            assert_eq!(fact["needs"][0]["resource"], fact["connector"]["url"]);
            review["sections"][0]["facts"][0]["connector"]["url"] =
                json!("https://Mcp.example.com/Team-B/mcp");
        });
        assert_eq!(applies(&bad), 0, "{side}: a different server");
        assert!(blocked(
            &bad,
            &Blocker::Connections("@cortexkit/plugin-server-listed".into())
        ));
        assert!(
            bad.assessment().connections.is_empty(),
            "no sign-in button for the wrong service"
        );
    }
}

#[test]
fn an_update_to_another_address_says_before_and_after_and_can_be_approved() {
    for side in ["app", "phone"] {
        let reviewed = reviewed(FILE, &format!("{side}-plugin-update-url"));
        assert_eq!(reviewed.assessment().blockers, []);
        let card = reviewed.assessment().plugins().next().unwrap();
        assert_eq!(
            card.access,
            Some(PluginAccess::Changes(vec![AccessChange {
                label: "url".into(),
                before: "https://mcp.linear.app/mcp".into(),
                after: "https://New.example.com/Team/mcp".into(),
                change: "changed".into(),
            }]))
        );
        let server = card.connector.as_ref().unwrap();
        assert_eq!((server.reads, server.writes), (Some(2), Some(3)));
        assert_eq!(reviewed.assessment().comparable.len(), 1);
        assert_eq!(applies(&reviewed), 1);
    }
}

#[test]
fn a_plugin_saying_more_or_less_than_the_recordings_show_holds_approval() {
    const ZERO: &str = "@cortexkit/plugin-reviewed-zero";
    const LINEAR: &str = "@cortexkit/plugin-linear";
    const LISTED: &str = "@cortexkit/plugin-server-listed";
    let unrecognized = |package: &str, version: &str| Blocker::UnrecognizedFact {
        package: package.into(),
        version: version.into(),
    };
    type Edit = fn(&mut Value);
    let cases: Vec<(&str, &str, Edit, Blocker)> = vec![
        (
            "app-plugin-reviewed-zero",
            "listed tools with no count of writes",
            |review| {
                review["sections"][0]["facts"][0]["connector"]
                    .as_object_mut()
                    .unwrap()
                    .remove("writes");
            },
            unrecognized(ZERO, "1.0.0"),
        ),
        (
            "app-plugin-reviewed-zero",
            "a word for its tools no recording shows",
            |review| review["sections"][0]["facts"][0]["connector"]["tools"] = json!("guessed"),
            unrecognized(ZERO, "1.0.0"),
        ),
        (
            "app-plugin-reviewed-zero",
            "a choice of its own",
            |review| review["sections"][0]["facts"][0]["choices"] = json!([{"key": "team"}]),
            unrecognized(ZERO, "1.0.0"),
        ),
        (
            "app-plugin-from-server",
            "a sign-in its module doesn't name",
            |review| {
                review["sections"][0]["facts"][0]["needs"] = json!([]);
            },
            Blocker::Connections(LISTED.into()),
        ),
        (
            "app-plugin-from-server",
            "a sign-in for another address",
            |review| {
                review["needs"][0]["resource"] = json!("https://mcp.example.com/Team-A/mcp");
            },
            Blocker::Connections(LISTED.into()),
        ),
        (
            "app-plugin-update-url",
            "an address change that keeps the access",
            |review| {
                review["sections"][0]["facts"][0]["update"]["keeps_access"] = json!(true);
            },
            Blocker::AccessUnchecked(LINEAR.into()),
        ),
        (
            "app-plugin-update-url",
            "a change no recording shows",
            |review| {
                review["sections"][0]["facts"][0]["update"]["rows"][0]["change"] = json!("removed");
            },
            Blocker::AccessUnchecked(LINEAR.into()),
        ),
        (
            "app-plugin-update-url",
            "a setting no recording shows",
            |review| {
                review["sections"][0]["facts"][0]["update"]["rows"][0]["label"] = json!("scopes");
            },
            Blocker::AccessUnchecked(LINEAR.into()),
        ),
        (
            "app-plugin-update-url",
            "a row of a shape no recording shows",
            |review| {
                review["sections"][0]["facts"][0]["update"]["rows"][0] =
                    json!({"grants": ["admin"]});
            },
            Blocker::AccessUnchecked(LINEAR.into()),
        ),
        (
            "app-plugin-update-url",
            "an address it doesn't connect to",
            |review| {
                review["sections"][0]["facts"][0]["connector"]["url"] =
                    json!("https://mcp.linear.app/mcp");
            },
            Blocker::AccessUnchecked(LINEAR.into()),
        ),
        (
            "app-plugin-update-url",
            "a move from another version",
            |review| {
                review["sections"][0]["facts"][0]["update"]["from_version"] = json!("0.9.0");
            },
            Blocker::AccessUnchecked(LINEAR.into()),
        ),
        (
            "app-plugin-update-url",
            "no update facts for an update",
            |review| review["sections"][0]["facts"][0]["update"] = Value::Null,
            Blocker::AccessUnchecked(LINEAR.into()),
        ),
        (
            "app-plugin-reviewed-zero",
            "a plugin described as another kind",
            |review| review["packages"][0]["kind"] = json!("skill"),
            Blocker::Ambiguous(ZERO.into()),
        ),
    ];
    for (case, what, change, blocker) in cases {
        let reviewed = changed(FILE, case, change);
        assert!(
            blocked(&reviewed, &blocker),
            "{what}: {blocker:?} not in {:?}",
            reviewed.assessment().blockers
        );
        assert_eq!(applies(&reviewed), 0, "{what}");
    }
    // An unrecognized change is never shown as keeping the access.
    let reviewed = changed(FILE, "app-plugin-update-url", |review| {
        review["sections"][0]["facts"][0]["update"]["rows"][0] = json!({"grants": ["admin"]});
    });
    assert_eq!(
        reviewed.assessment().plugins().next().unwrap().access,
        Some(PluginAccess::Unchecked)
    );
    assert_eq!(
        Blocker::AccessUnchecked(LINEAR.into()).words(),
        ACCESS_UNCHECKED
    );
}

#[test]
fn ability_and_memory_pack_reports_cover_their_packages() {
    for side in ["app", "phone"] {
        for (kind, package) in [
            ("ability", "@cortexkit/ability-install-check"),
            ("memory-pack", "@example/memory-project-pack"),
        ] {
            let reviewed = reviewed(FILE, &format!("{side}-{kind}"));
            assert_eq!(reviewed.assessment().blockers, [], "{side}-{kind}");
            let [Part::Report { packages, .. }] = &reviewed.assessment().parts[..] else {
                panic!("{side}-{kind}: not one report");
            };
            assert_eq!(packages[0].package, package);
            assert_eq!(applies(&reviewed), 1);
            // A blank report accounts for nothing, as for every other kind.
            let blank = changed(FILE, &format!("{side}-{kind}"), |review| {
                review["sections"][0]["text"] = json!(" \n");
            });
            assert_eq!(applies(&blank), 0);
        }
    }
}

/// The handle each route's recording gives the server's sign-in: the
/// handles are numbered across the whole recording.
fn connect_ref(side: &str) -> &'static str {
    match side {
        "app" => "<connect-ref-1>",
        _ => "<connect-ref-2>",
    }
}
