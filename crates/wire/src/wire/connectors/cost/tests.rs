use serde_json::json;
use subc_protocol::RouteTarget;

use super::*;
use crate::wire::connectors::decode_list;

const BASIS_ROWS: &[u8] = fixture_bytes!("charge-basis-v1.1/connectors.json");
const BASIS_ADMIN: &[u8] = fixture_bytes!("charge-basis-v1.1/admin.json");
const ALLOWANCE_ADMIN: &[u8] = fixture_bytes!("charge-allowance-v1/admin.json");

fn pin(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes).unwrap()
}

fn body(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

fn allowance_row() -> Connector {
    let samples = pin(ALLOWANCE_ADMIN);
    let list = json!({"result": {"rows": [&samples["connectors_list_row"]]}});
    decode_list(&body(&list)).unwrap().remove(0)
}

#[test]
fn connectors_keep_unknown_method_override_and_subscription_costs_distinct() {
    use Basis::*;
    use Metadata::*;
    use Source::*;

    let rows = decode_list(BASIS_ROWS).unwrap();
    assert_eq!(
        decode_list(&body(&pin(BASIS_ROWS)["result"])).unwrap(),
        rows
    );
    assert_eq!(
        rows.iter().map(|row| row.cost.clone()).collect::<Vec<_>>(),
        [
            Unknown,
            Known {
                basis: MeteredApi,
                source: Method,
                allowance: None
            },
            Known {
                basis: MeteredApi,
                source: Override,
                allowance: None
            },
            Known {
                basis: SubscriptionIncluded,
                source: Plan,
                allowance: None
            },
            Unknown,
        ]
    );
    assert_eq!(rows[0].incarnation, "00000000000000000000000000000004");
    assert!(rows[4].plan.is_some() && rows[4].home_computer.is_some());

    let Known {
        basis,
        source,
        allowance: Some(allowance),
    } = allowance_row().cost
    else {
        panic!("the recorded allowance must be readable");
    };
    assert_eq!(
        (basis, source, allowance.amount(), allowance.unit()),
        (MeteredApi, Override, "1000", Unit::Request)
    );
}

#[test]
fn unreadable_cost_does_not_drop_the_connector_or_make_it_editable() {
    let samples = pin(ALLOWANCE_ADMIN);
    let original = &samples["connectors_list_row"];
    for (field, replacement) in [
        ("charge_basis", None),
        ("charge_basis", Some(json!(null))),
        ("charge_basis", Some(json!("future_basis"))),
        ("charge_basis", Some(json!("subscription_included"))),
        ("charge_basis_source", None),
        ("charge_basis_source", Some(json!("future_source"))),
        ("charge_allowance", Some(json!(null))),
        (
            "charge_allowance",
            Some(json!({"amount": 1000, "unit": "request"})),
        ),
        (
            "charge_allowance",
            Some(json!({"amount": "1000", "unit": "future_unit"})),
        ),
        ("charge_allowance", Some(json!({"amount": "1000"}))),
    ] {
        let mut row = original.clone();
        if let Some(value) = replacement {
            row[field] = value;
        } else {
            row.as_object_mut().unwrap().remove(field);
        }
        let rows = decode_list(&body(&json!({"rows": [row]}))).unwrap();
        assert_eq!(rows[0].id, original["id"].as_str().unwrap(), "{field}");
        assert_eq!(rows[0].cost, Metadata::Unreadable, "{field}");
        assert_eq!(
            edit_request(&rows[0], &rows, None, None),
            Err(InvalidEdit::UnreadableMetadata)
        );
    }
}

#[test]
fn cost_request_uses_only_v3_with_the_exact_key_and_incarnation() {
    let samples = pin(ALLOWANCE_ADMIN);
    let key = allowance_row();
    let inventory = std::slice::from_ref(&key);
    for (case, basis, allowance) in [
        (
            "set",
            Some(Basis::MeteredApi),
            Some(Allowance::new("1000", Unit::Request).unwrap()),
        ),
        (
            "careful_confirmation",
            Some(Basis::MeteredApi),
            Some(Allowance::new("5.00", Unit::Usd).unwrap()),
        ),
        ("clear", None, None),
    ] {
        let (target, _, bytes) = edit_request(&key, inventory, basis, allowance.as_ref()).unwrap();
        assert_eq!(
            target,
            RouteTarget::ManagementSurface {
                module_id: "claustrum".into()
            }
        );
        assert_eq!(
            pin(&bytes),
            json!({"method": "operator.op", "params": samples[case]["op"]})
        );
        assert_eq!(
            decode_edit_reply(&body(&samples[case]["reply"])),
            Ok(Setting { basis, allowance })
        );
    }
    for basis in [Basis::MeteredApi, Basis::SubscriptionIncluded] {
        let (_, _, bytes) = edit_request(&key, inventory, Some(basis), None).unwrap();
        let request = pin(&bytes);
        assert_eq!(request["params"]["charge_basis"], json!(basis));
        assert!(request["params"].get("allowance").is_none());
    }
}

#[test]
fn cost_edit_rejects_stale_keys_duplicates_remote_copies_and_accounts() {
    let rows = decode_list(BASIS_ROWS).unwrap();
    let unknown = &rows[0];
    assert!(edit_request(unknown, &rows, Some(Basis::MeteredApi), None).is_ok());

    let key = allowance_row();
    let samples = pin(BASIS_ADMIN);
    let matching = &samples["desktop_matching_incarnation"]["op"];
    let stale = &samples["desktop_stale_incarnation"]["op"];
    assert_eq!(key.id, stale["credential_id"].as_str().unwrap());
    assert_eq!(key.incarnation, stale["incarnation"].as_str().unwrap());
    let mut replacement = key.clone();
    replacement.incarnation = matching["incarnation"].as_str().unwrap().into();
    assert_eq!(
        edit_request(&key, &[replacement], None, None),
        Err(InvalidEdit::Changed)
    );
    let remote = Connector {
        home_computer: rows[4].home_computer.clone(),
        ..key.clone()
    };
    assert_eq!(
        edit_request(&key, std::slice::from_ref(&remote), None, None),
        Err(InvalidEdit::RemoteCopy)
    );
    assert_eq!(
        edit_request(&key, &[key.clone(), remote], None, None),
        Err(InvalidEdit::Conflict)
    );
    assert_eq!(
        edit_request(&rows[4], &rows, None, None),
        Err(InvalidEdit::NotApiKey)
    );

    let no_identity = Connector {
        incarnation: String::new(),
        ..key
    };
    assert_eq!(
        edit_request(&no_identity, std::slice::from_ref(&no_identity), None, None),
        Err(InvalidEdit::InvalidIdentity)
    );
}

#[test]
fn a_cost_edit_cannot_overwrite_a_new_allowance_on_the_same_key() {
    let shown = allowance_row();
    let mut current = shown.clone();
    let Metadata::Known { allowance, .. } = &mut current.cost else {
        panic!("the recorded key has a monthly allowance");
    };
    assert!(allowance.take().is_some());
    assert_eq!(
        edit_request(&shown, std::slice::from_ref(&current), None, None),
        Err(InvalidEdit::Changed)
    );
    assert!(edit_request(&current, std::slice::from_ref(&current), None, None).is_ok());
}

#[test]
fn synced_billing_refusals_do_not_look_like_success_or_an_unknown_error() {
    let sample = pin(fixture_bytes!("sync-change-sets-v1.2/billing.json"));
    for kind in ["plan", "basis", "allowance"] {
        for code in ["not_found", "statement_outdated"] {
            let record = &sample[kind][code];
            assert_eq!(record["request"]["method"], "operator.op");
            assert_eq!(
                record["request"]["params"].get("items").is_some(),
                code == "not_found"
            );
            let raw = body(&record["response"]);
            if kind == "plan" {
                use crate::wire::connectors::{RefusalCode, ReplyError, decode_ack};
                let expected = if code == "not_found" {
                    RefusalCode::NotFound
                } else {
                    RefusalCode::StatementOutdated
                };
                assert_eq!(
                    decode_ack(&raw),
                    Err(ReplyError::Refused {
                        code: expected,
                        has_message: true
                    })
                );
            } else {
                let Err(Failure::Refused(reason)) = decode_edit_reply(&raw) else {
                    panic!("{kind} {code}")
                };
                if code == "not_found" {
                    assert_eq!(reason, Refusal::NotFound)
                } else {
                    assert_eq!(reason, Refusal::StatementOutdated, "{kind}");
                }
            }
        }
    }
}

#[test]
fn duplicate_billing_records_keep_the_earliest_allowance_and_name_every_version() {
    let sample = pin(fixture_bytes!("sync-conflict-listing-v1.3/cases.json"));
    let mut key = allowance_row();
    let inventory = &sample["duplicate_merge"]["inventory"];
    key.sync = Some(serde_json::from_value(inventory.clone()).unwrap());
    assert_eq!(key.sync.as_ref().unwrap().items.len(), 2);
    for received in [&sample["receiver"], &sample["duplicate_merge"]["receiver"]] {
        key.cost = decode_metadata(received).unwrap();
        assert_eq!(
            key.cost,
            Metadata::Known {
                basis: Basis::MeteredApi,
                source: Source::Override,
                allowance: Some(Allowance::new("5.00", Unit::Usd).unwrap())
            }
        );
        // However the row orders its versions, the request sorts them.
        let mut turned = key.clone();
        turned.sync.as_mut().unwrap().items.reverse();
        let sent = [&key, &turned].map(|row| {
            let (_, _, bytes) = edit_request(
                row,
                std::slice::from_ref(row),
                Some(Basis::MeteredApi),
                None,
            )
            .unwrap();
            pin(&bytes)["params"]["items"].clone()
        });
        let ids: Vec<_> = sent[0]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["item_id"].as_str().unwrap())
            .collect();
        assert_eq!(ids.len(), 2);
        assert!(ids.is_sorted());
        assert_eq!(sent[0], sent[1]);
    }
}

/// The recorded shared key, whose one version is `1111…` at version 1.
fn shared_key(id: &str) -> Connector {
    let versions = pin(fixture_bytes!("sync-change-sets-v1/changes.json"));
    let mut key = decode_list(&body(&versions["single_version"]["credential"]))
        .unwrap()
        .remove(0);
    id.clone_into(&mut key.id);
    let items = &mut key.sync.as_mut().unwrap().items;
    assert_eq!(items.len(), 1);
    items[0].item_id = "1".repeat(32);
    items[0].version = 1;
    key
}

#[test]
fn a_shared_key_s_edit_names_its_versions_as_the_vault_recorded_it() {
    let sample = pin(fixture_bytes!("sync-change-sets-v1.2/billing.json"));
    let recorded = &sample["allowance"]["not_found"]["request"];
    let key = shared_key(recorded["params"]["credential_id"].as_str().unwrap());
    let allowance = Allowance::new("5.00", Unit::Usd).unwrap();
    let (_, _, sent) = edit_request(
        &key,
        std::slice::from_ref(&key),
        Some(Basis::MeteredApi),
        Some(&allowance),
    )
    .unwrap();
    assert_eq!(pin(&sent), *recorded);
    assert_eq!(
        std::str::from_utf8(&sent).unwrap(),
        concat!(
            r#"{"method":"operator.op","params":{"op":"admin.set_charge_basis","v":3,"#,
            r#""credential_id":"apikey:openai:sync-billing","charge_basis":"metered_api","#,
            r#""allowance":{"amount":"5.00","unit":"usd"},"#,
            r#""items":[{"item_id":"11111111111111111111111111111111","version":1}]}}"#,
        )
    );
    // The older operation without an allowance differs in its version alone.
    let mut plan = sample["basis"]["not_found"]["request"].clone();
    plan["params"]["v"] = json!(3);
    let (_, _, sent) = edit_request(
        &key,
        std::slice::from_ref(&key),
        Some(Basis::SubscriptionIncluded),
        None,
    )
    .unwrap();
    assert_eq!(pin(&sent), plan);
}

#[test]
fn a_shared_key_needs_the_versions_that_were_shown() {
    let shown = shared_key("apikey:openai:work");
    let edit = |current: &Connector| {
        edit_request(
            &shown,
            std::slice::from_ref(current),
            Some(Basis::MeteredApi),
            None,
        )
    };
    let mut later = shown.clone();
    later.sync.as_mut().unwrap().items[0].version += 1;
    assert_eq!(edit(&later), Err(InvalidEdit::Changed));
    let mut unlisted = shown.clone();
    unlisted.sync.as_mut().unwrap().items.clear();
    assert_eq!(edit(&unlisted), Err(InvalidEdit::Conflict));
    assert_eq!(
        edit_request(&unlisted, std::slice::from_ref(&unlisted), None, None),
        Err(InvalidEdit::Conflict)
    );
}

#[test]
fn only_a_short_line_of_the_vault_is_shown_as_its_sentence() {
    let reply = |message: Value| {
        body(&json!({"result": {"error": {"code": "sync_update_needed", "message": message}}}))
    };
    let said = "Update CortexKit on Studio first.";
    assert_eq!(
        decode_edit_reply(&reply(json!(said))),
        Err(Failure::Refused(Refusal::SyncUpdateNeeded))
    );
    assert_eq!(refusal_sentence(&reply(json!(said))).as_deref(), Some(said));
    for unusable in [
        json!(null),
        json!("  "),
        json!("a\nb"),
        json!("a".repeat(401)),
    ] {
        assert_eq!(refusal_sentence(&reply(unusable)), None);
    }
    assert_eq!(
        decode_edit_reply(br#"{"error":{"code":"sync_conflict_unresolved"}}"#),
        Err(Failure::Refused(Refusal::SyncConflictUnresolved))
    );
}

#[test]
fn a_local_cost_request_cannot_choose_between_synced_versions() {
    let cases = pin(fixture_bytes!("sync-conflict-listing-v1.2/cases.json"));
    let rows = decode_list(&body(&cases["duplicates"][1]["response"])).unwrap();
    let [key] = rows.as_slice() else {
        panic!("one synced name")
    };
    assert_eq!(key.sync_conflict.as_ref().unwrap().candidates.len(), 2);
    let resolved = decode_list(&body(&cases["resolved"][1]["response"])).unwrap();
    let single = &resolved[0];
    assert!(edit_request(single, &resolved, Some(Basis::MeteredApi), None).is_ok());
    let versions = pin(fixture_bytes!("sync-change-sets-v1/changes.json"));
    let synced = decode_list(&body(&versions["single_version"]["credential"])).unwrap();
    let shared = &synced[0];
    assert_eq!(shared.sync.as_ref().unwrap().items.len(), 1);
    // A shared key can be edited, but only over the versions that were shown.
    let one = std::slice::from_ref(shared);
    assert!(edit_request(shared, one, Some(Basis::MeteredApi), None).is_ok());
    let mut unshared = shared.clone();
    unshared.sync = None;
    for (shown, current) in [(&unshared, shared), (shared, &unshared)] {
        assert_eq!(
            edit_request(shown, std::slice::from_ref(current), None, None),
            Err(InvalidEdit::Changed)
        );
    }
    for (shown, current) in [(single, key), (key, single), (key, key)] {
        assert_eq!(
            edit_request(
                shown,
                std::slice::from_ref(current),
                Some(Basis::MeteredApi),
                None
            ),
            Err(InvalidEdit::Conflict)
        );
    }
}

#[test]
fn allowances_are_exact_positive_decimal_strings_for_explicit_metered_api() {
    let samples = pin(ALLOWANCE_ADMIN);
    for (case, unit) in [("usd_precision", Unit::Usd), ("zero", Unit::Request)] {
        let amount = samples[case]["op"]["allowance"]["amount"].as_str().unwrap();
        assert_eq!(Allowance::new(amount, unit), Err(InvalidAmount));
    }
    for value in ["1", "0.01", "5.00", "9007199254740993.99"] {
        assert_eq!(Allowance::new(value, Unit::Usd).unwrap().amount(), value);
    }
    for value in [
        "", "0.00", "-1", "+1", "1e2", "1,000", " 1", "١", ".1", "1.", "1.2.3",
    ] {
        assert_eq!(
            Allowance::new(value, Unit::Usd),
            Err(InvalidAmount),
            "{value:?}"
        );
    }
    for value in ["1.5", "1.0"] {
        assert_eq!(Allowance::new(value, Unit::Token), Err(InvalidAmount));
    }
    let key = allowance_row();
    let allowance = Allowance::new("1000", Unit::Request).unwrap();
    for basis in [Some(Basis::SubscriptionIncluded), None] {
        assert_eq!(
            edit_request(&key, std::slice::from_ref(&key), basis, Some(&allowance)),
            Err(InvalidEdit::AllowanceRequiresMeteredApi)
        );
    }
}

#[test]
fn operator_replies_distinguish_refusals_from_a_setting_or_clear() {
    let basis = pin(BASIS_ADMIN);
    let allowance = pin(ALLOWANCE_ADMIN);
    for (reply, refusal) in [
        (
            &basis["desktop_stale_incarnation"]["reply"],
            Refusal::NotFound,
        ),
        (
            &basis["careful_desktop_declined"]["reply"],
            Refusal::ApprovalDeclined,
        ),
        (&allowance["usd_precision"]["reply"], Refusal::InvalidParams),
        (
            &allowance["with_subscription"]["reply"],
            Refusal::InvalidParams,
        ),
        (&allowance["with_v2"]["reply"], Refusal::InvalidParams),
    ] {
        assert_eq!(
            decode_edit_reply(&body(reply)),
            Err(Failure::Refused(refusal))
        );
    }
    assert_eq!(
        decode_edit_reply(&body(
            &basis["careful_desktop_confirmed"]["reply"]["result"]
        )),
        Ok(Setting {
            basis: Some(Basis::SubscriptionIncluded),
            allowance: None
        })
    );
    for incomplete in [
        json!({}),
        json!({"charge_basis": "future_basis"}),
        json!({"charge_basis": "metered_api", "allowance": null}),
        json!({"charge_basis": null, "allowance": {"amount": "1", "unit": "usd"}}),
    ] {
        assert_eq!(
            decode_edit_reply(&body(&json!({"result": incomplete}))),
            Err(Failure::Unreadable)
        );
    }
}
