use serde_json::{Value, json};

#[cfg(test)]
pub fn samples(dir: &std::path::Path) -> serde_json::Map<String, Value> {
    std::fs::read_dir(dir)
        .expect("recorded Browser and Computer Use cards")
        .map(|entry| entry.expect("entry in the recordings").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .map(|path| {
            let name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .expect("card name");
            let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("read {name}: {e}"));
            let card =
                serde_json::from_slice(&bytes).unwrap_or_else(|e| panic!("parse {name}: {e}"));
            (name.to_owned(), card)
        })
        .collect()
}

/// Project the filed fields as an operator's pending list, using the envelope
/// from `cerebellum-agent-permission-v1/list-pending.json`. The desktop does
/// not request `option-grant`: Approvals serves the filed local label in
/// place of the shared one, as the list for an older reader shows in
/// `option-grant-v1.1/local-desktop.json`. Preview text is read separately.
pub fn listed(name: &str, filed: &Value, now: i64) -> Value {
    let mut row = filed.as_object().expect("filed card object").clone();
    row.remove("module");
    for (from, to) in [
        ("card_picks", "cardPicks"),
        ("dedup_key", "dedupKey"),
        ("expires_in_ms", "expiresInMs"),
        ("late_execution", "lateExecution"),
        ("material_damage", "materialDamage"),
        ("on_expiry", "onExpiry"),
        ("picks_digest", "picksDigest"),
        ("require_presence", "requirePresence"),
    ] {
        if let Some(value) = row.remove(from) {
            row.insert(to.into(), value);
        }
    }
    row.remove("requester_ref");
    for option in row
        .get_mut("options")
        .and_then(Value::as_array_mut)
        .expect("filed answers")
    {
        let option = option.as_object_mut().expect("filed answer object");
        option.remove("grant");
        if let Some(label) = option.remove("local_label") {
            option.insert("label".into(), label);
        }
    }
    if let Some(sections) = row
        .get_mut("cardPicks")
        .and_then(|picks| picks["sections"].as_array_mut())
    {
        for section in sections {
            let section = section.as_object_mut().expect("filed pick section");
            if let Some(noun) = section.remove("item_noun") {
                section.insert("itemNoun".into(), noun);
            }
        }
    }
    if let Some(preview) = row.remove("transient_preview") {
        row.insert(
            "transientPreview".into(),
            json!({
                "label": preview["label"],
                "complete": preview["complete"],
                "bytes": preview["text"].as_str().expect("filed preview text").len(),
            }),
        );
    }
    let expires = now + row["expiresInMs"].as_i64().expect("filed card duration");
    row.extend([
        ("elicitationId".into(), json!(name)),
        ("state".into(), json!("pending")),
        ("createdAtMs".into(), json!(now)),
        ("expiresAtMs".into(), json!(expires)),
        ("requesterLabel".into(), json!("reserved:cerebellum")),
    ]);
    json!({"result": {"records": [row]}})
}
