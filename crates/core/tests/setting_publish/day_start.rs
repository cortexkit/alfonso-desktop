//! The first limit for all computers brings the time zone whose midnight
//! starts the day there: compared, planned, signed and sent with it.

use std::cell::RefCell;

use alfonso_core::{
    panes::{
        settings::shared::{CompanionCall, CompanionState, PublishHandoff},
        spending::{
            Scope, Span,
            day_start::{self, ZoneEdit, Zones},
            settings as limits,
            shared::{Input, Row, StagedEdit, shared_limit_summary},
        },
    },
    vault_card_approval::SignError,
    wire::setting_status::{Signer, SigningInput},
};
use p256::ecdsa::{Signature, signature::Signer as _};
use subc_control::AppConfirmRequest;

use super::*;

const ZONE_ID: &str = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
const DAY: &str = "/spend_limits/overall/day_usd";
const MADRID: &str = "Europe/Madrid";

/// The Spending Tracker's own declaration, recorded.
fn declared() -> Value {
    let recorded: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/settings-declaration-v4/schema.json"
    ))
    .unwrap();
    recorded
}

fn declaration() -> Schema {
    schema(limits::MODULE, declared())
}

/// The accepted settings, with what all computers share and what is this
/// computer's own.
fn held(shared: Value, own: Value) -> ShowPair {
    fn leaves(at: &str, value: &Value, found: &mut Vec<(String, Value)>) {
        match value.as_object() {
            Some(members) => members
                .iter()
                .for_each(|(name, value)| leaves(&format!("{at}/{name}"), value, found)),
            None => found.push((at.to_owned(), value.clone())),
        }
    }
    fn put(document: &mut Value, path: &str, value: &Value) {
        let mut at = document;
        for name in path.split('/').skip(1) {
            at = &mut at[name];
        }
        *at = value.clone();
    }
    let read = |layers: &[(&str, &Value)], through: Option<&str>| {
        let mut effective = json!({});
        let mut sources = json!({});
        for (layer, limits) in layers {
            let mut found = Vec::new();
            leaves(limits::ROOT, limits, &mut found);
            for (path, value) in found {
                put(&mut effective, &path, &value);
                sources[path] = json!(layer);
            }
        }
        let documents = layers.iter().map(|(layer, limits)| {
            let empty = limits.as_object().is_none_or(serde_json::Map::is_empty);
            let document = if empty {
                json!({})
            } else {
                json!({"spend_limits": limits})
            };
            json!({"layer": layer, "document": document})
        });
        let documents: Vec<_> = [json!({"layer":"default", "document":{}})]
            .into_iter()
            .chain(documents)
            .collect();
        let mut show = json!({
            "module_id": limits::MODULE, "base_generation": 3, "stamped": true,
            "effective": effective, "sources": sources, "layers": documents,
        });
        if let Some(through) = through {
            show["through"] = json!(through);
        }
        decode_show(&serde_json::to_vec(&show).unwrap()).unwrap()
    };
    ShowPair {
        shown: read(&[("fleet", &shared), ("user", &own)], None),
        above: read(&[("fleet", &shared)], Some("fleet")),
    }
}

/// A daily limit for all computers, over `pair`, as the page holds it.
fn limit(schema: &Schema, pair: &ShowPair, amount: &str) -> StagedEdit {
    Row::read(&Scope::Overall, Some(schema), Some(pair))
        .expect("the recorded declaration shares the overall limits")
        .stage(REVISION, Input::Typed(amount), Input::Unchanged)
        .unwrap()
        .expect("a changed limit")
}

fn zone(staged: &StagedEdit) -> Option<&Edit> {
    staged.review_draft().also
}

#[test]
fn the_first_shared_limit_sets_the_zone_and_a_later_one_leaves_it() {
    let schema = declaration();
    let none = held(json!({}), json!({}));
    let first = limit(&schema, &none, "20").starting_day_in(Some(MADRID));
    assert_eq!(first.day_start(), Some(MADRID));
    let set = zone(&first).expect("the zone goes with the first limit");
    assert_eq!(
        (set.layer.as_str(), set.path.as_str()),
        ("fleet", limits::TIME_ZONE)
    );
    assert_eq!(set.action, EditAction::Set(json!(MADRID)));

    // A zone that all computers share already stands.
    let shared = held(json!({"time_zone":"Europe/London"}), json!({}));
    let later = limit(&schema, &shared, "20").starting_day_in(Some(MADRID));
    assert_eq!((later.day_start(), zone(&later)), (None, None));
    // A Spending Tracker that doesn't say its zone, or says no zone's name.
    for unknown in [None, Some("your zone"), Some("")] {
        let alone = limit(&schema, &none, "20").starting_day_in(unknown);
        assert_eq!((alone.day_start(), zone(&alone)), (None, None));
    }
    // Taking a limit away needs no midnight.
    let limited = held(json!({"overall":{"day_usd":12}}), json!({}));
    let removed = limit(&schema, &limited, "").starting_day_in(Some(MADRID));
    assert_eq!(zone(&removed), None);
    // An older Spending Tracker's settings don't know the zone, or don't
    // share it.
    let mut older = declared();
    let group = &mut older["properties"]["spend_limits"]["properties"];
    group["time_zone"]
        .as_object_mut()
        .unwrap()
        .remove("x-ck-fleet");
    let unshared = older.clone();
    older["properties"]["spend_limits"]["properties"]
        .as_object_mut()
        .unwrap()
        .remove("time_zone");
    for older in [older, unshared] {
        let schema = self::schema(limits::MODULE, older);
        assert_eq!(Zones::read(Some(&schema), Some(&none)), None);
        let alone = limit(&schema, &none, "20").starting_day_in(Some(MADRID));
        assert_eq!(zone(&alone), None);
    }
}

#[test]
fn a_computers_own_zone_is_told_from_the_shared_one() {
    let schema = declaration();
    let read = |shared: Value, own: Value| {
        Zones::read(Some(&schema), Some(&held(shared, own))).expect("a readable zone")
    };
    let zones = |shared: Option<&str>, local: Option<&str>| Zones {
        shared: shared.map(str::to_owned),
        local: local.map(str::to_owned),
    };
    let set = |zone: &str| json!({"time_zone": zone});
    assert_eq!(read(json!({}), json!({})), zones(None, None));
    assert_eq!(read(set(MADRID), json!({})), zones(Some(MADRID), None));
    assert_eq!(
        read(json!({}), set("Asia/Tokyo")),
        zones(None, Some("Asia/Tokyo"))
    );
    assert_eq!(
        read(set(MADRID), set("Asia/Tokyo")),
        zones(Some(MADRID), Some("Asia/Tokyo"))
    );
}

#[test]
fn what_is_signed_says_where_the_day_starts() {
    let schema = declaration();
    let none = held(json!({}), json!({}));
    let staged = limit(&schema, &none, "20");
    assert_eq!(
        shared_limit_summary(&staged),
        "Set the shared daily limit for all paid usage to $20.00"
    );
    assert_eq!(
        shared_limit_summary(&staged.starting_day_in(Some(MADRID))),
        "Set the shared daily limit for all paid usage to $20.00, with the day starting at \
         midnight in Europe/Madrid"
    );
    let words = |apart: &[&str]| {
        let apart: Vec<_> = apart.iter().map(|name| (*name).to_owned()).collect();
        day_start::set_with_limit(MADRID, &apart)
    };
    assert_eq!(
        words(&[]),
        "The day starts at midnight in Europe/Madrid, on all your computers."
    );
    assert_eq!(
        words(&["Studio"]),
        "The day starts at midnight in Europe/Madrid, on all your computers except Studio, \
         which has its own time zone."
    );
    assert_eq!(
        words(&["Studio", "Office"]),
        "The day starts at midnight in Europe/Madrid, on all your computers except 2 that \
         have their own time zone."
    );
}

fn planned(edit: &Edit, id: &str) -> ConfigFleetPlan {
    let EditAction::Set(value) = &edit.action else {
        panic!("expected a value");
    };
    let mut plan = synthetic_plan(edit, 2, PREDECESSOR, &json!({"set": value}));
    plan.record["id"] = json!(id);
    plan.record_b64url = URL_SAFE_NO_PAD.encode(serde_jcs::to_vec(&plan.record).unwrap());
    plan
}

/// A review of a first limit of $20 with its zone, ready for a press.
fn both(rules: &Rules) -> (StagedEdit, Finished) {
    let schema = declaration();
    let staged = limit(&schema, &held(json!({}), json!({})), "20").starting_day_in(Some(MADRID));
    let draft = staged.review_draft();
    let (mut pending, pair) = Pending::begin(OWNER, staged.review_draft(), rules, Some(MACHINE))
        .unwrap_or_else(|review| panic!("expected a pending review, got {:?}", review.state()));
    let reply = staged.checked_reply(Some(pair_reply(&pair, draft.schema, draft.reference)));
    let base = status(pending.pair_finished(&pair, reply, rules, Some(MACHINE)));
    let first = plan(pending.status_finished(&base, None, Some(&[]), rules, Some(MACHINE)));
    assert_eq!(serde_json::to_value(&first.edit).unwrap()["path"], DAY);
    let next = pending.plan_finished(
        first.ticket,
        Ok(planned(draft.edit, PLAN_ID)),
        rules,
        Some(MACHINE),
    );
    let second = plan(next);
    assert_eq!(
        serde_json::to_value(&second.edit).unwrap(),
        json!({"module_id":"astrocyte", "layer":"fleet", "path":"/spend_limits/time_zone",
            "set":"Europe/Madrid"})
    );
    let zone = planned(draft.also.unwrap(), ZONE_ID);
    let post = status(pending.plan_finished(second.ticket, Ok(zone), rules, Some(MACHINE)));
    let review = finished(pending.status_finished(&post, None, Some(&[]), rules, Some(MACHINE)));
    ready(&review);
    (staged, review)
}

/// Signs every text it is asked for with the registered key.
#[derive(Default)]
struct Signs(RefCell<Vec<Vec<u8>>>);

impl Signer for Signs {
    fn sign(&self, input: SigningInput<'_>) -> Result<Vec<u8>, SignError> {
        self.0.borrow_mut().push(input.as_bytes().to_vec());
        let signer = SigningKey::from_bytes((&[1; 32]).into()).unwrap();
        let signature: Signature = signer.sign(input.as_bytes());
        let signature = signature.normalize_s().unwrap_or(signature);
        Ok(signature.to_der().as_bytes().to_vec())
    }
}

/// One press on `review`, signed; `lists` says that every computer reads a
/// signed list. How often the person was asked for a signature, and what goes
/// out.
fn confirmed(review: &mut Finished, rules: &Rules, lists: bool) -> (usize, PublishHandoff) {
    let mut gate = Gate::default();
    let start = Instant::now();
    gate.set_active(OWNER.into(), true, start);
    let press = PublishPress {
        owner: OWNER,
        review: review.id(),
        press: Press::Direct,
        now: start + DWELL,
    };
    let job = review
        .publish(press, &mut gate, rules, Some(MACHINE))
        .expect("one press signs both");
    let signer = Signs::default();
    let result = job.run_for(&signer, lists);
    let handoff = review
        .signing_finished(result, rules, Some(MACHINE))
        .expect("both signatures check out");
    (signer.0.into_inner().len(), handoff)
}

fn params(body: &[u8]) -> Value {
    serde_json::from_slice::<Value>(body).unwrap()["params"].clone()
}

fn payload(params: &Value) -> Value {
    let bytes = URL_SAFE_NO_PAD.decode(params["payload_b64url"].as_str().unwrap());
    serde_json::from_slice(&bytes.unwrap()).unwrap()
}

fn answer(outcome: &Value) -> Vec<u8> {
    serde_json::to_vec(&json!({"result": outcome})).unwrap()
}

#[test]
fn one_press_sends_the_limit_and_then_its_zone() {
    for lists in [false, true] {
        let (rules, _) = registered();
        let (_, mut review) = both(&rules);
        assert_eq!(review.companion(), None);
        let (signatures, mut handoff) = confirmed(&mut review, &rules, lists);
        assert_eq!(signatures, if lists { 1 } else { 2 });
        let call = handoff.take_companion().expect("the zone goes out, too");
        let (ticket, first) = handoff.into_parts();
        let first = params(&first.2);
        assert_eq!(payload(&first), json!({"set":20}));

        let saved = answer(&json!({"outcome":"published", "record_id":PLAN_ID}));
        let zone = call.after(Ok(&saved)).expect("the limit was saved");
        let zone = params(&zone.2);
        assert_eq!(payload(&zone), json!({"set":"Europe/Madrid"}));
        for sent in [&first, &zone] {
            let digests = sent.get("digests").and_then(Value::as_array);
            assert_eq!(digests.map(Vec::len), lists.then_some(2));
        }

        assert!(review.publish_finished(&ticket, Ok(&saved)).is_none());
        assert!(matches!(review.state(), ReviewState::Published { .. }));
        assert_eq!(review.companion(), Some(CompanionState::Out));
        let saved = answer(&json!({"outcome":"published", "record_id":ZONE_ID}));
        review.companion_finished(&call, Some(Ok(&saved)));
        assert_eq!(review.companion(), Some(CompanionState::Saved));
    }
}

#[test]
fn a_zone_set_in_between_stands_and_a_refused_limit_sends_none() {
    let sent = |rules: &Rules| -> (Finished, CompanionCall) {
        let (_, mut review) = both(rules);
        let (_, mut handoff) = confirmed(&mut review, rules, false);
        let call = handoff.take_companion().unwrap();
        (review, call)
    };
    let (rules, _) = registered();
    let (mut review, call) = sent(&rules);
    // The limit's answer decides whether the zone leaves at all.
    let lost = CallError::OutcomeUnknown("the link went".into());
    assert!(call.after(Err(&lost)).is_some());
    for refused in [
        json!({"outcome":"stale"}),
        json!({"outcome":"hub_unavailable"}),
        json!({"outcome":"refused", "code":"record_conflict"}),
    ] {
        assert!(call.after(Ok(&answer(&refused))).is_none());
    }
    review.companion_finished(&call, None);
    assert_eq!(review.companion(), Some(CompanionState::NotSaved));

    let (mut review, call) = sent(&rules);
    let stale = answer(&json!({"outcome":"stale"}));
    review.companion_finished(&call, Some(Ok(&stale)));
    assert_eq!(review.companion(), Some(CompanionState::SetElsewhere));

    let (mut review, call) = sent(&rules);
    review.companion_finished(&call, Some(Err(&lost)));
    assert_eq!(review.companion(), Some(CompanionState::NotSaved));
    // Another review's call says nothing about this one.
    let (_, other) = sent(&rules);
    let saved = answer(&json!({"outcome":"published", "record_id":ZONE_ID}));
    review.companion_finished(&other, Some(Ok(&saved)));
    assert_eq!(review.companion(), Some(CompanionState::NotSaved));
}

#[test]
fn a_zone_set_before_the_press_has_the_change_compared_again() {
    let (rules, _) = registered();
    let schema = declaration();
    let staged = limit(&schema, &held(json!({}), json!({})), "20").starting_day_in(Some(MADRID));
    let (mut pending, pair) = Pending::begin(OWNER, staged.review_draft(), &rules, Some(MACHINE))
        .unwrap_or_else(|review| panic!("expected a pending review, got {:?}", review.state()));
    let now = held(json!({"time_zone":"Europe/London"}), json!({}));
    let reply = staged.checked_reply(Some(pair_reply(&pair, &schema, &now)));
    let review = finished(pending.pair_finished(&pair, reply, &rules, Some(MACHINE)));
    rejected(&review, Cause::CheckFailed);
    assert!(review.initial_pair_changed());
    let row = Row::read(&Scope::Overall, Some(&schema), Some(&now)).unwrap();
    let again = staged
        .recompare(&row)
        .unwrap()
        .expect("the limit still changes");
    assert_eq!(again.span(), Span::Day);
    assert_eq!(again.starting_day_in(Some(MADRID)).day_start(), None);
}

#[test]
fn a_picked_zone_is_a_change_of_its_own_over_the_one_that_stood() {
    let schema = declaration();
    let london = held(json!({"time_zone":"Europe/London"}), json!({}));
    let pick = |zone: &str, pair: &ShowPair| ZoneEdit::stage(zone, REVISION, &schema, pair);
    let edit = pick(MADRID, &london).unwrap().expect("another zone");
    assert_eq!(edit.zone(), MADRID);
    assert_eq!(edit.held().shared.as_deref(), Some("Europe/London"));
    let request = AppConfirmRequest::new(edit.approval());
    assert_eq!(
        serde_json::to_value(request).unwrap()["summary"],
        "Start the day of the shared spending limits at midnight in Europe/Madrid"
    );
    // The one that stands changes nothing, and what is no zone is refused.
    assert!(pick("Europe/London", &london).unwrap().is_none());
    assert!(pick("my zone", &london).is_err());

    let (rules, _) = registered();
    let (mut pending, pair) = Pending::begin(OWNER, edit.review_draft(), &rules, Some(MACHINE))
        .unwrap_or_else(|review| panic!("expected a pending review, got {:?}", review.state()));
    let reply = edit.checked_reply(Some(pair_reply(&pair, &schema, &london)));
    let base = status(pending.pair_finished(&pair, reply, &rules, Some(MACHINE)));
    let request = plan(pending.status_finished(&base, None, Some(&[]), &rules, Some(MACHINE)));
    let zone = planned(edit.review_draft().edit, ZONE_ID);
    let post = status(pending.plan_finished(request.ticket, Ok(zone), &rules, Some(MACHINE)));
    let mut review =
        finished(pending.status_finished(&post, None, Some(&[]), &rules, Some(MACHINE)));
    let (signatures, mut handoff) = confirmed(&mut review, &rules, true);
    assert_eq!(signatures, 1);
    assert!(handoff.take_companion().is_none(), "the zone goes alone");
    let sent = params(&handoff.into_parts().1.2);
    assert_eq!(payload(&sent), json!({"set":"Europe/Madrid"}));
    assert!(sent.get("digests").is_none());

    // Over a zone set meanwhile it is still a change, or none any more.
    let tokyo = held(json!({"time_zone":"Asia/Tokyo"}), json!({}));
    let again = edit.recompare(&schema, &tokyo).unwrap().unwrap();
    assert_eq!(again.held().shared.as_deref(), Some("Asia/Tokyo"));
    let madrid = held(json!({"time_zone":"Europe/Madrid"}), json!({}));
    assert!(edit.recompare(&schema, &madrid).unwrap().is_none());
}
