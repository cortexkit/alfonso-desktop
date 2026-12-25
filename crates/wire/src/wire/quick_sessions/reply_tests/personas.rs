use super::*;

fn private_row() -> Value {
    let slot = private_slot();
    let mut row = chat_row();
    row["persona"] = slot["persona"].clone();
    row["persona_version"] = slot["version"].clone();
    row["persona_incarnation"] = slot["version"].clone();
    row
}

#[test]
fn private_selector_accepts_the_slug_length_boundaries_and_whole_segments() {
    let slot = private_slot();
    let digest = slot["version"].as_str().unwrap();
    for slug in ["0".into(), "a0-b-9".into(), "z".repeat(114)] {
        assert_eq!(
            classify_selector(&format!("local:persona-{slug}@{digest}")),
            Selector::Private { digest }
        );
    }
}

#[test]
fn malformed_local_selectors_are_never_catalog_selectors_or_valid_rows() {
    let slot = private_slot();
    let digest = slot["version"].as_str().unwrap();
    let row = private_row();
    let malformed = [
        String::from("local:persona-slug"),
        format!("local:persona-@{digest}"),
        format!("local:persona-{}@{digest}", "a".repeat(115)),
        format!("local:persona-slug@{}", &digest[..63]),
        format!("local:persona-slug@{digest}0"),
        format!("local:persona-slug@{}", digest.to_ascii_uppercase()),
        format!("local:persona-slug@{}g", &digest[..63]),
        format!("local:persona-Slug@{digest}"),
        format!("local:persona-s_lug@{digest}"),
        format!("local:persona-s--lug@{digest}"),
        format!("local:persona--slug@{digest}"),
        format!("local:persona-slug-@{digest}"),
        format!("local:persona-slug@@{digest}"),
        format!("local:slug@{digest}"),
        format!("local:persona-é@{digest}"),
    ];
    for selector in malformed {
        assert_eq!(
            classify_selector(&selector),
            Selector::MalformedPrivate,
            "{selector}"
        );
        let mut row = row.clone();
        row["persona"] = json!(selector);
        assert!(matches!(
            decode_open(&open_body(row)),
            Err(RowError::PersonaSelector)
        ));
    }
}

#[test]
fn private_row_keeps_the_exact_selector_and_both_digest_fields() {
    let slot = private_slot();
    let row = decode_open(&open_body(private_row())).unwrap();
    assert_eq!(row.persona, slot["persona"]);
    assert_eq!(row.persona_version, slot["version"]);
    assert_eq!(row.persona_incarnation, slot["version"]);
}

#[test]
fn private_row_version_and_incarnation_must_each_equal_the_digest() {
    let other_digest = "f".repeat(64);
    for invalid in ["", &other_digest] {
        let mut row = private_row();
        row["persona_version"] = json!(invalid);
        assert!(matches!(
            decode_open(&open_body(row)),
            Err(RowError::PersonaVersion)
        ));

        let mut row = private_row();
        row["persona_incarnation"] = json!(invalid);
        assert!(matches!(
            decode_open(&open_body(row)),
            Err(RowError::PersonaIncarnation)
        ));
    }
}

#[test]
fn catalog_row_requires_two_nonempty_but_independently_opaque_fields() {
    let mut row = chat_row();
    row["persona_version"] = json!("1.2.3");
    row["persona_incarnation"] = json!("opaque-incarnation");
    let decoded = decode_open(&open_body(row.clone())).unwrap();
    assert_eq!(classify_selector(&decoded.persona), Selector::Catalog);
    assert_eq!(decoded.persona_version, "1.2.3");
    assert_eq!(decoded.persona_incarnation, "opaque-incarnation");
    let mut empty_version = row.clone();
    empty_version["persona_version"] = json!("");
    assert!(matches!(
        decode_open(&open_body(empty_version)),
        Err(RowError::PersonaVersion)
    ));
    row["persona_incarnation"] = json!("");
    assert!(matches!(
        decode_open(&open_body(row)),
        Err(RowError::PersonaIncarnation)
    ));
}

#[test]
fn persona_reads_keep_missing_slots_and_candidate_metadata() {
    let fixture = recording(PERSONAS, "read-not-installed.json");
    let choices = personas_outcome(Ok(&bytes(&fixture["reply"]))).unwrap();
    let missing = &choices.slots[0];
    assert_eq!(missing.persona, "@example/session-custom");
    assert_eq!(missing.state, SlotState::NotInstalled);
    assert_eq!(missing.version, None);
    assert!(!missing.has_matching_version());
    assert_eq!(choices.candidates.len(), 6);
    let search = &choices.candidates[4];
    assert_eq!(search.title, "My code helper");
    assert_eq!(search.description, "A person's own quick-session persona.");
    assert_eq!(search.version, "1.0.0");
    assert!(!search.eligible);
    let reason = search.reason.as_ref().unwrap();
    assert_eq!(reason.code, RefusalCode::SessionDeliveryUnsupported);
    assert_eq!(reason.capability.as_deref(), Some("code.read/v1"));
    assert!(choices.candidates[5].has_matching_version());
}

#[test]
fn a_missing_version_outside_a_not_installed_slot_invalidates_read_and_save() {
    for state in ["ready", "unsupported"] {
        let file = recording(PERSONAS, "read-stored.json");
        let mut reply = file["reply"].clone();
        let slot = reply["result"]["slots"][0].as_object_mut().unwrap();
        slot.insert("state".into(), json!(state));
        slot.remove("version");
        assert_eq!(
            personas_outcome(Ok(&bytes(&reply))),
            Err(Failure::Malformed)
        );
        reply["result"]
            .as_object_mut()
            .unwrap()
            .remove("candidates");
        assert_eq!(
            set_personas_outcome(Ok(&bytes(&reply))),
            Err(Failure::Malformed)
        );
    }
}

#[test]
fn a_digestless_missing_slot_stays_visible_without_poisoning_its_siblings() {
    let mut reply = recording(PERSONAS, "read-not-installed.json")["reply"].clone();
    reply["result"]["slots"][0]["persona"] = json!("local:persona-private-session");
    let choices = personas_outcome(Ok(&bytes(&reply))).unwrap();
    assert_eq!(choices.slots[0].persona, "local:persona-private-session");
    assert!(!choices.slots[0].has_matching_version());
    assert!(choices.slots[1..].iter().all(Slot::has_matching_version));
    assert!(choices.candidates[5].has_matching_version());
}

#[test]
fn unusable_private_items_keep_their_returned_selectors_and_versions() {
    let mut read = recording(PERSONAS, "read-stored.json")["reply"].clone();
    let mut save = recording(PERSONAS, "set-private.json")["reply"].clone();
    save["result"]["slots"][0]["version"] = json!("contradictory");
    read["result"]["slots"] = save["result"]["slots"].clone();
    read["result"]["candidates"][6]["persona"] = json!("local:persona-private-session");

    let slots = set_personas_outcome(Ok(&bytes(&save))).unwrap();
    let choices = personas_outcome(Ok(&bytes(&read))).unwrap();
    assert_eq!(slots, choices.slots);
    assert_eq!(slots[0].persona, private_slot()["persona"]);
    assert_eq!(slots[0].version.as_deref(), Some("contradictory"));
    assert!(!slots[0].has_matching_version());
    let candidate = &choices.candidates[6];
    assert_eq!(candidate.persona, "local:persona-private-session");
    assert_eq!(candidate.version, private_slot()["version"]);
    assert!(candidate.eligible);
    assert!(!candidate.has_matching_version());
}

#[test]
fn persona_reason_preserves_a_missing_dependency_package_and_version() {
    let mut reply = recording(PERSONAS, "read-stored.json")["reply"].clone();
    let candidate = &mut reply["result"]["candidates"][6];
    candidate["eligible"] = json!(false);
    candidate["reason"] = json!({
        "code": "example_dependency_reason", "package": "@example/helper", "version": "2.0.0",
    });
    let choices = decode_personas(&bytes(&reply)).unwrap();
    let reason = choices.candidates[6].reason.as_ref().unwrap();
    assert_eq!(
        reason.code,
        RefusalCode::Other("example_dependency_reason".into())
    );
    assert_eq!(reason.package.as_deref(), Some("@example/helper"));
    assert_eq!(reason.version.as_deref(), Some("2.0.0"));
}
