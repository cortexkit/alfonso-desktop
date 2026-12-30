use alfonso_core::sign_ins::secrets::edit::Part;
use alfonso_core::wire::secrets::edit::{self as wire, Reply};
use serde_json::{Value, json};

use crate::state::App;

use super::scenes::{Preview, show_rows};

pub(super) fn declare(s: &mut App, epoch: u64, features: &[&str]) {
    let catalog = serde_json::from_value(json!({"generation": 1, "modules": [{
        "module_id": "claustrum", "control_ops": [], "ready": true, "nonce_verified": true,
        "capabilities": {"provides": features, "requires": [], "must_never_reach": []},
        "roles": [],
    }]}))
    .expect("the vault's catalog shape");
    s.data.sign_ins_transport_epoch = Some(epoch);
    s.data.local_vault.observe(epoch, Some(&catalog));
}

fn show(s: &mut App, preview: Preview, metadata: Value) {
    show_rows(s, preview, |rows| {
        let row = rows
            .iter_mut()
            .find(|row| {
                row["name"]
                    .as_str()
                    .is_some_and(|name| name.starts_with("github"))
            })
            .expect("the example key");
        for (field, value) in metadata.as_object().expect("row members") {
            row[field] = value.clone();
        }
        row["revision"] = json!(1);
        row["edit_keeps"] = json!({"permissions":2, "automations":0});
        row["flow_grants"] = json!([]);
    });
    declare(s, 1, &[wire::FEATURE]);
}

pub(super) fn opened(s: &mut App) {
    show(s, Preview::Opened, json!({}));
}

pub(super) fn websites(s: &mut App) {
    opened(s);
    super::edit::picture(s, Part::Websites, "uploads.github.com", None);
}

pub(super) fn replacement(s: &mut App) {
    opened(s);
    // Invented characters only, to draw a password field with text in it.
    super::edit::picture(s, Part::Key, "xxxxxxxxxxxxxxxxxxxxxx", None);
}

pub(super) fn awaits(s: &mut App) {
    let samples: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/secret-edit-v1-pretag/list-awaits.json"
    ))
    .unwrap();
    show(
        s,
        Preview::Opened,
        json!({"awaits": samples["waiting"]["awaits"]}),
    );
}

pub(super) fn behind(s: &mut App) {
    let samples: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/secret-edit-v1-pretag/list-behind.json"
    ))
    .unwrap();
    let mut peers = samples["before"]["behind"].clone();
    peers[0]["name"] = json!("Studio");
    show(s, Preview::Opened, json!({"behind": peers}));
}

pub(super) fn refused(s: &mut App) {
    opened(s);
    let samples: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/secret-edit-v1-pretag/refusals.json"
    ))
    .unwrap();
    let Reply::Refused(error) =
        Reply::decode(&serde_json::to_vec(&samples["key_is_placeholder"]).unwrap())
    else {
        panic!("expected a refusal")
    };
    super::edit::picture(s, Part::Key, "xxxxxxxxxxxxxxxxxxxxxx", Some(error));
}

pub(super) fn long(s: &mut App) {
    show(
        s,
        Preview::Long,
        json!({"behind": [{"computer":"fed-computer:22222222222222222222222222222222", "name":"StudioWithAVeryLongUnbrokenComputerNameFindingRoomForTheEditButtons"}]}),
    );
}
