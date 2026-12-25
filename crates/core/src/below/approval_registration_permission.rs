//! Tests of `crate::approval_registration::permission` that need a page: its words, rows or controls.

use crate::approval_registration::local::LocalTarget;
use crate::approval_registration::*;
use crate::wire::paired_approval::registration as wire;
use crate::wire::paired_approval::registration::ApprovalPublicKey;
use crate::wire::paired_approval::registration::StatusObservation;
use crate::wire::paired_approval::registration::StatusRefusal;
use crate::wire::paired_approval::registration::StatusReply;
use serde_json::Value;

const DEPOSIT: [u8; 32] = [9; 32];

/// The paired desktop's computer in the v6.1 recording (constructed name).
const PORTABLE: &str = "portable";

/// The binding number of the link selected now (constructed).
const LINK: u64 = 7;

/// The epoch of the connection to this computer (constructed).
const EPOCH: u64 = 3;

/// This computer's local inventory identifier (constructed).
const HERE: &str = "c0ffee11d2a94b7e";

/// A v6.1 desktop status reply, by its recorded name.
fn consent(name: &str) -> Value {
    let file: Value =
        serde_json::from_str(fixture!("config-consent-v6.1/key-operations.json")).unwrap();
    file["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == name)
        .unwrap_or_else(|| panic!("no recorded case {name}"))["reply"]
        .clone()
}

fn decoded(status: &Value) -> Result<StatusObservation, Failure<StatusRefusal>> {
    wire::decode_status_observation(&serde_json::to_vec(status).unwrap()).map_err(Failure::from)
}

/// The paired desktop v6.1 records: its account key is `[3; 32]`, whose
/// SHA-256 begins with the recorded `device_fingerprint`.
fn portable() -> Pairing {
    let status = consent("desktop_status_none");
    Pairing {
        computer: PORTABLE.into(),
        remote_static_key: status["computer"].as_str().unwrap().into(),
        pairing_id: status["pairing_id"].as_str().unwrap().into(),
        device_key: [3; 32],
    }
}

/// The approval key v6.1's desktop registered, recorded as a public key in
/// `claustrum-vault-app-approval-v1`.
fn portable_keys() -> Keys {
    let file: Value =
        serde_json::from_str(fixture!("claustrum-vault-app-approval-v1/cases.json")).unwrap();
    let case = file["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == "replace_app_keys_after_proof_moves")
        .unwrap();
    let bytes = hex::decode(case["params"]["approval_pub"].as_str().unwrap()).unwrap();
    let key =
        ApprovalKey::from_public(ApprovalPublicKey::P256(&bytes.try_into().unwrap())).unwrap();
    assert_eq!(
        hex::encode(key.fingerprint()),
        consent("desktop_status_vouched")["fingerprint"]
    );
    Keys {
        approval: Slot::Found(key),
        deposit: Slot::Found(DEPOSIT),
    }
}

/// Rules holding `keys`, with the connection to this computer known and
/// the link to `pairing`'s computer selected, before any read.
fn linked(pairing: Pairing, keys: Keys) -> Rules {
    let mut rules = Rules::new(keys);
    rules.observe_local_target(Some(LocalTarget {
        computer: HERE.into(),
        epoch: EPOCH,
    }));
    assert!(rules.observe_links([(pairing.computer.as_str(), LINK)]));
    rules.pair(pairing);
    rules
}

#[test]
fn a_paired_row_offers_only_the_actions_supported_by_the_recorded_status() {
    use crate::panes::approval_key::{
        Facts, KeyState, Permit, Remote, RowAction, System, Tone, paired_row,
    };

    let mut rules = linked(portable(), portable_keys());
    let mut remote = Remote::Unknown;
    for (recording, action, tone, extra_off) in [
        (None, RowAction::Busy, Tone::Off, false),
        (
            Some("desktop_status_none"),
            RowAction::SetUp,
            Tone::Off,
            false,
        ),
        (
            Some("desktop_status_vouched"),
            RowAction::TurnOff,
            Tone::On,
            false,
        ),
        (
            Some("desktop_status_unvouched"),
            RowAction::SetUpAgain,
            Tone::Warn,
            true,
        ),
        (
            Some("desktop_status_revouched"),
            RowAction::TurnOff,
            Tone::On,
            false,
        ),
    ] {
        if let Some(name) = recording {
            let result = decoded(&consent(name));
            let reply = &result.as_ref().unwrap().reply;
            remote = match reply {
                StatusReply::None(_) => Remote::None,
                StatusReply::Registered(_) => Remote::Registered { ours: true },
            };
            rules.observe_status(PORTABLE, reply);
            rules.observe_fresh_status(PORTABLE, LINK, &result);
        }
        let permit = Permit {
            permission: rules.permission(PORTABLE).unwrap(),
            note: rules.permission_note(PORTABLE),
            typed: rules
                .setup_again_confirmation(PORTABLE)
                .map(|(_, text)| text),
        };
        for system in [System::Mac, System::Windows, System::Linux] {
            let facts = Facts {
                other: "Workshop",
                here: "Studio",
                app: None,
                system,
                key: KeyState::Found {
                    password_only: false,
                },
                remote,
                devices: rules.connected_devices(PORTABLE),
                vault: rules.vault(PORTABLE),
                busy: rules.busy(PORTABLE),
                setup_failure: rules.setup_failure(PORTABLE),
                turn_off_failure: rules.turn_off_failure(PORTABLE),
                typed: rules.confirmation_summary(PORTABLE),
                typed_expired: false,
            };
            let row = paired_row(&facts, &permit);
            assert_eq!(
                (row.action, row.tone, row.turn_off),
                (action, tone, extra_off),
                "{system:?} {recording:?}"
            );
            assert_eq!(
                row.action == RowAction::SetUpAgain,
                rules.prepare_setup_again(PORTABLE).is_some()
            );
            assert_eq!(
                row.turn_off || row.action == RowAction::TurnOff,
                rules.prepare_turn_off(PORTABLE).is_some()
            );
            assert!(!row.status.contains("Portable"));
        }
    }
}
