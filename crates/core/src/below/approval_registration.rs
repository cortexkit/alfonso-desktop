//! Tests of `crate::approval_registration` that need a page: its words, rows or controls.

use crate::approval_registration::setup_operation;
use crate::approval_registration::*;
use crate::gate::Gate;
use crate::gate::Press;
use crate::wire::paired_approval::PairingFacts;
use crate::wire::paired_approval::Plan;
use crate::wire::paired_approval::registration as wire;
use crate::wire::paired_approval::registration::ApprovalPublicKey;
use crate::wire::paired_approval::registration::ConfirmReply;
use crate::wire::paired_approval::registration::RegisteredFacts;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::Value;
use std::time::Instant;

const A: &str = "first";

const B: &str = "other";

const DEVICE: &str = "99428f8b20c25e950740451df43b4ace";

const STATIC: &str = "5dfedd3b6bd47f6fa28ee15d969d5bb0ea53774d488bdaf9df1c6e0124b3ef22";

const PAIR: &str = "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0:1";

const DEPOSIT: [u8; 32] = [9; 32];

fn sample() -> Value {
    serde_json::from_str(fixture!("callosum-desktop-approver-v1.1/cases.json")).unwrap()
}

fn approval() -> ApprovalKey {
    let bytes = STANDARD
        .decode(
            sample()["target"]["frames"][0]["approval_key"]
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

fn pairing(computer: &str) -> Pairing {
    Pairing {
        computer: computer.into(),
        remote_static_key: if computer == A {
            STATIC
        } else {
            "another-static-key"
        }
        .into(),
        pairing_id: PAIR.into(),
        device_key: [6; 32],
    }
}

fn rules(keys: Keys) -> Rules {
    let mut rules = Rules::new(keys);
    rules.pair(pairing(A));
    rules.pair(pairing(B));
    rules
}

fn facts(computer: &str, fingerprint: &str) -> RegisteredFacts {
    RegisteredFacts {
        pairing: PairingFacts {
            computer: pairing(computer).remote_static_key,
            pairing_id: PAIR.into(),
            device_fingerprint: DEVICE.into(),
        },
        approval_key_fingerprint: fingerprint.into(),
    }
}

fn start(rules: &mut Rules, computer: &str, now: Instant) -> Option<Action> {
    let prepared = rules.prepare_setup(computer)?;
    let mut gate = Gate::settled(now);
    gate.authorize(prepared.operation(), Press::Direct, now)
        .unwrap();
    let action = rules.start_setup(prepared, &mut gate, now).unwrap();
    // A second use cannot authorize setup even if setup has already finished.
    assert!(
        gate.consume(&setup_operation(&pairing(computer), &rules.keys), now)
            .is_err()
    );
    action
}

fn confirm(action: Option<Action>) -> (Ticket, Plan) {
    match action {
        Some(Action::Confirm(ticket, plan)) => (ticket, plan),
        _ => panic!("expected exactly one confirm"),
    }
}

fn vault(action: Option<Action>) -> (Ticket, Plan) {
    match action {
        Some(Action::RegisterWithVault(ticket, plan)) => (ticket, plan),
        _ => panic!("expected one vault write without a confirm"),
    }
}

fn finish_confirm(rules: &mut Rules, ticket: &Ticket, now: Instant) -> (Ticket, Plan) {
    let fingerprint = hex::encode(rules.keys.approval.found().unwrap().fingerprint());
    vault(rules.confirm_finished(
        ticket,
        Ok(ConfirmReply::Registered(facts(
            &ticket.computer,
            &fingerprint,
        ))),
        now,
    ))
}

fn begin_vault(rules: &mut Rules, computer: &str, now: Instant) -> Ticket {
    let (ticket, _) = confirm(start(rules, computer, now));
    finish_confirm(rules, &ticket, now).0
}

/// Set up again after Turn off, with the vault's recorded answers
/// (`vault-app-approval-vectors-v1.2`): `replaced` makes this computer ready
/// there; `phone_key_conflict`, while the old key is still proven, says what
/// the person can do and offers no Allow.
#[test]
fn the_vaults_replacement_answers_settle_set_up_and_say_why() {
    use crate::panes::approval_key::{self as words, KeyState, Remote, System};
    let sample: Value =
        serde_json::from_str(fixture!("claustrum-vault-app-approval-v1/cases.json")).unwrap();
    let body = |name: &str| {
        let case = sample["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|case| case["name"] == name)
            .unwrap();
        serde_json::to_vec(&case["body"]).unwrap()
    };
    let decoded = |name: &str| wire::decode_phone_keys(&body(name)).map_err(Failure::from);
    let now = Instant::now();

    let mut replaced = rules(found());
    let ticket = begin_vault(&mut replaced, A, now);
    replaced.vault_finished(&ticket, decoded("replace_app_keys_after_proof_moves"));
    assert_eq!(replaced.vault(A), Some(&Vault::Ready));
    assert!(replaced.vault_binding(A).is_some());

    let mut conflict = rules(found());
    let ticket = begin_vault(&mut conflict, A, now);
    conflict.vault_finished(
        &ticket,
        decoded("replacement_refused_while_stored_key_proven"),
    );
    assert_eq!(conflict.vault(A), Some(&Vault::Conflict));
    assert!(conflict.vault_binding(A).is_none(), "no vault card signs");
    let facts = words::Facts {
        other: "Test VM",
        here: "mac-garden",
        app: None,
        system: System::Mac,
        key: KeyState::Found {
            password_only: false,
        },
        remote: Remote::Registered { ours: true },
        devices: conflict.connected_devices(A),
        vault: conflict.vault(A),
        busy: None,
        setup_failure: None,
        turn_off_failure: None,
        typed: None,
        typed_expired: false,
    };
    assert_eq!(
        words::refusal(&facts).map(|refusal| refusal.words),
        Some(
            "Test VM\u{2019}s vault already holds other keys for this computer. Unpair and pair again to set up."
                .into()
        )
    );
}
