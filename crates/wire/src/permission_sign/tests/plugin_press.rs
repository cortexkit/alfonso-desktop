//! One plugin that is switched on by the press alone, over Service Connections'
//! recorded exchanges (`shared-permissions-by-tap-v1.1`), and everything
//! that asks for the check instead.

use p256::ecdsa::SigningKey as Secret;

use super::*;
use crate::permission_sign::plugins::{Answer, Fonso, Sorted, read as answered, sort};
use crate::permission_sign::samples::plugins::{
    CEDAR, MAIL, NOW as RECORDED_AT, edited_from, page, record_in, recorded as exchange,
};
use crate::second_key::Rules as SecondKey;
use crate::second_key::tests::standing;
use crate::wire::plugin_access::{self, Refusal as Refused, State};

const NOTES: &str = "@example/plugin-notes";

fn cedar() -> Fonso {
    Fonso {
        id: CEDAR.into(),
        name: Some("Cedar".into()),
    }
}

fn asked(package: &str, reply: &Value) -> Answer {
    answered(&cedar(), package, Ok(&answer(reply.clone())))
}

fn sorted(replies: &[(&str, Value)]) -> Sorted {
    let answers = replies
        .iter()
        .map(|(package, reply)| ((*package).to_owned(), asked(package, reply)));
    sort(&cedar(), EPOCH, answers.collect())
}

fn prepared(replies: &[(&str, Value)]) -> Arc<Prepared> {
    let sorted = sorted(replies);
    assert!(sorted.here.is_empty() && sorted.refused.is_empty());
    Arc::new(sorted.prepared.unwrap())
}

/// The recorded answer `name` for the plugin `package`, whose record says
/// `signing`; with none it says nothing.
fn says(name: &str, package: &str, signing: Option<Value>) -> Value {
    let mut reply = edited_from(name, |payload, card, record| {
        if package != MAIL {
            payload["grant_id"] = "0c".repeat(16).into();
            record["id"] = "0c".repeat(16).into();
            payload["rows"][0]["subject"]["id"] = package.into();
            card["rows"][0]["subject"]["id"] = package.into();
        }
    });
    let record = reply["result"]["records"][0].as_object_mut().unwrap();
    match signing {
        Some(word) => record.insert("signing".into(), word),
        None => record.remove("signing"),
    };
    reply
}

fn tap() -> Arc<Prepared> {
    prepared(&[(MAIL, exchange("prepare-tap")["reply"].clone())])
}

fn now<'a>(registration: &'a Registration, second: Option<&'a SecondKey>) -> Current<'a> {
    Current {
        inventory: None,
        registration,
        epoch: Some(EPOCH),
        vault_lifts: false,
        second_key: second,
        now_ms: RECORDED_AT,
    }
}

/// The second key that [`standing`] knows.
fn second() -> Secret {
    Secret::from_slice(&[52; 32]).unwrap()
}

fn fingerprint(secret: &Secret) -> String {
    let point = secret.verifying_key().to_encoded_point(false);
    let point = point.as_bytes().try_into().unwrap();
    let key = ApprovalKey::from_public(ApprovalPublicKey::P256(point)).unwrap();
    hex::encode(key.fingerprint())
}

/// The vault, which signs with the second key and asks nobody.
struct Vault<'a>(&'a Prepared);

impl Signer for Vault<'_> {
    fn sign(&self, input: SigningInput<'_>) -> Result<Vec<u8>, SignError> {
        let call = input.vault_call(None).expect("the vault keeps the key");
        let (op, params) = call.for_test_connection(None).unwrap();
        assert_eq!(op.name(), "approver.tap_sign");
        let [record] = self.0.records.as_slice() else {
            panic!("it signs one permission")
        };
        assert_eq!(decoded(&params["input_b64url"]), input.text());
        assert_eq!(decoded(&params["statement_b64url"]), record.signed.bytes());
        assert_eq!(decoded(&params["payload_b64url"]), record.signed.payload());
        let signature: Signature = second().sign(input.text());
        let low = signature.normalize_s().unwrap_or(signature);
        Ok(low.to_der().as_bytes().to_vec())
    }
}

#[test]
fn one_plugin_is_signed_by_the_press_alone_and_granted_as_recorded() {
    let _offered = offer_for_tests(true);
    let prepare = exchange("prepare-tap");
    let request = plugin_access::prepare(CEDAR, MAIL);
    let sent: Value = serde_json::from_slice(&request.body()).unwrap();
    assert_eq!(sent, prepare["request"]);
    let prepared = tap();
    assert_eq!(
        prepared.records[0].lines[0].words,
        "Cedar may read, and change things after asking you, with Mail (@example)."
    );

    let registration = registration();
    let rules = standing(true);
    let current = now(&registration, Some(&rules));
    let review = Review::of(&prepared, &current).unwrap();
    assert!(review.by_press());
    // The gate asks before such a press that isn't the person's own, since
    // nothing after it does.
    let operation = review.operation();
    assert_eq!(operation.kind, "permissions.switch_on");
    assert!(crate::gate::unasked::why(&operation, true).is_none());
    for named in [CEDAR, MAIL] {
        assert!(operation.target.contains(named), "{operation:?}");
    }
    for named in [prepared.records[0].signed.digest(), &fingerprint(&second())] {
        assert!(operation.choice.contains(named), "{operation:?}");
    }

    let (mut gate, at) = pressed(operation);
    let opening = Arc::new(());
    let job = start(&current, &prepared, &review, &opening, &mut gate, at).unwrap();
    assert!(!job.asks());
    // The press is used up.
    let again = start(&current, &prepared, &review, &opening, &mut gate, at).err();
    assert!(matches!(again, Some(Refusal::Gate(_))));
    let result = job.run(&Vault(&prepared));
    let publication = signed(&current, Some((&prepared, &opening)), result).unwrap();
    let [(package, container)] = <[_; 1]>::try_from(publication.plugins()).unwrap();
    assert_eq!(package, MAIL);
    assert_eq!(
        record_in(&json!(container)),
        prepared.records[0].signed.bytes()
    );
    let container: Value = serde_json::from_slice(&decoded(&json!(container))).unwrap();
    assert_eq!(container["signer"]["fingerprint"], fingerprint(&second()));

    // The recorded permission has the same form. Its key is known by its
    // fingerprint alone, so the recorded signature stands for this one.
    let grant = exchange("grant-tap");
    let recorded = &grant["request"]["params"]["container_b64url"];
    let read: Value = serde_json::from_slice(&decoded(recorded)).unwrap();
    let signer = read["signer"]["fingerprint"].as_str().unwrap().to_owned();
    let unsigned = unsigned_over(&[&prepared.records[0].signed], None, signer).unwrap();
    let publication =
        publish::Publication::new(&prepared, &unsigned, &decoded(&read["signature"])).unwrap();
    assert_eq!(json!(publication.plugins()), json!([[MAIL, recorded]]));
    let reply = |name: &str| {
        plugin_access::signed_reply(Ok(serde_json::to_vec(&exchange(name)["reply"]).unwrap()))
    };
    assert_eq!(reply("grant-tap"), Ok(State::Granted));
    assert_eq!(reply("needs-check"), Err(Refused::GrantChanged));
}

/// Every case but the one above is signed by the first key, with the check.
#[test]
fn everything_else_asks_for_the_check() {
    let _offered = offer_for_tests(true);
    let registration = registration();
    let rules = standing(true);
    let checks = |prepared: &Arc<Prepared>, second: Option<&SecondKey>, why: &str| {
        let review = Review::of(prepared, &now(&registration, second)).unwrap();
        assert!(!review.by_press(), "{why}");
        let own = hex::encode(super::key().fingerprint());
        assert!(review.operation().choice.contains(&own), "{why}");
        let opening = Arc::new(());
        assert!(SigningJob::new(review, &opening).unwrap().asks(), "{why}");
    };
    let one = |reply: Value| prepared(&[(MAIL, reply)]);
    checks(
        &one(exchange("prepare-check")["reply"].clone()),
        Some(&rules),
        "the recorded word for it",
    );
    for word in [
        Some(json!("Tap")),
        Some(json!("a_new_word")),
        Some(json!(true)),
        Some(Value::Null),
        None,
    ] {
        let why = format!("signing {word:?}");
        checks(&one(says("prepare-tap", MAIL, word)), Some(&rules), &why);
    }
    // Several plugins of one Save are one press, and that key signs only one.
    for (mail, notes) in [("tap", "tap"), ("tap", "check"), ("check", "tap")] {
        let both = prepared(&[
            (MAIL, says("prepare-tap", MAIL, Some(json!(mail)))),
            (NOTES, says("prepare-tap", NOTES, Some(json!(notes)))),
        ]);
        assert_eq!(both.records.len(), 2);
        checks(&both, Some(&rules), &format!("{mail} and {notes}"));
    }

    let tap = tap();
    checks(&tap, None, "the dialog asks for it");
    checks(&tap, Some(&SecondKey::default()), "no second key");
    checks(&tap, Some(&standing(false)), "it isn't registered here");
    let mut gone = standing(true);
    gone.check_again();
    checks(&tap, Some(&gone), "what the vault holds isn't known");
    drop(_offered);
    let _off = offer_for_tests(false);
    checks(&tap, Some(&rules), "it is switched off");
}

/// Nor does the word open a way for a record that isn't what was asked for.
#[test]
fn a_record_for_anything_else_is_refused_whatever_it_says() {
    let other = "agent_another";
    let wrong = [
        edited_from("prepare-tap", |payload, _, _| {
            payload["rows"][0]["holder"]["agent_id"] = other.into();
        }),
        edited_from("prepare-tap", |payload, card, _| {
            for rows in [&mut payload["rows"], &mut card["rows"]] {
                let more = rows[0].clone();
                rows.as_array_mut().unwrap().push(more);
            }
            payload["rows"][1]["holder"]["agent_id"] = other.into();
        }),
        edited_from("prepare-tap", |payload, _, _| {
            payload["replaces"] = json!(["09".repeat(16)]);
        }),
        says("prepare-tap", NOTES, Some(json!("tap"))),
    ];
    for reply in &wrong {
        assert_eq!(reply["result"]["records"][0]["signing"], "tap");
        assert_eq!(asked(MAIL, reply), Answer::Refused(Refused::NotPrepared));
    }
    assert!(matches!(
        asked(MAIL, &exchange("prepare-tap")["reply"]),
        Answer::Permission(_)
    ));
    // A press with the second key never carries more than what it may sign,
    // whoever put the review together.
    let _offered = offer_for_tests(true);
    let registration = registration();
    let rules = standing(true);
    let both = prepared(&[
        (MAIL, says("prepare-tap", MAIL, Some(json!("tap")))),
        (NOTES, says("prepare-tap", NOTES, Some(json!("tap")))),
    ]);
    let key = Review::of(&tap(), &now(&registration, Some(&rules)))
        .unwrap()
        .key;
    let made_up = Review {
        prepared: both,
        key,
    };
    let refused = SigningJob::new(made_up, &Arc::new(())).err();
    assert_eq!(refused, Some(Refusal::Unaskable));
}

/// A press counts for what the button said, and a signature only while that is
/// still so.
#[test]
fn a_key_that_changes_meanwhile_signs_and_sends_nothing() {
    let _offered = offer_for_tests(true);
    let registration = registration();
    let (ready, unready) = (standing(true), standing(false));
    let (press, check) = (
        now(&registration, Some(&ready)),
        now(&registration, Some(&unready)),
    );
    let prepared = tap();
    for (drawn, then) in [(press, check), (check, press)] {
        let drawn = Review::of(&prepared, &drawn).unwrap();
        let (mut gate, at) = pressed(drawn.operation());
        let opening = Arc::new(());
        let refused = start(&then, &prepared, &drawn, &opening, &mut gate, at).err();
        assert_eq!(refused, Some(Refusal::Changed));
        let again = start(&then, &prepared, &drawn, &opening, &mut gate, at).err();
        assert!(matches!(again, Some(Refusal::Gate(_))), "the press is used");
    }
    let run = |current: &Current<'_>, signer: &dyn Fn(SigningJob) -> SigningResult| {
        let drawn = Review::of(&prepared, current).unwrap();
        let (mut gate, at) = pressed(drawn.operation());
        let opening = Arc::new(());
        let job = start(current, &prepared, &drawn, &opening, &mut gate, at).unwrap();
        (signer(job), opening)
    };
    let vault = |job: SigningJob| job.run(&Vault(&prepared));
    let pen = |job: SigningJob| job.run(&Pen::default());
    let (result, opening) = run(&press, &vault);
    let gone = signed(&check, Some((&prepared, &opening)), result).err();
    assert_eq!(gone, Some(Refusal::Changed));
    let (result, opening) = run(&press, &|job| {
        struct Wrong;
        impl Signer for Wrong {
            fn sign(&self, input: SigningInput<'_>) -> Result<Vec<u8>, SignError> {
                let signature: Signature = secret().sign(input.text());
                Ok(signature.to_der().as_bytes().to_vec())
            }
        }
        job.run(&Wrong)
    });
    let wrong = signed(&press, Some((&prepared, &opening)), result).err();
    assert_eq!(wrong, Some(Refusal::SignatureDoesNotVerify));
    // The check of the person is always enough, also where the press alone
    // would be by now.
    let (result, opening) = run(&check, &pen);
    assert!(signed(&press, Some((&prepared, &opening)), result).is_ok());
}

/// The rows of a permission that was given with a press elsewhere and waits
/// here. Confirming one is always for the first key, even where everything
/// says that a press would be enough.
#[test]
fn a_waiting_row_is_confirmed_with_the_first_key_only() {
    let _offered = offer_for_tests(true);
    let waiting = inventory_of_reply(&page("page-waiting"));
    let confirmed = inventory_of_reply(&page("page-confirmed"));
    let rows: Vec<_> = waiting.shown().collect();
    assert_eq!(rows.len(), 2);
    for (row, new) in rows.iter().zip(confirmed.shown()) {
        assert!(row.waiting && !row.flagged() && !row.ordinary());
        assert!(Target::of(row, Action::Confirm).is_some(), "{}", row.id);
        assert!(!new.waiting && !new.flagged());
        assert!(Target::of(new, Action::Confirm).is_none(), "{}", new.id);
        // What confirms a record has an id made from it.
        let (old, new) = (row.shared.as_ref().unwrap(), new.shared.as_ref().unwrap());
        let id = Sha256::digest(format!("ck-confirm/v1:{}", old.record_digest));
        assert_eq!(new.grant_id, hex::encode(&id[..16]));
    }

    let target = Target::of(rows[0], Action::Confirm).unwrap();
    let digest = Sha256::digest(format!("ck-confirm/v1:{}", target.record_digest));
    let id = hex::encode(&digest[..16]);
    let reply = edited_from("prepare-tap", |payload, card, record| {
        payload["grant_id"] = id.clone().into();
        record["id"] = id.clone().into();
        payload["replaces"] = json!([target.record_id]);
        card["replaces"] = payload["replaces"].clone();
    });
    assert_eq!(reply["result"]["records"][0]["signing"], "tap");
    let body = serde_json::to_vec(&reply["result"]).unwrap();
    let prepared = prepare::read(Action::Confirm, vec![target], EPOCH, Ok(&body)).unwrap();
    let registration = registration();
    let rules = standing(true);
    let current = Current {
        inventory: Some(&waiting),
        ..now(&registration, Some(&rules))
    };
    let review = Review::of(&Arc::new(prepared), &current).unwrap();
    assert!(!review.by_press());
}
