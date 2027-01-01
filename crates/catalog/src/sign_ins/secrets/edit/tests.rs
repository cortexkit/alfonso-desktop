use super::*;
use serde_json::{Value, json};

const SCOPE: &str = include_str!("../../../../../../fixtures/secret-edit-v1/desktop-scope.json");
const REFUSALS: &str = include_str!("../../../../../../fixtures/secret-edit-v1/refusals.json");

fn sample(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn state(row: Value) -> State {
    let home = sample(include_str!(
        "../../../../../../fixtures/secret-home-desktop-v1/home.confirm.json"
    ));
    let mut state = State::default();
    state.set_home(crate::wire::secrets::decode_home(
        &serde_json::to_vec(&home["reply"]).unwrap(),
    ));
    state.set_list(crate::wire::secrets::decode_list(
        &serde_json::to_vec(&json!({"secrets": [row]})).unwrap(),
    ));
    state
}

#[test]
fn sign_ins_secret_edit_offers_only_supported_parts_of_reviewable_rows() {
    let name = "operations-key";
    let mut row = sample(SCOPE)["before"]["row"].clone();
    assert!(
        state(row.clone())
            .reviewed_edit(name, Part::Websites)
            .is_some()
    );
    assert!(state(row.clone()).reviewed_edit(name, Part::Key).is_some());
    row["awaits"] =
        json!({"computer": "fed-computer:22222222222222222222222222222222", "name": "Studio"});
    assert!(state(row.clone()).reviewed_edit(name, Part::Key).is_none());
    row.as_object_mut().unwrap().remove("awaits");
    row["behind"] =
        json!([{"computer": "fed-computer:22222222222222222222222222222222", "name": "Studio"}]);
    assert!(
        state(row.clone())
            .reviewed_edit(name, Part::Websites)
            .is_some()
    );
    row["rules"] = json!([]);
    assert!(
        state(row.clone())
            .reviewed_edit(name, Part::Websites)
            .is_none()
    );
    assert!(state(row.clone()).reviewed_edit(name, Part::Key).is_some());
    row["kind"] = json!("site_login");
    row["origin"] = json!("https://site.test");
    let login = state(row.clone());
    let shown = login.reviewed_edit(name, Part::Password).unwrap();
    assert_eq!(replacement(&shown, "x"), Ok(Change::Password));
    assert!(replacement(&shown, "").is_err());
    assert!(login.reviewed_edit(name, Part::Websites).is_some());
    assert!(login.reviewed_edit(name, Part::Key).is_none());
    row["kind"] = json!("local_program");
    assert!(state(row).reviewed_edit(name, Part::Password).is_none());
}

#[test]
fn sign_ins_secret_edit_scope_diffs_legible_addresses_not_list_order() {
    let samples = sample(SCOPE);
    let before = state(samples["before"]["row"].clone());
    let shown = before
        .reviewed_edit("operations-key", Part::Websites)
        .unwrap();
    assert!(
        websites(&shown, &["x.test/two", "x.test/one"], false)
            .change
            .is_none()
    );
    let changed = websites(&shown, &["x.test/one", "x.test/three"], false);
    assert!(
        changed.added.is_empty() && changed.removed.is_empty(),
        "a path change does not add or remove a host"
    );
    let after: Entry = serde_json::from_value(samples["after"]["row"].clone()).unwrap();
    let change = changed.change.unwrap();
    assert!(change.observed(&shown.target, &after));
    assert!(!Change::Key.observed(&shown.target, &after));
    let mut other = after;
    other.incarnation = "11111111111111111111111111111111".into();
    assert!(!change.observed(&shown.target, &other));
    assert!(websites(&shown, &["x.test/no/../here"], false).problems[0].is_some());
    assert_eq!(
        websites(&shown, &["invalid address"], false).problems[0],
        Some("The host must be a plain lowercase host name, such as api.example.com.")
    );
    let long = format!("x.test/{}", "a".repeat(114));
    let too_many = websites(&shown, &["x.test/one", &long], false);
    assert!(too_many.too_many_additions && too_many.change.is_none());
}

#[test]
fn sign_ins_secret_edit_refusals_use_approved_words_or_specific_row_actions() {
    let samples = sample(REFUSALS);
    let no_change = "The Credential Vault couldn’t save this. Nothing was changed.";
    for (name, expected) in [
        ("basic_sign_in_off", Some(no_change)),
        (
            "cannot_show_every_added_rule",
            Some("Add fewer websites at once."),
        ),
        ("confirmation_unavailable", None),
        ("conflicting_live_values", None),
        ("declined", None),
        ("deposit_id_in_use", Some(no_change)),
        ("home_elsewhere", Some(no_change)),
        ("home_setup_incomplete", Some(no_change)),
        ("invalid_edit", Some(no_change)),
        (
            "key_is_placeholder",
            Some("This isn’t a real key. Paste the key itself."),
        ),
        ("key_too_short", Some(super::super::TOO_SHORT)),
        ("last_website", Some("A key needs at least one website.")),
        ("missing_reviewed_items", None),
        ("multi_host_off", Some(no_change)),
        ("pairing_lookup_unavailable", Some(no_change)),
        ("phone_not_paired", Some(no_change)),
        ("phone_not_production", Some(no_change)),
        ("port_or_address_unsupported", Some(no_change)),
        ("stale_admission", None),
        ("unknown_or_corrupt_row", Some(no_change)),
        (
            "unreadable_sync_item",
            Some(
                "This key was changed by a newer CortexKit. Update CortexKit on this computer first.",
            ),
        ),
        (
            "unsendable_key",
            Some(
                "This key has a character that can’t be sent, such as a line break or an accent. Copy it again.",
            ),
        ),
        ("unsupported_op_version", Some(no_change)),
    ] {
        let body = serde_json::to_vec(&samples[name]).unwrap();
        let wire::Reply::Refused(error) = wire::Reply::decode(&body) else {
            panic!("expected a refusal for {name}")
        };
        assert_eq!(refusal(error).as_deref(), expected, "{name}");
    }
    assert_eq!(
        refusal(wire::Refusal::Unknown).as_deref(),
        Some("The Credential Vault couldn’t save this.")
    );
}
