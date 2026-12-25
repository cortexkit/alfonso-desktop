use std::{fs, path::PathBuf};

use sha2::{Digest, Sha256};

use super::*;

fn pinned(dir: &str, digest: &str) -> Vec<(String, Vec<u8>)> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(dir);
    let manifest = fs::read(path.join("SHA256SUMS")).unwrap();
    assert_eq!(hex::encode(Sha256::digest(&manifest)), digest);
    String::from_utf8(manifest)
        .unwrap()
        .lines()
        .map(|line| {
            let (expected, name) = line.split_once("  ").unwrap();
            let bytes = fs::read(path.join(name)).unwrap();
            assert_eq!(hex::encode(Sha256::digest(&bytes)), expected, "{name}");
            (name.into(), bytes)
        })
        .collect()
}

fn rows(overview: &Value) -> &Vec<Value> {
    overview["flows"].as_array().unwrap()
}

/// A pending key belongs to the attempt. It must not displace the version
/// or state of an already installed flow in either the list or its details.
#[test]
fn key_wait_exchanges_keep_the_listed_flow_and_current_version() {
    let mut counts = [0, 0];
    for (dir, digest) in [
        (
            "flows-phone-v1-key-wait",
            "dd44d11582cced7e08cc377a5d15f26fc4e32a298df6f9c17ccf345c1a389235",
        ),
        (
            "flows-phone-v1-connect-needed",
            "f8b98876363153591ff21eba75ee05477d773f490599033dac75b091829e9d18",
        ),
    ] {
        for (name, bytes) in pinned(dir, digest) {
            let exchange: Value = serde_json::from_slice(&bytes).unwrap();
            let reply = &exchange["response"]["result"];
            let (flow, raw) = match exchange["request"]["method"].as_str() {
                Some("flow.overview") => {
                    let (mut list, skipped) = overview(reply).unwrap();
                    assert!(skipped.is_empty(), "{dir}/{name}: {skipped:?}");
                    assert_eq!(list.flows.len(), 1, "{dir}/{name}");
                    counts[0] += 1;
                    (list.flows.remove(0), &rows(reply)[0])
                }
                Some("flow.details") => {
                    let (read, skipped) = details(reply).unwrap();
                    assert!(skipped.is_empty(), "{dir}/{name}: {skipped:?}");
                    counts[1] += 1;
                    (read.flow, reply)
                }
                other => panic!("{dir}/{name}: unexpected method {other:?}"),
            };
            assert_eq!(flow.id, raw["flow_id"], "{dir}/{name}");
            assert_eq!(flow.state, raw["state"], "{dir}/{name}");
            let current = match name.as_str() {
                // This copy was revoked, but is still a stored flow.
                "overview-revoked-legacy-module.json" => None,
                "overview-replacement-attempt.json" => Some(2),
                _ => Some(1),
            };
            assert_eq!(raw["version"], serde_json::json!(current), "{dir}/{name}");
            assert_eq!(flow.version, current, "{dir}/{name}");
        }
    }
    assert_eq!(counts, [14, 4]);
}

fn members(value: &Value) -> Vec<&str> {
    value
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect()
}

/// A pinned row's run facts read as Basal sent them, beside its trigger
/// words, which stay as written. Every member the samples put in `when`
/// is one this app reads, so none is dropped unseen.
fn run_facts_as_sent(name: &str, flow: &Flow, raw: &Value) {
    let at = format!("{name} {}", flow.id);
    assert_eq!(flow.trigger, raw["trigger"].as_str().unwrap(), "{at}");
    assert_eq!(
        flow.display.expires_at_ms,
        raw.get("expires_at_ms").and_then(Value::as_i64),
        "{at}"
    );
    let ends = raw.get("ends").map(|ends| match ends.as_str() {
        Some("first_match") => Ends::FirstMatch,
        _ => panic!("{at}: an ending the samples don't record: {ends}"),
    });
    assert_eq!(flow.display.ends, ends, "{at}");
    let sent = &raw["when"];
    let when = flow.display.when.as_ref().unwrap_or_else(|| panic!("{at}"));
    for member in members(sent) {
        assert!(
            ["schedule", "events", "repeats"].contains(&member),
            "{at}: when.{member}"
        );
    }
    assert_eq!(
        when.repeats,
        Some(sent["repeats"].as_bool().unwrap()),
        "{at}"
    );
    match sent.get("schedule") {
        None => assert_eq!(when.schedule, None, "{at}"),
        Some(schedule_sent) => {
            let schedule = when.schedule.as_ref().unwrap();
            for member in members(schedule_sent) {
                assert!(
                    ["cron", "interval", "at", "tz"].contains(&member),
                    "{at}: when.schedule.{member}"
                );
            }
            for (member, read) in [
                ("cron", &schedule.cron),
                ("interval", &schedule.interval),
                ("at", &schedule.at),
                ("tz", &schedule.tz),
            ] {
                assert_eq!(
                    read.as_deref(),
                    schedule_sent.get(member).and_then(Value::as_str),
                    "{at}: when.schedule.{member}"
                );
            }
        }
    }
    let events = when.events.as_ref().map(|events| {
        events
            .iter()
            .map(|event| (event.module.as_str(), event.name.as_str()))
            .collect::<Vec<_>>()
    });
    let events_sent = sent.get("events").map(|events| {
        events
            .as_array()
            .unwrap()
            .iter()
            .map(|event| {
                assert_eq!(members(event).len(), 2, "{at}: {event}");
                (
                    event["module"].as_str().unwrap(),
                    event["name"].as_str().unwrap(),
                )
            })
            .collect::<Vec<_>>()
    });
    assert_eq!(events, events_sent, "{at}");
}

/// The typed facts of the samples that show each kind of schedule, an
/// event, a declared ending, an expiry and each recorded `disabled.by`.
#[test]
fn flows_read_run_facts_and_who_disabled_them_from_the_pinned_rows() {
    let samples: std::collections::HashMap<String, Value> = pinned(
        "flows-phone-v1",
        "8bfacd0f0b919b5b11576a6fef3b41f6d9ed05d73d720fc97abea4f1c7bfcd72",
    )
    .into_iter()
    .map(|(name, bytes)| (name, serde_json::from_slice(&bytes).unwrap()))
    .collect();
    let listed = |name: &str| {
        let (read, skipped) = overview(&samples[name]).unwrap();
        assert!(skipped.is_empty(), "{name}: {skipped:?}");
        read.flows
    };
    let only = |name: &str| listed(name).remove(0);
    let schedule =
        |cron: Option<&str>, interval: Option<&str>, at: Option<&str>, tz: Option<&str>| {
            Some(Schedule {
                cron: cron.map(str::to_owned),
                interval: interval.map(str::to_owned),
                at: at.map(str::to_owned),
                tz: tz.map(str::to_owned),
            })
        };
    let review = || {
        Some(vec![Event {
            module: "plexus".into(),
            name: "pull_request_review".into(),
        }])
    };

    let cron = only("overview-own-cron.json");
    assert_eq!(cron.trigger, "cron 30 9 * * 1-5, Europe/Madrid");
    assert_eq!(
        cron.display.when,
        Some(When {
            schedule: schedule(Some("30 9 * * 1-5"), None, None, Some("Europe/Madrid")),
            events: None,
            repeats: Some(true),
        })
    );
    assert_eq!(
        (cron.display.ends, cron.display.expires_at_ms),
        (None, None)
    );

    let remind = only("overview-own-remind-at.json");
    assert_eq!(remind.trigger, "at 2026-05-01 00:30:00 UTC");
    let when = remind.display.when.unwrap();
    assert_eq!(
        when,
        When {
            schedule: schedule(None, None, Some("2026-05-01T00:30:00Z"), None),
            events: None,
            repeats: Some(false),
        }
    );
    // 00:30 UTC on 1 May 2026, half an hour before the copy expires.
    assert_eq!(when.schedule.unwrap().at_ms(), Some(1_777_595_400_000));
    assert_eq!(remind.display.expires_at_ms, Some(1_777_597_200_000));
    assert_eq!(remind.display.ends, None);

    let proposals = only("overview-own-docs-proposals.json");
    assert_eq!(
        proposals.display.when,
        Some(When {
            schedule: None,
            events: review(),
            repeats: Some(true),
        })
    );
    assert_eq!(proposals.display.expires_at_ms, Some(1_777_597_200_000));
    assert_eq!(proposals.display.ends, None);

    // A watch that ends after its first match still repeats until then.
    let first_match = only("overview-first-match.json");
    let (full, _) = details(&samples["details-first-match.json"]).unwrap();
    for flow in [&first_match, &full.flow] {
        assert_eq!(flow.display.ends, Some(Ends::FirstMatch));
        assert_eq!(
            flow.display.when,
            Some(When {
                schedule: None,
                events: review(),
                repeats: Some(true),
            })
        );
        assert_eq!(flow.trigger, "on plexus pull_request_review");
        assert_eq!(flow.display.expires_at_ms, Some(1_777_597_200_000));
    }

    let every_minute = When {
        schedule: schedule(None, Some("1m"), None, None),
        events: None,
        repeats: Some(true),
    };
    let catalog = only("overview-catalog-update-open.json");
    assert_eq!(catalog.trigger, "every 1 minute");
    assert_eq!(catalog.display.when.as_ref(), Some(&every_minute));
    let (template_copy, _) = details(&samples["details-catalog-template.json"]).unwrap();
    assert_eq!(template_copy.flow.display.when, Some(every_minute));
    assert_eq!(template_copy.flow.display.expires_at_ms, Some(1_820_000));

    // Who disabled each copy, as the samples record it.
    let disabled = |flow: &Flow| flow.disabled.clone();
    let said = |by: &str, why: &str| Some((Some(by.to_owned()), Some(why.to_owned())));
    let off = listed("overview-persona-off.json");
    assert_eq!(
        off.iter().map(disabled).collect::<Vec<_>>(),
        [
            said("owner", "Paused by agent"),
            said("persona", "persona_off")
        ]
    );
    let removed = listed("overview-copies-and-removed.json");
    assert_eq!(removed[3].id, "phone-removed-newer");
    assert_eq!(disabled(&removed[3]), said("operator", "uninstalled"));
    assert!(removed[..3].iter().all(|flow| flow.disabled.is_none()));
}

#[test]
fn flows_decode_all_basal_replies_pinned_at_flows_phone_v1_10() {
    let records = pinned(
        "flows-phone-v1",
        "8bfacd0f0b919b5b11576a6fef3b41f6d9ed05d73d720fc97abea4f1c7bfcd72",
    );
    assert_eq!(records.len(), 46);
    for (name, bytes) in records {
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        let wrapped = || serde_json::to_vec(&serde_json::json!({"result": value})).unwrap();
        match name.as_str() {
            "templates.json" => {
                let catalog = templates_reply(&wrapped()).unwrap();
                assert_eq!(catalog, templates(&value).unwrap());
                assert_eq!(catalog.len(), 2);
                assert_eq!(catalog[1].icon.as_deref(), Some("bell"));
                assert_eq!(catalog[1].params[0].title.as_deref(), Some("Tone"));
                assert_eq!(
                    catalog[1].params[0].labels.as_ref().unwrap()["short"],
                    "Quick"
                );
            }
            "templates-catalog-template.json" => {
                let catalog = templates_reply(&wrapped()).unwrap();
                assert_eq!(catalog.len(), 1);
                assert_eq!(catalog[0].name, "cortexkit--flow-remind-at");
                assert_eq!(catalog[0].version, 2);
                assert_eq!(catalog[0].copies, Some(1));
            }
            "templates-persona-title.json" => {
                let catalog = templates_reply(&wrapped()).unwrap();
                assert_eq!(catalog, templates(&value).unwrap());
                assert_eq!(catalog.len(), 1);
                let makers = catalog[0].made_by.as_ref().unwrap();
                assert_eq!(makers.personas, Some(vec!["docs".to_string()]));
                // The title map rides beside the id list: a listed id with
                // no entry, and an older reply with no map, show the id.
                assert_eq!(
                    makers.persona_titles.as_ref().unwrap()["docs"],
                    "Docs Helper"
                );
            }
            "overview-watch.json" => {
                for (frame, read) in [("snapshot", "read"), ("changed", "changedRead")] {
                    let event = super::super::read_snapshot(
                        Op::BasalFlowOverviewWatch,
                        &serde_json::to_vec(&value[frame]).unwrap(),
                        overview_reply,
                    )
                    .unwrap();
                    let SnapshotEvent::Versioned(_, seen, skipped, _) = event else {
                        panic!("{frame}")
                    };
                    assert!(skipped.is_empty());
                    assert_eq!(seen, overview(&value[read]).unwrap().0);
                    for (flow, raw) in seen.flows.iter().zip(rows(&value[read])) {
                        run_facts_as_sent(&name, flow, raw);
                    }
                }
            }
            name if name.starts_with("overview") => {
                let (read, skipped) = overview_reply(&wrapped()).unwrap();
                assert!(skipped.is_empty(), "{name}: {skipped:?}");
                assert_eq!(read.flows.len(), value["flows"].as_array().unwrap().len());
                for (flow, raw) in read.flows.iter().zip(rows(&value)) {
                    run_facts_as_sent(name, flow, raw);
                }
                assert_eq!(read.removed_count, value["removed_count"].as_u64());
                // What keeps each copy in place, as v1.7 says it: a persona
                // or a module, or nothing for a copy an Alfonso made, even
                // when a persona approves its version.
                let magic_context = || Keeper::Module {
                    module: "magic-context".into(),
                };
                let keeper = |flow: &Flow| flow.display.managed_by.clone();
                match name {
                    "overview-catalog-update-open.json"
                    | "overview-catalog-update-vault-failed.json" => {
                        assert_eq!(read.flows[0].version, Some(3));
                        assert_eq!(read.flows[0].state, "enabled");
                    }
                    "overview-managed-by-persona.json" => assert_eq!(
                        keeper(&read.flows[0]),
                        Some(Keeper::Persona {
                            persona_id: "alfonso".into(),
                            title: Some("Alfonso".into()),
                        })
                    ),
                    "overview-managed-by-module.json"
                    | "overview-copies-and-removed.json"
                    | "overview-persona-title.json" => {
                        assert_eq!(keeper(&read.flows[0]), Some(magic_context()))
                    }
                    "overview-persona-off.json" => assert!(read.flows.iter().all(|flow| keeper(
                        flow
                    ) == Some(
                        magic_context()
                    ))),
                    "overview-own-remind-at.json" => {
                        assert_eq!(keeper(&read.flows[0]), None);
                        assert_eq!(
                            read.flows[0].display.persona.as_ref().unwrap().id,
                            "alfonso"
                        );
                    }
                    "overview-own-docs-proposals.json" => {
                        assert_eq!(keeper(&read.flows[0]), None);
                        assert_eq!(read.flows[0].display.persona, None);
                    }
                    _ => {}
                }
                if name == "overview-copies-and-removed.json" {
                    // Only the copy a module keeps says so.
                    assert!(read.flows[1..].iter().all(|flow| keeper(flow).is_none()));
                }
                if name == "overview-persona-title.json" {
                    let persona = read.flows[0].display.persona.as_ref().unwrap();
                    assert_eq!(persona.id, "docs");
                    assert_eq!(persona.title.as_deref(), Some("Docs Helper"));
                }
                if name == "overview-copies-and-removed.json" {
                    // An older reply omits the title field: no title, not an
                    // empty one.
                    assert_eq!(read.flows[0].display.persona.as_ref().unwrap().title, None);
                    assert_eq!(read.removed_count, Some(2));
                    assert_eq!(read.flows[3].id, "phone-removed-newer");
                    assert_eq!(
                        read.removed_next_cursor.as_deref(),
                        Some("WzE3Nzc1OTM2MDAwMDIsInBob25lLXJlbW92ZWQtbmV3ZXIiXQ")
                    );
                    assert_eq!(read.flows[0].display.persona.as_ref().unwrap().id, "docs");
                    assert_eq!(read.flows[1].display.params.as_ref().unwrap()["limit"], 2);
                }
            }
            name if name.starts_with("details") => {
                let (read, skipped) = details(&body(&wrapped()).unwrap()).unwrap();
                assert!(skipped.is_empty(), "{name}: {skipped:?}");
                assert_eq!(read.flow.id, value["flow_id"].as_str().unwrap());
                run_facts_as_sent(name, &read.flow, &value);
                if name == "details-catalog-template.json" {
                    // This is a copy of the template, not an install history.
                    assert_eq!(read.flow.version, Some(1));
                    assert_eq!(read.flow.state, "enabled");
                    assert_eq!(
                        read.flow.display.template.as_deref(),
                        Some("cortexkit--flow-remind-at")
                    );
                    assert!(read.installs.is_empty());
                } else if name.starts_with("details-catalog-") {
                    let versions: &[u64] = if name == "details-catalog-approved.json" {
                        &[1]
                    } else {
                        &[3, 2, 1]
                    };
                    assert_eq!(read.flow.version, Some(versions[0]));
                    assert_eq!(read.flow.state, "enabled");
                    assert_eq!(
                        read.installs
                            .iter()
                            .map(|install| install.version)
                            .collect::<Vec<_>>(),
                        versions
                    );
                    assert!(
                        read.installs
                            .iter()
                            .all(|install| install.state == "approved")
                    );
                }
                match name {
                    "details-copy-no-display.json" => {
                        assert_eq!(read.flow.display.name, None);
                        assert_eq!(read.flow.display.icon, None);
                    }
                    "details-copy-display.json" => {
                        let name = read.flow.display.name.unwrap();
                        assert_eq!(name.text, "Quick for Owner at 2026-05-01 00:30Z");
                        assert_eq!(
                            name.parts[1],
                            NamePart::Time {
                                time_ms: 1777595400000
                            }
                        );
                    }
                    name if name.starts_with("details-persona-") => {
                        // These older details omit the title field: no title.
                        assert_eq!(read.flow.display.persona.as_ref().unwrap().title, None);
                        assert_eq!(
                            read.flow.display.managed_by,
                            Some(Keeper::Module {
                                module: "magic-context".into()
                            })
                        );
                    }
                    _ => assert_eq!(read.flow.display.managed_by, None, "{name}"),
                }
            }
            name if name.starts_with("refusal-") => {
                let error = serde_json::from_value(value["error"].clone()).unwrap();
                assert!(
                    value["error"]["code"]
                        .as_str()
                        .is_some_and(|code| !code.is_empty())
                );
                if name.starts_with("refusal-uninstall") {
                    assert!(uninstall_outcome(Err(CallError::Module(error))).is_err());
                }
            }
            name if name.starts_with("uninstall") => {
                assert_eq!(uninstall_outcome(Ok(wrapped())), Ok(()))
            }
            _ => panic!("unexpected pinned file {name}"),
        }
    }
}

#[test]
fn flows_removed_paging_carries_only_the_server_cursor_and_original_scope() {
    let cursor = "WzE3Nzc1OTM2MDAwMDIsInBob25lLXJlbW92ZWQtbmV3ZXIiXQ";
    // Basal flows-phone-v1.5, crates/basal-module/src/phone_flows.rs:43–60.
    for (only, rows) in [(false, "include_removed"), (true, "only_removed")] {
        assert_eq!(
            removed_params(&Some("agent_phone_owner".into()), Some(cursor), only),
            serde_json::json!({
                "agent_id": "agent_phone_owner", rows: true, "removed_limit": 20,
                "removed_cursor": "WzE3Nzc1OTM2MDAwMDIsInBob25lLXJlbW92ZWQtbmV3ZXIiXQ"
            })
        );
    }
}

/// A pinned persona-list row reads with every value Prefrontal sent, and
/// carries no member this app leaves unread.
fn declaration_as_sent(name: &str, row: &crate::wire::persona_flows::Declaration, sent: &Value) {
    use crate::wire::persona_flows::{Kind, State};
    let at = format!("{name} {}", row.package);
    for member in members(sent) {
        assert!(
            [
                "package",
                "kind",
                "state",
                "off",
                "need",
                "can_turn_on",
                "can_turn_off",
                "declared_version",
                "package_version",
                "pinned_version",
                "reason",
                "flow_ids",
                "template_id",
            ]
            .contains(&member),
            "{at}: {member} is left unread"
        );
    }
    let kind = match row.kind {
        Kind::Instance => "instance",
        Kind::Template => "template",
    };
    let state = match row.state {
        State::On => "on",
        State::Off => "off",
        State::Pending => "pending",
        State::Error => "error",
    };
    assert_eq!(row.package, sent["package"], "{at}");
    assert_eq!(kind, sent["kind"], "{at}");
    assert_eq!(state, sent["state"], "{at}");
    assert_eq!(row.off, sent["off"], "{at}");
    assert_eq!(
        row.need,
        Some(serde_json::from_value(sent["need"].clone()).unwrap()),
        "{at}"
    );
    assert_eq!(row.can_turn_on, sent["can_turn_on"].as_bool(), "{at}");
    assert_eq!(row.can_turn_off, sent["can_turn_off"].as_bool(), "{at}");
    assert_eq!(
        Some(row.declared_version),
        sent["declared_version"].as_u64(),
        "{at}"
    );
    assert_eq!(row.pinned_version, sent["pinned_version"].as_u64(), "{at}");
    assert_eq!(
        row.package_version.as_deref(),
        sent["package_version"].as_str(),
        "{at}"
    );
    assert_eq!(row.reason.as_deref(), sent["reason"].as_str(), "{at}");
    assert_eq!(
        row.flow_ids.as_ref().map(|ids| serde_json::json!(ids)),
        sent.get("flow_ids").cloned(),
        "{at}"
    );
    assert_eq!(
        row.template_id.as_deref(),
        sent.get("template_id").and_then(Value::as_str),
        "{at}"
    );
}

#[test]
fn a_plain_connection_refusal_is_an_answer_not_a_lost_flow_change() {
    use crate::wire::persona_flows::Failure;
    for (code, expected) in [
        ("plain_connection_refused", Failure::Unauthorized),
        ("other_error", Failure::Unanswered),
    ] {
        let refusal = subc_protocol::ErrorBody::new(code, "The change was refused.");
        assert_eq!(
            Failure::from_call(Op::CorePersonaFlowsOverride, CallError::Module(refusal)),
            expected,
            "{code}"
        );
    }
}

#[tokio::test]
async fn flows_decode_all_persona_replies_pinned_at_persona_flows_v1_4() {
    use crate::wire::persona_flows::*;
    for (name, bytes) in pinned(
        "persona-flows-v1",
        "a072d9fd675b736ea5452d3371f2e24fa4516644f40285f071894416725d6268",
    ) {
        let vector: Value = serde_json::from_slice(&bytes).unwrap();
        let params = &vector["request"]["params"];
        let agent = params["agent"].as_str().unwrap_or("invalid");
        if name.starts_with("list") {
            assert_eq!(list_params(agent), *params);
            let list = list_reply(&serde_json::to_vec(&vector["reply"]).unwrap()).unwrap();
            assert_eq!(list.agent_id, agent);
            assert_eq!(list.flows.len(), 9);
            let calendar = list
                .flows
                .iter()
                .find(|f| f.package == "sample-calendar")
                .unwrap();
            assert_eq!(calendar.off, name == "list-after-disable.json");
            assert_eq!(calendar.can_turn_off, Some(!calendar.off));
            assert_eq!(calendar.can_turn_on, Some(calendar.off));
            assert_eq!(list.persona.as_ref().unwrap().id, "sample-sage");
            for (row, sent) in list.flows.iter().zip(rows(&vector["reply"]["result"])) {
                declaration_as_sent(&name, row, sent);
            }
            // Copy ids are listed, explicitly none, or left out by the
            // template-only row, which says nothing about copies.
            let row = |package: &str| list.flows.iter().find(|f| f.package == package).unwrap();
            let ids = |ids: &[&str]| Some(ids.iter().map(|id| id.to_string()).collect::<Vec<_>>());
            let calendar_ids = if name == "list-after-clear.json" {
                ids(&[])
            } else {
                ids(&["sample-calendar_61666885b4a4d111"])
            };
            assert_eq!(row("sample-calendar").flow_ids, calendar_ids, "{name}");
            assert_eq!(row("sample-cleanup").flow_ids, ids(&[]), "{name}");
            assert_eq!(
                row("sample-proposals").flow_ids,
                ids(&["sample-proposals-copy"]),
                "{name}"
            );
            assert_eq!(row("sample-watch").kind, Kind::Template);
            assert_eq!(row("sample-watch").flow_ids, None, "{name}");
            // Catalog rows name their template; plain packages don't.
            assert_eq!(row("@a/b").template_id.as_deref(), Some("a--b"));
            assert_eq!(
                row("@cortexkit/a-very-long-package-name-that-needs-hashing")
                    .template_id
                    .as_deref(),
                Some("cortexkit--a-very-long-packag_6c425ad00b478de3")
            );
            assert_eq!(row("sample-calendar").template_id, None);
        } else if name.starts_with("override") {
            let request = Override {
                agent: agent.into(),
                package: params["package"].as_str().unwrap().into(),
                clear: name == "override-clear.json",
            };
            let result = request
                .send_using(async |op, actual| {
                    assert_eq!(op.name(), vector["request"]["method"].as_str().unwrap());
                    assert_eq!(&actual, params);
                    Ok(serde_json::to_vec(&vector["reply"]).unwrap())
                })
                .await
                .unwrap();
            assert_eq!(result.flows.len(), 9);
            assert_eq!(result.package, "sample-calendar");
            let changed = result
                .flows
                .iter()
                .find(|f| f.package == result.package)
                .unwrap();
            assert_eq!(
                changed.action,
                if request.clear { "ensure" } else { "remove" }
            );
        } else {
            let error = serde_json::from_value(vector["reply"].clone()).unwrap();
            let expected = match name.as_str() {
                "refused-unknown-agent.json" => Failure::UnknownAgent,
                "refused-unknown-package.json" => Failure::UnknownInstance,
                "refused-mandatory-flow.json" => Failure::Mandatory,
                "refused-unauthorized.json" | "refused-unauthorized-override.json" => {
                    Failure::Unauthorized
                }
                "refused-invalid-request.json" => Failure::InvalidRequest,
                _ => panic!("unexpected pinned file {name}"),
            };
            assert_eq!(
                Failure::from_call(Op::CorePersonaFlowsOverride, CallError::Module(error)),
                expected
            );
        }
    }
}

#[tokio::test]
async fn flows_decode_new_catalog_persona_replies() {
    use crate::wire::persona_flows::*;

    let mut replayed = 0;
    for (name, bytes) in pinned(
        "persona-flows-v1-1226-pretag",
        "cb299e3f9bc46eaca499a1c6935c21521c9d4b0f57aa2897d883e813fcd547ab",
    ) {
        let vector: Value = serde_json::from_slice(&bytes).unwrap();
        let params = &vector["request"]["params"];
        let reply = &vector["reply"];
        if name.starts_with("list-catalog") || name == "list-private.json" {
            let agent = params["agent"].as_str().unwrap();
            assert_eq!(list_params(agent), *params, "{name}");
            let list = list_reply(&serde_json::to_vec(reply).unwrap()).unwrap();
            let body = &reply["result"];
            assert_eq!(list.agent_id, agent, "{name}");
            assert_eq!(
                list.persona,
                serde_json::from_value::<Option<Persona>>(body["persona"].clone()).unwrap()
            );
            assert_eq!(list.flows.len(), rows(body).len(), "{name}");
            for (row, sent) in list.flows.iter().zip(rows(body)) {
                declaration_as_sent(&name, row, sent);
                assert!(row.is_catalog(), "{name}: {}", row.package);
            }
        } else if name.starts_with("override-catalog-") {
            let request = Override {
                agent: params["agent"].as_str().unwrap().into(),
                package: params["package"].as_str().unwrap().into(),
                clear: name == "override-catalog-clear.json",
            };
            let receipt = request
                .send_using(async |op, actual| {
                    assert_eq!(op.name(), vector["request"]["method"].as_str().unwrap());
                    assert_eq!(&actual, params);
                    Ok(serde_json::to_vec(reply).unwrap())
                })
                .await
                .unwrap();
            assert_eq!(receipt.agent, request.agent, "{name}");
            assert_eq!(receipt.package, request.package, "{name}");
            assert_eq!(receipt.flow_id, reply["result"]["flow_id"], "{name}");
            let [flow] = receipt.flows.as_slice() else {
                panic!("{name}: expected one changed flow")
            };
            assert_eq!(flow.package, request.package, "{name}");
            assert_eq!(
                flow.action,
                if request.clear { "ensure" } else { "remove" },
                "{name}"
            );
            assert_eq!(flow.state, "queued", "{name}");
            assert_eq!(flow.reason, None, "{name}");
        } else if name.starts_with("refused-catalog-") {
            let (code, expected) = match name.as_str() {
                "refused-catalog-mandatory-flow.json" => ("flow_mandatory", Failure::Mandatory),
                "refused-catalog-pin.json" => ("pin_not_supported", Failure::Unanswered),
                _ => panic!("unexpected pinned file {name}"),
            };
            let error: subc_protocol::ErrorBody = serde_json::from_value(reply.clone()).unwrap();
            assert_eq!(error.code, code, "{name}");
            assert_eq!(
                Failure::from_call(Op::CorePersonaFlowsOverride, CallError::Module(error)),
                expected,
                "{name}"
            );
        } else {
            continue;
        }
        replayed += 1;
    }
    assert_eq!(replayed, 8);
}
