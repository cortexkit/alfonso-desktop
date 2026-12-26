//! What the pages say when a paired computer holds its vault back from this
//! app, and that the vault is not asked again without a press. Both recorded
//! refusals with `detail.reason` `"vault_hold"` are replayed through the wire
//! readers, beside refusals from older computers that carry no reason.

use std::time::{Duration, Instant};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::Value;

use crate::{
    approval_registration::{
        Action, ApprovalKey, ConnectedDevices, DeviceFailure, Failure, Keys, Pairing, Permission,
        Rules, Slot, Vault,
    },
    gate::{Gate, Press},
    panes::approval_key::{self as words, CardStage, KeyState, Permit, Remote, System},
    wire::{
        conn::CallError,
        paired_approval::{
            PairingFacts,
            registration::{
                self as reg, ApprovalPublicKey, ConfirmReply, PhoneKeysRefusal, RegisteredFacts,
                StatusObservation, StatusRefusal,
            },
        },
    },
};

const A: &str = "studio-link";
const STATIC: &str = "5dfedd3b6bd47f6fa28ee15d969d5bb0ea53774d488bdaf9df1c6e0124b3ef22";
const PAIR: &str = "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0:1";
const DEVICE: &str = "99428f8b20c25e950740451df43b4ace";
const DEPOSIT: [u8; 32] = [9; 32];

fn held_approver() -> Value {
    let sample: Value =
        serde_json::from_str(fixture!("callosum-desktop-approver-v2.6/cases.json")).unwrap();
    serde_json::from_str(sample["vault_hold"]["held"]["reply"].as_str().unwrap()).unwrap()
}

fn older_approver() -> Value {
    let sample: Value =
        serde_json::from_str(fixture!("callosum-desktop-approver-v2.1/cases.json")).unwrap();
    serde_json::from_str(sample["vault_hold"]["held"]["reply"].as_str().unwrap()).unwrap()
}

fn held_ops() -> Value {
    ops_case("remote-pairing-ops-v2/ops.json")
}

fn older_ops() -> Value {
    ops_case("remote-pairing-ops-v1/ops.json")
}

fn ops_case(fixture: &str) -> Value {
    let text = match fixture {
        "remote-pairing-ops-v2/ops.json" => fixture!("remote-pairing-ops-v2/ops.json"),
        _ => fixture!("remote-pairing-ops-v1/ops.json"),
    };
    let vectors: Value = serde_json::from_str(text).unwrap();
    vectors["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["id"] == "vault-hold-dispatch-refused")
        .unwrap()["outcome"]["error"]
        .clone()
}

fn approval() -> ApprovalKey {
    let sample: Value =
        serde_json::from_str(fixture!("callosum-desktop-approver-v1.1/cases.json")).unwrap();
    let bytes = STANDARD
        .decode(
            sample["target"]["frames"][0]["approval_key"]
                .as_str()
                .unwrap(),
        )
        .unwrap();
    ApprovalKey::from_public(ApprovalPublicKey::P256(&bytes.try_into().unwrap())).unwrap()
}

fn found() -> Keys {
    Keys {
        approval: Slot::Found(approval()),
        deposit: Slot::Found(DEPOSIT),
    }
}

fn pairing() -> Pairing {
    Pairing {
        computer: A.into(),
        remote_static_key: STATIC.into(),
        pairing_id: PAIR.into(),
        device_key: [6; 32],
    }
}

fn rules() -> Rules {
    let mut rules = Rules::new(found());
    rules.pair(pairing());
    rules
}

fn registered_facts(rules: &Rules) -> RegisteredFacts {
    RegisteredFacts {
        pairing: PairingFacts {
            computer: STATIC.into(),
            device_fingerprint: DEVICE.into(),
            pairing_id: PAIR.into(),
        },
        approval_key_fingerprint: hex::encode(rules.keys.approval.found().unwrap().fingerprint()),
    }
}

/// Starts set-up with a press's authorized gate and finishes the Connected
/// Devices confirmation so the next action is the vault's registration.
fn begin_vault(rules: &mut Rules, now: Instant) -> crate::approval_registration::Ticket {
    let prepared = rules.prepare_setup(A).unwrap();
    let mut gate = Gate::settled(now);
    gate.authorize(prepared.operation(), Press::Direct, now)
        .unwrap();
    let Some(Action::Confirm(ticket, _)) = rules.start_setup(prepared, &mut gate, now).unwrap()
    else {
        panic!("set-up confirms with Connected Devices first");
    };
    let facts = registered_facts(rules);
    match rules.confirm_finished(&ticket, Ok(ConfirmReply::Registered(facts)), now) {
        Some(Action::RegisterWithVault(vault_ticket, _)) => vault_ticket,
        _ => panic!("expected vault registration"),
    }
}

fn page_facts<'a>(other: &'a str, app: Option<&'a str>, rules: &'a Rules) -> words::Facts<'a> {
    words::Facts {
        other,
        here: "mac-studio",
        app,
        system: System::Mac,
        key: KeyState::Found {
            password_only: false,
        },
        remote: Remote::Registered { ours: true },
        devices: rules.connected_devices(A),
        vault: rules.vault(A),
        busy: None,
        setup_failure: None,
        turn_off_failure: None,
        typed: None,
        typed_expired: false,
    }
}

#[test]
fn recorded_holds_and_older_plain_refusals_say_the_set_up_words_and_ask_only_on_a_press() {
    for bodies in [
        vec![held_approver(), held_ops()],
        vec![older_approver(), older_ops()],
    ] {
        let is_named_hold =
            crate::wire::vault_hold_refusal("fed_not_exposed", bodies[0].get("detail"));
        for value in bodies {
            assert_eq!(value["code"], "fed_not_exposed");
            assert_eq!(
                value["detail"]["reason"].as_str().unwrap_or(""),
                if is_named_hold { "vault_hold" } else { "" }
            );
            // Both ways the app reads the vault registration's answer: the
            // reply body decoder and a transport refusal's code and detail.
            let decoded: Result<reg::PhoneKeysReply, Failure<PhoneKeysRefusal>> =
                reg::decode_phone_keys(&serde_json::to_vec(&value).unwrap()).map_err(Failure::from);
            let call_error = CallError::Module(serde_json::from_value(value.clone()).unwrap());
            let CallError::Module(error) = &call_error else {
                unreachable!()
            };
            let from_transport: Result<reg::PhoneKeysReply, Failure<PhoneKeysRefusal>> = {
                assert_eq!(crate::wire::call_is_vault_hold(&call_error), is_named_hold);
                Err(Failure::Refused(PhoneKeysRefusal::from_error(
                    &error.code,
                    error.detail.as_ref(),
                )))
            };
            let expected_refusal = if is_named_hold {
                PhoneKeysRefusal::VaultHeld
            } else {
                PhoneKeysRefusal::NotExposed
            };
            for refusal in [decoded, from_transport] {
                assert_eq!(refusal, Err(Failure::Refused(expected_refusal.clone())));
                let mut rules = rules();
                let now = Instant::now();
                let ticket = begin_vault(&mut rules, now);
                let next = rules.vault_finished(&ticket, refusal);
                assert_eq!(rules.vault(A), Some(&Vault::Held));

                // A hold is an answer: only one settlement read of status
                // follows, and neither it nor later reads ask the vault again.
                let Some(Action::ReadStatus(status_ticket, _)) = next else {
                    panic!("expected one settlement status read");
                };
                assert!(
                    rules
                        .status_finished(&status_ticket, Err(Failure::Unreachable))
                        .is_none(),
                    "a failed settlement read started another write"
                );
                let Some(Action::ReadStatus(passive, _)) = rules.read_status(A) else {
                    panic!("expected a passive status read");
                };
                let observation = StatusObservation {
                    reply: reg::StatusReply::Registered(registered_facts(&rules)),
                    eligibility: reg::Eligibility::Eligible { since_ms: 100 },
                };
                assert!(rules.status_finished(&passive, Ok(observation)).is_none());
                rules.observe_keys(found());
                assert_eq!(rules.vault(A), Some(&Vault::Held));

                // The row, the refusal words and a card's set-up face all say
                // the held words ending in setting up again.
                for app in [Some(DEVICE), None] {
                    let facts = page_facts("studio", app, &rules);
                    let expected = words::held_back_setup("studio", app);
                    assert_eq!(
                        words::refusal(&facts).map(|r| r.words),
                        Some(expected.clone())
                    );
                    let permit = Permit {
                        permission: Permission::Off,
                        note: None,
                        typed: None,
                    };
                    assert_eq!(
                        words::paired_row(&facts, &permit).refusal.map(|r| r.words),
                        Some(expected.clone())
                    );
                    assert_eq!(
                        words::card(&facts, CardStage::NotSetUp, true)
                            .notice
                            .map(|(text, _)| text),
                        Some(expected)
                    );
                }

                // Only a person's new press asks the vault again.
                let prepared = rules.prepare_setup(A).unwrap();
                let later = now + Duration::from_secs(60);
                let mut gate = Gate::settled(later);
                gate.authorize(prepared.operation(), Press::Direct, later)
                    .unwrap();
                assert!(
                    matches!(
                        rules.start_setup(prepared, &mut gate, later).unwrap(),
                        Some(Action::RegisterWithVault(..))
                    ),
                    "a press asks the vault again"
                );
            }
        }
    }
}

#[test]
fn try_again_words_and_status_refusal_words_match_their_place() {
    for (app, tail) in [
        (
            Some(DEVICE),
            format!("On studio, run `ck callosum vault-hold clear {DEVICE}`, then try again here."),
        ),
        (None, "Allow it on studio, then try again here.".to_owned()),
    ] {
        assert_eq!(
            words::held_back_try_again("studio", app),
            format!(
                "Alfonso on this computer may not use studio\u{2019}s sign-ins and keys yet. {tail}"
            )
        );
    }

    // A status read refused with the hold reason says the hold; without the
    // reason it keeps its generic words and code as before.
    let rules = rules();
    let facts_for = |failure| words::Facts {
        devices: Some(ConnectedDevices::Failed(DeviceFailure::ReadStatus(failure))),
        ..page_facts("studio", Some(DEVICE), &rules)
    };
    let held = facts_for(Failure::Refused(StatusRefusal::VaultHeld));
    assert_eq!(
        words::refusal(&held).map(|r| r.words),
        Some(words::held_back_setup("studio", Some(DEVICE)))
    );
    let plain = words::refusal(&facts_for(Failure::Refused(StatusRefusal::NotExposed))).unwrap();
    assert_eq!(
        plain.words,
        "Couldn\u{2019}t set up approvals on studio. Nothing changed."
    );
    assert_eq!(plain.code.as_deref(), Some("fed_not_exposed"));
}
