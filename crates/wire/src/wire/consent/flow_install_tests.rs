//! A flow can need a vault decision as well as a signature for a saved
//! key. Neither an ordinary Install nor the home vault's batch does both.

use super::*;
use crate::wire::vault_cards::flow_review::FlowKeyKind;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::json;

const DECLARED: &str = fixture!("flow-install-grants-v1.6/vault-declared.json");
const BOUND: &str = fixture!("flow-install-grants-v1.6/fleet-bound-credential.json");
const CONNECT: &str = fixture!("flow-install-grants-v1.6/fleet-connect-only.json");
const MIXED: &str = fixture!("flow-install-grants-v1.6/fleet-mixed-flow-and-connection-batch.json");
const MACHINE: &str = "0000000000000000000000000000000b";
const FINGERPRINT: &str = "0000000000000000000000000000000a";
const DEADLINE: i64 = 1_800_086_400_000;
const ENTRIES: &str = "/flowInstall/secrets";

mod malformed;

fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

fn recording(sample: &str) -> Value {
    let book: Value = serde_json::from_str(sample).unwrap();
    book["routes"]["local-desktop"]["get"]["reply"]["result"].clone()
}

fn entries(card: &mut Value) -> &mut Vec<Value> {
    card.pointer_mut(ENTRIES).unwrap().as_array_mut().unwrap()
}

fn decoded(encoded: &Value) -> Value {
    serde_json::from_slice(&URL_SAFE_NO_PAD.decode(encoded.as_str().unwrap()).unwrap()).unwrap()
}

fn canonical(value: &Value) -> Vec<u8> {
    cingulate_grant::canonicalize(&bytes(value)).unwrap()
}

fn edit_statement(entry: &mut Value, edit: impl FnOnce(&mut Value)) {
    let mut statement = decoded(&entry["statement_b64url"]);
    edit(&mut statement);
    entry["statement_b64url"] = URL_SAFE_NO_PAD.encode(canonical(&statement)).into();
}

fn edit_record(entry: &mut Value, edit: impl FnOnce(&mut Value)) {
    let record = &mut entry["grant"]["record_b64url"];
    let mut value = decoded(record);
    edit(&mut value);
    *record = URL_SAFE_NO_PAD.encode(canonical(&value)).into();
}

fn card_for(value: &Value) -> Card {
    card_from_bytes(&bytes(&json!({"result": value}))).unwrap()
}

fn changed(value: &Value) -> WatchEvent {
    item(&bytes(
        &json!({"type":"changed", "card":value, "cursor":"next"}),
    ))
    .unwrap()
    .advance(&mut None)
    .unwrap()
}

#[test]
fn flow_install_reviews_keep_independent_computer_roles_and_per_use_deadlines() {
    for (statement_offset, grant_offset) in [(0, 1000), (1000, 0)] {
        for swapped in [false, true] {
            let mut record = recording(MIXED);
            let uses = entries(&mut record);
            edit_record(&mut uses[0], |record| {
                record["deliver_until_ms"] = json!(DEADLINE + grant_offset)
            });
            edit_statement(&mut uses[1], |statement| {
                statement["request_expires_at_ms"] = json!(DEADLINE + statement_offset);
                statement["use"]["methods"] = json!(["GET", "POST"]);
            });
            if swapped {
                uses.swap(0, 1);
            }
            let card = card_for(&record);
            let review = card.flow_key_review().unwrap();
            assert_ne!(FINGERPRINT, MACHINE);
            assert_eq!(review.member_fingerprint.as_deref(), Some(FINGERPRINT));
            assert_eq!(review.machine_id.as_deref(), Some(MACHINE));
            assert_eq!(review.expires_at_ms, DEADLINE);
            for one in &review.uses {
                let offset = match one.kind {
                    FlowKeyKind::SavedKey { .. } => grant_offset,
                    FlowKeyKind::Connection { .. } => {
                        assert_eq!(one.item().unwrap().use_lines[1], "Only GET, POST requests");
                        statement_offset
                    }
                    _ => panic!("expected a fleet entry"),
                };
                assert_eq!(one.expires_at_ms, DEADLINE + offset);
                assert_eq!(one.is_expired_at(DEADLINE), offset == 0);
                assert!(!one.is_expired_at(DEADLINE - 1));
            }
            let (listed, _, skipped) = page(&bytes(&json!({"records":[record]}))).unwrap();
            assert!(skipped.is_empty());
            assert_eq!(listed[0].flow_key_review(), Some(review));
            assert!(
                matches!(changed(&record), WatchEvent::Changed { card, .. } if card.flow_key_review() == Some(review))
            );
            for deadline in [DEADLINE - 1, DEADLINE + 1000] {
                record["expiresAtMs"] = json!(deadline);
                assert!(card_for(&record).flow_key_review().is_none());
            }
        }
    }
}

#[test]
fn flow_install_reviews_do_not_merge_repeated_connections_or_destinations() {
    let mut record = recording(CONNECT);
    let uses = entries(&mut record);
    let mut second = uses[0].clone();
    second["request_id"] = json!("next-request");
    edit_statement(&mut second, |statement| {
        statement["request_id"] = json!("next-request")
    });
    uses.push(second);
    let card = card_for(&record);
    let review = card.flow_key_review().unwrap();
    assert_eq!(review.uses.len(), 2);
    assert_eq!(review.uses[0].kind, review.uses[1].kind);
    assert_ne!(review.uses[0].request_id, review.uses[1].request_id);
    assert_eq!(
        review.uses[0].item().unwrap().use_lines,
        review.uses[1].item().unwrap().use_lines
    );
    let uses = entries(&mut record);
    edit_statement(&mut uses[1], |statement| {
        statement["connect"]["name"] = json!("Second key")
    });
    let card = card_for(&record);
    let review = card.flow_key_review().unwrap();
    assert_eq!(
        review.uses[1].item().unwrap().rows,
        [("Provider".into(), "anthropic".into())]
    );
    edit_statement(&mut entries(&mut record)[1], |statement| {
        statement["member_id"] = json!(format!("fed-computer:{MACHINE}"));
    });
    assert!(card_for(&record).flow_key_review().is_none());
}

#[test]
fn flow_install_watch_retirement_and_failed_reread_drop_only_filing_reviews() {
    let mut local = recording(CONNECT);
    let mut paired = recording(BOUND);
    paired["elicitationId"] = json!("paired");
    let mut approvals = Approvals::default();
    assert!(approvals.apply_watch_event(None, None, changed(&local)));
    assert!(approvals.apply_watch_event(Some("there"), None, changed(&paired)));
    let initial = approvals.cards["el_1"].clone();
    local["round"] = json!(2);
    edit_statement(&mut entries(&mut local)[0], |statement| {
        statement["use"]["methods"] = json!(["POST"])
    });
    assert!(approvals.apply_watch_event(None, None, changed(&local)));
    let replacement = approvals.cards["el_1"].flow_key_review().unwrap();
    assert_eq!(replacement.round, 2);
    assert_eq!(
        replacement.uses[0].item().unwrap().use_lines[1],
        "Only POST requests"
    );

    // The later duplicate would pass if the first occurrence were lost. The
    // skipped watch item retires the held review, not its unrelated sibling.
    let raw = serde_json::to_string(&local).unwrap().replacen(
        "\"round\":2",
        "\"round\":1,\"round\":2",
        1,
    );
    let unreadable = item(format!(r#"{{"type":"changed","card":{raw}}}"#).as_bytes()).unwrap();
    let event = unreadable.advance(&mut None).unwrap();
    assert!(matches!(event, WatchEvent::Retire(_)));
    assert!(approvals.apply_watch_event(None, None, event));
    assert_eq!(approvals.cards.len(), 2);
    assert!(approvals.cards["el_1"].flow_key_review().is_none());
    assert!(approvals.cards["paired"].flow_key_review().is_some());
    assert!(!approvals.cards["el_1"].can_grant());

    local = recording(CONNECT);
    assert!(approvals.apply_watch_event(None, None, changed(&local)));
    assert_eq!(approvals.cards["el_1"], initial);
    let (listed, _, skipped) = page(&bytes(&json!({"records":[local]}))).unwrap();
    assert!(skipped.is_empty());
    assert_eq!(&listed[0], &initial);
    let failure = || WatchEvent::Failed("Couldn't reread pending approvals".into());
    assert!(approvals.apply_watch_event(None, None, failure()));
    assert!(approvals.cards["el_1"].flow_key_review().is_none());
    assert!(approvals.cards["paired"].flow_key_review().is_some());
    assert!(approvals.apply_watch_event(None, None, changed(&local)));
    assert_eq!(approvals.cards["el_1"], initial);
}

#[test]
fn the_older_feed_omits_only_the_fleet_request_including_its_removal() {
    let sample: Value =
        serde_json::from_str(fixture!("flow-install-grants-v1.6/fleet-refusals.json")).unwrap();
    let older = &sample["old_reader"];
    let feature = "flow-install-fleet-statements";
    // The recorded reader is an older app. This one names the feature on
    // every list and watch, so it is sent such a request.
    for read in ["list_pending", "watch_pending"] {
        let declared = older[read]["params"]["clientFeatures"].as_array();
        assert!(!declared.unwrap().iter().any(|one| one == feature));
    }
    assert!(LIST_FEATURES.contains(&feature));
    assert!(
        watch_params(None, Features::default())["clientFeatures"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f == feature)
    );
    let hidden = older["get"]["params"]["elicitationId"].as_str().unwrap();
    let (listed, next, skipped) = page(&bytes(&older["list_pending"]["reply"])).unwrap();
    assert!(listed.is_empty() && skipped.is_empty() && next.is_none());
    assert_eq!(
        older["get"]["reply"]["error"]["code"],
        "elicitation_not_found"
    );
    assert_eq!(older["answer"]["params"]["elicitationId"], hidden);
    assert_eq!(
        older["answer"]["reply"]["error"]["code"],
        "elicitation_flow_install_fleet_statements_required"
    );

    // The watch isn't empty: it also covers a later, ordinary install.
    let watch = &older["watch_pending"];
    let later = watch["later_filing"]["reply"]["result"]["elicitation_id"]
        .as_str()
        .unwrap();
    assert_ne!(hidden, later);
    let events = watch["items"].as_array().unwrap();
    assert_eq!(events.len(), 2);
    assert_eq!(item(&bytes(&events[0])).unwrap(), Item::Reread);
    let Item::Changed { card, .. } = item(&bytes(&events[1])).unwrap() else {
        panic!("missing plain install");
    };
    assert_eq!(card.id, later);
    assert!(card.vault.is_none() && card.can_grant());
    assert!(AnswerRequest::new(&card, "install", vec![]).is_ok());
    let removals = older["watch_after_pruning"]["items"].as_array().unwrap();
    assert_eq!(removals.len(), 1);
    assert!(matches!(item(&bytes(&removals[0])).unwrap(), Item::Removed { id, .. } if id == later));
}
