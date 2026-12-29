//! A permission card that offers a choice of records, read from Approvals'
//! own recordings of one and from controls made of it. The filings its
//! service refuses must be refused here as well, since this app shows and
//! signs what it read itself.

use serde_json::json;

use super::{
    bundle_tests::{card, offers, rendering},
    *,
};
use crate::fleet_secret_card::samples::{decode, encode};
use crate::wire::consent::Card;
use crate::wire::vault_approval::Duration::{self, Hour, Once, Permanent, Session};
use crate::wire::vault_cards::{FleetUse, VaultCard};

mod deferred;

#[test]
fn without_hour_support_the_new_card_permits_a_decline_only() {
    let suite: Value =
        serde_json::from_str(fixture!("grant-hour-v1/app-without-the-feature.json")).unwrap();
    for route in ["local-desktop", "paired-desktop"] {
        use crate::wire::consent::grant_frame::PendingGrant;
        let outer = &suite[route]["get"]["reply"]["result"];
        let at = outer["servedAtMs"].as_i64().unwrap();
        let expires = outer["expiresAtMs"].as_i64().unwrap();
        assert!(at < expires);
        let off = crate::fleet_secret_card::switched_for_tests(false);
        let read = card(outer);
        assert!(
            matches!(read.pending_grant(&read.id,at),Some(PendingGrant::DeclineOnly{deadline_ms}) if deadline_ms == expires),
            "{route}"
        );
        assert!(read.pending_grant(&read.id, expires).is_none());
        assert!(!read.offers_records());
        drop(off);
        let enabled = card(outer);
        assert!(enabled.offers_records());
        assert!(matches!(
            enabled.pending_grant(&enabled.id, at),
            Some(PendingGrant::Offered(_))
        ));
        assert!(enabled.pending_grant(&enabled.id, expires).is_none());
        let mut missing = outer.clone();
        missing["options"]
            .as_array_mut()
            .unwrap()
            .retain(|o| o["duration"] != "hour");
        let incomplete = card(&missing);
        assert!(matches!(
            incomplete.pending_grant(&incomplete.id, at),
            Some(PendingGrant::DeclineOnly { .. })
        ));
        missing["grant"]
            .as_object_mut()
            .unwrap()
            .remove("hour")
            .unwrap();
        let supported = card(&missing);
        assert!(matches!(
            supported.pending_grant(&supported.id, at),
            Some(PendingGrant::Offered(_))
        ));
        missing["grant"]["extra"] = json!({});
        let unknown = card(&missing);
        assert!(unknown.pending_grant(&unknown.id, at).is_none());
    }
}

#[test]
fn an_hour_built_at_the_yes_matches_the_requesting_computers_record() {
    for suite in [
        fixture!("grant-hour-v1/key-card.json"),
        fixture!("grant-hour-v1/login-card-in-its-last-hour.json"),
    ] {
        let suite: Value = serde_json::from_str(suite).unwrap();
        for route in ["local-desktop", "paired-desktop"] {
            let case = &suite[route];
            let outer = &case["get"]["reply"]["result"];
            let grant = &outer["grant"];
            let hour = &grant["hour"];
            let from = hour["from"].as_str().unwrap();
            let id = hour["grant_id"].as_str().unwrap();
            let alternatives = grant[ALTERNATIVES]
                .as_array()
                .unwrap()
                .iter()
                .map(|one| {
                    let bytes = RecordBytes::of(one);
                    let checked = CheckedRecord::decode(
                        outer,
                        one.as_object().unwrap(),
                        &bytes,
                        Form::Alternatives,
                        &mut DecodeFacts::default(),
                    )
                    .unwrap();
                    assert!(checked.in_scope);
                    (checked, bytes)
                })
                .collect::<Vec<_>>();
            let (base, bytes) = alternatives
                .iter()
                .find(|(record, _)| record.grant_id() == from)
                .unwrap();
            let FleetRecord::Grant(base) = base.signed().record() else {
                panic!("expected a grant")
            };
            let (payload, issued, _) = grant_payload(base, bytes).unwrap();
            let yes = case["answer"]["params"]["issuedAtMs"].as_i64().unwrap();
            assert!(yes > issued);
            let (record, payload) = cingulate_grant::hour_grant(base, &payload, id, yes).unwrap();
            assert_eq!(record.deliver_until_ms, (yes + 3_600_000) as u64);
            let built = RecordBytes::of(&case["built"]);
            assert_eq!(
                FleetRecord::Grant(record).canonical_bytes().unwrap(),
                built.record.unwrap()
            );
            assert_eq!(payload.canonical_bytes(), built.payload.unwrap());
            assert_eq!(case["answer"]["params"], case["the_same_again"]["params"]);
        }
    }
}

pub(crate) const HOUR_ID: &str = "16161616161616161616161616161616";
pub(crate) const LASTING_ID: &str = "23232323232323232323232323232323";
pub(crate) const WORKERS_ID: &str = "24242424242424242424242424242424";

pub(crate) fn suite() -> Value {
    serde_json::from_str(fixture!("grant-card-alternatives-v1.1/cases.json")).unwrap()
}

/// The recorded card, as Approvals serves it.
pub(crate) fn recorded() -> Value {
    suite()["served"]["get"]["reply"]["result"].take()
}

/// The request for a secret the card `outer` is read as; none for a card
/// this app doesn't offer a choice on.
fn asks(card: &Card) -> Option<&FleetUse> {
    match &card.vault {
        Some(Ok(VaultCard::FleetSecretUse(fleet))) if card.offers_records() => Some(fleet),
        _ => None,
    }
}

fn records(card: &Card) -> Vec<(String, Duration, bool)> {
    let records = &asks(card).expect("a choice is offered").records;
    records
        .iter()
        .map(|one| (one.grant_id.clone(), one.duration, one.workers))
        .collect()
}

fn option(outer: &mut Value, id: &str) -> usize {
    let options = outer["options"].as_array().unwrap();
    options.iter().position(|one| one["id"] == id).unwrap()
}

fn entries(outer: &mut Value) -> &mut Vec<Value> {
    outer["grant"][ALTERNATIVES].as_array_mut().unwrap()
}

/// The card with the vault's statement for the short choices changed.
fn stated(change: impl FnOnce(&mut Value)) -> Value {
    let mut outer = recorded();
    let mut statement = decode(outer["grant"]["local_statement_b64url"].as_str().unwrap());
    change(&mut statement);
    outer["grant"]["local_statement_b64url"] = json!(encode(&statement));
    outer
}

#[track_caller]
fn only_declined(what: &str, outer: &Value) {
    let read = card(outer);
    assert!(!read.offers_records() && read.is_grant(), "{what}");
    assert!(read.grant_review().is_none(), "{what}: no rows");
    assert_eq!(offers(outer), "decline", "{what}");
}

/// It reads as the card a person gets when the vault asks the other way: the
/// Fonso, the secret, its destination, and two answers whose words don't come
/// from the card.
#[test]
fn the_recorded_card_reads_as_the_request_for_a_secret_it_stands_for() {
    let read = card(&recorded());
    assert_eq!(read.kind, "secret_use");
    assert!(read.fleet.is_some() && !read.is_grant());
    assert_eq!(read.agent.as_deref(), Some("agent-A"));
    let options: Vec<_> = read
        .options
        .iter()
        .map(|one| (one.id.as_str(), one.label.as_str()))
        .collect();
    assert_eq!(options, [("allow", "Allow"), ("decline", "Decline")]);
    assert_eq!(read.default.as_deref(), Some("decline"));
    let fleet = asks(&read).unwrap();
    assert_eq!(fleet.item.decoded.durations, [Once, Session]);
    let secret = fleet.item.decoded.secret.as_ref().unwrap();
    assert_eq!(secret.name, "github-token");
    assert_eq!(
        records(&read),
        [
            (WORKERS_ID.into(), Permanent, true),
            (HOUR_ID.into(), Hour, false),
            (LASTING_ID.into(), Permanent, false),
        ]
    );
    let computers: Vec<_> = fleet.records[0]
        .computers
        .iter()
        .map(|one| one.machine_id.as_str())
        .collect();
    assert_eq!(computers, ["10000000000000000000000000000000"]);
}

/// The watch delivers the same card the read does, and nothing depends on the
/// order in which entries or options stand, or on what an option is called.
#[test]
fn neither_the_watch_nor_another_order_or_label_changes_what_is_read() {
    let suite = suite();
    let watched = suite["served"]["watch"]["items"].as_array().unwrap().iter();
    let mut watched = watched.filter_map(|item| item.get("card"));
    let pending = watched.find(|card| card["state"] == "pending").unwrap();
    assert_eq!(card(pending), card(&recorded()));

    let mut outer = recorded();
    entries(&mut outer).reverse();
    outer["options"].as_array_mut().unwrap().reverse();
    for option in outer["options"].as_array_mut().unwrap() {
        option["label"] = json!("Decline");
        option["detail"] = json!("Something else.");
    }
    let read = card(&outer);
    let mut found = records(&read);
    found.reverse();
    assert_eq!(found, records(&card(&recorded())));
    assert_eq!(read.options[0].label, "Allow");
}

/// Every filing the service refuses, with the rendering it would have served,
/// offers no Allow here either.
#[test]
fn no_filing_the_service_refuses_can_be_allowed() {
    let suite = suite();
    let mut checked = 0;
    for refused in suite["filing_refusals"].as_array().unwrap() {
        let case = refused["case"].as_str().unwrap();
        let params = &refused["exchange"]["params"];
        let mut outer = recorded();
        if let Some(wait) = params.get("expires_in_ms").and_then(Value::as_i64) {
            outer["expiresAtMs"] = json!(outer["createdAtMs"].as_i64().unwrap() + wait);
        }
        let shown = outer["grant"][ALTERNATIVES][0]["card"].take();
        outer["grant"] = params["grant"].clone();
        if let Some(entries) = outer["grant"]
            .get_mut(ALTERNATIVES)
            .and_then(Value::as_array_mut)
        {
            for entry in entries {
                entry["card"] = rendering(entry).unwrap_or_else(|| shown.clone());
            }
        }
        let read = card(&outer);
        assert!(!read.offers_records(), "{case}");
        assert_ne!(offers(&outer), "both", "{case}");
        checked += 1;
    }
    assert_eq!(checked, 45);
}

/// An option without its record, a record without its option, an unknown
/// option or one whose typed members say something else: such a card can only
/// be declined.
#[test]
fn options_and_records_that_do_not_belong_together_leave_only_decline() {
    let hour = format!("grant:{HOUR_ID}");
    let edited = |edit: &dyn Fn(&mut Value)| {
        let mut outer = recorded();
        edit(&mut outer);
        outer
    };
    let on_hour = |member: &str, value: Value| {
        edited(&|outer| {
            let at = option(outer, &hour);
            outer["options"][at][member] = value.clone();
        })
    };
    for (what, outer) in [
        (
            "a record without its option",
            edited(&|outer| {
                let at = option(outer, &hour);
                outer["options"].as_array_mut().unwrap().remove(at);
            }),
        ),
        (
            "an option without its record",
            edited(&|outer| {
                entries(outer).remove(1);
            }),
        ),
        (
            "an unknown option",
            edited(&|outer| {
                let more = json!({"id": "week", "label": "For a week", "effect": "grant"});
                outer["options"].as_array_mut().unwrap().push(more);
            }),
        ),
        (
            "the same option twice",
            edited(&|outer| {
                let at = option(outer, &hour);
                let again = outer["options"][at].clone();
                let last = option(outer, "once");
                outer["options"][last] = again;
            }),
        ),
        (
            "a short choice without its option",
            edited(&|outer| {
                let at = option(outer, "session");
                outer["options"].as_array_mut().unwrap().remove(at);
            }),
        ),
        (
            "a short choice that names a record",
            edited(&|outer| {
                let at = option(outer, "once");
                outer["options"][at]["grant_id"] = json!(HOUR_ID);
            }),
        ),
        (
            "another record's ID",
            on_hour("grant_id", json!(LASTING_ID)),
        ),
        ("another duration", on_hour("duration", json!("lasting"))),
        ("the workers as well", on_hour("workers", json!(true))),
        ("the workers unsaid", on_hour("workers", json!(null))),
        ("another effect", on_hour("effect", json!("choose"))),
    ] {
        only_declined(what, &outer);
    }
}

#[test]
fn an_hour_from_the_yes_and_a_prepared_hour_leave_only_decline_together() {
    use crate::fleet_secret_card::samples::{HOUR, recording};

    let refusal = recording(HOUR, "refusal.json");
    assert_eq!(
        refusal["reply"]["error"]["code"],
        "elicitation_invalid_request"
    );
    let mut both = stated(|statement| statement["durations"] = json!(["once", "hour", "session"]));
    both["grant"]["local_choices"] = refusal["params"]["grant"]["local_choices"].clone();
    assert_eq!(
        both["grant"]["local_choices"],
        json!(["once", "hour", "session"])
    );
    both["options"].as_array_mut().unwrap().push(json!({
        "id": "hour", "effect": "grant", "label": "For an hour",
    }));
    only_declined("two kinds of hour", &both);

    // Apart from the two hours, the filing is usable: removing the prepared
    // record and its matching option is enough to allow the hour from the yes.
    let at = option(&mut both, &format!("grant:{HOUR_ID}"));
    both["options"].as_array_mut().unwrap().remove(at);
    entries(&mut both).retain(|record| record["card"]["expert"]["grant_id"] != HOUR_ID);
    assert_eq!(
        asks(&card(&both)).unwrap().item.decoded.durations,
        [Once, Hour, Session]
    );
}

/// The statement behind the short choices names the very Fonso, secret,
/// destination and choices of the card, in the form a Fonso's own request has.
#[test]
fn a_statement_about_anything_else_leaves_only_decline() {
    type Change = fn(&mut Value);
    let changes: [(&str, Change); 9] = [
        ("another secret", |one| {
            one["secret"]["name"] = json!("other");
        }),
        ("another kind", |one| {
            one["secret"]["kind"] = json!("site_login");
        }),
        ("another Fonso", |one| one["agent_id"] = json!("agent-B")),
        ("another destination", |one| {
            one["use"]["rules"][0]["path_prefix"] = json!("/user");
        }),
        ("its workers", |one| {
            one["coverage"] = json!("agent_and_workers");
        }),
        ("a worker", |one| one["scope"]["kind"] = json!("worker")),
        ("fewer choices", |one| one["durations"] = json!(["once"])),
        ("an earlier end", |one| {
            one["request_expires_at_ms"] = json!(1_800_000_299_999_i64);
        }),
        ("an older form", |one| {
            one["v"] = json!("ck-secret-use-statement/v3");
        }),
    ];
    assert_eq!(asks(&card(&stated(|_| ()))), asks(&card(&recorded())));
    for (what, change) in changes {
        only_declined(what, &stated(change));
    }
}

/// A card may offer fewer ways: records alone, or one record beside the short
/// choices.
#[test]
fn a_card_with_fewer_ways_to_answer_offers_just_those() {
    let mut outer = recorded();
    for id in ["once", "session"] {
        let at = option(&mut outer, id);
        outer["options"].as_array_mut().unwrap().remove(at);
    }
    let grant = outer["grant"].as_object_mut().unwrap();
    grant.remove("local_choices");
    grant.remove("local_statement_b64url");
    let read = card(&outer);
    assert_eq!(records(&read).len(), 3);
    let fleet = asks(&read).unwrap();
    assert!(fleet.item.decoded.durations.is_empty());
    assert_eq!(fleet.item.decoded.agent_id.as_deref(), Some("agent-A"));

    let mut outer = recorded();
    for id in [HOUR_ID, WORKERS_ID] {
        let at = option(&mut outer, &format!("grant:{id}"));
        outer["options"].as_array_mut().unwrap().remove(at);
        entries(&mut outer).retain(|entry| entry["card"]["expert"]["grant_id"] != id);
    }
    let read = card(&outer);
    assert_eq!(records(&read), [(LASTING_ID.into(), Permanent, false)]);
    assert_eq!(asks(&read).unwrap().item.decoded.durations, [Once, Session]);
}

/// A signature the vault refuses afterwards ends the card that was answered,
/// and the vault files its request again: another card, read as one, which
/// nothing given for the first can answer.
#[test]
fn the_card_filed_again_after_a_refused_signature_is_a_card_of_its_own() {
    let suite = suite();
    let again = &suite["vault_refiles_after_rejection"]["fresh_get"]["reply"]["result"];
    let (first, second) = (card(&recorded()), card(again));
    assert!(second.offers_records());
    assert_ne!(first.id, second.id);
    let request = |card: &Card| asks(card).unwrap().item.request_id.clone();
    assert_ne!(request(&first), request(&second));
    assert_eq!(records(&first), records(&second));
}
