use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::Value;

use crate::wire::secrets::{Listing, decode_home, decode_list, list_request};

use super::super::decode_delete;
use super::*;

const NAMED: &str = "unreachable_named_target";
const UNNAMED: &str = "unpaired_unnamed_target";
const LOCAL: &str = "fed-computer:00000000000000000000000000000011";

fn samples() -> Value {
    serde_json::from_str(fixture!("secret-delete-elsewhere-v1/samples.json")).unwrap()
}

fn listing(case: &Value) -> Listing {
    decode_list(&bytes(&case["list"]["body"])).unwrap()
}

fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

fn home() -> Home {
    let recorded: Value =
        serde_json::from_str(fixture!("secret-home-desktop-v1/home.confirm.json")).unwrap();
    decode_home(&bytes(&recorded["reply"])).unwrap()
}

fn clock() -> i64 {
    let inputs: Value =
        serde_json::from_str(fixture!("secret-delete-elsewhere-v1/inputs.json")).unwrap();
    inputs["clock_ms"].as_i64().unwrap()
}

fn encode_statement(reply: &Value, document: &Value) -> Vec<u8> {
    let mut reply = reply.clone();
    reply["result"]["statement_b64url"] =
        json!(URL_SAFE_NO_PAD.encode(serde_jcs::to_vec(document).unwrap()));
    bytes(&reply)
}

fn normalize_request_items(mut request: Value) -> Value {
    request["params"]["items"]
        .as_array_mut()
        .unwrap()
        .sort_unstable_by(|a, b| a["item_id"].as_str().cmp(&b["item_id"].as_str()));
    request
}

#[test]
fn elsewhere_delete_replays_both_local_confirmations_without_touching_the_local_name() {
    let samples = samples();
    let home = home();
    let (list_route, list_identity, _) = list_request();
    for scenario in [NAMED, UNNAMED] {
        let case = &samples["recorded"][scenario];
        let before = listing(case);
        let after = decode_list(&bytes(&case["list_after"]["body"])).unwrap();
        let there = &before.there[0];
        let computer = &there.computer;
        let password = &there.passwords[0];
        assert_eq!(before.secrets.len(), 1);
        assert_eq!(before.secrets[0].name, password.name);
        assert_eq!(after.secrets, before.secrets);
        assert!(after.there.is_empty());

        let mut reversed = password.clone();
        reversed.sync.items.reverse();
        let reply = &case["prepare"]["body"];
        let doc = reply["result"]["statement_b64url"].as_str().unwrap();
        assert_eq!(
            URL_SAFE_NO_PAD.decode(doc).unwrap(),
            case["statement_utf8"].as_str().unwrap().as_bytes()
        );
        for reviewed in [password, &reversed] {
            let (route, identity, body) = elsewhere_preview(computer, reviewed).unwrap();
            assert_eq!(route, list_route);
            assert_eq!(identity, list_identity);
            let sent: Value = serde_json::from_slice(&body).unwrap();
            let order: Vec<_> = sent["params"]["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|item| item["item_id"].as_str().unwrap())
                .collect();
            assert_eq!(
                order,
                reviewed
                    .sync
                    .items
                    .iter()
                    .map(|item| item.item_id.as_str())
                    .collect::<Vec<_>>()
            );
            assert_eq!(
                normalize_request_items(sent),
                normalize_request_items(case["prepare"]["request"].clone())
            );

            let statement =
                DeleteStatement::decode_elsewhere(&bytes(reply), computer, reviewed, &home)
                    .unwrap();
            assert!(statement.all_computers());
            assert_eq!(statement.items(), 2);
            assert_eq!(
                statement.request_id(),
                reply["result"]["request_id"].as_str().unwrap(),
            );
            assert_eq!(
                DeleteStatement::decode_elsewhere(
                    &bytes(&reply["result"]),
                    computer,
                    reviewed,
                    &home
                ),
                Ok(statement.clone()),
            );
            // The unsigned envelope must name the exact statement bytes,
            // independent of the order in which the values were listed.
            let approved = statement.commit(clock(), home.authority()).unwrap();
            assert_eq!(
                json!({"method": approved.op.name(), "params": approved.params}),
                case["commit"]["request"]
            );
            let envelope = approved.params["envelope_b64url"].as_str().unwrap();
            assert_eq!(
                URL_SAFE_NO_PAD.decode(envelope).unwrap(),
                case["envelope_utf8"].as_str().unwrap().as_bytes()
            );
            assert_eq!(
                decode_delete(&approved, &bytes(&case["commit"]["body"])),
                Ok(())
            );
        }
        assert_eq!(
            DeleteStatement::decode(&bytes(reply), &before.secrets[0], &home),
            Err(Failure::Unreadable)
        );
    }
}

#[test]
fn elsewhere_delete_distinguishes_a_changed_review_from_a_vault_refusal() {
    let samples = samples();
    let recorded = &samples["recorded"];
    let home = home();
    let case = &recorded[NAMED];
    let list = listing(case);
    let there = &list.there[0];
    let reviewed = &there.passwords[0];
    let reply = &case["prepare"]["body"];

    let mut version = reviewed.clone();
    version.sync.items[0].version += 1;
    let mut missing = reviewed.clone();
    missing.sync.items.truncate(1);
    for changed in [&version, &missing] {
        assert_eq!(
            DeleteStatement::decode_elsewhere(&bytes(reply), &there.computer, changed, &home),
            Err(Failure::SetChanged)
        );
    }
    for name in ["stale_version", "stale_prepare"] {
        let refused = &recorded[name];
        let failed = DeleteStatement::decode_elsewhere(
            &bytes(&refused["prepare"]["body"]),
            &there.computer,
            reviewed,
            &home,
        )
        .unwrap_err();
        assert_eq!(failed.code(), Some("not_found"));
    }
    let approved =
        DeleteStatement::decode_elsewhere(&bytes(reply), &there.computer, reviewed, &home).unwrap();
    assert_eq!(
        approved
            .commit(
                reply["result"]["expires_at_ms"].as_i64().unwrap(),
                home.authority()
            )
            .unwrap_err()
            .code(),
        Some("approval_invalid")
    );
    let approved = approved.commit(clock(), home.authority()).unwrap();
    let later = &recorded["change_between_prepare_and_commit"]["commit"]["body"];
    assert_eq!(
        decode_delete(&approved, &bytes(later)).unwrap_err().code(),
        Some("not_found")
    );
}

#[test]
fn elsewhere_delete_refuses_an_unreviewable_listing_before_preparing() {
    let samples = samples();
    let recorded = &samples["recorded"];
    let case = &recorded["update_needed"];
    let list = listing(case);
    let there = &list.there[0];
    let blocked = &there.passwords[0];
    assert!(blocked.update_needed);
    assert_eq!(
        elsewhere_preview(&there.computer, blocked)
            .unwrap_err()
            .code(),
        Some("sync_update_needed")
    );
    let home = home();
    for (reply, password) in [
        (&case["prepare"]["body"], blocked),
        (&recorded[NAMED]["prepare"]["body"], blocked),
        (
            &case["prepare"]["body"],
            &listing(&recorded[NAMED]).there[0].passwords[0],
        ),
    ] {
        assert_eq!(
            DeleteStatement::decode_elsewhere(&bytes(reply), &there.computer, password, &home)
                .unwrap_err()
                .code(),
            Some("sync_update_needed")
        );
    }

    let list = listing(&recorded[NAMED]);
    let there = &list.there[0];
    let password = &there.passwords[0];
    let mut empty = password.clone();
    empty.sync.items.clear();
    let mut repeated = password.clone();
    repeated.sync.items[0].item_id = repeated.sync.items[1].item_id.clone();
    let mut bad_item_id = password.clone();
    bad_item_id.sync.items[0].item_id = "not an item id".into();
    let mut zero_version = password.clone();
    zero_version.sync.items[0].version = 0;
    let mut many = password.clone();
    many.sync.items = (0..256)
        .map(|id| {
            let mut item = password.sync.items[0].clone();
            item.item_id = format!("{id:032x}");
            item
        })
        .collect();
    assert!(elsewhere_preview(&there.computer, &many).is_ok());
    let mut extra = many.sync.items[0].clone();
    extra.item_id = "f".repeat(32);
    many.sync.items.push(extra);
    let mut invisible = password.clone();
    invisible.name = "su\u{200b}do".into();
    for bad in [empty, repeated, bad_item_id, zero_version, many, invisible] {
        assert_eq!(
            elsewhere_preview(&there.computer, &bad).unwrap_err(),
            Failure::Unreadable
        );
    }
    assert_eq!(
        elsewhere_preview("malformed", password).unwrap_err(),
        Failure::Unreadable
    );
}

#[test]
fn elsewhere_delete_binds_the_statement_to_its_target_and_issue() {
    let samples = samples();
    let case = &samples["recorded"][NAMED];
    let other = &samples["recorded"][UNNAMED];
    let list = listing(case);
    let there = &list.there[0];
    let computer = &there.computer;
    let password = &there.passwords[0];
    let home = home();
    let reply = &case["prepare"]["body"];
    let verify = |body: &[u8]| DeleteStatement::decode_elsewhere(body, computer, password, &home);
    assert_eq!(
        verify(&bytes(&other["prepare"]["body"])),
        Err(Failure::Unreadable)
    );

    let document: Value = serde_json::from_str(case["statement_utf8"].as_str().unwrap()).unwrap();
    let mut address = document.clone();
    address["secret"]["computer"] = json!(LOCAL);
    assert_eq!(
        DeleteStatement::decode_elsewhere(
            &encode_statement(reply, &address),
            LOCAL,
            password,
            &home
        ),
        Err(Failure::Unreadable)
    );

    type Change = fn(&mut Value);
    let changes: &[(&str, Change)] = &[
        ("wrong name", |d| d["secret"]["name"] = json!("other")),
        ("wrong kind", |d| d["secret"]["kind"] = json!("site_login")),
        ("local fields", |d| {
            d["secret"]["incarnation"] = json!("0".repeat(32))
        }),
        ("local version", |d| {
            d["v"] = json!("ck-secret-delete-statement/v2")
        }),
        ("not all copies", |d| d["all_computers"] = json!(false)),
        ("wrong member", |d| {
            d["member_id"] = d["secret"]["computer"].clone()
        }),
        ("wrong request", |d| {
            d["request_id"] = json!("01HF7YAT000000000000000007")
        }),
        ("wrong deadline", |d| {
            d["request_expires_at_ms"] = json!(1700000600001_i64)
        }),
        ("empty set", |d| d["items"] = json!([])),
        ("unsorted set", |d| {
            d["items"].as_array_mut().unwrap().reverse()
        }),
        ("duplicate id", |d| {
            d["items"][1]["item_id"] = d["items"][0]["item_id"].clone()
        }),
        ("extra item field", |d| {
            d["items"][0]["owner"] = json!("somebody")
        }),
        ("zero version", |d| d["items"][0]["version"] = json!(0)),
    ];
    for (what, change) in changes {
        let mut tampered = document.clone();
        change(&mut tampered);
        assert_eq!(
            verify(&encode_statement(reply, &tampered)),
            Err(Failure::Unreadable),
            "{what}"
        );
    }
    let mut change = document.clone();
    change["items"][0]["version"] = json!(3);
    assert_eq!(
        verify(&encode_statement(reply, &change)),
        Err(Failure::SetChanged)
    );

    let mut duplicate = reply.to_string();
    duplicate.insert_str(
        duplicate.find("\"request_id\"").unwrap(),
        "\"request_id\":\"another\",",
    );
    assert_eq!(verify(duplicate.as_bytes()), Err(Failure::Unreadable));
}

#[test]
fn elsewhere_delete_accepts_only_the_listing_vaults_local_confirm_authority() {
    let samples = samples();
    let case = &samples["recorded"][NAMED];
    let list = listing(case);
    let there = &list.there[0];
    let password = &there.passwords[0];
    let body = bytes(&case["prepare"]["body"]);
    let verify =
        |home: &Home| DeleteStatement::decode_elsewhere(&body, &there.computer, password, home);
    let home = home();
    let approved = verify(&home).unwrap();
    for authority in [
        Authority::Off,
        Authority::Unreadable,
        Authority::Unknown,
        Authority::Confirm("f".repeat(32)),
    ] {
        assert_eq!(
            approved.commit(clock(), &authority).unwrap_err(),
            Failure::Unreadable
        );
    }

    let fingerprint = LOCAL.strip_prefix("fed-computer:").unwrap();
    for (local, member, device) in [
        (false, LOCAL, fingerprint),
        (true, there.computer.as_str(), fingerprint),
        (
            true,
            LOCAL,
            there.computer.strip_prefix("fed-computer:").unwrap(),
        ),
    ] {
        let untrusted = decode_home(&bytes(&json!({
            "home": local, "home_member_id": member,
            "desktop_approval": {"mode": "confirm", "device_fingerprint": device},
        })))
        .unwrap();
        assert_eq!(verify(&untrusted), Err(Failure::Unreadable));
    }
    let off = decode_home(&bytes(&json!({"home": true, "home_member_id": null,
        "desktop_approval": {"mode": "off", "device_fingerprint": null},
    })))
    .unwrap();
    assert_eq!(verify(&off), Err(Failure::Unreadable));
}
