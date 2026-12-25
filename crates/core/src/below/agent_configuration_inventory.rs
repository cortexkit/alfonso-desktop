//! Tests of `crate::wire::agent_configuration` that need a page: its words, rows or controls.

use crate::panes::persona_config::Draft;
use crate::panes::persona_config::diff;
use crate::panes::persona_config::skills;
use crate::wire::agent_configuration::autonomy::Autonomy;
use crate::wire::agent_configuration::inventory::SkillChoice;
use crate::wire::agent_configuration::inventory::SkillReasonCode;
use crate::wire::agent_configuration::inventory::SkillSourceKind;
use crate::wire::agent_configuration::*;
use serde_json::Value;
use serde_json::json;
use std::collections::BTreeMap;

// These Skill Inventory replies are synthetic. The producer replies recorded
// in the wire tests predate the inventory.
fn synthetic_row(id: &str) -> Value {
    json!({
        "id": id, "title": "A synthetic skill",
        "source": {"kind": "shared", "label": "Shared", "reference": "Example reference"},
        "personaNeed": "recommended", "effective": "search", "default": "off",
        "allowed": ["off", "search", "pinned"], "override": null, "pinState": "absent",
    })
}

fn synthetic_result() -> Value {
    json!({
        "persona": {"id": "example"}, "revision": 17,
        "supportsAutonomyLevel": true,
        "capabilities": [{
            "tag": "toolbox", "title": "Toolbox", "checked": true, "locked": false,
            "need": "optional", "delivery": "direct", "deliveries": ["direct", "search"],
            "state": "served", "served_by": "toolbox-module", "candidates": ["toolbox-module"],
            "tools": [{"name": "one_tool", "unticked": false}],
        }],
        "flows": [], "other": {"capabilities": [], "flows": []},
    })
}

fn synthetic_inventory(items: Value, sources: Value) -> Value {
    json!({"revision": " inventory-1 ", "items": items, "unavailableSources": sources})
}

fn wrapped(result: &Value) -> Vec<u8> {
    serde_json::to_vec(&json!({"result": result})).unwrap()
}

fn existing(result: &Value) -> Configuration {
    agent_configuration_reply(Ok(wrapped(result))).unwrap()
}

fn mutate(object: &mut Value, key: &str, value: Option<Value>) {
    if let Some(value) = value {
        object[key] = value;
    } else {
        object.as_object_mut().unwrap().remove(key);
    }
}

fn synthetic_legacy_skill(title: &str, checked: bool) -> Value {
    json!({
        "id": "same-legacy-id", "title": title, "need": "optional", "checked": checked,
        "locked": false, "delivery": "search", "deliveries": ["search"],
    })
}

#[test]
fn request_context_distinguishes_agent_inventory_from_persona_lists() {
    for inventory in [
        None,
        Some(json!({"revision": " \t", "items": [], "unavailableSources": []})),
        Some(synthetic_inventory(
            json!([synthetic_row("current")]),
            json!([]),
        )),
    ] {
        let valid = inventory
            .as_ref()
            .is_some_and(|v| v["items"].as_array().unwrap().len() == 1);
        let mut result = synthetic_result();
        mutate(&mut result, "skillInventory", inventory);
        assert!(
            configuration_reply(Ok(wrapped(&result))).is_err(),
            "missing skills"
        );
        assert!(
            preview_reply("example", Ok(wrapped(&result))).is_err(),
            "missing skills"
        );

        // The same reply can still stage a tools-only Save for an Alfonso.
        for legacy in [
            None,
            Some((json!(7), json!(false))),
            Some((
                json!([synthetic_legacy_skill("Listed", true)]),
                json!([synthetic_legacy_skill("Other", false)]),
            )),
        ] {
            let mut answer = result.clone();
            if let Some((listed, other)) = legacy {
                answer["skills"] = listed;
                answer["other"]["skills"] = other;
            }
            let read = existing(&answer);
            assert_eq!(read.skill_inventory.is_some(), valid);
            assert_eq!(read.autonomy, Autonomy::Inherited);
            assert!(read.other.is_some());
            assert_eq!(read.skills().count(), 0);
            assert!(diff(&read, &read).is_empty());
            let mut draft = Draft::new(read);
            assert!(draft.toggle_tool("toolbox", "one_tool"));
            let request = configure("example", &draft.changes(), 17, "tools-only").unwrap();
            assert_eq!(
                request.params(),
                &json!({
                    "agentId": "example", "expectedRevision": 17, "requestKey": "tools-only",
                    "changes": [{"kind": "capability", "id": "toolbox", "unticked_tools": ["one_tool"]}],
                })
            );
        }

        result["skills"] = json!([synthetic_legacy_skill("Listed", true)]);
        assert!(
            configuration_reply(Ok(wrapped(&result))).is_err(),
            "missing other.skills"
        );
        result["other"]["skills"] = json!([synthetic_legacy_skill("Other", false)]);
        for read in [
            configuration_reply(Ok(wrapped(&result))),
            preview_reply("example", Ok(wrapped(&result))),
        ] {
            let read = read.unwrap();
            assert!(read.skill_inventory.is_none());
            assert_eq!(read.listed.skills[0].title, "Listed");
            assert_eq!(read.other.unwrap().skills[0].title, "Other");
        }
    }
}

/// Agent Coordination's own replies: every row and every report of a source
/// it couldn't read comes through, field by field, and none is called
/// partial. A plugin's skills are missing while Service Connections can't
/// say what they are, which the report says and the list doesn't hide.
#[test]
fn the_recorded_lists_read_whole() {
    let recorded: Value =
        serde_json::from_str(fixture!("agent-configuration-skills-v1/samples.json")).unwrap();
    let word = |choice: &Option<SkillChoice>| match choice {
        None => Value::Null,
        Some(SkillChoice::Known(mode)) => json!(mode),
        Some(SkillChoice::Unknown(word)) => panic!("unknown choice {word}"),
    };
    let mut read = BTreeMap::new();
    for (name, exchange) in recorded.as_object().unwrap() {
        let result = &exchange["reply"]["result"];
        let served = &result["skillInventory"];
        let configuration =
            agent_configuration_reply(Ok(serde_json::to_vec(&exchange["reply"]).unwrap())).unwrap();
        let inventory = *configuration.skill_inventory.expect("the list is served");
        assert!(!inventory.partial, "{name}");
        assert_eq!(json!(inventory.revision), served["revision"], "{name}");
        let rows = served["items"].as_array().unwrap();
        assert_eq!(inventory.items.len(), rows.len(), "{name}");
        for (row, raw) in inventory.items.iter().zip(rows) {
            assert_eq!(json!(row.id), raw["id"]);
            assert_eq!(json!(row.title), raw["title"]);
            assert_eq!(json!(row.source.label), raw["source"]["label"]);
            assert_eq!(word(&row.effective), raw["effective"]);
            assert_eq!(word(&row.saved_override), raw["override"]);
            assert_eq!(word(&Some(row.default.clone())), raw["default"]);
            assert_eq!(json!(row.allowed), raw["allowed"]);
            assert_eq!(json!(row.reason), raw["reason"]);
            assert_ne!(row.reason_code, Some(SkillReasonCode::Unknown));
            assert_eq!(row.reason_code.is_none(), raw["reasonCode"].is_null());
            assert_eq!(skills::editable(row), raw["reasonCode"].is_null());
        }
        let reasons: Vec<&Value> = served["unavailableSources"]
            .as_array()
            .unwrap()
            .iter()
            .map(|source| &source["reason"])
            .collect();
        assert_eq!(json!(inventory.unavailable_sources), json!(reasons));
        read.insert(name.as_str(), inventory);
    }
    assert_eq!(read["skills_chosen"], read["skills_chosen_paired"]);
    let absent = &read["skills"].items[0];
    assert_eq!(absent.reason_code, Some(SkillReasonCode::NotInstalled));
    assert!(absent.allowed.is_empty() && absent.effective.is_none());
    for name in ["skills_plugin_unread", "skills_connections_down"] {
        let inventory = &read[name];
        assert_eq!(inventory.unavailable_sources.len(), 1, "{name}");
        assert!(
            inventory
                .items
                .iter()
                .all(|row| row.source.kind != SkillSourceKind::PluginPackage)
        );
    }
}
