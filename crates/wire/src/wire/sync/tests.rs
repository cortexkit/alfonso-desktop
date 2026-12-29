//! The vault's synced-name samples, pinned in
//! `fixtures/sync-conflict-listing-v1.2/` and both `sync-change-sets` tags,
//! decoded as the app reads the live replies.

use serde_json::{Value, json};

use super::*;
use crate::wire::{connectors, login, secrets};

fn listing() -> Value {
    serde_json::from_str(fixture!("sync-conflict-listing-v1.2/cases.json")).unwrap()
}

fn changes(name: &str) -> Value {
    let raw = match name {
        "changes" => fixture!("sync-change-sets-v1/changes.json"),
        "login" => fixture!("sync-change-sets-v1/login.json"),
        "module-cookie" => fixture!("sync-change-sets-v1/module-cookie.json"),
        "phone" => fixture!("sync-change-sets-v1/phone.json"),
        _ => unreachable!(),
    };
    serde_json::from_str(raw).unwrap()
}

fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

#[test]
fn a_missing_reviewed_set_is_not_a_missing_name() {
    use connectors::{RefusalCode, RemoveError, ReplyError};
    let updated: Value =
        serde_json::from_str(fixture!("sync-change-sets-v1.1/changes.json")).unwrap();
    let previous = changes("changes");
    assert_eq!(
        previous["missing"]["request"],
        updated["missing"]["request"]
    );
    for (case, expected) in [
        ("missing", RefusalCode::StatementOutdated),
        ("unknown", RefusalCode::NotFound),
        ("added", RefusalCode::NotFound),
        ("raised", RefusalCode::NotFound),
    ] {
        // Unlike list reads, operator.op requires a `result` wrapper.
        // Stripping it must not produce a deletion receipt.
        let [recorded, bare] = both_shapes(&updated[case]["response"]);
        assert_eq!(
            connectors::decode_remove(&recorded),
            Err(RemoveError::Reply(ReplyError::Refused {
                code: expected,
                has_message: true
            })),
            "{case}"
        );
        assert_eq!(
            connectors::decode_remove(&bare),
            Err(RemoveError::Reply(ReplyError::Unreadable)),
            "unwrapped {case}"
        );
    }
    let mixed: Value = serde_json::from_str(fixture!("sync-change-sets-v1.1/phone.json")).unwrap();
    let reply = &mixed["presigned_v1_mixed_batch"]["response"];
    assert_eq!(
        secrets::decode_revoke(&bytes(reply)).unwrap_err().code(),
        Some("statement_outdated")
    );
}

/// The reply as recorded, and the bare result a vault may send instead.
fn both_shapes(response: &Value) -> [Vec<u8>; 2] {
    [bytes(response), bytes(&response["result"])]
}

fn item(id: char, version: u64) -> Item {
    Item {
        item_id: id.to_string().repeat(32),
        version,
    }
}

fn sent(request: Request) -> Value {
    let (target, _, body) = request;
    assert_eq!(
        target,
        Op::VaultOperator.target(),
        "the vault's own surface"
    );
    serde_json::from_slice(&body).unwrap()
}

fn conflict_of(row: &connectors::Connector) -> Vec<Item> {
    row.sync_conflict
        .as_ref()
        .unwrap()
        .candidates
        .iter()
        .map(Candidate::item)
        .collect()
}

#[test]
fn both_listings_name_each_candidate_with_its_owner_time_and_the_one_in_use() {
    let cases = listing();
    let [secret_list, connector_list] = [&cases["duplicates"][0], &cases["duplicates"][1]];
    assert_eq!(secret_list["request"]["method"], "secret.list");
    assert_eq!(connector_list["request"]["method"], "connectors.list");
    for body in both_shapes(&secret_list["response"]) {
        let rows = secrets::decode_list(&body).unwrap().secrets;
        let [secret] = rows.as_slice() else {
            panic!("one secret: {rows:?}")
        };
        assert_eq!(secret.name, "sync-listing-secret");
        assert_eq!(secret.sync, None);
        let candidates = &secret.sync_conflict.as_ref().unwrap().candidates;
        assert_eq!(
            candidates,
            &[
                Candidate {
                    item_id: "3".repeat(32),
                    version: 1,
                    owner: "a".repeat(32),
                    created_at_ms: 1_700_000_000_000,
                    in_use: true,
                },
                Candidate {
                    item_id: "4".repeat(32),
                    version: 1,
                    owner: "b".repeat(32),
                    created_at_ms: 1_700_000_001_000,
                    in_use: false,
                },
            ]
        );
    }
    for body in both_shapes(&connector_list["response"]) {
        let rows = connectors::decode_list(&body).unwrap();
        let [key] = rows.as_slice() else {
            panic!("one key: {rows:?}")
        };
        assert_eq!(key.id, "apikey:sync-listing");
        assert_eq!(conflict_of(key), [item('1', 1), item('2', 1)]);
        let candidates = &key.sync_conflict.as_ref().unwrap().candidates;
        assert_eq!(
            candidates.iter().map(|c| c.in_use).collect::<Vec<_>>(),
            [true, false],
            "only the value this vault serves is marked"
        );
    }
    // Once kept, the names are listed without a conflict.
    let resolved = &cases["resolved"];
    let secrets = secrets::decode_list(&bytes(&resolved[0]["response"]))
        .unwrap()
        .secrets;
    assert_eq!(secrets[0].sync_conflict, None);
    let keys = connectors::decode_list(&bytes(&resolved[1]["response"])).unwrap();
    assert_eq!(keys[0].sync_conflict, None);
}

#[test]
fn keeping_a_value_sends_the_recorded_resolve_and_reads_its_answer() {
    let cases = listing();
    let resolves = cases["resolve"].as_array().unwrap();
    for (case, id) in resolves.iter().zip([
        secret_id("sync-listing-secret"),
        credential_id("apikey:sync-listing"),
    ]) {
        let params = &case["request"]["params"];
        let candidates: Vec<Item> = serde_json::from_value(params["candidates"].clone()).unwrap();
        let request = resolve_request(&id, params["keep"].as_str().unwrap(), &candidates);
        assert_eq!(sent(request), case["request"], "{id}");
        for body in both_shapes(&case["response"]) {
            assert_eq!(decode_resolve(&body), Ok(()));
        }
    }
    assert_eq!(
        decode_resolve(br#"{"result":{"status":"pending"}}"#),
        Err(ResolveError::Unreadable),
        "only resolved says the value was kept"
    );
}

#[test]
fn a_resolve_over_a_set_that_changed_is_refused_and_the_next_listing_shows_the_new_set() {
    let cases = listing();
    let listed = connectors::decode_list(&bytes(&cases["duplicates"][1]["response"])).unwrap();
    let before = conflict_of(&listed[0]);

    // A third value arrived after the listing.
    let stale = &cases["stale_resolve"];
    let request = resolve_request(
        &credential_id("apikey:sync-listing"),
        &"2".repeat(32),
        &before,
    );
    assert_eq!(sent(request), stale["resolve"]["request"]);
    let refused = decode_resolve(&bytes(&stale["resolve"]["response"])).unwrap_err();
    assert_eq!(refused, ResolveError::Refused("not_found".into()));
    assert!(refused.set_changed());
    let after =
        connectors::decode_list(&bytes(&stale["listed_after_refusal"]["response"])).unwrap();
    assert_eq!(
        conflict_of(&after[0]),
        [item('1', 1), item('2', 1), item('5', 1)]
    );
    assert!(!same_set(&before, &conflict_of(&after[0])));

    // A value edited in place: the same id and creation time, a raised
    // version.
    let edited = &cases["edited_resolve"];
    let first = connectors::decode_list(&bytes(&edited["listed_before_edit"]["response"])).unwrap();
    let then =
        connectors::decode_list(&bytes(&edited["listed_after_refusal"]["response"])).unwrap();
    assert_eq!(conflict_of(&first[0]), before);
    let raised: Item = serde_json::from_value(edited["edited_candidate"].clone()).unwrap();
    assert_eq!(raised, item('2', 2));
    assert_eq!(conflict_of(&then[0]), [item('1', 1), raised]);
    let [old, new] =
        [&first[0], &then[0]].map(|row| row.sync_conflict.as_ref().unwrap().candidates[1].clone());
    assert_eq!(
        (&old.item_id, old.created_at_ms, &old.owner),
        (&new.item_id, new.created_at_ms, &new.owner)
    );
    assert!(!same_set(&conflict_of(&first[0]), &conflict_of(&then[0])));
    let refused = decode_resolve(&bytes(&edited["resolve"]["response"])).unwrap_err();
    assert!(refused.set_changed());
    assert_eq!(
        edited["resolve"]["request"], stale["resolve"]["request"],
        "both refused requests named the first listing's set"
    );
}

#[test]
fn a_single_synced_value_lists_its_set_on_keys_secrets_and_the_status_row() {
    let single = &changes("changes")["single_version"];
    let keys = connectors::decode_list(&bytes(&single["credential"])).unwrap();
    assert_eq!(keys[0].sync_conflict, None);
    assert_eq!(
        keys[0].sync.as_ref().and_then(Synced::set),
        Some(vec![item('1', 1)])
    );
    let secrets = secrets::decode_list(&bytes(&single["secret"]))
        .unwrap()
        .secrets;
    assert_eq!(
        secrets[0].sync.as_ref().and_then(Synced::set),
        Some(vec![item('3', 1)])
    );
    let status: Synced =
        serde_json::from_value(single["admin_status_row"]["sync"].clone()).unwrap();
    assert_eq!(status.set(), Some(vec![item('1', 1)]));
    assert_eq!(Synced { items: Vec::new() }.set(), None);
}

#[test]
fn removing_a_synced_key_carries_its_set_and_each_refusal_reads_as_recorded() {
    let changes = changes("changes");
    let single = &changes["single_version"]["credential"];
    let key = connectors::decode_list(&bytes(single)).unwrap().remove(0);
    let set = key.sync.as_ref().and_then(Synced::set).unwrap();
    // The Desktop's removal goes through `operator.op`; the recorded
    // success came through the signed-admin wrapper (`admin.op`) with the
    // same operation body.
    let removal = sent(connectors::action_request(connectors::Action::Remove {
        id: &key.id,
        items: Some(&set),
    }));
    assert_eq!(removal["method"], "operator.op");
    assert_eq!(removal["params"], changes["delete"]["request"]["params"]);
    assert_eq!(removal["params"], changes["raised"]["request"]["params"]);
    // The removal's reply is read as recorded, wrapped in `result`.
    assert_eq!(
        connectors::decode_remove(&bytes(&changes["delete"]["response"])),
        Ok(())
    );
    // A removal without the set, of a set an item was added to, or of a
    // version since raised, is refused as an unknown item; one of a name
    // whose computers disagree says why.
    for (case, code) in [
        ("missing", connectors::RefusalCode::NotFound),
        ("added", connectors::RefusalCode::NotFound),
        ("raised", connectors::RefusalCode::NotFound),
        ("conflict", connectors::RefusalCode::SyncConflictUnresolved),
    ] {
        assert_eq!(changes[case]["request"]["method"], "operator.op", "{case}");
        {
            assert_eq!(
                connectors::decode_remove(&bytes(&changes[case]["response"])),
                Err(connectors::RemoveError::Reply(
                    connectors::ReplyError::Refused {
                        code,
                        has_message: true
                    }
                )),
                "{case}"
            );
        }
    }
    let without = sent(connectors::action_request(connectors::Action::Remove {
        id: &key.id,
        items: None,
    }));
    assert_eq!(without["params"], changes["missing"]["request"]["params"]);
    assert_eq!(
        changes["conflict"]["request"]["params"]["items"],
        json!([item('1', 1), item('2', 1)])
    );
}

#[test]
fn replacing_a_synced_key_names_its_labelled_id_provider_and_set() {
    let recorded = changes("login");
    let start = &recorded["start"];
    let items: Vec<Item> = serde_json::from_value(start["params"]["items"].clone()).unwrap();
    let id = "apikey:openai:work";
    let request = sent(login::start_request(login::Start::Replace {
        id,
        synced: Some(login::Synced {
            provider: start["params"]["provider"].as_str(),
            items: &items,
        }),
    }));
    assert_eq!(request["method"], start["method"]);
    // The recording's own fields, with the id of the row pressed beside
    // them, which the vault checks the set against.
    let mut expected = start["params"].clone();
    expected["id"] = json!(id);
    assert_eq!(request["params"], expected);
    // The session the vault refuses once the reviewed version rose.
    let terminal = login::decode_event(&bytes(&recorded["terminal"])).unwrap();
    assert_eq!(
        terminal,
        login::Event::Failed {
            reason: login::Failure::Unknown,
            message: None,
            missing_scopes: Vec::new(),
        }
    );
    // A key kept on this computer alone is replaced by its id, as before.
    let plain = sent(login::start_request(login::Start::Replace {
        id,
        synced: None,
    }));
    assert_eq!(plain["params"], json!({"id": id, "replace": true}));
}

#[test]
fn a_modules_redeposit_carries_no_set() {
    // A module replacing its own cookie is not a change the person makes,
    // so it names no reviewed set; the app never sends it.
    let cookie = changes("module-cookie");
    assert_eq!(cookie["request"]["method"], "credential.deposit_cookie");
    assert!(cookie["request"]["params"].get("items").is_none());
    assert_eq!(cookie["response"]["result"]["outcome"], "replaced");
    assert_eq!(cookie["response"]["result"]["record_version"], 2);
}
