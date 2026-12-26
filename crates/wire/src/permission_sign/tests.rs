use std::sync::Arc;
use std::time::Instant;

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use p256::ecdsa::{Signature, SigningKey as P256, signature::Signer as _};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use subc_client_rs::CallError;
use subc_protocol::ErrorBody;

use super::prepare::{self, LeftOut, Who};
use super::publish::Outcome;
use super::samples::{NOW, cases, decoded, lift_alone, list_for, list_of, recorded, targets};
use super::*;
use crate::approval_registration::{
    ApprovalKey, Keys, LocalAction, LocalTarget, Rules as Registration, Slot,
};
use crate::gate::Press;
use crate::signable::unsigned_over;
use crate::wire::paired_approval::{local::decode_local_status, registration::ApprovalPublicKey};
use crate::wire::permissions::tests::inventory_of_reply;

mod answer;
mod list;
mod plugin_press;
mod plugins;
mod press;
mod review;
mod rules;

const EPOCH: u64 = 7;
/// Every recorded confirmation, by its place in the file.
const CONFIRMED: [&str; 5] = [
    "/one_permission",
    "/one_permission/confirmed_on_a_second_device",
    "/several_rows_of_one_record",
    "/two_records",
    "/a_permission_that_replaced_another",
];

fn read(prepare: &Value, action: Action) -> Result<Prepared, prepare::Refusal> {
    read_reply(prepare, action, &prepare["reply"])
}

fn read_reply(
    prepare: &Value,
    action: Action,
    reply: &Value,
) -> Result<Prepared, prepare::Refusal> {
    let inventory = inventory_of_reply(&list_for(prepare));
    let targets = targets(prepare, action, &inventory);
    let body = serde_json::to_vec(reply).unwrap();
    prepare::read(action, targets, EPOCH, Ok(&body))
}

fn confirm(case: &str) -> (Value, Arc<Prepared>) {
    let case = recorded("confirm", case);
    let prepared = read(&case["prepare"], Action::Confirm).unwrap();
    (case, Arc::new(prepared))
}

fn secret() -> P256 {
    P256::from_slice(&[42; 32]).unwrap()
}

fn key() -> ApprovalKey {
    let point = secret().verifying_key().to_encoded_point(false);
    let point = point.as_bytes().try_into().unwrap();
    ApprovalKey::from_public(ApprovalPublicKey::P256(point)).unwrap()
}

/// This desktop with `key()` registered on this computer.
fn registration() -> Registration {
    let mut rules = Registration::new(Keys {
        approval: Slot::Found(key()),
        deposit: Slot::Missing,
    });
    rules.observe_local_target(Some(LocalTarget {
        computer: "1".repeat(32),
        epoch: EPOCH,
    }));
    rules.observe_local_check(true);
    status(&mut rules, &registered());
    rules
}

fn registered() -> Value {
    json!({"registered": true, "registered_at_ms": 100,
        "fingerprint": hex::encode(key().fingerprint())})
}

fn status(rules: &mut Registration, status: &Value) {
    let Some(LocalAction::Status(ticket, _)) = rules.read_local_status() else {
        panic!("a status read");
    };
    let status = decode_local_status(&serde_json::to_vec(status).unwrap());
    rules.local_status_finished(&ticket, status.map_err(Into::into));
}

fn current<'a>(inventory: &'a Inventory, registration: &'a Registration) -> Current<'a> {
    Current {
        inventory: Some(inventory),
        registration,
        epoch: Some(EPOCH),
        vault_lifts: false,
        second_key: None,
        now_ms: NOW,
    }
}

/// A gate that has settled and holds a press for exactly `operation`.
fn pressed(operation: Operation) -> (Gate, Instant) {
    let now = Instant::now();
    let mut gate = Gate::settled(now);
    gate.authorize(operation, Press::Direct, now).unwrap();
    (gate, now)
}

/// Signs what it is given and keeps count.
#[derive(Default)]
struct Pen {
    signed: std::cell::RefCell<Vec<Vec<u8>>>,
    refuses: Option<SignError>,
}

impl Signer for Pen {
    fn sign(&self, input: SigningInput<'_>) -> Result<Vec<u8>, SignError> {
        self.signed.borrow_mut().push(input.text().to_vec());
        assert_eq!(input.public(), key().public());
        match self.refuses {
            Some(why) => Err(why),
            None => {
                let signature: Signature = secret().sign(input.text());
                let low = signature.normalize_s().unwrap_or(signature);
                Ok(low.to_der().as_bytes().to_vec())
            }
        }
    }
}

fn answer(body: Value) -> Vec<u8> {
    serde_json::to_vec(&body).unwrap()
}

#[test]
fn what_is_asked_signed_and_sent_is_each_recorded_confirmation_byte_for_byte() {
    for name in CONFIRMED {
        let case = recorded("confirm", name);
        let asked = &case["prepare"];
        let inventory = inventory_of_reply(&list_for(asked));
        let targets = targets(asked, Action::Confirm, &inventory);
        assert_eq!(
            prepare::params(Action::Confirm, &targets),
            asked["params"],
            "{name}"
        );
        let prepared = read(asked, Action::Confirm).unwrap();

        for record in &prepared.records {
            let computers = record.computers.as_ref().unwrap();
            let labels: Vec<&str> = computers.iter().map(|one| one.label.as_str()).collect();
            assert_eq!(labels, ["Studio", "Laptop"]);
        }

        // The samples' key is known by its fingerprint alone, so the text and
        // the containers are compared, with the recorded signature in them.
        let signed = &case["publish"]["signed"][0];
        let text: Value = serde_json::from_slice(&decoded(&signed["text_b64url"])).unwrap();
        let fingerprint = text["signer"]["fingerprint"].as_str().unwrap().to_owned();
        let records: Vec<_> = prepared.records.iter().map(|one| &one.signed).collect();
        let unsigned = unsigned_over(&records, None, fingerprint).unwrap();
        assert_eq!(unsigned.text, decoded(&signed["text_b64url"]), "{name}");
        let sent = &case["publish"]["params"]["containers_b64url"];
        let first: Value = serde_json::from_slice(&decoded(&sent[0])).unwrap();
        let publication =
            publish::Publication::new(&prepared, &unsigned, &decoded(&first["signature"])).unwrap();
        // The recorded call is an older app's, which passes no names on.
        let params = publication.params();
        assert_eq!(
            params["containers_b64url"], case["publish"]["params"]["containers_b64url"],
            "{name}"
        );
        assert_eq!(params["subject_names"], asked["reply"]["subject_names"]);
        assert_eq!(publication.op().name(), case["publish"]["method"]);
        let reply = answer(case["publish"]["reply"].clone());
        assert_eq!(publication.outcome(Ok(&reply)), Outcome::Taken, "{name}");
        let wrapped = answer(json!({"result": case["publish"]["reply"]}));
        assert_eq!(publication.outcome(Ok(&wrapped)), Outcome::Taken, "{name}");
    }
}

#[test]
fn a_record_with_a_second_row_shows_both_and_says_how_many_were_pressed() {
    let mut asked = recorded("confirm", "/several_rows_of_one_record/prepare");
    let inventory = inventory_of_reply(&list_for(&asked));
    asked["params"]["targets"]
        .as_array_mut()
        .unwrap()
        .truncate(1);
    let targets = targets(&asked, Action::Confirm, &inventory);
    let body = answer(json!({"result": asked["reply"]}));
    let prepared = prepare::read(Action::Confirm, targets.clone(), EPOCH, Ok(&body)).unwrap();
    assert_eq!((prepared.count(), prepared.records.len()), (2, 1));
    assert_eq!(prepared.records[0].pressed(&targets), 1);
    assert_eq!(prepared.question(), "Confirm 2 permissions?");
    let who: Vec<_> = prepared.records[0]
        .lines
        .iter()
        .map(|one| &one.who)
        .collect();
    assert_eq!(
        who,
        [
            &Who::Fonso("agent-cedar".into()),
            &Who::Fonso("agent-marble".into())
        ]
    );
}

#[test]
fn every_recorded_refusal_of_preparing_says_which_rows_stand_in_the_way() {
    let mut seen = Vec::new();
    for name in cases("refusals") {
        let case = recorded("refusals", &format!("/{name}"));
        if case["method"] != "permissions.prepare" {
            continue;
        }
        let asked: Vec<Target> = case["params"]["targets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|one| Target {
                module: one["module"].as_str().unwrap().into(),
                id: one["id"].as_str().unwrap().into(),
                record_digest: one["record_digest"].as_str().unwrap().into(),
                record_id: String::new(),
                row_key: String::new(),
                computers: None,
            })
            .collect();
        let refusal = match case.get("error") {
            Some(error) => {
                let error = ErrorBody::new(
                    error["code"].as_str().unwrap(),
                    error["message"].as_str().unwrap(),
                );
                prepare::read(
                    Action::Confirm,
                    asked,
                    EPOCH,
                    Err(&CallError::Module(error)),
                )
            }
            None => prepare::read(
                Action::Confirm,
                asked,
                EPOCH,
                Ok(&answer(case["reply"].clone())),
            ),
        };
        seen.push((name, refusal.unwrap_err()));
    }
    use prepare::Refusal::{Failed, Rows};
    let expected = |name: &str| match name {
        "prepare_module_does_not_answer" => Rows(LeftOut::Unreachable, vec![1]),
        "prepare_not_a_provider" => Rows(LeftOut::NotProvided, vec![1]),
        "prepare_not_waiting" => Rows(LeftOut::Changed, vec![1]),
        "prepare_outdated_digest" => Rows(LeftOut::Changed, vec![0, 1]),
        "prepare_row_not_in_its_record" => Rows(LeftOut::Changed, vec![0]),
        "prepare_a_lift_before_the_denial_is_signed" => Rows(LeftOut::NotReady, vec![0]),
        "prepare_a_lift_of_a_denial_dated_ahead" => Rows(LeftOut::DatedAhead(7_210_000), vec![0]),
        _ => Failed,
    };
    assert_eq!(seen.len(), 14);
    for (name, refusal) in &seen {
        assert_eq!(*refusal, expected(name), "{name}");
    }
    let large = ErrorBody::new("elicitation_request_too_large", "too large");
    let large = prepare::read(
        Action::Confirm,
        vec![],
        EPOCH,
        Err(&CallError::Module(large)),
    );
    assert_eq!(large.unwrap_err(), prepare::Refusal::TooLarge);
    // A refusal that names a row nobody asked about, or none, says nothing.
    let (case, _) = confirm("/one_permission");
    for named in [json!([]), json!([{"module": "plexus", "id": "another"}])] {
        let reply = json!({"outcome": "refused", "code": "row_changed", "targets": named});
        let refusal = read_reply(&case["prepare"], Action::Confirm, &reply);
        assert_eq!(refusal.unwrap_err(), Failed);
    }
}

/// Changes the payload and the record of the first prepared record alike, so
/// that only what they say is wrong, never how they are written. The answer is
/// an Approvals' before 0.81.0, which doesn't bring the listed record along.
fn edited(case: &Value, edit: impl FnOnce(&mut Value, &mut Value, &mut Value)) -> Value {
    let mut reply = case["prepare"]["reply"].clone();
    let mut outer = json!({"grant": reply["records"][0]});
    crate::grant_review::edit_fixture(&mut outer, edit);
    reply["records"][0] = outer["grant"].clone();
    let entry = reply["records"][0].as_object_mut().unwrap();
    assert!(entry.remove("confirms").is_some());
    reply
}

/// A confirmation that says more, or something else, than the permission it
/// confirms. The words of the new one alone don't show what was added, so
/// each edit still passes where the answer doesn't bring the old one along.
#[test]
fn a_confirmation_that_differs_from_what_it_confirms_is_never_shown() {
    type Edit = fn(&mut Value, &mut Value, &mut Value);
    let changed: [(&str, Edit); 6] = [
        ("one action more", |payload, _, _| {
            let actions = payload["rows"][0]["actions"].as_array_mut().unwrap();
            let mut more = actions.last().unwrap().clone();
            more["id"] = "zz.delete".into();
            more["label"] = "Delete email".into();
            actions.push(more);
        }),
        ("one row more", |payload, card, _| {
            for rows in [&mut payload["rows"], &mut card["rows"]] {
                let more = rows[0].clone();
                rows.as_array_mut().unwrap().push(more);
            }
            payload["rows"][1]["holder"]["agent_id"] = "agent-zoe".into();
        }),
        ("one computer more", |payload, _, record| {
            let more = json!("3".to_owned() + &"0".repeat(31));
            for one in [payload, record] {
                one["computers"].as_array_mut().unwrap().push(more.clone());
            }
        }),
        ("another end", |payload, _, _| {
            payload["expires_at_ms"] = json!(NOW + 60_000);
        }),
        ("another decision", |payload, _, _| {
            payload["decision"] = "keep_existing".into();
        }),
        ("one more it ends", |payload, _, _| {
            let ends = payload["replaces"].as_array_mut().unwrap();
            ends.push(json!("f0".repeat(16)));
        }),
    ];
    for name in ["/one_permission", "/a_permission_that_replaced_another"] {
        let (case, _) = confirm(name);
        let asked = &case["prepare"];
        let read = |reply: &Value| read_reply(asked, Action::Confirm, reply);
        let old = &asked["reply"]["records"][0]["confirms"];
        let beside = |mut reply: Value, old: &Value| {
            reply["records"][0]["confirms"] = old.clone();
            reply
        };
        let same = edited(&case, |_, _, _| {});
        assert!(read(&beside(same.clone(), old)).is_ok(), "{name}");
        for (what, edit) in changed {
            let reply = edited(&case, edit);
            // The list's own computers were compared before, too.
            let before = read(&reply).is_ok();
            assert_eq!(before, what != "one computer more", "{name}: {what}");
            let refused = read(&beside(reply, old)).unwrap_err();
            assert_eq!(refused, prepare::Refusal::Failed, "{name}: {what}");
        }

        // The old one is another than was pressed, or can't be read.
        let two = recorded("confirm", "/two_records/prepare");
        let other = &two["reply"]["records"][1]["confirms"];
        let mut mixed = old.clone();
        mixed["payload_b64url"] = other["payload_b64url"].clone();
        for (what, old) in [
            ("another record", other.clone()),
            ("another record's payload", mixed),
            ("no record", json!({})),
            ("null", Value::Null),
        ] {
            let refused = read(&beside(same.clone(), &old)).unwrap_err();
            assert_eq!(refused, prepare::Refusal::Failed, "{name}: {what}");
        }
    }
    // The new record also has to replace every record that the old one did.
    let (case, _) = confirm("/a_permission_that_replaced_another");
    let old = case["prepare"]["reply"]["records"][0]["confirms"].clone();
    let mut fewer = edited(&case, |payload, _, _| {
        let own = json!([old["grant_id"]]);
        payload["replaces"] = own;
    });
    fewer["records"][0]["confirms"] = old.clone();
    let refused = read_reply(&case["prepare"], Action::Confirm, &fewer).unwrap_err();
    assert_eq!(refused, prepare::Refusal::Failed);
}

#[test]
fn an_answer_that_is_not_for_the_pressed_row_is_never_shown() {
    let (case, _) = confirm("/one_permission");
    let asked = &case["prepare"];
    let refused = |reply: &Value, why: &str| {
        let read = read_reply(asked, Action::Confirm, reply);
        assert_eq!(read.unwrap_err(), prepare::Refusal::Failed, "{why}");
    };
    // The same edit without a change is still a good answer.
    let same = edited(&case, |_, _, _| {});
    assert!(read_reply(asked, Action::Confirm, &same).is_ok());
    let others = json!(["09".repeat(16)]);
    refused(
        &edited(&case, |payload, card, _| {
            payload["replaces"] = others.clone();
            card["replaces"] = others.clone();
        }),
        "it replaces another permission",
    );
    let one = json!(["1".to_owned() + &"0".repeat(31)]);
    refused(
        &edited(&case, |payload, card, record| {
            payload["computers"] = one.clone();
            record["computers"] = one.clone();
            card["computers"].as_array_mut().unwrap().truncate(1);
        }),
        "it is for other computers than the row",
    );
    let id = json!("0a".repeat(16));
    refused(
        &edited(&case, |payload, card, record| {
            payload["grant_id"] = id.clone();
            record["id"] = id.clone();
            card["expert"]["grant_id"] = id.clone();
        }),
        "its id isn't made from the row's record",
    );
    refused(
        &edited(&case, |payload, card, record| {
            for one in [payload, record] {
                one["issuer"] = "cerebellum".into();
            }
            card["expert"]["issuer"] = "cerebellum".into();
        }),
        "another module issued it",
    );
    // The card beside a record says nothing here: the words are the record's.
    let mut renamed = asked["reply"].clone();
    renamed["records"][0]["card"]["rows"][0]["resource"]["label"] = "zoe@example.com".into();
    let words = |reply: &Value| {
        let read = read_reply(asked, Action::Confirm, reply).unwrap();
        let lines = read.records.iter().flat_map(|one| one.lines.clone());
        lines.map(|line| line.words).collect::<Vec<_>>()
    };
    assert_eq!(words(&renamed), words(&same));
    let mut twice = asked["reply"].clone();
    let record = twice["records"][0].clone();
    twice["records"].as_array_mut().unwrap().push(record);
    refused(&twice, "one record more than was asked for");
    let two = recorded("confirm", "/two_records/prepare");
    let mut other = asked["reply"].clone();
    other["records"][0] = two["reply"]["records"][1].clone();
    refused(&other, "the record of another row");
    refused(&json!({"records": []}), "none at all");
}

/// Presses on `prepared` over `inventory`, and gives the job and the opening
/// it belongs to.
fn press(
    prepared: &Arc<Prepared>,
    inventory: &Inventory,
    registration: &Registration,
) -> (SigningJob, Arc<()>) {
    let current = current(inventory, registration);
    let drawn = Review::of(prepared, &current).unwrap_or_else(|why| panic!("{why:?}"));
    let (mut gate, at) = pressed(drawn.operation());
    let opening = Arc::new(());
    let job = start(&current, prepared, &drawn, &opening, &mut gate, at);
    let job = job.unwrap_or_else(|why| panic!("{why:?}"));
    assert!(
        gate.consume(&drawn.operation(), at).is_err(),
        "the press is used"
    );
    (job, opening)
}

#[test]
fn one_press_is_one_question_one_signature_and_one_call_for_every_record() {
    let registration = registration();
    for (name, records) in [("/one_permission", 1), ("/two_records", 2)] {
        let (case, prepared) = confirm(name);
        let inventory = inventory_of_reply(&list_for(&case["prepare"]));
        let (job, opening) = press(&prepared, &inventory, &registration);
        assert_eq!(job.confirmation().summary(), prepared.question());
        assert_eq!(job.confirmation().computers(), ["Studio", "Laptop"]);
        let pen = Pen::default();
        let result = job.run(&pen);
        assert_eq!(pen.signed.borrow().len(), 1, "one signature");
        let current = current(&inventory, &registration);
        let publication = signed(&current, Some((&prepared, &opening)), result);
        let publication = publication.unwrap_or_else(|why| panic!("{why:?}"));
        let sent = publication.params()["containers_b64url"].clone();
        assert_eq!(sent.as_array().unwrap().len(), records);
        for (sent, record) in sent.as_array().unwrap().iter().zip(&prepared.records) {
            let container: Value = serde_json::from_slice(&decoded(sent)).unwrap();
            let bytes = serde_json::to_vec(&container["record"]).unwrap();
            assert_eq!(bytes, record.signed.bytes(), "the drawn record, unchanged");
        }
    }
}

#[test]
fn the_operation_names_the_rows_every_digest_and_the_key() {
    let registration = registration();
    let (case, prepared) = confirm("/two_records");
    let inventory = inventory_of_reply(&list_for(&case["prepare"]));
    let review = Review::of(&prepared, &current(&inventory, &registration)).ok();
    let operation = review.unwrap().operation();
    assert_eq!(operation.kind, "permissions.confirm");
    assert_eq!(
        operation.target,
        "6:plexus18:mail-1-agent-cedar6:plexus19:mail-3-agent-marble"
    );
    for record in case["publish"]["reply"]["records"].as_array().unwrap() {
        let digest = record["record_digest"].as_str().unwrap();
        assert!(operation.choice.contains(digest));
    }
    assert!(
        operation
            .choice
            .ends_with(&hex::encode(key().fingerprint()))
    );
}

/// The record that the dialog drew and the one it would sign must be the
/// same bytes: a second answer whose record was issued a moment later says
/// the same in every word, and still isn't what the person pressed on.
#[test]
fn a_record_whose_bytes_differ_from_the_drawn_ones_is_never_signed() {
    let registration = registration();
    let (case, drawn) = confirm("/one_permission");
    let (_, later) = confirm("/one_permission/confirmed_on_a_second_device");
    let inventory = inventory_of_reply(&list_for(&case["prepare"]));
    let current = current(&inventory, &registration);
    assert_eq!(drawn.records[0].lines, later.records[0].lines);
    assert_ne!(
        drawn.records[0].signed.bytes(),
        later.records[0].signed.bytes()
    );
    let review = Review::of(&drawn, &current).ok().unwrap();
    let (mut gate, at) = pressed(review.operation());
    let refused = start(&current, &later, &review, &Arc::new(()), &mut gate, at);
    assert_eq!(refused.err(), Some(Refusal::Changed));
    assert!(
        gate.consume(&review.operation(), at).is_err(),
        "the press is used"
    );

    // Nor is a signature used once the dialog holds another record.
    let (job, opening) = press(&drawn, &inventory, &registration);
    let result = job.run(&Pen::default());
    let refused = signed(&current, Some((&later, &opening)), result);
    assert_eq!(refused.err(), Some(Refusal::Changed));
}

#[test]
fn a_press_that_changed_under_the_check_signs_or_sends_nothing() {
    let (case, prepared) = confirm("/one_permission");
    let inventory = inventory_of_reply(&list_for(&case["prepare"]));

    // The dialog closed while the person was asked for: nobody is asked.
    let registration_ = registration();
    let (job, opening) = press(&prepared, &inventory, &registration_);
    drop(opening);
    let pen = Pen::default();
    let result = job.run(&pen);
    assert!(pen.signed.borrow().is_empty());
    let now = current(&inventory, &registration_);
    assert_eq!(signed(&now, None, result).err(), Some(Refusal::Changed));

    // Another opening of the same dialog never takes over a signature.
    let (job, opening) = press(&prepared, &inventory, &registration_);
    let result = job.run(&Pen::default());
    let another = Arc::new(());
    let refused = signed(&now, Some((&prepared, &another)), result);
    assert_eq!(refused.err(), Some(Refusal::Changed));
    drop(opening);

    // The list says something else about the row, or a new connection is
    // there, or the key was registered again.
    let gone = inventory_of_reply(&list_of(&[]));
    let mut counts = list_for(&case["prepare"]);
    let row = counts.pointer_mut("/modules/0/grants/0").unwrap();
    row.as_object_mut().unwrap().remove("waiting");
    let counts = inventory_of_reply(&counts);
    let mut again = registration();
    status(&mut again, &json!({"registered": false}));
    let with = |inventory, registration, epoch| Current {
        inventory: Some(inventory),
        registration,
        epoch,
        vault_lifts: false,
        second_key: None,
        now_ms: NOW,
    };
    for (now, why) in [
        (with(&gone, &registration_, Some(EPOCH)), Refusal::Changed),
        (with(&counts, &registration_, Some(EPOCH)), Refusal::Changed),
        (
            with(&inventory, &registration_, Some(EPOCH + 1)),
            Refusal::Changed,
        ),
        (with(&inventory, &registration_, None), Refusal::Changed),
        (with(&inventory, &again, Some(EPOCH)), Refusal::NoKey),
        (
            Current {
                now_ms: 604_810_000,
                ..with(&inventory, &registration_, Some(EPOCH))
            },
            Refusal::Expired,
        ),
    ] {
        assert_eq!(Review::of(&prepared, &now).err(), Some(why));
        let (job, opening) = press(&prepared, &inventory, &registration_);
        let result = job.run(&Pen::default());
        assert_eq!(
            signed(&now, Some((&prepared, &opening)), result).err(),
            Some(why)
        );
    }
}

#[test]
fn a_check_that_was_declined_or_a_signature_by_another_key_sends_nothing() {
    let registration = registration();
    let (case, prepared) = confirm("/one_permission");
    let inventory = inventory_of_reply(&list_for(&case["prepare"]));
    let current = current(&inventory, &registration);
    for why in [
        SignError::Cancelled,
        SignError::Unavailable,
        SignError::Failed,
    ] {
        let (job, opening) = press(&prepared, &inventory, &registration);
        let result = job.run(&Pen {
            refuses: Some(why),
            ..Pen::default()
        });
        let refused = signed(&current, Some((&prepared, &opening)), result);
        assert_eq!(refused.err(), Some(Refusal::Unsigned(why)));
    }
    struct Forged;
    impl Signer for Forged {
        fn sign(&self, input: SigningInput<'_>) -> Result<Vec<u8>, SignError> {
            let signature: Signature = P256::from_slice(&[43; 32]).unwrap().sign(input.text());
            let low = signature.normalize_s().unwrap_or(signature);
            Ok(low.to_der().as_bytes().to_vec())
        }
    }
    let (job, opening) = press(&prepared, &inventory, &registration);
    let refused = signed(&current, Some((&prepared, &opening)), job.run(&Forged));
    assert_eq!(refused.err(), Some(Refusal::SignatureDoesNotVerify));
}

/// The names go back only to an Approvals that says it takes them: an older
/// one refuses a call with a member it doesn't know.
#[test]
fn the_services_names_go_back_only_where_the_answer_asks_for_them() {
    let registration = registration();
    let case = recorded("confirm", "/two_records");
    let sent = |edit: &dyn Fn(&mut Value)| {
        let mut asked = case["prepare"].clone();
        edit(&mut asked["reply"]);
        let prepared = Arc::new(read(&asked, Action::Confirm).unwrap());
        let inventory = inventory_of_reply(&list_for(&asked));
        let (job, opening) = press(&prepared, &inventory, &registration);
        let current = current(&inventory, &registration);
        let sent = signed(
            &current,
            Some((&prepared, &opening)),
            job.run(&Pen::default()),
        );
        sent.ok().unwrap().params()
    };
    let members = |params: &Value| params.as_object().unwrap().len();
    let taken = sent(&|reply| {
        reply["publish_accepts"] = json!(["something_newer", "subject_names"]);
    });
    assert_eq!(
        taken["subject_names"],
        json!({"connection:gmail-1": "Gmail"})
    );
    assert_eq!(members(&taken), 2);
    type Edit<'a> = &'a dyn Fn(&mut Value);
    let left_out: [Edit; 5] = [
        &|reply| {
            reply.as_object_mut().unwrap().remove("publish_accepts");
        },
        &|reply| reply["publish_accepts"] = json!([]),
        &|reply| reply["publish_accepts"] = json!(["something_newer"]),
        &|reply| reply["publish_accepts"] = "subject_names".into(),
        &|reply| {
            reply["publish_accepts"] = json!(["subject_names"]);
            reply["subject_names"] = json!({});
        },
    ];
    for edit in left_out {
        assert_eq!(members(&sent(edit)), 1);
    }
}

#[test]
fn an_answer_to_the_call_counts_only_when_it_says_what_became_of_it() {
    let registration = registration();
    let (case, prepared) = confirm("/two_records");
    let inventory = inventory_of_reply(&list_for(&case["prepare"]));
    let current = current(&inventory, &registration);
    let (job, opening) = press(&prepared, &inventory, &registration);
    let publication = signed(
        &current,
        Some((&prepared, &opening)),
        job.run(&Pen::default()),
    );
    let publication = publication.ok().unwrap();
    let module = |code: &str| CallError::Module(ErrorBody::new(code, "no"));
    for name in [
        "publish_a_lift_with_a_signature_list",
        "publish_another_lift_under_the_same_id",
    ] {
        let code = recorded("refusals", &format!("/{name}/error/code"));
        let error = module(code.as_str().unwrap());
        assert_eq!(publication.outcome(Err(&error)), Outcome::Refused, "{name}");
    }
    let unsent = crate::wire::withheld("the connection changed");
    assert_eq!(publication.outcome(Err(&unsent)), Outcome::NotSent);
    let lost = CallError::OutcomeUnknown("lost".into());
    for error in [lost, module("outcome_unknown"), module("internal")] {
        assert_eq!(
            publication.outcome(Err(&error)),
            Outcome::Unknown,
            "{error}"
        );
    }
    let good = case["publish"]["reply"].clone();
    let mut one = good.clone();
    one["records"].as_array_mut().unwrap().truncate(1);
    let mut swapped = good.clone();
    swapped["records"].as_array_mut().unwrap().reverse();
    let mut odd = good;
    odd["records"][0]["state"] = "held".into();
    for reply in [one, swapped, odd, json!({}), json!({"records": "queued"})] {
        assert_eq!(publication.outcome(Ok(&answer(reply))), Outcome::Unknown);
    }
}

#[test]
fn a_lift_shows_the_words_of_its_own_no_and_is_signed_by_itself() {
    let registration = registration();
    for (id, computers) in [("no-1", None), ("no-3", Some(vec!["Laptop"]))] {
        let asked = lift_alone(id);
        let inventory = inventory_of_reply(&list_for(&asked));
        let prepared = Arc::new(read(&asked, Action::Lift).unwrap());
        let [record] = prepared.records.as_slice() else {
            panic!("one record")
        };
        let words: Vec<&str> = record.lines.iter().map(|one| one.words.as_str()).collect();
        let to = if id == "no-1" { "press" } else { "anna" };
        assert_eq!(
            words,
            [format!(
                "No Fonso may send email with Gmail to {to}@example.com."
            )]
        );
        assert!(record.lines.iter().all(|one| one.who == Who::Everyone));
        let labels = record.computers.as_ref();
        let labels = labels.map(|all| all.iter().map(|one| one.label.as_str()).collect());
        assert_eq!(labels, computers, "{id}");
        assert_eq!(prepared.question(), "Let these Fonsos ask again?");
        let (job, opening) = press(&prepared, &inventory, &registration);
        assert_eq!(
            job.confirmation().computers().len(),
            computers.map_or(0, |all| all.len())
        );
        let current = current(&inventory, &registration);
        let sent = signed(
            &current,
            Some((&prepared, &opening)),
            job.run(&Pen::default()),
        );
        let sent = sent.ok().unwrap().params();
        let [container] = sent["containers_b64url"].as_array().unwrap().as_slice() else {
            panic!("one container")
        };
        let container: Value = serde_json::from_slice(&decoded(container)).unwrap();
        assert_eq!(container["record"]["kind"], "fleet-deny-lift/v1");
        assert!(container.get("payload").is_none(), "a lift has no payload");
        assert!(container.get("digests").is_none(), "and is in no list");
    }
}

#[test]
fn a_lift_for_one_fonso_is_named_for_that_fonso() {
    use cingulate_grant::{DenyComputers, DenyInput, DenyPayload, DenyRowInput};
    use cortexkit_fleet_records::{Computers, Deny, DenyLift, LiftedDeny, Record as Signed};
    let asked = lift_alone("no-1");
    let deny = &asked["reply"]["records"][0]["denies"][0];
    let Ok(Signed::Deny(no)) = Signed::decode(&decoded(&deny["record_b64url"])) else {
        panic!()
    };
    let payload: Value = serde_json::from_slice(&decoded(&deny["payload_b64url"])).unwrap();
    let everyone = DenyPayload::decode(
        &decoded(&deny["payload_b64url"]),
        cingulate_grant::DenyRecordFacts {
            id: &no.id,
            issuer: &no.issuer,
            computers: &DenyComputers::Fleet,
            payload_digest: &no.payload_digest,
        },
    )
    .unwrap();
    assert_eq!(payload["rows"].as_array().unwrap().len(), 1);
    let row = &everyone.rows()[0];
    let own = DenyPayload::encode(DenyInput {
        deny_id: no.id.clone(),
        issuer: no.issuer.clone(),
        computers: DenyComputers::Fleet,
        rows: vec![DenyRowInput {
            holder: cingulate_grant::DenyHolder::Agent {
                agent_id: "agent-juniper".into(),
            },
            subject: row.subject().clone(),
            resource: row.resource().cloned(),
            actions: row.actions().map(<[_]>::to_vec),
        }],
    })
    .unwrap();
    let no = Signed::Deny(Deny {
        computers: Computers::Fleet,
        payload_digest: own.payload_digest(),
        ..no
    });
    let digest = no.canonical_digest().unwrap();
    let Signed::Deny(facts) = &no else { panic!() };
    let lift = Signed::DenyLift(DenyLift {
        id: "0c".repeat(16),
        fleet_id: facts.fleet_id.clone(),
        issuer: facts.issuer.clone(),
        computers: Computers::Fleet,
        lifts: vec![LiftedDeny {
            deny_id: facts.id.clone(),
            deny_digest: digest.clone(),
        }],
        issued_at_ms: facts.issued_at_ms,
    });
    let encoded = |bytes: &[u8]| Value::from(URL_SAFE_NO_PAD.encode(bytes));
    let mut reply = asked["reply"].clone();
    reply["names"] = json!({"agent-juniper": "Juniper"});
    reply["records"] = json!([{
        "record_b64url": encoded(&lift.canonical_bytes().unwrap()),
        "denies": [{
            "deny_id": facts.id,
            "record_b64url": encoded(&no.canonical_bytes().unwrap()),
            "payload_b64url": encoded(own.canonical_bytes()),
        }],
    }]);
    let target = Target {
        module: "plexus".into(),
        id: "no-1".into(),
        record_digest: digest,
        record_id: facts.id.clone(),
        row_key: own.rows()[0].row_key().into(),
        computers: None,
    };
    let read = |target: Target, reply: &Value| {
        prepare::read(
            Action::Lift,
            vec![target],
            EPOCH,
            Ok(&answer(reply.clone())),
        )
    };
    let prepared = read(target.clone(), &reply).unwrap();
    assert_eq!(prepared.question(), "Let Juniper ask again?");
    assert_eq!(
        prepared.records[0].lines[0].words,
        "Juniper may not send email with Gmail to press@example.com."
    );
    // The lift, the "no" and the row must all be the same one.
    let other = Target {
        record_digest: "ab".repeat(32),
        ..target.clone()
    };
    assert!(read(other, &reply).is_err());
    let other = Target {
        record_id: "0d".repeat(16),
        ..target.clone()
    };
    assert!(read(other, &reply).is_err());
    let other = Target {
        computers: Some(vec!["1".repeat(32)]),
        ..target.clone()
    };
    assert!(read(other, &reply).is_err());
    let mut other = reply.clone();
    other["records"][0]["denies"][0]["payload_b64url"] = deny["payload_b64url"].clone();
    assert!(read(target, &other).is_err());
}

/// Approvals can lift several at once. The app never asks for that: a lift is
/// signed by itself, so one press is for one row.
#[test]
fn a_lift_of_several_rows_is_not_offered() {
    for name in cases("lift") {
        let asked = recorded("lift", &format!("/{name}/prepare"));
        let refused = read(&asked, Action::Lift);
        assert_eq!(refused.unwrap_err(), prepare::Refusal::Failed, "{name}");
    }
}

/// This computer's registration where the vault keeps the key: `held` is the
/// vault's answer that it holds it.
fn vault_keeps(held: &Value, fingerprint: &Value) -> Registration {
    use crate::wire::paired_approval::vault_kept::{KeyState, read_key};
    let held = read_key(Ok(&answer(held.clone())));
    assert!(matches!(held, Ok(KeyState::Held(_))));
    let mut rules = Registration::new(Keys {
        approval: Slot::Blocked(crate::approval_registration::KeyFailure::NoStore),
        deposit: Slot::Missing,
    });
    rules.observe_local_target(Some(LocalTarget {
        computer: "1".repeat(32),
        epoch: EPOCH,
    }));
    status(
        &mut rules,
        &json!({"registered": true, "registered_at_ms": 100, "fingerprint": fingerprint}),
    );
    let Some(LocalAction::VaultStatus(ticket, _)) = rules.read_vault_key() else {
        panic!("the vault is asked for its key");
    };
    rules.vault_key_finished(&ticket, held);
    rules
}

/// The vault's recorded calls for one "no": Approvals prepares the same lift
/// for the same row, and the vault is asked with the recorded request's
/// members, each the same to the byte. Its recorded signature then lets the
/// lift go.
#[test]
fn a_lift_asks_the_vault_exactly_as_recorded() {
    use crate::wire::paired_approval::vault_kept::{SignRefusal, read_signature};
    /// Compares the call with the recorded one, and gives its answer.
    struct Recorded<'a>(&'a Value);
    impl Signer for Recorded<'_> {
        fn sign(&self, input: SigningInput<'_>) -> Result<Vec<u8>, SignError> {
            let call = input.vault_call(None).expect("the vault signs");
            let (op, params) = call.for_test_connection(None).unwrap();
            assert_eq!(op.name(), self.0["request"]["method"]);
            // The recording sorts the members, which carries no meaning. Each
            // value is the text of the exact bytes.
            assert_eq!(*params, self.0["request"]["params"]);
            Ok(read_signature(Ok(&answer(self.0["body"].clone()))).unwrap())
        }
    }
    let samples = fixture!("approver-sign-lift-v1/samples.json");
    let samples: Value = serde_json::from_str(samples).unwrap();
    let held = json!({"state": "held", "public_key_b64url": samples["public_key_b64url"]});
    let rules = vault_keeps(&held, &samples["key_fingerprint"]);
    let cases = samples["cases"].as_array().unwrap();
    for name in ["sign-lift-one", "sign-lift-this-computer"] {
        let case = cases.iter().find(|case| case["case"] == name).unwrap();
        let params = &case["request"]["params"];
        let no = &params["denies"][0];
        let record: Value = serde_json::from_slice(&decoded(&no["record_b64url"])).unwrap();
        let container = json!({"record": record, "payload": no["payload_b64url"]});
        let digest = hex::encode(Sha256::digest(decoded(&no["record_b64url"])));
        let asked = json!({
            "params": {"targets": [{"module": "plexus", "id": "no", "record_digest": digest}]},
            "module_records": [{"module": "plexus", "params": {"id": "no"},
                "reply": {"container_b64url": URL_SAFE_NO_PAD.encode(answer(container))}}],
            "reply": {
                "records": [{"record_b64url": params["statements_b64url"][0], "denies": [no]}],
                "computers": {},
            },
        });
        let inventory = inventory_of_reply(&list_for(&asked));
        let lift = Arc::new(read(&asked, Action::Lift).unwrap());
        let at = |now_ms, vault_lifts| Current {
            now_ms,
            vault_lifts,
            ..current(&inventory, &rules)
        };
        let issued = 1_700_000_000_000;
        let refused = |now: &Current<'_>| Review::of(&lift, now).err();
        // Without the vault's word it is never sent a "no".
        assert_eq!(refused(&at(issued, false)), Some(Refusal::VaultTooOld));
        // Nor a lift dated further ahead than it takes.
        assert_eq!(refused(&at(issued - 120_001, true)), Some(Refusal::Expired));
        let now = at(issued - 120_000, true);
        let drawn = Review::of(&lift, &now).ok().unwrap();
        let (mut gate, pressed_at) = pressed(drawn.operation());
        let opening = Arc::new(());
        let job = start(&now, &lift, &drawn, &opening, &mut gate, pressed_at);
        let result = job.ok().unwrap().run(&Recorded(case));
        let sent = signed(&now, Some((&lift, &opening)), result);
        assert!(sent.is_ok(), "{name}: the recorded signature is the key's");
    }

    let mut refused = 0;
    for case in cases {
        let name = case["case"].as_str().unwrap();
        let body = answer(case["body"].clone());
        let why = match case["frame"].as_str().unwrap() {
            "Error" => {
                let error = ErrorBody::new(case["body"]["code"].as_str().unwrap(), "refused");
                read_signature(Err(&CallError::Module(error)))
            }
            _ => read_signature(Ok(&body)),
        };
        let expected = match name {
            "sign-lift-one" | "sign-lift-several" | "sign-lift-this-computer" => {
                assert!(why.is_ok(), "{name}");
                continue;
            }
            "refused-lift-declined" => SignRefusal::Declined,
            "refused-lift-invalid-params" => SignRefusal::Refused("invalid_params".into()),
            _ => SignRefusal::NotSignable,
        };
        assert_eq!(why, Err(expected), "{name}");
        refused += 1;
    }
    assert_eq!(refused, 19);
}

/// Where the Credential Vault keeps this computer's key it signs what it can
/// read: a confirmation comes with its records and their contents, and a lift
/// with the "no" it is about. A vault that doesn't say it can read that one is
/// never asked.
#[test]
fn a_key_the_vault_keeps_confirms_and_lifts_where_the_vault_can_read_it() {
    let samples: Value = serde_json::from_str(fixture!("approver-key-v1/samples.json")).unwrap();
    let held = samples["cases"].as_array().unwrap().iter();
    let held = held
        .clone()
        .find(|case| case["case"] == "status-with-a-key");
    let rules = vault_keeps(&held.unwrap()["body"], &samples["key_fingerprint"]);

    let asked = lift_alone("no-1");
    let inventory = inventory_of_reply(&list_for(&asked));
    let lift = Arc::new(read(&asked, Action::Lift).unwrap());
    let refused = Review::of(&lift, &current(&inventory, &rules));
    assert_eq!(refused.err(), Some(Refusal::VaultTooOld));
    struct Reads(Value);
    impl Signer for Reads {
        fn sign(&self, input: SigningInput<'_>) -> Result<Vec<u8>, SignError> {
            let call = input.vault_call(None).expect("the vault signs");
            let (op, params) = call.for_test_connection(None).unwrap();
            assert_eq!(op.name(), "approver.sign");
            let record = &self.0["records"][0];
            let no = &record["denies"][0];
            assert_eq!(
                *params,
                json!({
                    "input_b64url": URL_SAFE_NO_PAD.encode(input.text()),
                    "statements_b64url": [record["record_b64url"]],
                    "denies": [{
                        "record_b64url": no["record_b64url"],
                        "payload_b64url": no["payload_b64url"],
                    }],
                })
            );
            Err(SignError::Cancelled)
        }
    }
    let newer = Current {
        vault_lifts: true,
        ..current(&inventory, &rules)
    };
    let drawn = Review::of(&lift, &newer).ok().unwrap();
    let (mut gate, at) = pressed(drawn.operation());
    let opening = Arc::new(());
    let job = start(&newer, &lift, &drawn, &opening, &mut gate, at);
    job.ok().unwrap().run(&Reads(asked["reply"].clone()));

    struct Vault(Value);
    impl Signer for Vault {
        fn sign(&self, input: SigningInput<'_>) -> Result<Vec<u8>, SignError> {
            let call = input.vault_call(None).expect("the vault signs");
            let (op, params) = call.for_test_connection(None).unwrap();
            assert_eq!(op.name(), "approver.sign");
            assert_eq!(decoded(&params["input_b64url"]), input.text());
            let records = self.0["records"].as_array().unwrap();
            for (at, record) in records.iter().enumerate() {
                assert_eq!(params["statements_b64url"][at], record["record_b64url"]);
                assert_eq!(params["payloads_b64url"][at], record["payload_b64url"]);
            }
            Err(SignError::Cancelled)
        }
    }
    let (case, prepared) = confirm("/two_records");
    let inventory = inventory_of_reply(&list_for(&case["prepare"]));
    let (job, _opening) = press(&prepared, &inventory, &rules);
    job.run(&Vault(case["prepare"]["reply"].clone()));
}
