use serde_json::json;

use super::*;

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

fn read_inventory(items: Value, sources: Value) -> SkillInventory {
    let mut result = synthetic_result();
    result["skillInventory"] = synthetic_inventory(items, sources);
    *existing(&result).skill_inventory.unwrap()
}

fn mutate(object: &mut Value, key: &str, value: Option<Value>) {
    if let Some(value) = value {
        object[key] = value;
    } else {
        object.as_object_mut().unwrap().remove(key);
    }
}

#[test]
fn an_unreadable_envelope_does_not_replace_the_rest_of_the_agent_read() {
    let mut result = synthetic_result();
    for value in [
        json!(null),
        json!("revision"),
        json!([]),
        json!(17),
        json!({}),
    ] {
        result["skillInventory"] = value;
        let read = existing(&result);
        assert!(read.skill_inventory.is_none());
        assert_eq!(read.revision, Some(17));
        assert_eq!(read.capabilities().count(), 1);
    }
    for key in ["revision", "items", "unavailableSources"] {
        for value in [
            None,
            Some(json!(null)),
            Some(json!({})),
            Some(json!(5)),
            Some(json!(" \n")),
        ] {
            result["skillInventory"] = synthetic_inventory(json!([]), json!([]));
            mutate(&mut result["skillInventory"], key, value.clone());
            assert!(
                existing(&result).skill_inventory.is_none(),
                "{key}: {value:?}"
            );
        }
    }
    assert!(agent_configuration_reply(Ok(serde_json::to_vec(&result).unwrap())).is_err());
}

#[test]
fn a_malformed_twin_excludes_both_rows_without_affecting_unrelated_ids() {
    let mut malformed_twin = synthetic_row("duplicate");
    malformed_twin["title"] = json!(null);
    let read = read_inventory(
        json!([
            synthetic_row("duplicate"),
            malformed_twin,
            synthetic_row(" duplicate "),
            synthetic_row("independent"),
        ]),
        json!([]),
    );
    assert_eq!(read.revision, " inventory-1 ");
    assert_eq!(
        read.items
            .iter()
            .map(|row| row.id.as_str())
            .collect::<Vec<_>>(),
        [" duplicate ", "independent"],
        "both carriers of the duplicate id must be omitted"
    );
    assert!(read.partial);
    assert!(!read.is_empty());
    let unrelated = &read.items[1];
    assert_eq!(unrelated.saved_override, None);
    assert_eq!(
        unrelated.effective,
        Some(SkillChoice::Known(SkillMode::Search))
    );
    assert!(unrelated.allowed.contains(&SkillMode::Search));
}

fn assert_omitted(row: Value, field: &str) {
    let read = read_inventory(json!([row, synthetic_row("good")]), json!([]));
    assert!(read.partial, "{field}");
    assert_eq!(read.items.len(), 1, "{field}");
    assert_eq!(read.items[0].id, "good", "{field}");
}

#[test]
fn required_fields_are_validated_row_by_row() {
    for key in ["id", "title", "source", "override", "effective", "default"] {
        for value in [None, Some(json!(7)), Some(json!({})), Some(json!(null))] {
            if matches!(key, "override" | "effective") && value == Some(Value::Null) {
                continue;
            }
            let mut row = synthetic_row("candidate");
            mutate(&mut row, key, value);
            assert_omitted(row, key);
        }
    }
    for key in ["id", "title"] {
        let mut row = synthetic_row("candidate");
        row[key] = json!(" \n\t");
        assert_omitted(row, key);
    }
    for key in ["kind", "label"] {
        for value in [None, Some(json!(null)), Some(json!(7)), Some(json!(" \t"))] {
            let mut row = synthetic_row("candidate");
            mutate(&mut row["source"], key, value);
            assert_omitted(row, key);
        }
    }
    for source in [
        json!("shared"),
        json!([]),
        json!({"kind": "server", "label": "Server"}),
    ] {
        let mut row = synthetic_row("candidate");
        row["source"] = source;
        assert_omitted(row, "source");
    }
}

#[test]
fn null_choices_and_future_words_are_not_guessed() {
    let mut row = synthetic_row("unknown-choices");
    row["effective"] = json!(null);
    row["override"] = json!("future-override");
    row["default"] = json!("future-default");
    row["reason"] = json!("Can't see the installed source.");
    let mut future_effective = synthetic_row("future-effective");
    future_effective["effective"] = json!("future-effective");
    let read = read_inventory(json!([row, future_effective]), json!([]));
    assert!(!read.partial);
    let unknown = &read.items[0];
    assert_eq!(unknown.effective, None);
    assert_eq!(
        unknown.saved_override,
        Some(SkillChoice::Unknown("future-override".into()))
    );
    assert_eq!(
        unknown.default,
        SkillChoice::Unknown("future-default".into())
    );
    assert_eq!(
        unknown.reason.as_deref(),
        Some("Can't see the installed source.")
    );
    assert_eq!(unknown.reason_code, None);
    let inherited = &read.items[1];
    assert_eq!(
        inherited.effective,
        Some(SkillChoice::Unknown("future-effective".into()))
    );
    assert_eq!(inherited.saved_override, None);
    assert_eq!(inherited.default.known(), Some(SkillMode::Off));
}

#[test]
fn a_missing_or_invalid_offer_is_empty_and_never_asks_the_reader_to_guess() {
    for allowed in [
        None,
        Some(json!(null)),
        Some(json!("off")),
        Some(json!({"search": true})),
        Some(json!([])),
    ] {
        let mut row = synthetic_row("no-offer");
        row["override"] = json!("pinned");
        mutate(&mut row, "allowed", allowed);
        let read = read_inventory(json!([row]), json!([]));
        assert!(!read.partial);
        assert_eq!(read.items.len(), 1);
        assert!(read.items[0].allowed.is_empty());
        assert_eq!(
            read.items[0].saved_override,
            Some(SkillChoice::Known(SkillMode::Pinned))
        );
    }
    let mut row = synthetic_row("filtered-offer");
    row["allowed"] = json!([
        "search",
        "off",
        "search",
        "future-mode",
        "direct",
        null,
        {},
        17
    ]);
    let read = read_inventory(json!([row]), json!([]));
    assert!(!read.partial);
    assert_eq!(
        read.items[0].allowed,
        [SkillMode::Off, SkillMode::Search].into()
    );
}

#[test]
fn optional_fields_fail_independently_of_the_choice_and_the_offer() {
    for value in [
        None,
        Some(json!(null)),
        Some(json!(17)),
        Some(json!("future-word")),
    ] {
        let mut row = synthetic_row("optional-fields");
        for key in ["personaNeed", "pinState", "reason", "reasonCode"] {
            mutate(&mut row, key, value.clone());
        }
        mutate(&mut row["source"], "reference", value.clone());
        let read = read_inventory(json!([row]), json!([]));
        assert!(!read.partial);
        let row = &read.items[0];
        assert_eq!(row.persona_need, None);
        assert_eq!(row.pin_state, SkillPinState::Unknown);
        assert_eq!(
            row.reason_code,
            value
                .as_ref()
                .filter(|value| !value.is_null())
                .map(|_| SkillReasonCode::Unknown),
            "null says that nothing holds the skill back"
        );
        let text = value.as_ref().and_then(Value::as_str);
        assert_eq!(row.reason.as_deref(), text);
        assert_eq!(row.source.reference.as_deref(), text);
        assert_eq!(row.effective, Some(SkillChoice::Known(SkillMode::Search)));
        assert_eq!(row.allowed.len(), 3);
    }
}

#[test]
fn the_known_sources_and_status_words_are_kept_separate() {
    for (kind, source_kind, persona_need, need, pin, state) in [
        (
            "shared",
            SkillSourceKind::Shared,
            "optional",
            Some(SkillPersonaNeed::Optional),
            "absent",
            SkillPinState::Absent,
        ),
        (
            "project",
            SkillSourceKind::Project,
            "recommended",
            Some(SkillPersonaNeed::Recommended),
            "pending_add",
            SkillPinState::PendingAdd,
        ),
        (
            "package",
            SkillSourceKind::Package,
            "mandatory",
            Some(SkillPersonaNeed::Mandatory),
            "present",
            SkillPinState::Present,
        ),
        (
            "plugin_package",
            SkillSourceKind::PluginPackage,
            "future",
            None,
            "pending_remove",
            SkillPinState::PendingRemove,
        ),
        (
            "plugin_package",
            SkillSourceKind::PluginPackage,
            "future",
            None,
            "unknown",
            SkillPinState::Unknown,
        ),
    ] {
        let mut row = synthetic_row("status");
        row["source"]["kind"] = json!(kind);
        row["source"]["label"] = json!("  Provided label  ");
        row["source"]["reference"] = json!("  <Provided reference>  ");
        row["personaNeed"] = json!(persona_need);
        row["pinState"] = json!(pin);
        let read = read_inventory(json!([row]), json!([]));
        assert_eq!(read.items[0].source.kind, source_kind);
        assert_eq!(read.items[0].source.label, "  Provided label  ");
        assert_eq!(
            read.items[0].source.reference.as_deref(),
            Some("  <Provided reference>  ")
        );
        assert_eq!(read.items[0].persona_need, need);
        assert_eq!(read.items[0].pin_state, state);
    }
    for (code, expected) in [
        ("persona_required", SkillReasonCode::PersonaRequired),
        ("permission_required", SkillReasonCode::PermissionRequired),
        ("not_installed", SkillReasonCode::NotInstalled),
        ("source_unavailable", SkillReasonCode::SourceUnavailable),
        ("conflicting_choices", SkillReasonCode::ConflictingChoices),
        ("pin_limit", SkillReasonCode::PinLimit),
    ] {
        let mut row = synthetic_row("restriction");
        row["reasonCode"] = json!(code);
        let read = read_inventory(json!([row]), json!([]));
        assert_eq!(read.items[0].reason_code, Some(expected));
        assert_eq!(read.items[0].reason, None);
    }
}

#[test]
fn only_unqualified_absence_is_empty() {
    let empty = read_inventory(json!([]), json!([]));
    assert!(!empty.partial);
    assert!(empty.is_empty());
    for items in [json!([]), json!([synthetic_row("good")])] {
        let count = items.as_array().unwrap().len();
        let partial = read_inventory(items, json!([null]));
        assert!(partial.partial);
        assert!(!partial.is_empty());
        assert_eq!(partial.items.len(), count);
        assert!(partial.unavailable_sources.is_empty());
    }
    let source_only = read_inventory(
        json!([]),
        json!([{"kind": "unknown source", "reason": "Cannot list."}]),
    );
    assert!(!source_only.partial);
    assert!(!source_only.is_empty());
    assert_eq!(source_only.unavailable_sources, ["Cannot list."]);
    let items_only = read_inventory(json!([null]), json!([]));
    assert!(items_only.partial);
    assert!(!items_only.is_empty());
}

#[test]
fn diagnostics_include_positions_and_classifications_but_never_skill_content() {
    let mut row = synthetic_row("PRIVATE-ID");
    row["title"] = json!("PRIVATE-TITLE");
    row["source"]["reference"] = json!("PRIVATE-REFERENCE");
    row["reason"] = json!("PRIVATE-REASON");
    row["effective"] = json!({"PRIVATE-VALUE": true});
    let records = crate::log::capture(|| {
        let read = read_inventory(
            json!([synthetic_row("good"), row, synthetic_row("second")]),
            json!([
                {"reason": "Keep the first reason"},
                {"kind": "PRIVATE-KIND", "reason": ["PRIVATE-REPORT"]},
                {"kind": 3, "reason": "Keep the second reason"},
            ]),
        );
        assert!(read.partial);
        assert_eq!(read.items.len(), 2);
        assert_eq!(
            read.unavailable_sources,
            ["Keep the first reason", "Keep the second reason"]
        );
    });
    assert_eq!(records.len(), 2);
    assert!(
        records[0]
            .ends_with("configuration: skipped skill item at index 1: invalid effective choice\n")
    );
    assert!(
        records[1]
            .ends_with("configuration: skipped skill source report at index 1: invalid reason\n")
    );
    assert!(!records.iter().any(|line| line.contains("PRIVATE-")));
}

#[test]
fn even_a_number_outside_json_values_range_stays_local_to_its_row() {
    let mut result = synthetic_result();
    let mut row = synthetic_row("bad-number");
    row["override"] = json!("synthetic-oversized");
    result["skillInventory"] = synthetic_inventory(json!([row, synthetic_row("good")]), json!([]));
    let reply = String::from_utf8(wrapped(&result))
        .unwrap()
        .replace("\"synthetic-oversized\"", "1e500");
    let inventory = agent_configuration_reply(Ok(reply.into_bytes()))
        .unwrap()
        .skill_inventory
        .unwrap();
    assert!(inventory.partial);
    assert_eq!(inventory.items.len(), 1);
    assert_eq!(inventory.items[0].id, "good");
}
