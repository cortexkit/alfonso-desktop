use super::*;
use serde_json::json;

const SPKI: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/claustrum-vault-app-approval-v2/public.spki"
));

fn catalog(module: &str, verified: bool, provides: &[&str]) -> subc_client_rs::CatalogList {
    serde_json::from_value(json!({"generation": 1, "modules": [{
        "module_id": module,
        "ready": true,
        "roles": [],
        "control_ops": [],
        "nonce_verified": verified,
        "capabilities": {"provides": provides, "requires": [], "must_never_reach": []},
    }]}))
    .unwrap()
}

/// A Windows Hello key is an RSA key. Set-up sends it to the paired
/// computer's vault as it does any other, from the one press, and the vault
/// alone says whether it takes it.
#[test]
fn a_windows_hello_key_goes_to_the_paired_vault_and_the_vault_decides() {
    let key = ApprovalKey::from_public(ApprovalPublicKey::Rsa(SPKI)).unwrap();
    let fingerprint = "8c05934853568af562c16fe6ab8b2d33dfe58303d63144531b6517a396f7fa00";
    assert_eq!(hex::encode(key.fingerprint()), fingerprint);
    let now = Instant::now();
    let refused = Failure::Refused(PhoneKeysRefusal::InvalidParams);
    for (reply, holds) in [
        (Ok(PhoneKeysReply::Stored), true),
        (Err(refused.clone()), false),
    ] {
        let mut rules = rules(Keys {
            approval: Slot::Found(key.clone()),
            deposit: Slot::Found([0x42; 32]),
        });
        let (ticket, plan) = confirm(start(&mut rules, A, now));
        assert_confirm_params(&plan, A, &key);
        let (ticket, plan) = vault(rules.confirm_finished(
            &ticket,
            Ok(ConfirmReply::Registered(facts(A, fingerprint))),
            now,
        ));
        assert_vault_params(&plan, A, &key, [0x42; 32]);
        let check = read(rules.vault_finished(&ticket, reply));
        assert!(
            rules
                .status_finished(&check, Err(Failure::Unreachable))
                .is_none()
        );
        assert_eq!(rules.vault_binding(A).is_some(), holds);
        if holds {
            assert_eq!(rules.vault(A), Some(&Vault::Ready));
            assert!(rules.prepare_setup(A).is_none());
        } else {
            assert_eq!(rules.vault(A), Some(&Vault::Failed(refused.clone())));
            // Another press sends it again; nothing does by itself.
            vault(start(&mut rules, A, now));
        }
    }
}

/// The vault has no capability for taking a request to give a permission: its
/// entry in the module catalog lists the operation.
#[test]
fn the_local_vault_takes_access_requests_only_while_its_catalog_lists_them() {
    let listing = |module: &str, operation: &str| -> subc_client_rs::CatalogList {
        serde_json::from_value(serde_json::json!({"generation": 1, "modules": [{
            "module_id": module, "control_ops": [], "roles": [{
                "role": "management_surface",
                "operations": [{"name": operation, "kind": "mutate"}],
                "config_schema": {}, "observability": [], "identity_scope": [],
            }],
        }]}))
        .unwrap()
    };
    let takes = listing("claustrum", "operator.request");
    let mut vault = LocalVault::default();
    assert!(!vault.takes_access_requests(Some(1)), "not read yet");
    assert!(vault.observe(1, Some(&takes)));
    assert!(vault.takes_access_requests(Some(1)));
    assert!(!vault.takes_access_requests(Some(2)), "another connection");
    assert!(!vault.takes_access_requests(None));
    for other in [
        None,
        Some(&listing("claustrum", "operator.op")),
        Some(&listing("another-module", "operator.request")),
    ] {
        vault.observe(1, Some(&takes));
        vault.observe(1, other);
        assert!(!vault.takes_access_requests(Some(1)));
    }
}

/// Sign-ins & keys offers to ask another computer for the recovery key by this
/// alone. A vault that lists its operations has to list all three: with only
/// some of them, a request could be started and never cancelled.
#[test]
fn a_recovery_key_is_asked_for_only_where_the_vault_serves_the_whole_transfer() {
    let ops = [
        Op::VaultRecoveryTransferStatus,
        Op::VaultRecoveryTransferStart,
        Op::VaultRecoveryTransferCancel,
    ]
    .map(Op::name);
    let listing = |verified: bool, served: &[&str]| -> subc_client_rs::CatalogList {
        let operations: Vec<_> = served
            .iter()
            .map(|name| json!({"name": name, "kind": "mutate"}))
            .collect();
        serde_json::from_value(json!({"generation": 1, "modules": [{
            "module_id": "claustrum", "ready": true, "control_ops": [],
            "nonce_verified": verified,
            "roles": [{
                "role": "management_surface", "operations": operations,
                "config_schema": {}, "observability": [], "identity_scope": [],
            }],
        }]}))
        .unwrap()
    };
    let capability = [crate::wire::recovery::transfer::CAPABILITY];
    for (what, read, offered) in [
        ("not read", None, false),
        ("all three", Some(listing(true, &ops)), true),
        ("one missing", Some(listing(true, &ops[..2])), false),
        ("not verified", Some(listing(false, &ops)), false),
        (
            "only its capability is known",
            Some(catalog("claustrum", true, &capability)),
            true,
        ),
        (
            "an older vault",
            Some(catalog("claustrum", true, &["approval-key-rsa/v1"])),
            false,
        ),
    ] {
        let mut vault = LocalVault::default();
        vault.observe(1, read.as_ref());
        assert_eq!(vault.transfers_recovery_key(Some(1)), offered, "{what}");
        assert!(
            !vault.transfers_recovery_key(Some(2)),
            "{what}: another connection"
        );
        assert!(!vault.transfers_recovery_key(None), "{what}: no connection");
    }
}

/// Only a catalog read on the current connection says that this computer's
/// vault refuses a second key for one connection.
#[test]
fn the_local_vault_binds_connection_references_only_as_its_current_catalog_says() {
    let cap = ["approval-key-rsa/v1", "connect-ref-bound/v1"];
    let supporting = catalog("claustrum", true, &cap);
    let mut vault = LocalVault::default();
    assert!(!vault.binds_connect_refs(None));
    assert!(!vault.binds_connect_refs(Some(1)), "not read yet");

    assert!(vault.observe(1, Some(&supporting)));
    assert!(!vault.observe(1, Some(&supporting)), "nothing changed");
    assert!(vault.binds_connect_refs(Some(1)));
    assert!(!vault.binds_connect_refs(None), "no connection");
    assert!(
        !vault.binds_connect_refs(Some(2)),
        "an earlier connection's catalog says nothing about this one"
    );

    for unsupporting in [
        None,
        Some(&catalog("claustrum", true, &["approval-key-rsa/v1"])),
        Some(&catalog("another-module", true, &cap)),
        Some(&catalog("claustrum", false, &cap)),
    ] {
        vault.observe(1, Some(&supporting));
        vault.observe(1, unsupporting);
        assert!(!vault.binds_connect_refs(Some(1)));
    }
}

/// Moving a sign-in is offered only by the vault's own word on the connection
/// in use, under the name it gives it.
#[test]
fn the_local_vault_moves_sign_ins_only_as_its_current_catalog_says() {
    let can = catalog("claustrum", true, &["login-move/v1"]);
    let mut vault = LocalVault::default();
    assert!(!vault.moves_sign_ins(Some(1)), "not read yet");
    assert!(vault.observe(1, Some(&can)));
    assert!(vault.moves_sign_ins(Some(1)));
    assert!(!vault.moves_sign_ins(None), "no connection");
    assert!(!vault.moves_sign_ins(Some(2)), "another connection");
    assert!(vault.moved_sign_ins(), "its last word");
    assert!(
        !vault.binds_connect_refs(Some(1)),
        "one name says nothing of the other"
    );
    for cannot in [
        None,
        Some(&catalog("claustrum", true, &["connect-ref-bound/v1"])),
        Some(&catalog("another-module", true, &["login-move/v1"])),
        Some(&catalog("claustrum", false, &["login-move/v1"])),
    ] {
        vault.observe(1, Some(&can));
        vault.observe(1, cannot);
        assert!(!vault.moves_sign_ins(Some(1)) && !vault.moved_sign_ins());
    }
}
