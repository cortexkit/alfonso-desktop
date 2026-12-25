//! Compare the common renderer with the recorded cards in Desktop's build.
//! Desktop enables serde_json's preserve_order feature. For any given set
//! of names, the lookup order must not change the canonical card bytes.

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use cingulate_grant::{GrantPayload, Names, RecordFacts, canonicalize, render};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
struct Cases<T> {
    cases: Vec<T>,
}

#[derive(Deserialize)]
struct Record {
    id: String,
    computers: Vec<String>,
    issued_at_ms: i64,
    payload_digest: String,
}

impl Record {
    fn facts(&self) -> RecordFacts<'_> {
        RecordFacts {
            id: &self.id,
            computers: &self.computers,
            payload_digest: &self.payload_digest,
            issued_at_ms: self.issued_at_ms,
        }
    }
}

#[derive(Deserialize)]
struct Valid {
    case: String,
    payload_utf8: String,
    record: Record,
    renders: Vec<Render>,
}

#[derive(Deserialize)]
struct Render {
    mode: String,
    names: Names,
    card_jcs: String,
}

#[test]
fn the_listed_permission_and_the_approved_card_name_the_same_grant() {
    use sha2::{Digest, Sha256};
    let suite: Value =
        serde_json::from_str(include_str!("../../../fixtures/grant-card-v1/cases.json")).unwrap();
    let grant = &suite["cases"]["get"]["reply"]["result"]["grant"];
    let bytes = URL_SAFE_NO_PAD
        .decode(grant["record_b64url"].as_str().unwrap())
        .unwrap();
    let record: Record = serde_json::from_slice(&bytes).unwrap();
    let served: Value = serde_json::from_str(include_str!(
        "../../../fixtures/permissions-fleet-v1.6/served-list-approved-grant-card.json"
    ))
    .unwrap();
    let [module] = served["reply"]["modules"].as_array().unwrap().as_slice() else {
        panic!("one service")
    };
    let [row] = module["grants"].as_array().unwrap().as_slice() else {
        panic!("one grant")
    };
    let fleet = &row["fleet"];
    let card = &grant["card"];
    assert_eq!(row["module"], card["expert"]["issuer"]);
    assert_eq!(row["holder"]["agent_id"], card["rows"][0]["holder"]["id"]);
    assert_eq!(fleet["grant_id"], record.id);
    assert_eq!(
        fleet["record_digest"],
        format!("{:x}", Sha256::digest(&bytes))
    );
    assert_eq!(fleet["row_key"], card["rows"][0]["row_key"]);
    let computers = fleet["computers"].as_array().unwrap();
    assert_eq!(computers.len(), 2);
    let ids = computers
        .iter()
        .map(|pc| pc["machine_id"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(ids, record.computers);
    assert_eq!(computers[0]["this_computer"], true);
    assert!(computers[1].get("this_computer").is_none());
    assert!(computers.iter().all(|pc| pc["state"] == "applied"));
}

#[test]
fn served_permission_card_matches_the_record_even_when_computer_names_are_unavailable() {
    let suite: Value =
        serde_json::from_str(include_str!("../../../fixtures/grant-card-v1/cases.json")).unwrap();
    let cases = &suite["cases"];
    let get = &cases["get"]["reply"]["result"];
    assert_eq!(get["kind"], "grant");
    assert_eq!(cases["list"]["reply"]["result"]["records"], json!([get]));
    let changes = &suite["watch_with_feature"]["items"];
    assert_eq!(changes[0]["type"], "reread");
    assert_eq!(changes[1]["card"], *get);
    assert_eq!(
        cases["list-without-feature"]["reply"]["result"]["records"],
        json!([])
    );
    assert_eq!(
        suite["watch_without_feature"]["items"],
        json!([{"type":"reread"}])
    );

    // Take the labels from the independent Connected Devices answer, not
    // from the card whose words we are comparing.
    let roster = &suite["computers_read"]["reply"];
    let mut computers = serde_json::Map::new();
    for pc in std::iter::once(&roster["self"]).chain(roster["computers"].as_array().unwrap()) {
        computers.insert(
            pc["machine_id"].as_str().unwrap().to_owned(),
            json!({"name":pc["name"],"source":"paired"}),
        );
    }
    assert_eq!(computers.len(), 2);
    for case in ["get", "get-name-read-refused", "get-name-read-timeout"] {
        let served = &cases[case]["reply"]["result"]["grant"];
        let decode = |key: &str| {
            URL_SAFE_NO_PAD
                .decode(served[key].as_str().unwrap())
                .unwrap()
        };
        let record: Record = serde_json::from_slice(&decode("record_b64url")).unwrap();
        let bytes = decode("payload_b64url");
        let payload = GrantPayload::decode(&bytes, record.facts()).unwrap();
        let mut names =
            json!({"agents":{},"projects":{},"subjects":{},"packages":{},"computers":{}});
        if case == "get" {
            names["computers"] = json!(computers);
        }
        let drawn = render(&payload, &serde_json::from_value(names).unwrap());
        assert_eq!(
            serde_json::to_value(drawn).unwrap(),
            served["card"],
            "{case}"
        );
    }
}

#[test]
fn named_ambiguous_and_unnamed_permissions_match_the_shared_cards() {
    let suite: Cases<Valid> = serde_json::from_str(include_str!(
        "../../../fixtures/grant-payload-v1/valid.json"
    ))
    .unwrap();
    assert_eq!(suite.cases.len(), 6);
    for row in suite.cases {
        let payload = GrantPayload::decode(row.payload_utf8.as_bytes(), row.record.facts())
            .unwrap_or_else(|error| panic!("{}: {error:?}", row.case));
        let modes: Vec<_> = row.renders.iter().map(|r| r.mode.as_str()).collect();
        assert_eq!(modes, ["full", "partial", "empty"], "{}", row.case);
        for expected in row.renders {
            let card = render(&payload, &expected.names);
            let bytes = canonicalize(&serde_json::to_vec(&card).unwrap()).unwrap();
            assert_eq!(
                String::from_utf8(bytes).unwrap(),
                expected.card_jcs,
                "{}: {}",
                row.case,
                expected.mode
            );
        }
    }
}

#[derive(Deserialize)]
struct Invalid {
    case: String,
    record: Record,
    payload_utf8: Option<String>,
    payload_hex: Option<String>,
    payload_repeat: Option<Repeat>,
    refusal: Refusal,
}

#[derive(Deserialize)]
struct Repeat {
    utf8: String,
    count: usize,
}

#[derive(Deserialize)]
struct Refusal {
    code: String,
    field: String,
}

#[test]
fn unreadable_permissions_give_the_recorded_reason_and_field() {
    let suite: Cases<Invalid> = serde_json::from_str(include_str!(
        "../../../fixtures/grant-payload-v1/refusals.json"
    ))
    .unwrap();
    assert_eq!(suite.cases.len(), 66);
    for row in suite.cases {
        // Keep the input as bytes: even a JSON round trip could repair a
        // noncanonical payload or remove a repeated field before the test.
        let bytes = match (row.payload_utf8, row.payload_hex, row.payload_repeat) {
            (Some(text), None, None) => text.into_bytes(),
            (None, Some(hex), None) => hex::decode(hex).unwrap(),
            (None, None, Some(repeat)) => repeat.utf8.repeat(repeat.count).into_bytes(),
            _ => panic!("{}: expected exactly one payload", row.case),
        };
        if row.case == "wrong-kind" {
            // Version one used the next version number as its unknown kind.
            // Version two accepts that exact bot request. Its unknown-kind
            // recording now checks the same refusal for version three.
            let suite: Cases<Valid> = serde_json::from_str(include_str!(
                "../../../fixtures/grant-payload-v1/valid.json"
            ))
            .unwrap();
            let bot = suite.cases.iter().find(|c| c.case == "vault-bot").unwrap();
            assert_eq!(
                bytes,
                bot.payload_utf8
                    .replace("grant-payload/v1", "grant-payload/v2")
                    .as_bytes()
            );
            let payload = GrantPayload::decode(&bytes, row.record.facts()).unwrap();
            assert_eq!(bot.renders.len(), 3);
            for expected in &bot.renders {
                let card = render(&payload, &expected.names);
                let bytes = canonicalize(&serde_json::to_vec(&card).unwrap()).unwrap();
                assert_eq!(bytes, expected.card_jcs.as_bytes(), "{}", expected.mode);
            }
            continue;
        }
        let Err(error) = GrantPayload::decode(&bytes, row.record.facts()) else {
            panic!("{}: accepted the recorded refusal", row.case);
        };
        assert_eq!(error.code, row.refusal.code, "{}", row.case);
        assert_eq!(error.field, row.refusal.field, "{}", row.case);
    }
}

#[test]
fn grouped_payloads_match_the_complete_canonical_card_and_expert_rows() {
    let suite: Cases<Valid> = serde_json::from_str(include_str!(
        "../../../fixtures/grant-payload-v2.1/valid.json"
    ))
    .unwrap();
    assert_eq!(suite.cases.len(), 4);
    for (row, expected_count) in suite.cases.into_iter().zip([1, 2, 37, 1]) {
        let payload = GrantPayload::decode(row.payload_utf8.as_bytes(), row.record.facts())
            .unwrap_or_else(|error| panic!("{}: {error:?}", row.case));
        assert_eq!(row.renders.len(), 1);
        let expected = &row.renders[0];
        let card = serde_json::to_value(render(&payload, &expected.names)).unwrap();
        for rows in [&card["rows"], &card["expert"]["rows"]] {
            assert_eq!(
                rows.as_array().unwrap().len(),
                expected_count,
                "{}",
                row.case
            );
        }
        assert_eq!(
            canonicalize(&serde_json::to_vec(&card).unwrap()).unwrap(),
            expected.card_jcs.as_bytes(),
            "{}",
            row.case
        );
    }
}

#[test]
fn invalid_groups_match_the_recorded_reason_and_field() {
    let suite: Cases<Invalid> = serde_json::from_str(include_str!(
        "../../../fixtures/grant-payload-v2.1/refusals.json"
    ))
    .unwrap();
    assert_eq!(suite.cases.len(), 11);
    for row in suite.cases {
        let Err(error) = GrantPayload::decode(
            row.payload_utf8.as_ref().unwrap().as_bytes(),
            row.record.facts(),
        ) else {
            panic!("accepted {}", row.case)
        };
        assert_eq!(error.code, row.refusal.code, "{}", row.case);
        assert_eq!(error.field, row.refusal.field, "{}", row.case);
    }
}

/// GitHub gives a company's managed accounts names such as `anna_acme`.
#[test]
fn a_managed_accounts_repository_is_read_and_a_malformed_owner_is_refused() {
    let suite: Cases<Valid> = serde_json::from_str(include_str!(
        "../../../fixtures/grant-repository-owners-v1/valid.json"
    ))
    .unwrap();
    let [row] = suite.cases.as_slice() else {
        panic!("expected one card")
    };
    let payload = GrantPayload::decode(row.payload_utf8.as_bytes(), row.record.facts()).unwrap();
    assert!(!row.renders.is_empty());
    for expected in &row.renders {
        let card = render(&payload, &expected.names);
        assert_eq!(
            canonicalize(&serde_json::to_vec(&card).unwrap()).unwrap(),
            expected.card_jcs.as_bytes(),
            "{}",
            expected.mode
        );
    }

    let suite: Cases<Invalid> = serde_json::from_str(include_str!(
        "../../../fixtures/grant-repository-owners-v1/refusals.json"
    ))
    .unwrap();
    assert_eq!(suite.cases.len(), 6);
    for row in suite.cases {
        let Err(error) = GrantPayload::decode(
            row.payload_utf8.as_ref().unwrap().as_bytes(),
            row.record.facts(),
        ) else {
            panic!("accepted {}", row.case)
        };
        assert_eq!(error.code, row.refusal.code, "{}", row.case);
        assert_eq!(error.field, row.refusal.field, "{}", row.case);
    }
}

fn group_cases() -> Vec<Value> {
    let examples: Cases<Value> =
        serde_json::from_str(include_str!("../../../fixtures/grant-card-v2.1/cases.json")).unwrap();
    assert_eq!(examples.cases.len(), 3);
    examples.cases
}

fn served_payload(grant: &Value) -> GrantPayload {
    let decode = |key: &str| {
        URL_SAFE_NO_PAD
            .decode(grant[key].as_str().unwrap())
            .unwrap()
    };
    let record: Record = serde_json::from_slice(&decode("record_b64url")).unwrap();
    GrantPayload::decode(&decode("payload_b64url"), record.facts()).unwrap()
}

const SERVED: &str = include_str!("../../../fixtures/grant-card-v2.3/cases.json");

#[test]
fn a_secret_recipient_and_destination_do_not_share_a_short_id() {
    use sha2::{Digest, Sha256};
    let suite: Cases<Valid> = serde_json::from_str(include_str!(
        "../../../fixtures/grant-secrets-v1.2/valid.json"
    ))
    .unwrap();
    let mut row = suite
        .cases
        .into_iter()
        .find(|r| r.case == "local-program-destination-only")
        .unwrap();
    assert_eq!(row.record.computers, ["10000000000000000000000000000000"]);
    for (destination, shared) in [
        ("10000000f00000000000000000000000", 8),
        ("1000000000000000000000000000000f", 31),
    ] {
        let changed = row
            .payload_utf8
            .replace("20000000000000000000000000000000", destination);
        assert_ne!(changed, row.payload_utf8);
        row.record.payload_digest = hex::encode(Sha256::digest(changed.as_bytes()));
        let payload = GrantPayload::decode(changed.as_bytes(), row.record.facts()).unwrap();
        let rendered = serde_json::to_value(render(&payload, &Names::default())).unwrap();
        let short = &row.record.computers[0][..=shared];
        assert_eq!(rendered["computers"][0]["short_id"], short);
        assert_eq!(
            rendered["computers"][0]["name"],
            format!("Unknown computer ‹{short}›")
        );
        let other = &destination[..=shared];
        assert_eq!(
            rendered["rows"][0]["subject"]["destination_computer"]["name"],
            format!("Unknown computer ‹{other}›")
        );
    }
}

#[test]
fn saved_secret_cards_match_the_checked_rendering_and_worker_scope() {
    let suite: Cases<Valid> = serde_json::from_str(include_str!(
        "../../../fixtures/grant-secrets-v1.3/valid.json"
    ))
    .unwrap();
    assert_eq!(suite.cases.len(), 16);
    let mut scoped = [0; 2];
    let mut checked = 0;
    for row in suite.cases {
        let payload = GrantPayload::decode(row.payload_utf8.as_bytes(), row.record.facts())
            .unwrap_or_else(|e| panic!("{}: {:?}", row.case, e));
        assert!(row.renders.len() >= 2);
        for expected in row.renders {
            let card = render(&payload, &expected.names);
            if matches!(
                row.case.as_str(),
                "agent-secret-head-only" | "agent-secret-with-workers"
            ) {
                let workers = row.case == "agent-secret-with-workers";
                let expected_key = if workers {
                    "agent+workers:agent-A|secret:github-token|*"
                } else {
                    "agent:agent-A|secret:github-token|*"
                };
                let value = serde_json::to_value(&card).unwrap();
                assert_eq!(value["rows"][0]["holder"]["workers"], workers);
                assert_eq!(value["rows"][0]["row_key"], expected_key);
                scoped[usize::from(workers)] += 1;
            }
            let bytes = canonicalize(&serde_json::to_vec(&card).unwrap()).unwrap();
            assert!(
                bytes == expected.card_jcs.as_bytes(),
                "{} {}",
                row.case,
                expected.mode
            );
            checked += 1;
        }
    }
    assert_eq!(checked, 33);
    assert_eq!(scoped, [2, 2]);
}

#[test]
fn saved_secret_refusals_match_the_decoder_named_by_each_recording() {
    let suite: Cases<Value> = serde_json::from_str(include_str!(
        "../../../fixtures/grant-secrets-v1.3/refusals.json"
    ))
    .unwrap();
    let (mut current, mut old) = (0, 0);
    for item in suite.cases {
        let decoder = item["decoder"].as_str().unwrap();
        let row: Invalid = serde_json::from_value(item.clone()).unwrap();
        let bytes = row.payload_utf8.unwrap();
        let (code, field) = match decoder {
            "0.4.0" => {
                current += 1;
                let Err(e) = GrantPayload::decode(bytes.as_bytes(), row.record.facts()) else {
                    panic!("{} accepted", row.case)
                };
                (e.code.to_string(), e.field.to_string())
            }
            "0.2.0" => {
                old += 1;
                let r = row.record.facts();
                let facts = previous_grant::RecordFacts {
                    id: r.id,
                    computers: r.computers,
                    payload_digest: r.payload_digest,
                    issued_at_ms: r.issued_at_ms,
                };
                let Err(e) = previous_grant::GrantPayload::decode(bytes.as_bytes(), facts) else {
                    panic!("{} accepted", row.case)
                };
                (e.code.to_string(), e.field.to_string())
            }
            _ => panic!("unexpected decoder"),
        };
        assert_eq!(
            (code, field),
            (row.refusal.code, row.refusal.field),
            "{}",
            row.case
        );
    }
    assert_eq!((current, old), (51, 5));
}

#[test]
fn install_rows_from_each_route() {
    let older = [
        ("one-key", 1, 1),
        ("two-keys", 2, 2),
        ("saved-key-and-connection", 2, 2),
        ("vault-declared", 1, 1),
        ("vault-mixed-flow-and-connection-batch", 2, 1),
    ];
    assert_eq!(install_rows("v1.4", &older), 21);
    // Both newer filings carry the same credential. One also asks the
    // vault for a connection, which must not count as a second grant.
    let fleet = [
        ("vault-declared", 1, 1),
        ("fleet-mixed-flow-and-connection-batch", 2, 1),
    ];
    assert_eq!(install_rows("v1.6", &fleet), 6);
}

fn install_rows(version: &str, cases: &[(&str, usize, usize)]) -> usize {
    let mut count = 0;
    for &(name, entries, grants) in cases {
        let book: Value = serde_json::from_slice(
            &std::fs::read(format!(
                "../../fixtures/flow-install-grants-{version}/{name}.json"
            ))
            .unwrap(),
        )
        .unwrap();
        for route in ["local-desktop", "paired-desktop", "paired-phone"] {
            let rows = book["routes"][route]["get"]["reply"]["result"]["flowInstall"]["secrets"]
                .as_array()
                .unwrap();
            assert_eq!(rows.len(), entries);
            let mut read = 0;
            for entry in rows.iter().filter(|entry| entry.get("grant").is_some()) {
                let grant = &entry["grant"];
                let p = served_payload(grant);
                let rendered = serde_json::to_value(render(&p, &Names::default())).unwrap();
                let r = &rendered["rows"][0];
                let shown = &grant["rows"][0];
                assert!(r["row_key"].is_string());
                for k in ["row_key", "methods", "reads", "sends", "changes"] {
                    assert_eq!(r[k], shown[k], "{name} {route}: {k}");
                }
                for k in ["destination_line", "destination"] {
                    assert_eq!(r["subject"][k], shown["subject"][k]);
                }
                count += 1;
                read += 1;
            }
            assert_eq!(read, grants, "{name} {route}: grant rows");
        }
    }
    count
}

#[test]
fn served_secret_cards_match_the_list_and_watch_without_enabling_plain_approval() {
    use alfonso_core::wire::consent::{AnswerRequest, card_from_bytes};
    use serde_json::value::RawValue;
    #[derive(Deserialize)]
    struct Exchange {
        reply: Box<RawValue>,
    }
    #[derive(Deserialize)]
    struct Step {
        case: String,
        approver: String,
        get: Exchange,
        list: Exchange,
        watch: Value,
    }
    let suite: Cases<Step> = serde_json::from_str(include_str!(
        "../../../fixtures/grant-card-secrets-v1.2/cases.json"
    ))
    .unwrap();
    let mut seen = std::collections::BTreeSet::new();
    let mut rejected = Vec::new();
    for row in suite.cases {
        let get: Value = serde_json::from_str(row.get.reply.get()).unwrap();
        let list: Value = serde_json::from_str(row.list.reply.get()).unwrap();
        let item = &get["result"];
        assert!(list["result"]["records"].as_array().unwrap().contains(item));
        assert!(
            row.watch["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|change| change.get("card") == Some(item))
        );
        served_payload(&item["grant"]);
        let card = card_from_bytes(row.get.reply.get().as_bytes()).unwrap();
        if card.grant_review().is_none() {
            rejected.push(format!("{} {}", row.case, row.approver))
        }
        assert!(AnswerRequest::new(&card, "approve", vec![]).is_err());
        assert!(seen.insert((row.case, row.approver)));
    }
    assert_eq!(seen.len(), 24);
    assert!(rejected.is_empty(), "could not read {rejected:?}");
}

fn served_cases() -> Vec<Value> {
    let suite: Cases<Value> = serde_json::from_str(SERVED).unwrap();
    assert_eq!(suite.cases.len(), 15);
    suite.cases
}

#[test]
fn served_grants_match_their_issuer_in_every_copy() {
    fn scan(node: &Value, path: &str, count: &mut usize, wrong: &mut Vec<String>) {
        match node {
            Value::Object(map) => {
                if map.contains_key("record_b64url") && map.contains_key("payload_b64url") {
                    *count += 1;
                    let decoded = |key: &str| -> Value {
                        serde_json::from_slice(
                            &URL_SAFE_NO_PAD.decode(node[key].as_str().unwrap()).unwrap(),
                        )
                        .unwrap()
                    };
                    let record = decoded("record_b64url");
                    let payload = decoded("payload_b64url");
                    assert!(
                        matches!(payload["issuer"].as_str(), Some("claustrum" | "plexus")),
                        "{path}"
                    );
                    if record["issuer"] != payload["issuer"] {
                        wrong.push(path.to_owned());
                    }
                    served_payload(node);
                }
                for (key, child) in map {
                    scan(child, &format!("{path}/{key}"), count, wrong);
                }
            }
            Value::Array(values) => {
                for (at, child) in values.iter().enumerate() {
                    scan(child, &format!("{path}/{at}"), count, wrong);
                }
            }
            _ => {}
        }
    }
    let mut count = 0;
    let mut wrong = Vec::new();
    for case in served_cases() {
        scan(
            &case,
            case["case"].as_str().unwrap(),
            &mut count,
            &mut wrong,
        );
    }
    assert_eq!(
        count, 84,
        "every grant in the replies, including the old watch"
    );
    assert!(
        wrong.is_empty(),
        "issuer mismatch in {} of {count}: {wrong:?}",
        wrong.len()
    );
}

#[test]
fn a_refresh_may_shorten_the_card_lifetime_but_not_extend_delivery() {
    use alfonso_core::wire::consent::{AnswerRequest, card, card_from_bytes};

    #[derive(Deserialize)]
    struct Filing {
        get: Option<Get>,
    }
    #[derive(Deserialize)]
    struct Get {
        reply: Box<serde_json::value::RawValue>,
    }

    // Keep the original reply bytes: a Value has already lost any repeated
    // fields, so it cannot establish a permission's deadline.
    let raw: Cases<Filing> = serde_json::from_str(SERVED).unwrap();
    let suite = served_cases();
    assert_eq!(raw.cases.len(), suite.len());
    let sequence = &suite[11..];
    assert_eq!(sequence.len(), 4);
    let id = &sequence[0]["get"]["reply"]["result"]["elicitationId"];
    let deadline = 1_800_000_600_000_i64;
    for ((sample, filing), (name, ttl)) in sequence.iter().zip(&raw.cases[11..]).zip([
        ("lifetime-omitted", None),
        ("refresh-omitted", None),
        ("refresh-past-delivery", Some(599_001)),
        ("refresh-within-delivery", Some(300_000)),
    ]) {
        assert_eq!(sample["case"], name);
        let file = &sample["file"];
        assert_eq!(file["params"]["expires_in_ms"].as_i64(), ttl);
        let current = &sample["get"]["reply"]["result"];
        let record: Value = serde_json::from_slice(
            &URL_SAFE_NO_PAD
                .decode(current["grant"]["record_b64url"].as_str().unwrap())
                .unwrap(),
        )
        .unwrap();
        assert_eq!(record["deliver_until_ms"], deadline);
        let expiry = ttl
            .map(|ttl| sample["now_ms"].as_i64().unwrap() + ttl)
            .unwrap_or(deadline);
        if expiry > deadline {
            assert_eq!(expiry, deadline + 1);
            assert_eq!(
                file["reply"]["error"]["code"],
                "elicitation_invalid_request"
            );
            assert_eq!(current, &sequence[1]["get"]["reply"]["result"]);
        } else {
            assert!(file["reply"]["result"].is_object());
        }
        let unchecked = card(current).unwrap();
        assert!(unchecked.grant_review().is_none());
        assert!(!unchecked.can_grant());
        assert!(AnswerRequest::new(&unchecked, "approve", vec![]).is_err());
        let reply = &filing.get.as_ref().unwrap().reply;
        let read = card_from_bytes(reply.get().as_bytes()).unwrap();
        assert_eq!(read.id, id.as_str().unwrap());
        assert_eq!(read.grant_review().unwrap().deliver_until_ms(), deadline);
        assert_eq!(read.expires_at, Some(expiry.min(deadline)));
        assert!(!read.can_grant());
        assert!(AnswerRequest::new(&read, "approve", vec![]).is_err());
    }
}

#[test]
fn served_grants_keep_their_first_answer_on_both_desktop_routes() {
    let mut seen = std::collections::BTreeSet::new();
    for case in served_cases() {
        let Some(pending) = case.get("operator_get_pending") else {
            continue;
        };
        let pending = &pending["reply"]["result"];
        let answered = &case["operator_get_answered"]["reply"]["result"];
        let answer = &case["answer"];
        let decision = answer["params"]["choiceId"].as_str().unwrap();
        let version = case["version"].as_str().unwrap();
        let route = case["approver"].as_str().unwrap();
        assert!(
            matches!(version, "v1" | "v2")
                && matches!(route, "paired-desktop" | "local-desktop")
                && matches!(decision, "approve" | "decline")
        );
        assert!(seen.insert(format!("{version}/{route}/{decision}")));
        assert_eq!(pending["state"], "pending");
        assert_eq!(answered["state"], "answered");
        assert_eq!(answered["answeredChoiceId"], decision);
        assert_eq!(answered["elicitationId"], pending["elicitationId"]);
        let yes = decision == "approve";
        assert_eq!(answer["params"].get("grantSignature").is_some(), yes);
        assert_eq!(answer["reply"]["result"]["ok"], true);
        assert_eq!(answer["reply"]["result"]["alreadyAnswered"], false);
        if yes {
            let retry = &case["approve_retry"];
            assert_eq!(retry["params"], answer["params"]);
            assert_eq!(retry["reply"]["result"]["ok"], true);
            assert_eq!(retry["reply"]["result"]["alreadyAnswered"], true);
        }
        let conflict = &case[if yes {
            "conflict_decline_after_approve"
        } else {
            "conflict_approve_after_decline"
        }]["reply"]["result"];
        assert_eq!(conflict["code"], "conflict");
        assert_eq!(conflict["ok"], false);
        assert_eq!(conflict["elicitation"]["answeredChoiceId"], decision);
        let receipt = &case["requester_get"]["reply"]["result"];
        assert_eq!(receipt["answered_choice_id"], decision);
        assert_eq!(receipt["grant_container_b64url"].is_string(), yes);
    }
    assert_eq!(seen.len(), 8);
}

#[test]
fn both_features_are_required_and_the_old_watch_still_gets_the_next_plain_card() {
    for case in group_cases() {
        let old = &case["old_reader"];
        for op in ["list", "groups_feature_only_list"] {
            assert_eq!(old[op]["reply"]["result"]["records"], json!([]));
        }
        assert_eq!(
            old["get"]["reply"]["error"]["code"],
            "elicitation_not_found"
        );
        assert_eq!(
            old["answer"]["reply"]["error"]["code"],
            "elicitation_grant_card_required"
        );
        let watched = case["old_watch"]["items"].as_array().unwrap();
        assert_eq!(watched.len(), 2);
        assert_eq!(watched[0]["type"], "reread");
        assert_eq!(watched[1]["type"], "changed");
        let next = &watched[1]["card"];
        assert_ne!(
            next["elicitationId"],
            case["get"]["reply"]["result"]["elicitationId"]
        );
        let grant = &next["grant"];
        let payload: Value = serde_json::from_slice(
            &URL_SAFE_NO_PAD
                .decode(grant["payload_b64url"].as_str().unwrap())
                .unwrap(),
        )
        .unwrap();
        assert_eq!(payload["kind"], "grant-payload/v1");
        served_payload(grant);
    }
}

#[test]
fn grouped_list_get_and_watch_show_the_same_rows_as_the_carried_record() {
    let names = serde_json::from_value(
        json!({"agents":{},"projects":{},"subjects":{},"packages":{},"computers":{}}),
    )
    .unwrap();
    for (case, count) in group_cases().into_iter().zip([37, 2, 1]) {
        let get = &case["get"]["reply"]["result"];
        assert_eq!(case["list"]["reply"]["result"]["records"], json!([get]));
        assert_eq!(case["watch"]["items"][1]["card"], *get);
        let grant = &get["grant"];
        let payload = served_payload(grant);
        let card = serde_json::to_value(render(&payload, &names)).unwrap();
        assert_eq!(card["rows"].as_array().unwrap().len(), count);
        assert_eq!(card, grant["card"], "{}", case["case"]);
    }
}
