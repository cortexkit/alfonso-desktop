//! What is signed for plugins that are switched on, over Service Connections'
//! recorded exchanges.

use super::*;
use crate::permission_sign::plugins::{Answer, Fonso, Sorted, read, sort};
use crate::permission_sign::samples::plugins::{
    ADA, NOTES, NOW as RECORDED_AT, answer_for, edited, record_in, recorded as exchange,
};
use crate::wire::plugin_access::{self, Refusal as Refused};

const MAPS: &str = "@example/plugin-maps";

fn ada() -> Fonso {
    Fonso {
        id: ADA.into(),
        name: Some("Ada".into()),
    }
}

fn asked(package: &str, reply: &Value) -> Answer {
    read(&ada(), package, Ok(&answer(reply.clone())))
}

fn sorted(replies: &[(&str, Value)]) -> Sorted {
    let answers = replies
        .iter()
        .map(|(package, reply)| ((*package).to_owned(), asked(package, reply)));
    sort(&ada(), EPOCH, answers.collect())
}

fn two() -> Arc<Prepared> {
    let notes = exchange("prepare")["reply"].clone();
    let maps = answer_for(ADA, MAPS, "Maps (@example)", &"0b".repeat(16));
    let sorted = sorted(&[(NOTES, notes), (MAPS, maps)]);
    assert!(sorted.here.is_empty() && sorted.refused.is_empty());
    Arc::new(sorted.prepared.unwrap())
}

fn now(registration: &Registration) -> Current<'_> {
    Current {
        inventory: None,
        registration,
        epoch: Some(EPOCH),
        vault_lifts: false,
        second_key: None,
        now_ms: RECORDED_AT,
    }
}

#[test]
fn one_plugin_is_asked_shown_signed_and_granted_as_recorded() {
    let prepare = exchange("prepare");
    let request = plugin_access::prepare(ADA, NOTES);
    let sent: Value = serde_json::from_slice(&request.body()).unwrap();
    assert_eq!(sent, prepare["request"]);

    let sorted = sorted(&[(NOTES, prepare["reply"].clone())]);
    let prepared = sorted.prepared.unwrap();
    assert_eq!(prepared.question(), "Confirm this permission?");
    let [record] = prepared.records.as_slice() else {
        panic!("one record")
    };
    let words: Vec<_> = record.lines.iter().map(|line| line.words.clone()).collect();
    assert_eq!(
        json!(words),
        prepare["reply"]["result"]["records"][0]["lines"]
    );
    let computers = record.computers.as_ref().unwrap();
    let labels: Vec<_> = computers.iter().map(|one| one.label.as_str()).collect();
    assert_eq!(labels, ["Studio", "Laptop"]);

    // The samples' key is known by its fingerprint alone, so its recorded
    // signature stands for the person's.
    let grant = exchange("grant");
    let container = &grant["request"]["params"]["container_b64url"];
    let read: Value = serde_json::from_slice(&decoded(container)).unwrap();
    let fingerprint = read["signer"]["fingerprint"].as_str().unwrap().to_owned();
    let unsigned = unsigned_over(&[&record.signed], None, fingerprint).unwrap();
    let signature = decoded(&read["signature"]);
    let publication = publish::Publication::new(&prepared, &unsigned, &signature).unwrap();
    assert_eq!(
        json!(publication.plugins()),
        json!([[NOTES, container]]),
        "the permission Service Connections took"
    );
    assert_eq!(
        publication.params(),
        json!({
            "containers_b64url": [container],
            "subject_names": prepare["reply"]["result"]["subject_names"],
        })
    );
}

#[test]
fn two_plugins_are_one_press_one_signature_and_a_permission_of_their_own() {
    let prepared = two();
    assert_eq!(prepared.question(), "Confirm 2 permissions?");
    let registration = registration();
    let review = Review::of(&prepared, &now(&registration)).unwrap();
    let operation = review.operation();
    for named in [ADA, NOTES, MAPS] {
        assert!(operation.target.contains(named), "{operation:?}");
    }
    let digests: Vec<_> = prepared
        .records
        .iter()
        .map(|one| one.signed.digest())
        .collect();
    let key = hex::encode(super::key().fingerprint());
    for named in digests.iter().copied().chain([key.as_str()]) {
        assert!(operation.choice.contains(named), "{operation:?}");
    }

    let (mut gate, at) = pressed(operation);
    let opening = Arc::new(());
    let current = now(&registration);
    let job = start(&current, &prepared, &review, &opening, &mut gate, at).unwrap();
    let pen = Pen::default();
    let result = job.run(&pen);
    assert_eq!(pen.signed.borrow().len(), 1, "one signature");
    let publication = signed(&current, Some((&prepared, &opening)), result).unwrap();
    let params = publication.params();
    assert_eq!(params["containers_b64url"].as_array().unwrap().len(), 2);
    assert_eq!(
        params["subject_names"],
        json!({NOTES: "Notes (@example)", MAPS: "Maps (@example)"}),
        "both replies' names"
    );
    for (at, (package, container)) in publication.plugins().into_iter().enumerate() {
        assert_eq!(package, [NOTES, MAPS][at]);
        let record = record_in(&json!(container));
        assert_eq!(record, prepared.records[at].signed.bytes());
    }
}

#[test]
fn without_a_permission_to_sign_the_plugin_goes_as_before() {
    let only = exchange("only-this-computer");
    assert_eq!(asked(NOTES, &only["reply"]), Answer::ThisComputerOnly);
    let unknown = ErrorBody::new("unknown_method", "not a plexus management operation");
    assert_eq!(
        read(&ada(), NOTES, Err(&CallError::Module(unknown))),
        Answer::ThisComputerOnly
    );
    let body = json!({"error": {"code": "unknown_method", "message": "no such method"}});
    assert_eq!(asked(NOTES, &body), Answer::ThisComputerOnly);

    // An earlier "no" keeps it on this computer for now, or for good.
    let until = exchange("stays-here-until");
    let request = plugin_access::prepare(ADA, NOTES);
    let sent: Value = serde_json::from_slice(&request.body()).unwrap();
    assert_eq!(sent, until["request"]);
    assert_eq!(asked(NOTES, &until["reply"]), Answer::ThisComputerOnly);
    let mut stays = until["reply"].clone();
    stays["result"].as_object_mut().unwrap().remove("from_ms");
    assert_eq!(asked(NOTES, &stays), Answer::ThisComputerOnly);

    for here in [&only, &until] {
        let sorted = sorted(&[
            (NOTES, exchange("prepare")["reply"].clone()),
            (MAPS, here["reply"].clone()),
        ]);
        assert_eq!(sorted.here, [MAPS]);
        assert!(sorted.refused.is_empty());
        assert_eq!(sorted.prepared.unwrap().records.len(), 1);
    }
}

#[test]
fn a_permission_for_anything_else_is_never_shown() {
    // The same edit without a change is still good.
    assert!(matches!(
        asked(NOTES, &edited(|_, _, _| {})),
        Answer::Permission(_)
    ));
    let nothing = |reply: &Value, why: &str| {
        assert_eq!(
            asked(NOTES, reply),
            Answer::Refused(Refused::NotPrepared),
            "{why}"
        );
    };
    let other = "agent_0000000000000002";
    let as_id = "0c".repeat(16);
    nothing(
        &answer_for(other, NOTES, "Notes (@example)", &as_id),
        "another Fonso's",
    );
    nothing(
        &answer_for(ADA, MAPS, "Maps (@example)", &as_id),
        "another plugin's",
    );
    nothing(
        &edited(|payload, card, _| {
            for rows in [&mut payload["rows"], &mut card["rows"]] {
                let more = rows[0].clone();
                rows.as_array_mut().unwrap().push(more);
            }
            payload["rows"][1]["holder"]["agent_id"] = other.into();
        }),
        "a row too many",
    );
    nothing(
        &edited(|payload, _, _| payload["expires_at_ms"] = json!(RECORDED_AT + 60_000)),
        "it ends by itself",
    );
    nothing(
        &edited(|payload, _, _| payload["replaces"] = json!(["09".repeat(16)])),
        "it replaces another permission",
    );
    nothing(
        &edited(|payload, _, _| payload["decision"] = json!("keep_existing")),
        "it keeps an earlier permission",
    );
    nothing(
        &edited(|payload, _, record| {
            payload["issuer"] = json!("claustrum");
            record["issuer"] = json!("claustrum");
        }),
        "another service's",
    );
    let one = json!(["0".repeat(31) + "a"]);
    nothing(
        &edited(|payload, _, record| {
            payload["computers"] = one.clone();
            record["computers"] = one.clone();
        }),
        "not the computers that are named",
    );
    let mut twice = exchange("prepare")["reply"].clone();
    let records = twice["result"]["records"].as_array_mut().unwrap();
    records.push(records[0].clone());
    nothing(&twice, "two records");
    let mut empty = exchange("only-this-computer")["reply"].clone();
    empty["result"]["reason"] = json!("another_reason");
    nothing(&empty, "a reason this app doesn't know");
}

/// The sentence calls the Fonso what this app calls it, whatever the answer
/// says, and by its id where the app has no name for it.
#[test]
fn the_fonsos_name_is_this_apps_own() {
    let reply = exchange("prepare")["reply"].clone();
    let says = |name: Option<&str>| {
        let fonso = Fonso {
            id: ADA.into(),
            name: name.map(str::to_owned),
        };
        let read = read(&fonso, NOTES, Ok(&answer(reply.clone())));
        let sorted = sort(&fonso, EPOCH, vec![(NOTES.into(), read)]);
        let prepared = sorted.prepared.unwrap();
        prepared.records[0].lines[0].words.clone()
    };
    assert!(says(Some("Juniper")).starts_with("Juniper may "));
    let unnamed = says(None);
    assert!(
        !unnamed.contains("Ada") && unnamed.contains("agent_"),
        "{unnamed}"
    );
}

#[test]
fn a_name_that_differs_between_two_answers_spoils_both() {
    let notes = exchange("prepare")["reply"].clone();
    let mut maps = answer_for(ADA, MAPS, "Maps (@example)", &"0b".repeat(16));
    maps["result"]["subject_names"][NOTES] = json!("Notebook");
    let files = "@example/plugin-files";
    let good = answer_for(ADA, files, "Files (@example)", &"0d".repeat(16));
    let sorted = sorted(&[(NOTES, notes), (MAPS, maps), (files, good)]);
    let refused = [NOTES, MAPS].map(|one| (one.to_owned(), Refused::NotPrepared));
    assert_eq!(sorted.refused, refused);
    let prepared = sorted.prepared.unwrap();
    assert_eq!(prepared.records.len(), 1);
    assert_eq!(prepared.records[0].of(), files);
    assert_eq!(
        prepared.subject_names,
        Some(json!({files: "Files (@example)"}))
    );
}

#[test]
fn one_press_covers_no_more_records_than_one_signature_may() {
    let signer = cortexkit_fleet_records::Signer::Device {
        fingerprint: "0a".repeat(32),
    };
    let signs = |count: usize| {
        let digests: Vec<_> = (0..count).map(|at| format!("{at:064x}")).collect();
        cortexkit_fleet_records::list_signing_input(&digests, &signer).is_ok()
    };
    let most = cortexkit_fleet_records::MAX_DIGESTS;
    assert!(signs(AT_ONCE) && signs(most) && !signs(most + 1));
}

#[test]
fn a_changed_connection_or_a_record_too_old_signs_nothing() {
    let prepared = two();
    let registration = registration();
    let current = now(&registration);
    assert!(Review::of(&prepared, &current).is_ok());
    let moved = Current {
        epoch: Some(EPOCH + 1),
        ..current
    };
    assert!(matches!(
        Review::of(&prepared, &moved),
        Err(Refusal::Changed)
    ));
    let late = Current {
        now_ms: RECORDED_AT + 604_800_000,
        ..current
    };
    assert!(matches!(
        Review::of(&prepared, &late),
        Err(Refusal::Expired)
    ));
}
