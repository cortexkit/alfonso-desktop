//! The permissions of a review's ticks, against Agents and Projects' recorded
//! exchanges: what is asked, taken, signed and sent.

use chrono::Utc;

use super::*;
use crate::permission_sign::answer::NotPicked;
use crate::permission_sign::permission::Known;
use crate::permission_sign::review::{self, Current as Now, Install, Picked, SignedGrant};
use crate::permission_sign::samples::reviews::{offer, picked as answer_for, recorded as exchange};
use crate::wire::card_picks::Selections;
use crate::wire::projects::Request;
use crate::wire::projects::review::{
    self as wire, Reply, Review, accepting_shared_lists, accepting_signed_picks, review_reply,
};

/// The clock the exchanges were recorded at.
const THEN: i64 = 100;

fn review() -> Review {
    let (_, reply) = exchange("review", "two-sections-with-grants");
    read_review(&reply)
}

fn read_review(reply: &Value) -> Review {
    let read = review_reply(crate::wire::Op::CatalogReviewGet, Ok(answer(reply.clone())));
    let Reply::Read(review) = read else {
        panic!("a readable review: {read:?}");
    };
    review
}

fn params(request: &Request) -> Value {
    let body: Value = serde_json::from_slice(&request.body()).unwrap();
    json!({"method": body["method"], "params": body["params"]})
}

fn selections(asked: &Value) -> Selections {
    serde_json::from_value(asked["params"]["selections"].clone()).unwrap()
}

/// The recorded answer `case` about ticks.
fn picked(case: &str) -> Picked {
    let (asked, reply) = exchange("picked-grants", case);
    review::picked(&review(), &selections(&asked), Ok(&answer(reply))).unwrap()
}

fn now(key: &Key) -> Now<'_, Utc> {
    Now {
        key: Some(key),
        known: Known {
            fonso: &|_| None,
            computer: &|_| None,
        },
        zone: &Utc,
        now_ms: THEN,
    }
}

fn key_here() -> Key {
    Key::Here(registration().signing_key().unwrap())
}

#[test]
fn a_review_is_asked_for_with_its_permissions_and_its_ticks_as_recorded() {
    let (asked, _) = exchange("review", "two-sections-with-grants");
    let id = review().review_id;
    assert_eq!(params(&accepting_signed_picks(wire::get(&id))), asked);
    let both = accepting_signed_picks(accepting_shared_lists(wire::get(&id)));
    assert_eq!(
        both.params()["accepts"],
        json!(["picks.packages", "picks.grant"])
    );
    let (asked, _) = exchange("picked-grants", "ticked-fonsos");
    let read = review();
    let request = wire::picked_grants(&read.review_id, &read.review_digest, &selections(&asked));
    assert_eq!(params(&request), asked);
}

#[test]
fn the_records_of_the_ticks_are_taken_only_as_the_review_offers_them() {
    assert_eq!(picked("ticked-fonsos").permissions().len(), 3);
    assert!(picked("no-ticks").permissions().is_empty());
    let (asked, reply) = exchange("picked-grants", "ticked-fonsos");
    let ticks = selections(&asked);
    let read = review();
    let ask = |ticks: &Selections, reply: &Value| {
        review::picked(&read, ticks, Ok(&answer(reply.clone()))).err()
    };
    assert_eq!(ask(&ticks, &reply), None);
    let failed = Some(NotPicked::Failed);
    let mut fewer = ticks.clone();
    fewer.insert("assistants".into(), Vec::new());
    assert_eq!(ask(&fewer, &reply), failed, "an answer for other ticks");
    // Even when it says that it is for these.
    let mut lies = reply.clone();
    lies["result"]["selections"] = json!(fewer);
    assert_eq!(ask(&fewer, &lies), failed);
    type Wrong = fn(&mut Value);
    let wrong: [(&str, Wrong); 6] = [
        ("another review", |r| r["review_id"] = json!("review-9")),
        ("another digest", |r| r["review_digest"] = json!("ab")),
        ("another order", |r| {
            r["grants"].as_array_mut().unwrap().swap(0, 1);
        }),
        ("one left out", |r| {
            r["grants"].as_array_mut().unwrap().pop();
        }),
        ("one twice", |r| {
            let one = r["grants"][0].clone();
            r["grants"].as_array_mut().unwrap().push(one);
        }),
        ("another list", |r| {
            r["grants"][0]["section"] = json!("assistants");
        }),
    ];
    for (what, change) in wrong {
        let mut reply = reply.clone();
        change(&mut reply["result"]);
        assert_eq!(ask(&ticks, &reply), failed, "{what}");
    }
    // A permission that lets the same Fonso do more, encoded without fault.
    let mut more = reply.clone();
    let entry = &mut json!({"grant": more["result"]["grants"][0].clone()});
    crate::grant_review::edit_fixture(entry, |payload, _, _| {
        payload["computers"] = json!(["1".repeat(32)]);
    });
    more["result"]["grants"][0] = entry["grant"].clone();
    assert_eq!(ask(&ticks, &more), failed);
}

#[test]
fn a_lists_offer_counts_only_for_its_own_options() {
    let (_, reply) = exchange("review", "two-sections-with-grants");
    let readable = |reply: &Value| {
        let picks = read_review(reply).picks.unwrap().sections;
        picks.iter().map(review::readable).collect::<Vec<_>>()
    };
    assert_eq!(readable(&reply), [true, true]);
    let list = "/result/picks/sections/0";
    let mut other = reply.clone();
    let holders = other
        .pointer_mut(&format!("{list}/grant/records/0/holders"))
        .unwrap();
    // The tick on one Fonso would let another one in.
    holders["agent_000000000000000a"]["holder"]["agent_id"] = json!("agent_000000000000000b");
    assert_eq!(readable(&other), [false, true]);
    let mut gone = reply.clone();
    let options = gone.pointer_mut(&format!("{list}/options")).unwrap();
    options.as_array_mut().unwrap().remove(0);
    assert_eq!(readable(&gone), [false, true]);
    let mut broken = reply;
    broken.pointer_mut(&format!("{list}/grant")).unwrap()["access"] = json!([]);
    assert_eq!(readable(&broken), [false, true]);
}

/// The recording has each device's signature but not its public key, so the
/// calls are compared with the recorded signatures in them.
#[test]
fn what_goes_with_the_apply_is_each_recorded_call_byte_for_byte() {
    for case in ["one-container", "several-containers-from-a-computer"] {
        let (asked, _) = exchange("apply", case);
        let ticks = selections(&asked);
        let read = review();
        // The calls were recorded over reviews of their own, each with the
        // same offer; what is prepared for these ticks is made here.
        let (_, served) = exchange("review", "two-sections-with-grants");
        let prepared = answer_for(&served["result"], &json!(ticks), &|id| id.to_owned());
        let picked = review::picked(&read, &ticks, Ok(&answer(prepared))).unwrap();
        let key = key_here();
        let install = Install::of(&picked, &now(&key)).unwrap().unwrap();
        let sent = asked["params"]["grant_containers"].as_array().unwrap();
        let first: Value = serde_json::from_slice(&decoded(&sent[0]["container_b64url"])).unwrap();
        let fingerprint = first["signer"]["fingerprint"].as_str().unwrap().to_owned();
        let records = &install.signs.prepared().records;
        let signed: Vec<_> = records.iter().map(|one| &one.signed).collect();
        let unsigned = unsigned_over(&signed, None, fingerprint).unwrap();
        let signature = decoded(&first["signature"]);
        let grants: Vec<SignedGrant> = records
            .iter()
            .zip(&install.sections)
            .map(|(record, section)| SignedGrant {
                section: section.clone(),
                grant_id: record.id.clone(),
                container_b64url: URL_SAFE_NO_PAD
                    .encode(record.signed.container(&unsigned, &signature).unwrap()),
            })
            .collect();
        let id = asked["params"]["review_id"].as_str().unwrap().to_owned();
        let apply = wire::apply(
            &id.try_into().unwrap(),
            &read.review_digest,
            asked["params"]["request_key"].as_str().unwrap(),
            Some(&ticks),
        );
        let sent = wire::with_grants(apply.clone(), &grants);
        assert_eq!(params(&sent)["params"], asked["params"], "{case}");
        // Without a permission the call has no such member.
        assert_eq!(wire::with_grants(apply.clone(), &[]), apply);
    }
}

#[test]
fn one_press_signs_every_ticks_permission_once_for_exactly_what_it_named() {
    let picked = picked("ticked-fonsos");
    let key = key_here();
    let install = || Install::of(&picked, &now(&key)).map(Option::unwrap);
    let apply = Operation {
        kind: "catalog.review_apply",
        target: "4:here".into(),
        choice: "8:review-1".into(),
    };
    let drawn = install().unwrap();
    let operation = drawn.operation(apply.clone());
    assert_eq!(operation.kind, "lasting_review.apply");
    assert_eq!(operation.target, apply.target);
    assert!(operation.choice.starts_with(&apply.choice));
    for digest in drawn.signs.digests() {
        assert!(operation.choice.contains(digest));
    }
    let (mut gate, at) = pressed(operation.clone());
    let (job, attempt) =
        review::start(install(), drawn.clone(), apply.clone(), &mut gate, at).unwrap();
    let pen = Pen::default();
    let signed = attempt.signed(install(), job.run(&pen)).unwrap();
    assert_eq!(pen.signed.borrow().len(), 1);
    let sections: Vec<_> = signed.iter().map(|one| one.section.as_str()).collect();
    assert_eq!(sections, ["alfonsos", "alfonsos", "assistants"]);

    // The press is used up, whatever comes of it.
    let again = review::start(install(), drawn.clone(), apply.clone(), &mut gate, at);
    assert!(matches!(again.err(), Some(Refusal::Gate(_))));
    let (mut gate, at) = pressed(operation.clone());
    let late = review::start(
        Err(Refusal::Expired),
        drawn.clone(),
        apply.clone(),
        &mut gate,
        at,
    );
    assert_eq!(late.err(), Some(Refusal::Expired));

    // Nothing goes when what was pressed for changed during the check.
    let (mut gate, at) = pressed(operation);
    let (job, attempt) = review::start(install(), drawn, apply, &mut gate, at).unwrap();
    let refused = attempt.signed(Err(Refusal::NoKey), job.run(&Pen::default()));
    assert_eq!(refused.err(), Some(Refusal::NoKey));
}

/// Several lists of Fonsos, one for each of `sizes`, every Fonso ticked. With
/// `heavy` each permission is for as many actions as a real one never has.
/// What is prepared for them, and why Install couldn't sign it.
fn ticked(sizes: &[usize], heavy: bool) -> Result<Option<Refusal>, NotPicked> {
    let (_, mut served) = exchange("review", "two-sections-with-grants");
    let sections = served["result"]["picks"]["sections"]
        .as_array_mut()
        .unwrap();
    let list = sections[0].clone();
    sections.clear();
    let mut ticks = Selections::new();
    let mut made = 0;
    for (at, size) in sizes.iter().enumerate() {
        let ids: Vec<String> = (0..*size)
            .map(|n| format!("agent_{:016x}", at * 100 + n))
            .collect();
        let named: Vec<&str> = ids.iter().map(String::as_str).collect();
        let mut own = offer(&named, "@example/plugin-many", THEN);
        for record in own["records"].as_array_mut().unwrap() {
            made += 1;
            record["grant_id"] = json!(format!("{made:032x}"));
        }
        if heavy {
            let actions: Vec<Value> = (0..32)
                .map(|n| {
                    json!({"id": format!("use-{n:02}"), "label": format!("a{n:02}"),
                        "effect": "change", "definition_digest": "ab".repeat(32)})
                })
                .collect();
            let access = (0..5).map(|n| {
                json!({"subject": {"kind": "package", "id": format!("@example/plugin-{n}")},
                    "actions": actions})
            });
            own["access"] = access.collect();
        }
        let mut list = list.clone();
        let key = format!("list-{at}");
        list["key"] = json!(key);
        list["options"] = ids
            .iter()
            .map(|id| json!({"id": id, "label": id}))
            .collect();
        list["max"] = json!(size);
        list["grant"] = own;
        sections.push(list);
        ticks.insert(key, ids);
    }
    let review = read_review(&served);
    let reply = answer_for(&served["result"], &json!(ticks), &|id| id.to_owned());
    let picked = review::picked(&review, &ticks, Ok(&answer(reply)))?;
    Ok(Install::of(&picked, &now(&key_here())).err())
}

#[test]
fn more_than_one_press_can_sign_or_send_is_said_before_the_press() {
    assert_eq!(ticked(&[32], false), Ok(None));
    // As many as one signature covers, from one list or from several.
    assert_eq!(ticked(&[45], false), Ok(None));
    assert_eq!(ticked(&[64], false), Ok(None));
    assert_eq!(ticked(&[32, 32], false), Ok(None));
    assert_eq!(ticked(&[32, 32, 1], false), Err(NotPicked::TooMany));
    // Few enough to sign, but too much for one call.
    assert_eq!(ticked(&[2], true), Ok(None));
    assert_eq!(ticked(&[32], true), Ok(Some(Refusal::TooMany)));
    // A service that takes no signature over several records.
    let (asked, reply) = exchange("picked-grants", "no-signature-list");
    let picked = review::picked(&review(), &selections(&asked), Ok(&answer(reply))).unwrap();
    let refused = Install::of(&picked, &now(&key_here())).err();
    assert_eq!(refused, Some(Refusal::NoList));
}

#[test]
fn older_reviews_keep_their_picks_without_permissions_to_sign() {
    let (_, mut reply) = exchange("review", "two-sections-with-grants");
    let with_grants = read_review(&reply).picks.unwrap();
    assert!(with_grants.sections.iter().all(|list| list.grant.is_some()));
    for list in reply["result"]["picks"]["sections"].as_array_mut().unwrap() {
        list.as_object_mut().unwrap().remove("grant");
    }
    let ordinary = read_review(&reply).picks.unwrap();
    assert_eq!(ordinary.sections.len(), with_grants.sections.len());
    for (older, current) in ordinary.sections.iter().zip(&with_grants.sections) {
        assert_eq!(older.key, current.key);
        assert_eq!(older.options, current.options);
        assert!(older.grant.is_none());
    }
}

#[test]
fn a_new_install_check_description_does_not_change_its_grant_offer() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let read = |folder: &str, file: &str| {
        let body = std::fs::read(fixtures.join(folder).join(file)).unwrap();
        let exchange: Value = serde_json::from_slice(&body).unwrap();
        crate::wire::result_or_bare(&serde_json::to_vec(&exchange["reply"]).unwrap()).unwrap()
    };
    for (file, packages) in [("check-one-plugin.json", 1), ("check-two-plugins.json", 2)] {
        let earlier = read("shared-permissions-writing-v1.2", file);
        let current = read("plexus-0.1.23-pretag/shared-permissions-writing-v1", file);
        assert_ne!(earlier["card_section"], current["card_section"]);
        assert_eq!(earlier["picks_digest"], current["picks_digest"]);
        assert_eq!(earlier["card_picks"], current["card_picks"]);
        let offer = &current["card_picks"]["sections"][0]["grant"];
        assert_eq!(offer["access"].as_array().unwrap().len(), packages);
        assert!(
            cingulate_grant::PickedGrant::decode(offer).is_ok(),
            "{file}"
        );
    }
}
