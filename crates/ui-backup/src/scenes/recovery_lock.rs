use alfonso_desktop::area;
use alfonso_desktop::state::App;
use serde_json::Value;

const SAMPLES: &str = include_str!("../../../../fixtures/recovery-lock-v1/samples.json");

/// Put the sample's recovery lock fields into a full `recovery.status` reply.
pub(crate) fn reply(face: &str) -> Value {
    let samples: Value = serde_json::from_str(SAMPLES).unwrap();
    let sync = |state: &str| {
        samples["recovery.lock_sync"]
            .as_array()
            .unwrap()
            .iter()
            .find(|sample| sample["response"]["result"]["state"] == state)
            .unwrap()
    };
    let added = match face {
        "after-yes" => &samples["admin.recovery_lock_confirm"]["status"],
        "wrong-entry" => &sync("wrong_entry")["status"],
        _ => &sync("needs_person")["status"],
    };
    let mut reply: Value = serde_json::from_slice(include_bytes!(
        "../../../../fixtures/recovery-status-desktop-v1/status.no-key.json"
    ))
    .unwrap();
    reply["result"]
        .as_object_mut()
        .unwrap()
        .extend(added.as_object().unwrap().clone());
    if matches!(face, "question" | "not-me" | "after-yes") {
        // A kept key still opens the backup after a yes. The ending-key scene
        // uses the same question on a computer that keeps no key of its own.
        reply["result"]["recovery_key_id"] = added["recovery_opens_with"][0].clone();
    }
    if face == "no-pair" {
        reply["result"]
            .as_object_mut()
            .unwrap()
            .remove("recovery_lock_waiting");
    }
    reply
}

pub(crate) fn account_key() -> String {
    reply("question")["result"]["recovery_lock_waiting"]["recovery_key_id"]
        .as_str()
        .unwrap()
        .to_owned()
}

pub(in super::super) fn show(s: &mut App, face: &str) {
    super::fill(s, "overview", "computers");
    s.data
        .backup
        .overview
        .as_mut()
        .unwrap()
        .recovery_key
        .as_mut()
        .unwrap()
        .id = Some(account_key());
    area::sample_vault_recovery(s, &serde_json::to_vec(&reply(face)).unwrap());
    if face == "not-me" {
        let waiting =
            alfonso_core::panes::backup::recovery::lock_question(area::vault_recovery(s)).unwrap();
        let window = s.windows.first_id();
        super::super::recovery::show_advice(s, window, waiting);
    }
}

pub(super) fn setup_refused(s: &mut App) {
    show(s, "question");
    alfonso_desktop::ui::setup_offer::show_as_required(s);
    area::sample_vault_lock_notice(
        s,
        &alfonso_core::wire::recovery::Failure::Refused {
            code: "approval_unavailable".into(),
            transient: true,
            reason: Some("operator_prompt_setup_required".into()),
            retry_after_ms: None,
        },
    );
}
