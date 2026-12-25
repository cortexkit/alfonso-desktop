use super::*;

const AGENT: &str = "synthetic-agent";

fn tool_change() -> Change {
    let mut tool = Change::new(Kind::Capability, "synthetic-toolbox");
    tool.delivery = Some(Delivery::Direct);
    tool
}

#[test]
fn resolved_skill_batches_encode_both_revisions_and_only_the_delivery() {
    let skills = [
        SkillChange::new("opaque/Off", SkillDelivery::Mode(SkillMode::Off)),
        SkillChange::new("opaque/Search", SkillDelivery::Mode(SkillMode::Search)),
        SkillChange::new("opaque/Pinned", SkillDelivery::Mode(SkillMode::Pinned)),
        SkillChange::new("opaque/Reset", SkillDelivery::Default),
    ];
    let request = configure_with_skills(
        AGENT,
        &[tool_change()],
        &skills,
        0,
        " synthetic:revision ",
        "synthetic-key",
    )
    .unwrap();
    let expected = concat!(
        r#"{"method":"agent.configure","params":{"agentId":"synthetic-agent","changes":["#,
        r#"{"delivery":"direct","id":"synthetic-toolbox","kind":"capability"},"#,
        r#"{"delivery":"off","id":"opaque/Off","kind":"skill"},"#,
        r#"{"delivery":"search","id":"opaque/Search","kind":"skill"},"#,
        r#"{"delivery":"pinned","id":"opaque/Pinned","kind":"skill"},"#,
        r#"{"delivery":"default","id":"opaque/Reset","kind":"skill"}],"#,
        r#""expectedRevision":0,"requestKey":"synthetic-key","skillInventoryRevision":" synthetic:revision "}}"#,
    );
    assert_eq!(request.body(), expected.as_bytes());
    assert_eq!(request.operation().choice, expected);
}

#[test]
fn a_tools_only_batch_never_carries_the_inventory_revision() {
    let changes = [tool_change()];
    let expected = concat!(
        r#"{"method":"agent.configure","params":{"agentId":"synthetic-agent","changes":["#,
        r#"{"delivery":"direct","id":"synthetic-toolbox","kind":"capability"}],"#,
        r#""expectedRevision":7,"requestKey":"synthetic-key"}}"#,
    );
    let ordinary = configure(AGENT, &changes, 7, "synthetic-key").unwrap();
    let with_inventory = configure_with_skills(
        AGENT,
        &changes,
        &[],
        7,
        "synthetic:revision",
        "synthetic-key",
    )
    .unwrap();
    assert_eq!(ordinary.body(), expected.as_bytes());
    assert_eq!(with_inventory.body(), expected.as_bytes());
}

#[test]
fn a_batch_cannot_send_a_legacy_skill_or_a_blank_inventory_revision() {
    let mut legacy = Change::new(Kind::Skill, "synthetic-legacy");
    legacy.checked = Some(true);
    let skills = [SkillChange::new(
        "synthetic-resolved",
        SkillDelivery::Default,
    )];
    for ordinary in [vec![legacy.clone()], vec![tool_change(), legacy]] {
        assert!(
            configure(AGENT, &ordinary, 7, "synthetic-key").is_none(),
            "a legacy skill must block the whole batch"
        );
        assert!(
            configure_with_skills(
                AGENT,
                &ordinary,
                &skills,
                7,
                "synthetic:revision",
                "synthetic-key"
            )
            .is_none(),
            "adding a resolved skill does not make a legacy skill sendable"
        );
    }
    assert!(
        configure_with_skills(AGENT, &[tool_change()], &skills, 7, " \t", "synthetic-key")
            .is_none(),
        "a blank inventory revision cannot authorize even part of the batch"
    );
}

#[test]
fn both_skill_refusal_shapes_log_only_the_known_reason() {
    const SENTINEL: &str = "synthetic-private-refusal-text";
    for (code, expected) in [
        ("skill_inventory_stale", Refused::SkillInventoryStale),
        ("skill_source_unavailable", Refused::SkillSourceUnavailable),
    ] {
        let body = json!({
            "code": code,
            "message": SENTINEL,
            "detail": {"reference": SENTINEL, "class": "transient"},
        });
        let error = CallError::Module(serde_json::from_value(body.clone()).unwrap());
        for (reply, source) in [
            (Err(error), "module error"),
            (Ok(serde_json::to_vec(&body).unwrap()), "reply body"),
        ] {
            let lines = crate::log::capture(|| {
                assert_eq!(configure_reply(reply), Err(expected.clone()), "{source}");
            });
            let [line] = lines.as_slice() else {
                panic!("expected one diagnostic for {code} from {source}");
            };
            assert!(!line.contains(SENTINEL));
            assert!(line.ends_with(&format!(
                "prefrontal agent.configure refused ({source}): reason={code}\n"
            )));
        }
    }
}

/// Every save Agent Coordination recorded, written by this app from the row
/// ids and the list's revision the recorded read gives, is the recorded
/// request, and its answer is read as what it came to.
#[test]
fn recorded_skill_saves_are_written_and_answered_as_recorded() {
    let samples: Value =
        serde_json::from_str(fixture!("agent-configuration-skills-v1/skill-saves.json")).unwrap();
    let mut written = 0;
    for (name, sample) in samples.as_object().unwrap() {
        let params = &sample["request"]["params"];
        if sample["request"]["method"] != "agent.configure" || name == "ambiguous_file_tick" {
            continue;
        }
        let skills: Vec<SkillChange> = params["changes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|change| {
                let delivery = match change["delivery"].as_str().unwrap() {
                    "default" => SkillDelivery::Default,
                    "off" => SkillDelivery::Mode(SkillMode::Off),
                    "search" => SkillDelivery::Mode(SkillMode::Search),
                    "pinned" => SkillDelivery::Mode(SkillMode::Pinned),
                    other => panic!("{name}: {other}"),
                };
                SkillChange::new(change["id"].as_str().unwrap(), delivery)
            })
            .collect();
        let request = configure_with_skills(
            params["agentId"].as_str().unwrap(),
            &[],
            &skills,
            params["expectedRevision"].as_u64().unwrap(),
            params["skillInventoryRevision"].as_str().unwrap(),
            params["requestKey"].as_str().unwrap(),
        )
        .unwrap();
        let sent: Value = serde_json::from_slice(&request.body()).unwrap();
        assert_eq!(sent, sample["request"], "{name}");

        let answer = configured(&serde_json::to_vec(&sample["reply"]).unwrap());
        if name == "stale_save" {
            assert_eq!(answer, Err(Refused::SkillInventoryStale));
        } else {
            let revision = sample["reply"]["result"]["revision"].as_u64().unwrap();
            assert_eq!(answer, Ok(Configured { revision }), "{name}");
        }
        written += 1;
    }
    assert_eq!(written, 7, "the recorded saves");

    // The app never ticks a skill by a name two files share. The refusal
    // that answers such a tick is no reason it knows.
    let ambiguous = serde_json::to_vec(&samples["ambiguous_file_tick"]["reply"]).unwrap();
    assert_eq!(configured(&ambiguous), Err(Refused::Other));
}

/// One Fonso followed through Agent Coordination's recording: every page
/// reads whole, every hint asks for a new read, and every save is written by
/// this app as recorded, on the page read before it, and answered with what
/// it came to. A refused save says nothing was saved.
#[test]
fn the_recorded_changes_of_one_fonso_read_from_first_to_last() {
    let text = fixture!("agent-configuration-skills-v1/skill-changes.json");
    let samples: Value = serde_json::from_str(text).unwrap();
    let manifest: Value =
        serde_json::from_str(fixture!("agent-configuration-skills-v1/manifest.json")).unwrap();
    let files = manifest["files"].as_array().unwrap();
    let file = files
        .iter()
        .find(|file| file["name"] == "skill-changes.json");
    let order = file.unwrap()["cases"].as_array().unwrap();
    assert_eq!(order.len(), samples.as_object().unwrap().len());

    let guide = "skill/v1/6666666666666666666666666666666666666666666666666666666666666666";
    let mut pages = BTreeMap::new();
    let mut inventories = Vec::new();
    let (mut hints, mut saved, mut refused, mut lookups) = (0, 0, 0, 0);
    for name in order.iter().map(|name| name.as_str().unwrap()) {
        let (request, reply) = (&samples[name]["request"], &samples[name]["reply"]);
        let bytes = serde_json::to_vec(reply).unwrap();
        // The Fonso's own calls, which no app makes.
        if request.get("tool").is_some() {
            lookups += 1;
            continue;
        }
        match request["method"].as_str().unwrap() {
            "agent.configuration.read" | "agent.configuration" => {
                let page = agent_configuration_reply(Ok(bytes)).unwrap();
                let list = *page.skill_inventory.expect("the list is served");
                let served = reply["result"]["skillInventory"]["items"]
                    .as_array()
                    .unwrap();
                assert_eq!(list.items.len(), served.len(), "{name}");
                assert!(!list.partial, "{name}");
                inventories.push(list.revision.clone());
                pages.insert(name, (page.revision, list));
            }
            "agent.configuration_watch" => {
                // Nothing goes out while the page is the same.
                if reply["changed"].is_null() {
                    assert_eq!(name, "watch_unchanged");
                    continue;
                }
                let hint = hint(&serde_json::to_vec(&reply["changed"]).unwrap()).unwrap();
                // A pin that reached the prompt moves no revision, so holding
                // the revision a hint names is no reason not to read.
                assert!(hint.reads_again(hint.revision), "{name}");
                hints += 1;
            }
            "agent.configure" => {
                let params = &request["params"];
                let mut skills = Vec::new();
                let mut changes = Vec::new();
                for change in params["changes"].as_array().unwrap() {
                    let id = change["id"].as_str().unwrap();
                    match change["kind"].as_str().unwrap() {
                        "skill" => skills.push(SkillChange::new(
                            id,
                            match change["delivery"].as_str().unwrap() {
                                "default" => SkillDelivery::Default,
                                "off" => SkillDelivery::Mode(SkillMode::Off),
                                "search" => SkillDelivery::Mode(SkillMode::Search),
                                "pinned" => SkillDelivery::Mode(SkillMode::Pinned),
                                other => panic!("{name}: {other}"),
                            },
                        )),
                        "flow" => {
                            let mut flow = Change::new(Kind::Flow, id);
                            flow.checked = change["checked"].as_bool();
                            changes.push(flow);
                        }
                        // Options are saved by their own dialog.
                        "option" => {}
                        other => panic!("{name}: {other}"),
                    }
                }
                if !skills.is_empty() {
                    let list = params["skillInventoryRevision"].as_str().unwrap();
                    assert!(
                        inventories.iter().any(|read| read == list),
                        "{name} names a list that was read before it"
                    );
                    let sent = configure_with_skills(
                        params["agentId"].as_str().unwrap(),
                        &changes,
                        &skills,
                        params["expectedRevision"].as_u64().unwrap(),
                        list,
                        params["requestKey"].as_str().unwrap(),
                    )
                    .unwrap();
                    let sent: Value = serde_json::from_slice(&sent.body()).unwrap();
                    let in_order = |params: &Value| {
                        let mut all = params.clone();
                        let changes = all["changes"].as_array_mut().unwrap();
                        changes.retain(|change| change["kind"] != "option");
                        changes.sort_by_key(Value::to_string);
                        all
                    };
                    assert_eq!(in_order(&sent["params"]), in_order(params), "{name}");
                }
                match configured(&bytes) {
                    Ok(answer) => {
                        assert_eq!(json!(answer.revision), reply["result"]["revision"]);
                        saved += 1;
                    }
                    Err(refusal) => {
                        let expected = match name {
                            "save_after_source_changed" => Refused::SkillInventoryStale,
                            "save_unavailable_skill" => Refused::SkillSourceUnavailable,
                            "save_required_skill" => Refused::DeliveryNotAllowed,
                            "save_with_used_key" => Refused::Other,
                            other => panic!("{other} was refused: {refusal:?}"),
                        };
                        assert_eq!(refusal, expected, "{name}");
                        refused += 1;
                    }
                }
            }
            other => panic!("{name}: {other}"),
        }
    }
    assert_eq!((hints, saved, refused, lookups), (6, 6, 4, 7));

    // The pin is saved, then reaches the prompt: neither revision says so.
    let pin = |page: &str| {
        let (_, list) = &pages[page];
        let row = list.items.iter().find(|row| row.id == guide).unwrap();
        row.pin_state
    };
    let (waiting, applied) = (&pages["waiting_for_prompt"], &pages["prompt_applied"]);
    assert_eq!(waiting.0, applied.0);
    assert_eq!(waiting.1.revision, applied.1.revision);
    assert_eq!(pin("waiting_for_prompt"), SkillPinState::PendingAdd);
    assert_eq!(pin("prompt_applied"), SkillPinState::Present);
    // A plugin that can't be read is reported, not taken for having no skills.
    assert!(!pages["source_unavailable"].1.unavailable_sources.is_empty());
}
