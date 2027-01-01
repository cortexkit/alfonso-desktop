use serde_json::json;
use sha2::{Digest, Sha256};
use subc_protocol::ErrorBody;

use super::*;

// Keep the earlier cases: web search starts off, the reply omits when each
// flow runs, and the saved batch still has template inputs the app omits.
const SAMPLES: &str = include_str!("../../../../../fixtures/agent-configuration-v1.5/samples.json");
const SUMS: &str = include_str!("../../../../../fixtures/agent-configuration-v1.5/SHA256SUMS");
// Keep the v1.10 flow cases at their recorded revisions. The v1.12
// examples start from different installed packages.
const CURRENT: &str =
    include_str!("../../../../../fixtures/agent-configuration-v1.10/samples.json");

/// One case of the current samples.
fn current(name: &str) -> Value {
    let samples: Value = serde_json::from_str(CURRENT).unwrap();
    samples
        .get(name)
        .unwrap_or_else(|| panic!("no current sample {name}"))
        .clone()
}

/// One case of the pinned samples: its request and its wire reply.
fn case(name: &str) -> Value {
    let samples: Value = serde_json::from_str(SAMPLES).unwrap();
    samples
        .get(name)
        .unwrap_or_else(|| panic!("no sample {name}"))
        .clone()
}

fn reply_bytes(name: &str) -> Vec<u8> {
    serde_json::to_vec(&case(name)["reply"]).unwrap()
}

/// A refusal as it arrives live: an error frame carrying the sample's code,
/// message and detail.
fn refusal(name: &str) -> CallError {
    let reply = &case(name)["reply"];
    let mut error = ErrorBody::new(
        reply["code"].as_str().unwrap(),
        reply["message"].as_str().unwrap(),
    );
    error.detail = reply.get("detail").cloned();
    CallError::Module(error)
}

fn decoded(name: &str) -> Configuration {
    configuration(&reply_bytes(name)).unwrap_or_else(|error| panic!("{name}: {error}"))
}

#[test]
fn the_unaltered_fresh_read_does_not_offer_an_autonomy_change() {
    let read = decoded("fresh");
    assert_eq!(read.revision, Some(0));
    assert_eq!(read.autonomy, Autonomy::Unavailable);
}

#[test]
fn always_on_reads_wrapped_rows_without_changing_editable_tools() {
    let mut reply = current("fresh")["reply"].clone();
    let read =
        |reply: &Value| agent_configuration_reply(Ok(reply.to_string().into_bytes())).unwrap();
    let legacy = read(&reply);
    assert!(legacy.always_on.is_none());

    reply["result"]["alwaysOn"] = json!([
        {"tag":"prefrontal:board/v1", "title":"Board", "summary":"Keeps a board.",
         "tools":[{"name":"board"}]},
        {"tag":"broken", "title":"Not a row without a summary", "tools":[]},
        {"tag":"blank", "title":"", "summary":"No title.", "tools":[]},
        {"tag":"prefrontal:rooms/v1", "title":"Rooms and meetings", "summary":"Talks in rooms.",
         "tools":[{"name":"room", "in_chat":true}, {"name":"room_wait", "in_chat":false}]},
        {"tag":"bad-tool", "title":"Bad tool", "summary":"Not a boolean.",
         "tools":[{"name":"board", "in_chat":"false"}]}
    ]);
    let mut current = read(&reply);
    let groups = current.always_on.take().unwrap();
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0].title, "Board");
    assert_eq!(groups[0].tools[0].in_chat, None);
    assert_eq!(groups[1].tools[0].in_chat, Some(true));
    assert_eq!(groups[1].tools[1].in_chat, Some(false));
    assert_eq!(current, legacy);

    reply["result"]["alwaysOn"] = json!({"not": "a list"});
    assert_eq!(read(&reply), legacy);
}

#[test]
fn always_on_recorded_rows_replay_in_an_agent_configuration_reply() {
    let rows: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/agent-configuration-v1.16/always-on.json"
    ))
    .unwrap();
    let mut reply = current("fresh")["reply"].clone();
    for (case, expected) in [
        ("before_the_chat_started", vec![("board", None)]),
        ("in_the_chat", vec![("board", Some(true))]),
        ("missing_in_the_chat", vec![("board", Some(false))]),
        (
            "one_of_two_missing",
            vec![("room", Some(true)), ("room_wait", Some(false))],
        ),
    ] {
        reply["result"]["alwaysOn"] = rows[case].clone();
        let read = agent_configuration_reply(Ok(reply.to_string().into_bytes())).unwrap();
        let groups = read.always_on.unwrap();
        assert_eq!(groups.len(), 1, "{case}");
        let tools: Vec<_> = groups[0]
            .tools
            .iter()
            .map(|tool| (tool.name.as_str(), tool.in_chat))
            .collect();
        assert_eq!(tools, expected, "{case}");
    }
}

fn capability<'a>(read: &'a Configuration, tag: &str) -> &'a Capability {
    read.listed
        .capabilities
        .iter()
        .find(|row| row.tag == tag)
        .unwrap_or_else(|| panic!("no capability {tag}"))
}

fn raw_capability<'a>(reply: &'a mut Value, tag: &str) -> &'a mut Value {
    reply["result"]["capabilities"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["tag"] == tag)
        .unwrap_or_else(|| panic!("no capability {tag}"))
}

fn phone_flow(read: &Configuration) -> &Flow {
    read.listed
        .flows
        .iter()
        .find(|row| row.package == "phone-template")
        .unwrap()
}

#[test]
fn the_pinned_samples_are_the_producers_bytes() {
    let listed = SUMS
        .lines()
        .find_map(|line| {
            line.split_once("  ")
                .filter(|(_, path)| *path == "samples.json")
        })
        .map(|(sum, _)| sum.to_owned());
    assert_eq!(listed, Some(hex::encode(Sha256::digest(SAMPLES))));
}

#[test]
fn current_configurations_keep_the_listed_and_installed_choices_separate() {
    let rows: Value = serde_json::from_str(CURRENT).unwrap();
    let mut counted = 0;
    let mut reads = 0;
    for (name, sample) in rows.as_object().unwrap() {
        let result = &sample["reply"]["result"];
        if !result["capabilities"].is_array() {
            continue;
        }
        let read = configuration(&serde_json::to_vec(&sample["reply"]).unwrap())
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        for (sent, list) in [
            (result, &read.listed),
            (&result["other"], read.other.as_deref().unwrap()),
        ] {
            assert_eq!(
                list.capabilities.len(),
                sent["capabilities"].as_array().unwrap().len(),
                "{name}"
            );
            assert_eq!(
                list.skills.len(),
                sent["skills"].as_array().unwrap().len(),
                "{name}"
            );
            let flows = sent["flows"].as_array().unwrap();
            assert_eq!(list.flows.len(), flows.len(), "{name}");
            for (flow, raw) in list.flows.iter().zip(flows) {
                flow_as_sent(name, flow, raw);
                counted += 1;
                assert_eq!(flow.package, raw["package"], "{name}");
                assert_eq!(flow.checked, raw["checked"], "{name}");
                assert_eq!(
                    flow.runs,
                    raw.get("runs")
                        .map(|v| serde_json::from_value::<Runs>(v.clone()).unwrap()),
                    "{name}"
                );
            }
        }
        reads += 1;
    }
    assert_eq!((reads, counted), (21, 99));
    let unavailable = &rows["flow_unavailable"]["reply"];
    let error = CallError::Module(serde_json::from_value(unavailable.clone()).unwrap());
    assert_eq!(configure_reply(Err(error)), Err(Refused::FlowUnavailable));
    let decode_case =
        |name: &str| configuration(&serde_json::to_vec(&rows[name]["reply"]).unwrap()).unwrap();
    let current = decode_case("fresh");
    let search = capability(&current, "web.search/v1");
    assert!(search.checked);
    assert_eq!(search.delivery, Delivery::Search);
    assert_eq!(phone_flow(&current).runs, Some(Runs::OnDemand));
    let keeper = decode_case("installed_unlisted_catalog_flow");
    let other = &keeper.other.unwrap().flows;
    assert_eq!(other.len(), 1);
    assert_eq!(other[0].package, "@cortexkit/flow-memory-keeper-list");
    assert_eq!(other[0].runs, Some(Runs::Automatic));
    assert!(!other[0].checked && !other[0].locked);
    assert_eq!(
        rows["configure"]["request"]["params"],
        recorded_batch_without_flow_settings("configure")
    );
}

/// Every read the samples record decodes whole, wrapped in `{"result": …}`
/// as Prefrontal's route sends it live. A bare body isn't Prefrontal's.
#[test]
fn every_read_sample_decodes_as_sent_live() {
    for name in [
        "fresh",
        "after_changes",
        "provider_down",
        "hired_configuration",
    ] {
        let wrapped = decoded(name);
        let bare = serde_json::to_vec(&case(name)["reply"]["result"]).unwrap();
        assert!(configuration(&bare).is_err(), "{name}");
        assert_eq!(
            wrapped.persona,
            Persona {
                id: "swe-head".into(),
                version: Some("42".into())
            }
        );
        assert_eq!(wrapped.listed.capabilities.len(), 15, "{name}");
        assert_eq!(wrapped.listed.flows.len(), 3, "{name}");
        assert_eq!(wrapped.listed.skills.len(), 2, "{name}");
        let other = wrapped.other.as_ref().expect("the samples list the others");
        assert_eq!(
            (
                other.capabilities.len(),
                other.flows.len(),
                other.skills.len()
            ),
            (1, 0, 1),
            "{name}"
        );
    }
}

#[test]
fn a_fresh_read_keeps_each_field_as_prefrontal_gave_it() {
    let fresh = decoded("fresh");
    assert_eq!(fresh.revision, Some(0));
    let board = capability(&fresh, "board/v1");
    assert_eq!(board.tag, "board/v1");
    assert_eq!(board.need, Need::Mandatory);
    assert!(board.checked && board.locked);
    // The board has no shared summary: absent, not empty.
    assert_eq!(board.summary, None);
    let read = capability(&fresh, "code.read/v1");
    assert_eq!(read.title, "Code reading");
    assert_eq!(read.need, Need::Recommended);
    assert_eq!(read.candidates, ["fixture-conflict", "fixture-read"]);
    assert_eq!(read.served_by.as_deref(), Some("fixture-read"));
    assert_eq!(
        read.deliveries,
        [Delivery::Direct, Delivery::Pinned, Delivery::Search]
    );
    assert_eq!(
        read.tools,
        [
            Tool {
                name: "read".into(),
                unticked: false
            },
            Tool {
                name: "outline".into(),
                unticked: false
            }
        ]
    );
    // The direct-only capability.
    let shell = capability(&fresh, "shell.exec/v1");
    assert_eq!(shell.deliveries, [Delivery::Direct]);
    assert!(!shell.checked);
    let web = capability(&fresh, "web.search/v1");
    assert_eq!(web.delivery, Delivery::Search);
    let flow = phone_flow(&fresh);
    assert_eq!(flow.package, "phone-template");
    assert_eq!(flow.state, State::NeedsSetup);
    assert_eq!(
        flow.requires,
        Some(Requires {
            modules: vec!["mock".into(), "plexus".into()]
        })
    );
    // Recorded before Prefrontal marked how a flow runs: no mark, which
    // says nothing about it.
    assert_eq!(flow.runs, None);
    let skill = &fresh.listed.skills[1];
    assert_eq!(
        (skill.id.as_str(), skill.need.clone()),
        ("fixture-skill", Need::Mandatory)
    );
    assert!(skill.locked);
}

#[test]
fn a_read_after_the_batch_shows_what_it_changed() {
    let after = decoded("after_changes");
    assert_eq!(after.revision, Some(1));
    let read = capability(&after, "code.read/v1");
    assert!(read.tools[1].unticked, "outline was unchecked");
    let web = capability(&after, "web.search/v1");
    assert!(web.checked);
    assert_eq!(web.delivery, Delivery::Pinned);
    let flow = phone_flow(&after);
    assert_eq!(flow.state, State::Served);
    assert!(flow.checked);
    assert!(after.listed.skills[0].checked);
}

#[test]
fn a_read_while_a_tool_provider_is_down_says_which_capability() {
    let down = decoded("provider_down");
    for (tag, state) in [
        ("board/v1", State::Other("provider_missing".into())),
        ("code.read/v1", State::Served),
        ("shell.exec/v1", State::Served),
        ("web.search/v1", State::ProviderDown),
        ("colliculus:image.generate/v1", State::ProviderDown),
    ] {
        assert_eq!(capability(&down, tag).state, state, "{tag}");
    }
}

/// One row this app can't read is left out; the rest of its list, and the
/// other lists, still show.
#[test]
fn an_unreadable_row_costs_only_itself() {
    let mut reply = case("fresh")["reply"].clone();
    raw_capability(&mut reply, "code.read/v1")["checked"] = json!("yes");
    reply["result"]["skills"][0] = json!({"id": "broken"});
    let answer = configuration(&serde_json::to_vec(&reply).unwrap()).unwrap();
    let tags: Vec<_> = answer
        .listed
        .capabilities
        .iter()
        .map(|c| c.tag.as_str())
        .collect();
    let other_tags: Vec<_> = reply["result"]["capabilities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["tag"].as_str().unwrap())
        .filter(|tag| *tag != "code.read/v1")
        .collect();
    assert_eq!(tags, other_tags);
    assert_eq!(answer.listed.skills.len(), 1);
    assert_eq!(answer.listed.flows.len(), 3);
}

/// A word this app doesn't know is kept as it came, and never costs the row.
#[test]
fn unknown_words_are_kept_as_they_came() {
    let mut reply = case("fresh")["reply"].clone();
    let row = raw_capability(&mut reply, "code.read/v1");
    row["need"] = json!("encouraged");
    row["delivery"] = json!("lazy");
    row["state"] = json!("warming_up");
    let answer = configuration(&serde_json::to_vec(&reply).unwrap()).unwrap();
    let row = capability(&answer, "code.read/v1");
    assert_eq!(row.need, Need::Other("encouraged".into()));
    assert_eq!(row.delivery, Delivery::Other("lazy".into()));
    assert_eq!(row.state, State::Other("warming_up".into()));
}

/// A reply without the `other` member doesn't say there are none.
#[test]
fn a_reply_without_others_is_kept_apart_from_none() {
    let mut reply = case("fresh")["reply"].clone();
    reply["result"].as_object_mut().unwrap().remove("other");
    let answer = configuration(&serde_json::to_vec(&reply).unwrap()).unwrap();
    assert_eq!(answer.other, None);
    assert_eq!(answer.capabilities().count(), 15);
    let fresh = decoded("fresh");
    assert_eq!(fresh.capabilities().count(), 16);
    assert_eq!(fresh.skills().count(), 3);
}

/// Before a hire, the read names a persona and has no Alfonso to revise:
/// the reply leaves the revision out, and the rest decodes alike.
#[test]
fn a_read_for_a_hire_has_no_revision() {
    let request = read_for_hire("swe-head");
    assert_eq!(request.op(), Op::CoreAgentConfiguration);
    assert_eq!(
        request.params(),
        &case("persona_defaults")["request"]["params"]
    );
    let mut reply = case("fresh")["reply"].clone();
    reply["result"].as_object_mut().unwrap().remove("revision");
    let answer = configuration(&serde_json::to_vec(&reply).unwrap()).unwrap();
    assert_eq!(answer.revision, None);
    assert_eq!(answer.listed, decoded("fresh").listed);
}

#[test]
fn the_read_request_is_the_samples() {
    let request = super::read("agent_00000002");
    assert_eq!(request.op(), Op::CoreAgentConfiguration);
    assert_eq!(Op::CoreAgentConfiguration.name(), "agent.configuration");
    assert_eq!(request.params(), &case("fresh")["request"]["params"]);
}

#[test]
fn the_recorded_existing_alfonso_read_keeps_tools_and_flows_but_not_legacy_skills() {
    let reply = reply_bytes("fresh");
    let legacy = configuration(&reply).unwrap();
    assert!(legacy.skills().next().is_some());
    let read = agent_configuration_reply(Ok(reply)).unwrap();
    assert_eq!(read.revision, legacy.revision);
    assert!(read.capabilities().eq(legacy.capabilities()));
    assert!(read.flows().eq(legacy.flows()));
    assert!(read.skills().next().is_none());
    assert!(read.skill_inventory.is_none());
}

/// The recorded batch with the values its flow change set for the flow's
/// template inputs taken out: the app sends a flow's check alone.
fn recorded_batch_without_flow_settings(name: &str) -> Value {
    let mut params = case(name)["request"]["params"].clone();
    let flow = params["changes"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|change| change["kind"] == "flow")
        .expect("the recorded batch changes a flow");
    assert!(
        flow.as_object_mut().unwrap().remove("settings").is_some(),
        "{name}: the recorded flow change sets its inputs"
    );
    params
}

/// The recording toggles a skill by checkmark. The app now sets its
/// delivery against an inventory revision instead.
fn recorded_supported_batch(name: &str) -> Value {
    let mut params = recorded_batch_without_flow_settings(name);
    params["changes"]
        .as_array_mut()
        .unwrap()
        .retain(|change| change["kind"] != "skill");
    params
}

/// Ordinary changes retain the recording's wire format except for flow
/// settings the app no longer sends. Both recorded replies still decode.
#[test]
fn ordinary_changes_keep_the_recorded_wire_format() {
    let mut code_read = Change::new(Kind::Capability, "code.read/v1");
    code_read.unticked_tools = Some(vec!["outline".into()]);
    let mut web = Change::new(Kind::Capability, "web.search/v1");
    web.checked = Some(true);
    web.delivery = Some(Delivery::Pinned);
    let mut flow = Change::new(Kind::Flow, "phone-template");
    flow.checked = Some(true);
    let request = configure("agent_00000002", &[code_read, web, flow], 0, "change").unwrap();
    assert_eq!(request.op(), Op::CoreAgentConfigure);
    assert_eq!(Op::CoreAgentConfigure.name(), "agent.configure");
    for name in ["configure", "replayed_configure"] {
        assert_eq!(request.params(), &recorded_supported_batch(name), "{name}");
        assert_eq!(
            configure_reply(Ok(reply_bytes(name))),
            Ok(Configured { revision: 1 }),
            "{name}"
        );
    }
}

/// A flow's change is its kind, its id and whether it is checked, and
/// nothing more.
#[test]
fn a_flow_change_is_its_check_alone() {
    let mut flow = Change::new(Kind::Flow, "synthetic-flow");
    flow.checked = Some(false);
    assert_eq!(
        serde_json::to_value(&flow).unwrap(),
        json!({"kind": "flow", "id": "synthetic-flow", "checked": false})
    );
}

/// How a flow runs is Prefrontal's own mark: `automatic` and `on_demand`
/// read as such, a word this app doesn't know is kept as it came, and a row
/// without the mark stays unmarked. The marks here are synthetic, set on the
/// pinned sample's rows, which were recorded before flows were marked.
#[test]
fn a_flows_run_mark_reads_as_given() {
    let mut reply = case("fresh")["reply"].clone();
    let flows = reply["result"]["flows"].as_array_mut().unwrap();
    flows[0]["runs"] = json!("automatic");
    flows[1]["runs"] = json!("on_demand");
    flows[2]["runs"] = json!("synthetic_unknown_mark");
    let read = configuration(&serde_json::to_vec(&reply).unwrap()).unwrap();
    let runs: Vec<Option<Runs>> = read.flows().map(|flow| flow.runs.clone()).collect();
    assert_eq!(
        runs,
        [
            Some(Runs::Automatic),
            Some(Runs::OnDemand),
            Some(Runs::Other("synthetic_unknown_mark".into())),
        ]
    );
    for name in [
        "fresh",
        "after_changes",
        "provider_down",
        "hired_configuration",
    ] {
        assert!(
            decoded(name).flows().all(|flow| flow.runs.is_none()),
            "{name}"
        );
    }
}

/// Each refusal the samples record reads as its own case, from an error
/// frame as it arrives live and from a reply body alike.
#[test]
fn every_refusal_sample_reads_as_its_own_case() {
    let cases = [
        ("configuration_changed", Refused::Changed(Some(1))),
        (
            "agent_moving",
            Refused::Move(crate::wire::change_move::Refusal::Moving, None),
        ),
        ("delivery_not_allowed", Refused::DeliveryNotAllowed),
        ("item_locked", Refused::Locked),
        ("served_by_unknown", Refused::ServedByUnknown),
        ("tool_name_clash", Refused::ToolNameClash),
        ("operator_carrier_required", Refused::OperatorOnly),
    ];
    for (name, expected) in cases {
        assert_eq!(
            configure_reply(Err(refusal(name))),
            Err(expected.clone()),
            "{name}"
        );
        assert_eq!(
            configure_reply(Ok(reply_bytes(name))),
            Err(expected),
            "{name} in a body"
        );
    }
}

#[test]
fn a_catalog_flow_waiting_for_confirmation_is_not_an_unsaved_or_rejected_change() {
    for (code, expected) in [
        ("flow_change_unconfirmed", Refused::FlowUnconfirmed),
        ("flow_change_pending", Refused::FlowPending),
        ("flow_change_must_be_alone", Refused::FlowAlone),
        ("flow_not_installed", Refused::FlowNotInstalled),
        ("flow_change_refused", Refused::FlowRefused),
    ] {
        let body = json!({"code":code,"message":"example","detail":{"code":"example_reason"}});
        let frame = CallError::Module(serde_json::from_value(body.clone()).unwrap());
        assert_eq!(configure_reply(Err(frame)), Err(expected.clone()));
        assert_eq!(
            configured(&serde_json::to_vec(&body).unwrap()),
            Err(expected)
        );
    }
}

#[test]
fn an_unknown_refusal_is_other_unless_prefrontal_is_only_busy() {
    let mut error = ErrorBody::new("zz_new_code", "words");
    assert_eq!(refused(&CallError::Module(error.clone())), Refused::Other);
    error.detail = Some(json!({"class": "transient"}));
    assert_eq!(refused(&CallError::Module(error)), Refused::Busy);
}

#[test]
fn an_answer_this_app_cannot_read_may_have_saved() {
    assert!(matches!(
        configure_reply(Ok(b"{\"result\":{\"rev\":2}}".to_vec())),
        Err(Refused::Unknown(_))
    ));
}

#[test]
fn a_read_the_person_may_not_make_reads_in_plain_words() {
    let words = configuration_reply(Err(refusal("operator_carrier_required"))).unwrap_err();
    assert!(!words.contains("operator_carrier_required"), "{words}");
}

/// The watch sends a hint, bare, at its start and after each change.
#[test]
fn the_watch_hints_decode_and_say_when_to_read_again() {
    let hints = &case("watch_hint")["reply"];
    let initial = hint(hints["initial"].to_string().as_bytes()).unwrap();
    assert_eq!(
        initial,
        Hint {
            agent: "agent_00000002".into(),
            kind: HintKind::Resync,
            revision: Some(0)
        }
    );
    let changed = hint(hints["changed"].to_string().as_bytes()).unwrap();
    assert_eq!(changed.kind, HintKind::Changed);
    assert_eq!(changed.revision, Some(1));
    assert_eq!(
        watch_params("agent_00000002"),
        case("watch_hint")["request"]["params"]
    );
    assert_eq!(
        Op::CoreAgentConfigurationWatch.name(),
        "agent.configuration_watch"
    );
    // A resync at the held revision needs no new read.
    assert!(initial.reads_again(None));
    assert!(!initial.reads_again(Some(0)));
    assert!(changed.reads_again(Some(0)));
    let bare = hint(br#"{"agentId":"a","kind":"compacted"}"#).unwrap();
    assert_eq!(bare.kind, HintKind::Other("compacted".into()));
    assert!(bare.reads_again(Some(3)));
}

#[test]
fn a_changed_hint_at_the_held_revision_reads_again() {
    let frame = hint(br#"{"agentId":"synthetic-agent","kind":"changed","revision":7}"#).unwrap();
    assert!(
        frame.reads_again(Some(7)),
        "a same-revision change can change the inventory"
    );
    assert!(hint(br#"{"agentId":"synthetic-agent","revision":7}"#).is_err());
}

/// The hire form's read of a persona's defaults is the sample's request,
/// and the persona's own lists decode apart from the others, with no
/// revision: the built-in persona names its own capabilities, and the
/// others hold one of each.
#[test]
fn a_persona_defaults_read_for_the_hire_form_is_the_samples() {
    let sample = case("persona_defaults");
    let request = read_for_hire("swe-head");
    assert_eq!(request.op().name(), sample["request"]["method"]);
    assert_eq!(request.params(), &sample["request"]["params"]);
    let read = preview_reply("swe-head", Ok(reply_bytes("persona_defaults"))).unwrap();
    assert_eq!(read.persona.id, "swe-head");
    assert_eq!(read.revision, None);
    assert_eq!(read.listed.capabilities.len(), 24);
    assert_eq!(read.listed.flows.len(), 10);
    let other = read.other.as_ref().expect("the sample lists the others");
    assert_eq!(
        (
            other.capabilities.len(),
            other.flows.len(),
            other.skills.len()
        ),
        (1, 1, 1)
    );
}

#[test]
fn replies_option_keeps_saved_and_applied_values_apart() {
    let saved = decoded("after_option_save");
    let [replies] = saved.options.as_deref().expect("the saved persona options") else {
        panic!("expected one saved persona option");
    };
    assert_eq!(replies.id, "reply_style");
    assert_eq!(replies.title, "Replies");
    assert_eq!(replies.default, "while_working");
    assert_eq!(replies.value, "end_of_turn");
    assert_eq!(replies.applied.as_deref(), Some("while_working"));
    assert_eq!(
        replies
            .values
            .iter()
            .map(|value| value.id.as_str())
            .collect::<Vec<_>>(),
        ["while_working", "end_of_turn"]
    );
    assert_eq!(
        decoded("persona_defaults").options.unwrap()[0].applied,
        None
    );

    let mut reply = case("fresh")["reply"].clone();
    reply["result"].as_object_mut().unwrap().remove("options");
    assert_eq!(
        configuration(&serde_json::to_vec(&reply).unwrap())
            .unwrap()
            .options,
        None
    );
}

#[test]
fn an_unready_catalog_persona_reads_without_its_version() {
    let read = decoded("unready_hire_persona");
    assert_eq!(read.persona.id, "@example/persona");
    assert_eq!(read.persona.version, None);
    assert_eq!(read.options.as_deref(), Some([].as_slice()));
}

/// A Catalog persona's package is refused until it is installed, which the
/// form says in its own words, as no failure. Prefrontal gives an id nobody
/// has the same refusal, so the persona asked about tells them apart: an
/// unknown built-in id keeps the read's own words.
#[test]
fn a_catalog_persona_not_yet_installed_reads_in_words() {
    let package = case("catalog_persona_not_found");
    let asked = package["request"]["params"]["personaId"].as_str().unwrap();
    assert_eq!(
        preview_reply(asked, Err(refusal("catalog_persona_not_found"))).unwrap_err(),
        NOT_INSTALLED
    );
    let nobody = case("persona_not_found");
    let asked = nobody["request"]["params"]["personaId"].as_str().unwrap();
    let unknown = preview_reply(asked, Err(refusal("persona_not_found"))).unwrap_err();
    assert_ne!(unknown, NOT_INSTALLED);
    assert!(!unknown.is_empty());
    // The two refusals are the same on the wire: only the id differs.
    assert_eq!(package["reply"], nobody["reply"]);
}

/// The wire words of a flow row's marks, written out here rather than
/// taken from the decoder, so a decoder that misreads one fails.
fn need_word(need: &Need) -> &str {
    match need {
        Need::Mandatory => "mandatory",
        Need::Recommended => "recommended",
        Need::Optional => "optional",
        Need::Other(word) => word,
    }
}

fn state_word(state: &State) -> &str {
    match state {
        State::Served => "served",
        State::ProviderDown => "provider_down",
        State::NeedsSetup => "needs_setup",
        State::Other(word) => word,
    }
}

fn runs_word(runs: &Runs) -> &str {
    match runs {
        Runs::Automatic => "automatic",
        Runs::OnDemand => "on_demand",
        Runs::Other(word) => word,
    }
}

/// A flow row reads with every value Prefrontal sent, and carries no
/// member this app leaves unread.
fn flow_as_sent(case: &str, flow: &Flow, sent: &Value) {
    let at = format!("{case} {}", flow.package);
    for member in sent.as_object().unwrap().keys() {
        assert!(
            [
                "package",
                "title",
                "summary",
                "can_turn_on",
                "can_turn_off",
                "need",
                "checked",
                "locked",
                "state",
                "requires",
                "runs",
                "flow_ids",
                "template_id",
            ]
            .contains(&member.as_str()),
            "{at}: {member} is left unread"
        );
    }
    assert_eq!(flow.package, sent["package"], "{at}");
    assert_eq!(flow.title, sent["title"], "{at}");
    assert_eq!(flow.summary.as_deref(), sent["summary"].as_str(), "{at}");
    assert_eq!(flow.can_turn_on, sent["can_turn_on"].as_bool(), "{at}");
    assert_eq!(flow.can_turn_off, sent["can_turn_off"].as_bool(), "{at}");
    assert_eq!(need_word(&flow.need), sent["need"], "{at}");
    assert_eq!(flow.checked, sent["checked"], "{at}");
    assert_eq!(flow.locked, sent["locked"], "{at}");
    assert_eq!(state_word(&flow.state), sent["state"], "{at}");
    assert_eq!(
        flow.requires
            .as_ref()
            .map(|requires| json!({ "modules": requires.modules })),
        sent.get("requires").cloned(),
        "{at}"
    );
    assert_eq!(
        flow.runs.as_ref().map(runs_word),
        sent.get("runs").and_then(Value::as_str),
        "{at}"
    );
    assert_eq!(
        flow.flow_ids.as_ref().map(|ids| json!(ids)),
        sent.get("flow_ids").cloned(),
        "{at}"
    );
    assert_eq!(
        flow.template_id.as_deref(),
        sent.get("template_id").and_then(Value::as_str),
        "{at}"
    );
}

fn ids(ids: &[&str]) -> Option<Vec<String>> {
    Some(ids.iter().map(|id| id.to_string()).collect())
}

/// The current samples' flow rows keep every value as recorded, including
/// each persona declaration's copy ids (listed, or explicitly none) and the
/// Catalog template a package maps to; rows that make no claim leave both
/// out.
#[test]
fn current_flow_rows_keep_their_copy_ids_and_templates_as_recorded() {
    let mut cases = Vec::new();
    for name in [
        "default_head_configuration",
        "after_catalog_install",
        "existing_alfonso_catalog_unavailable",
        "installed_unlisted_catalog_flow",
    ] {
        let reply = &current(name)["reply"];
        let read = configuration(&serde_json::to_vec(reply).unwrap())
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        let sent = &reply["result"];
        assert_eq!(read.persona.id, sent["persona"]["id"], "{name}");
        assert_eq!(read.revision, sent["revision"].as_u64(), "{name}");
        for (list, sent) in [
            (&read.listed, sent),
            (read.other.as_deref().unwrap(), &sent["other"]),
        ] {
            let flows = sent["flows"].as_array().unwrap();
            assert_eq!(list.flows.len(), flows.len(), "{name}");
            for (flow, sent) in list.flows.iter().zip(flows) {
                flow_as_sent(name, flow, sent);
            }
        }
        cases.push(read);
    }
    let [head, installed, unavailable, unlisted] = &cases[..] else {
        unreachable!()
    };
    let flow = |lists: &Lists, package: &str| {
        lists
            .flows
            .iter()
            .find(|flow| flow.package == package)
            .unwrap_or_else(|| panic!("no flow {package}"))
            .clone()
    };

    let board = flow(&head.listed, "board-tidy");
    assert_eq!(board.flow_ids, ids(&["board-tidy_5439ff4579b8eead"]));
    assert_eq!(board.template_id, None);
    let proposals = flow(&head.listed, "docs-proposals");
    assert_eq!(proposals.flow_ids, ids(&["sample-docs-proposals-copy"]));
    // A mandatory flow whose provider is missing declares no copies.
    assert_eq!(flow(&head.listed, "remind-at").flow_ids, None);
    let phone = flow(head.other.as_ref().unwrap(), "phone-template");
    assert_eq!((phone.flow_ids, phone.template_id), (None, None));

    let hello = flow(&installed.listed, "@example/hello-flow");
    assert_eq!(hello.template_id.as_deref(), Some("example--hello-flow"));
    // A Catalog flow the person added is no persona declaration.
    assert_eq!(hello.flow_ids, None);
    assert_eq!(
        flow(&installed.listed, "board-tidy").flow_ids,
        ids(&["board-tidy_5439ff4579b8eead"])
    );

    assert!(unavailable.listed.flows.is_empty());
    let keeper = flow(
        unavailable.other.as_ref().unwrap(),
        "@cortexkit/flow-memory-keeper-list",
    );
    assert_eq!(
        keeper.template_id.as_deref(),
        Some("cortexkit--flow-memory-keeper-list")
    );
    assert_eq!(keeper.flow_ids, None);
    for package in ["board-tidy", "phone-template", "remind-at"] {
        let row = flow(unavailable.other.as_ref().unwrap(), package);
        assert_eq!((row.flow_ids, row.template_id), (None, None), "{package}");
    }

    // A declaration with no copy says so with an empty list.
    assert_eq!(flow(&unlisted.listed, "board-tidy").flow_ids, ids(&[]));
}

/// The earlier samples were recorded before flow rows carried copy ids or
/// template ids: their rows read with neither, which is no claim either way.
#[test]
fn earlier_flow_rows_read_without_copy_ids_or_templates() {
    for name in [
        "fresh",
        "after_changes",
        "provider_down",
        "hired_configuration",
        "persona_defaults",
    ] {
        let sent = &case(name)["reply"]["result"];
        for rows in [&sent["flows"], &sent["other"]["flows"]] {
            for row in rows.as_array().unwrap() {
                assert!(row.get("flow_ids").is_none(), "{name}");
                assert!(row.get("template_id").is_none(), "{name}");
            }
        }
        let read = decoded(name);
        assert!(read.flows().count() > 0, "{name}");
        assert!(
            read.flows()
                .all(|flow| flow.flow_ids.is_none() && flow.template_id.is_none()),
            "{name}"
        );
    }
}

/// A refusal of the current samples as it arrives live: an error frame
/// with the recorded code, message and detail.
fn current_refusal(reply: &Value) -> CallError {
    let mut error = ErrorBody::new(
        reply["code"].as_str().unwrap(),
        reply["message"].as_str().unwrap(),
    );
    error.detail = reply.get("detail").cloned();
    CallError::Module(error)
}

/// Each recorded flow change keeps its wire format. The must-be-alone
/// recording also contains a legacy skill; only its flow can be built now.
/// Every recorded answer decodes from an error frame and a body alike.
#[test]
fn every_recorded_flow_change_replays_as_recorded() {
    let turn_on = |id: &str| {
        let mut change = Change::new(Kind::Flow, id);
        change.checked = Some(true);
        change
    };
    let watch = || turn_on("@example/flow-watch");
    let cases = [
        (
            "flow_change_applied",
            vec![watch()],
            5,
            "turn-on-pending",
            Ok(Configured { revision: 6 }),
        ),
        (
            "flow_change_must_be_alone",
            vec![watch()],
            5,
            "turn-on-mixed",
            Err(Refused::FlowAlone),
        ),
        (
            "flow_change_unconfirmed",
            vec![watch()],
            5,
            "turn-on-pending",
            Err(Refused::FlowUnconfirmed),
        ),
        (
            "flow_change_pending",
            vec![watch()],
            5,
            "turn-on-second",
            Err(Refused::FlowPending),
        ),
        (
            "flow_not_installed",
            vec![turn_on("@example/flow-missing")],
            6,
            "turn-on-not-installed",
            Err(Refused::FlowNotInstalled),
        ),
        (
            "flow_change_refused",
            vec![turn_on("@example/flow-blocked")],
            6,
            "turn-on-refused",
            Err(Refused::FlowRefused),
        ),
    ];
    for (name, changes, revision, key, outcome) in cases {
        let sample = current(name);
        let request = configure("agent_00000002", &changes, revision, key).unwrap();
        let mut params = sample["request"]["params"].clone();
        if name == "flow_change_must_be_alone" {
            params["changes"]
                .as_array_mut()
                .unwrap()
                .retain(|change| change["kind"] != "skill");
        }
        assert_eq!(request.op().name(), sample["request"]["method"], "{name}");
        assert_eq!(request.params(), &params, "{name}");
        let reply = &sample["reply"];
        let body = serde_json::to_vec(reply).unwrap();
        assert_eq!(configure_reply(Ok(body)), outcome, "{name}");
        if outcome.is_err() {
            assert_eq!(
                configure_reply(Err(current_refusal(reply))),
                outcome,
                "{name} as an error frame"
            );
        }
    }
    // The unconfirmed answer is retried with the very request that was then
    // applied; the pending refusal answered a second request's other key.
    assert_eq!(
        current("flow_change_unconfirmed")["request"],
        current("flow_change_applied")["request"]
    );
    assert_ne!(
        current("flow_change_pending")["request"]["params"]["requestKey"],
        current("flow_change_applied")["request"]["params"]["requestKey"]
    );
}

// The v1.12 samples that read a private persona by its slot, whose
// checksums tests/pin_checksums.rs checks.
const V1_12: &str = include_str!("../../../../../fixtures/agent-configuration-v1.12/samples.json");

fn v1_12(name: &str) -> Value {
    let samples: Value = serde_json::from_str(V1_12).unwrap();
    samples
        .get(name)
        .unwrap_or_else(|| panic!("no v1.12 sample {name}"))
        .clone()
}

/// How many rows of each list a reply carries: its own lists, then
/// `other`'s.
fn raw_counts(result: &Value) -> [usize; 6] {
    let count = |list: &Value| list.as_array().map_or(0, Vec::len);
    let other = &result["other"];
    [
        count(&result["capabilities"]),
        count(&result["flows"]),
        count(&result["skills"]),
        count(&other["capabilities"]),
        count(&other["flows"]),
        count(&other["skills"]),
    ]
}

fn decoded_counts(read: &Configuration) -> [usize; 6] {
    let other = read
        .other
        .as_ref()
        .expect("a persona read lists the others");
    [
        read.listed.capabilities.len(),
        read.listed.flows.len(),
        read.listed.skills.len(),
        other.capabilities.len(),
        other.flows.len(),
        other.skills.len(),
    ]
}

/// A configuration without the built-in persona can have fewer listed
/// tools. No row should be lost or cross to the other list on that account.
#[test]
fn catalog_only_configurations_keep_every_row_and_revision() {
    let samples: Value = serde_json::from_str(V1_12).unwrap();
    let mut totals = [0; 6];
    let mut reads = 0;
    let mut refused = 0;
    for (name, sample) in samples.as_object().unwrap() {
        if sample["request"]["method"] != "agent.configuration" {
            continue;
        }
        let reply = &sample["reply"];
        let Some(result) = reply.get("result") else {
            assert!(
                configuration_reply(Err(current_refusal(reply))).is_err(),
                "{name}"
            );
            refused += 1;
            continue;
        };
        let read = configuration_reply(Ok(serde_json::to_vec(reply).unwrap()))
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_eq!(read.persona.id, result["persona"]["id"], "{name}");
        assert_eq!(read.revision, result["revision"].as_u64(), "{name}");
        assert_eq!(decoded_counts(&read), raw_counts(result), "{name}");
        for (total, count) in totals.iter_mut().zip(decoded_counts(&read)) {
            *total += count;
        }
        reads += 1;
    }
    assert_eq!((reads, refused), (24, 4));
    assert_eq!(totals, [66, 24, 26, 59, 15, 24]);
}

/// Every case the samples ask with a `personaId` goes out as recorded and
/// replays through the reader: an answer decodes every row of every list,
/// with no revision, and a refusal reads as no configuration. A private
/// persona is asked by its exact slot.
#[test]
fn every_persona_id_case_replays_through_the_reader() {
    let samples: Value = serde_json::from_str(V1_12).unwrap();
    let mut replayed = Vec::new();
    for (name, case) in samples.as_object().unwrap() {
        let Some(asked) = case["request"]["params"]["personaId"].as_str() else {
            continue;
        };
        let persona = match SlotReference::parse(asked) {
            Some(slot) => PersonaRef::Private(slot),
            None => PersonaRef::Named(asked.to_owned()),
        };
        assert_eq!(persona.wire(), asked, "{name}");
        let request = read_for_hire(&persona.wire());
        assert_eq!(request.op().name(), case["request"]["method"], "{name}");
        assert_eq!(request.params(), &case["request"]["params"], "{name}");
        let reply = &case["reply"];
        if let Some(result) = reply.get("result") {
            let read = configuration_reply(Ok(serde_json::to_vec(reply).unwrap()))
                .unwrap_or_else(|error| panic!("{name}: {error}"));
            assert_eq!(read.revision, None, "{name}");
            assert_eq!(decoded_counts(&read), raw_counts(result), "{name}");
            assert_eq!(read.persona.id, result["persona"]["id"], "{name}");
            // Live replies come wrapped; a bare body isn't Prefrontal's.
            let bare = serde_json::to_vec(result).unwrap();
            assert!(configuration(&bare).is_err(), "{name}");
        } else {
            assert_eq!(reply["code"], "persona_not_found", "{name}");
            assert!(
                configuration_reply(Err(current_refusal(reply))).is_err(),
                "{name}"
            );
        }
        replayed.push(name.as_str().to_owned());
    }
    replayed.sort();
    assert_eq!(
        replayed,
        [
            "catalog_persona_catalog_unavailable",
            "catalog_persona_checked_served",
            "catalog_persona_not_found",
            "catalog_persona_optional_served",
            "persona_defaults",
            "persona_not_found",
            "private_persona_configuration",
            "private_persona_not_found",
        ]
    );
}

/// A private persona's read names its own entries and, apart, the ones
/// this computer serves that it doesn't list, each by the service's name.
#[test]
fn a_private_persona_reads_by_its_slot_with_its_own_lists_and_the_others() {
    let case = v1_12("private_persona_configuration");
    let slot = case["request"]["params"]["personaId"].as_str().unwrap();
    let slot = SlotReference::parse(slot).expect("the sample asks by a slot");
    assert_eq!(slot.slug.as_str(), "config-notes");
    let request = read_for_hire(&PersonaRef::Private(slot.clone()).wire());
    assert_eq!(request.params(), &case["request"]["params"]);
    let read = configuration(&serde_json::to_vec(&case["reply"]).unwrap()).unwrap();
    assert_eq!(read.persona.id, "local:persona-config-notes");
    assert_eq!(read.persona.version.as_deref(), Some(slot.digest.as_str()));
    let titles = |rows: Vec<(&str, &str)>| -> Vec<(String, String)> {
        rows.into_iter()
            .map(|(id, title)| (id.to_owned(), title.to_owned()))
            .collect()
    };
    let capabilities = |rows: &[Capability]| {
        titles(
            rows.iter()
                .map(|row| (row.tag.as_str(), row.title.as_str()))
                .collect(),
        )
    };
    let flows = |rows: &[Flow]| {
        titles(
            rows.iter()
                .map(|row| (row.package.as_str(), row.title.as_str()))
                .collect(),
        )
    };
    assert_eq!(
        capabilities(&read.listed.capabilities),
        titles(vec![("code.read/v1", "Code reading")])
    );
    assert_eq!(
        flows(&read.listed.flows),
        titles(vec![("@example/flow-inherited", "@example/flow-inherited")])
    );
    assert!(read.listed.skills.is_empty());
    let other = read.other.as_ref().unwrap();
    assert_eq!(
        capabilities(&other.capabilities),
        titles(vec![
            ("code.search/v1", "Code search"),
            ("shell.exec/v1", "Shell commands"),
            ("web.search/v1", "Web search"),
        ])
    );
    assert_eq!(
        flows(&other.flows),
        titles(vec![("phone-template", "Fixture flow")])
    );
    // The earlier catalog recording also includes two unavailable providers.
    // They are still real rows, unlike providers omitted from a later reply.
    let earlier = current("catalog_persona_catalog_unavailable");
    let catalog = configuration(&serde_json::to_vec(&earlier["reply"]).unwrap()).unwrap();
    assert_eq!(
        flows(&catalog.other.unwrap().flows),
        titles(vec![
            ("board-tidy", "board-tidy"),
            ("phone-template", "Fixture flow"),
            ("remind-at", "remind-at"),
        ])
    );
    assert_eq!(
        other
            .skills
            .iter()
            .map(|row| (row.id.as_str(), row.title.as_str()))
            .collect::<Vec<_>>(),
        [("fixture-extra", "Extra fixture skill")]
    );
}
