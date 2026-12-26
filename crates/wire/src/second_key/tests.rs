//! When the second key is read, registered, ready and offered.

use p256::ecdsa::{Signature, SigningKey, signature::Signer as _};
use serde_json::{Value, json};
use subc_protocol::ErrorBody;

use super::*;
use crate::permission_sign::offer_for_tests;

/// A second key as [`Rules::ready`] gives it here, whichever key it is.
pub(crate) fn ready(key: ApprovalKey) -> TapKey {
    TapKey {
        key,
        place: Place::Here,
        link: EPOCH,
        pairing: None,
    }
}

/// [`Rules::offer`] for the approval key `first`.
pub(crate) fn offer(first: ApprovalKey) -> Offer {
    Offer { first }
}

/// What the vault answers that makes the second key `second` for `first`.
pub(crate) fn made(first: &SigningKey, second: &SigningKey) -> Vec<u8> {
    body(&held(first, second))
}

/// What is known on a computer whose approval key and second key are those of
/// the bytes 42 and 52, and whose vault holds the second one. That can sign here
/// when it is `registered`.
pub(crate) fn standing(registered: bool) -> Rules {
    let mut rules = rules(&first());
    let own = second();
    read(
        &mut rules,
        &held(&first(), &own),
        registered.then_some(&own),
    );
    rules
}

const EPOCH: u64 = 7;
const NOW: i64 = 1_000_000;
const HOUR: i64 = 60 * 60 * 1000;
const MAC: &str = "a1";
const LINK: u64 = 3;

fn secret(byte: u8) -> SigningKey {
    SigningKey::from_slice(&[byte; 32]).unwrap()
}

fn public(secret: &SigningKey) -> ApprovalKey {
    let point = secret.verifying_key().to_encoded_point(false);
    let point = point.as_bytes().try_into().unwrap();
    ApprovalKey::from_public(ApprovalPublicKey::P256(point)).unwrap()
}

fn sign(secret: &SigningKey, text: &[u8]) -> Vec<u8> {
    let signature: Signature = secret.sign(text);
    low_s(signature.to_der().as_bytes()).unwrap()
}

/// The approval key, and another one that takes its place.
fn first() -> SigningKey {
    secret(42)
}
fn next() -> SigningKey {
    secret(43)
}
/// The second keys that the vault keeps for each.
fn second() -> SigningKey {
    secret(52)
}

fn encoded(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

/// What the vault says that keeps `second` for the approval key `first`.
fn held(first: &SigningKey, second: &SigningKey) -> Value {
    let text = format!(
        r#"{{"approval_key_fingerprint":"{}","tap_public_key_b64url":"{}","v":"ck-tap-key/v1"}}"#,
        hex::encode(public(first).fingerprint()),
        encoded(public(second).public())
    );
    json!({"result": {
        "state": "held",
        "public_key_b64url": encoded(public(second).public()),
        "statement_b64url": encoded(text.as_bytes()),
        "tap_key_signature_b64url": encoded(&sign(second, text.as_bytes())),
    }})
}

fn body(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

fn fingerprint(key: &SigningKey) -> String {
    hex::encode(public(key).fingerprint())
}

fn here(key: Option<&SigningKey>) -> Value {
    match key {
        Some(key) => {
            json!({"registered": true, "registered_at_ms": 1, "fingerprint": fingerprint(key)})
        }
        None => json!({"registered": false}),
    }
}

fn there(key: Option<&SigningKey>) -> Value {
    let mut said = json!({"computer": "", "device_fingerprint": "", "pairing_id": "p1",
        "state": if key.is_some() { "registered" } else { "none" }});
    if let Some(key) = key {
        said["fingerprint"] = json!(fingerprint(key));
    }
    said
}

fn refused(code: &str, reason: &str) -> CallError {
    CallError::Module(ErrorBody {
        code: code.into(),
        message: String::new(),
        detail: Some(json!({ "reason": reason })),
    })
}

/// This computer, with `first` as its approval key and services that know a
/// second one.
fn rules(first: &SigningKey) -> Rules {
    let mut rules = Rules::default();
    follow(&mut rules, Some(first));
    rules.observe_served(EPOCH, BOTH);
    rules
}

fn follow(rules: &mut Rules, first: Option<&SigningKey>) -> bool {
    rules.observe_here(Now {
        epoch: Some(EPOCH),
        first: first.map(public).as_ref(),
        off: false,
    })
}

fn pair(rules: &mut Rules, link: u64) {
    rules.observe_paired(vec![Paired {
        computer: MAC.into(),
        link,
        pairing_id: "p1".into(),
    }]);
}

fn at_mac() -> Place {
    Place::There(MAC.into())
}

/// The calls that are due, by where they go and what they do.
fn due(rules: &mut Rules, now_ms: i64) -> Vec<&'static str> {
    let calls = rules.due(now_ms).into_iter();
    calls
        .map(|call| match call {
            Call::Vault(EPOCH, plan) => plan.for_test_connection(None).unwrap().0.name(),
            Call::Here(EPOCH, _, plan) => plan.for_test_connection(None).unwrap().0.name(),
            Call::There(_, LINK, _, plan) => plan.for_test_connection(Some(MAC)).unwrap().0.name(),
            _ => panic!("a call over another connection"),
        })
        .collect()
}

const VAULT: &str = "approver.tap_key_status";
const READ: &str = "callosum.local_tap_key_status";
const WRITE: &str = "callosum.local_tap_key_register";
const READ_THERE: &str = "callosum.tap_key_status";
const WRITE_THERE: &str = "callosum.tap_key_register";

fn vault_says(rules: &mut Rules, said: &Value) -> Landed {
    rules.vault_answered(EPOCH, Ok(&body(said)), NOW)
}

fn here_says(rules: &mut Rules, kind: Kind, said: &Value) -> Landed {
    rules.answered(&Place::Here, EPOCH, kind, Ok(&body(said)), NOW)
}

fn there_says(rules: &mut Rules, kind: Kind, said: &Value) -> Landed {
    rules.answered(&at_mac(), LINK, kind, Ok(&body(said)), NOW)
}

/// Reads what the vault keeps, and which key counts here.
fn read(rules: &mut Rules, vault: &Value, registered: Option<&SigningKey>) {
    assert_eq!(due(rules, NOW), [VAULT, READ]);
    vault_says(rules, vault);
    here_says(rules, Kind::Read, &here(registered));
}

/// A person's yes: the vault makes `second`, and `first` signs for it.
fn yes(offer: &Offer, first: &SigningKey, second: &SigningKey) -> Registration {
    let made = body(&held(first, second));
    let statement = offer.statement(Ok(&made)).unwrap();
    let signature = sign(first, statement.text());
    offer.registration(statement, signature).unwrap()
}

fn none() -> Value {
    json!({"result": {"state": "none"}})
}

#[test]
fn it_is_read_offered_and_registered_once_here_and_there() {
    let _offered = offer_for_tests(true);
    let mut rules = rules(&first());
    let key = public(&first());
    pair(&mut rules, LINK);
    assert!(rules.offer(&key, NOW).is_none(), "nothing has answered yet");
    assert_eq!(due(&mut rules, NOW), [VAULT, READ, READ_THERE]);
    assert_eq!(due(&mut rules, NOW), [""; 0], "each is asked once");
    vault_says(&mut rules, &none());
    here_says(&mut rules, Kind::Read, &here(None));
    there_says(&mut rules, Kind::Read, &there(None));
    assert_eq!(due(&mut rules, NOW), [""; 0], "nobody said yes yet");
    assert!(rules.ready(&key, &Place::Here, EPOCH).is_none());

    let offer = rules.offer(&key, NOW).unwrap();
    rules.tried(NOW);
    assert!(rules.hold(yes(&offer, &first(), &second())));
    assert_eq!(due(&mut rules, NOW), [WRITE, WRITE_THERE]);
    assert!(rules.ready(&key, &Place::Here, EPOCH).is_none());
    here_says(&mut rules, Kind::Write, &here(Some(&second())));
    let mut answer = there(Some(&second()));
    answer["state"] = json!("replaced");
    there_says(&mut rules, Kind::Write, &answer);
    let ready = rules.ready(&key, &Place::Here, EPOCH).unwrap();
    assert_eq!(*ready.key(), public(&second()));
    assert!(rules.ready(&key, &at_mac(), LINK).is_some());
    // Only over the connection that said so, and only for that key.
    assert!(rules.ready(&key, &Place::Here, EPOCH + 1).is_none());
    assert!(rules.ready(&key, &at_mac(), LINK + 1).is_none());
    assert!(rules.ready(&public(&next()), &Place::Here, EPOCH).is_none());
    assert_eq!(due(&mut rules, NOW + HOUR), [""; 0]);
    assert!(rules.offer(&key, NOW + 2 * HOUR).is_none());
}

/// After a restart, a reconnect or a pairing, what was signed once is
/// registered without a question, wherever it is missing.
#[test]
fn what_is_kept_is_brought_only_where_it_is_missing_and_once() {
    let _offered = offer_for_tests(true);
    let mut earlier = rules(&first());
    read(&mut earlier, &none(), None);
    let kept = yes(
        &earlier.offer(&public(&first()), NOW).unwrap(),
        &first(),
        &second(),
    );

    let mut now = rules(&first());
    now.restore(Some(kept));
    assert!(!follow(&mut now, Some(&first())));
    pair(&mut now, LINK);
    assert_eq!(due(&mut now, NOW), [VAULT, READ, READ_THERE]);
    here_says(&mut now, Kind::Read, &here(Some(&second())));
    there_says(&mut now, Kind::Read, &there(None));
    // Until the vault says that it still holds this very key, nothing goes.
    assert_eq!(due(&mut now, NOW), [""; 0]);
    vault_says(&mut now, &held(&first(), &second()));
    assert_eq!(due(&mut now, NOW), [WRITE_THERE], "here it is registered");
    assert!(now.offer(&public(&first()), NOW).is_none());

    // The answer is lost: it is read again, and never sent twice.
    let lost = CallError::NotSent("the last attempt never left".into());
    let landed = now.answered(&at_mac(), LINK, Kind::Write, Err(&lost), NOW);
    assert_eq!(landed.again, Some(PAUSES[0]));
    assert_eq!(due(&mut now, NOW), [""; 0]);
    assert_eq!(due(&mut now, NOW + 5_000), [READ_THERE]);
    there_says(&mut now, Kind::Read, &there(None));
    assert_eq!(due(&mut now, NOW + HOUR), [""; 0]);
    // Another link to that computer is asked again.
    pair(&mut now, LINK + 1);
    assert_eq!(now.due(NOW + HOUR).len(), 1);
}

/// A computer that doesn't have the approval key isn't listed at all, and one
/// that lost it meanwhile is left to the approval key's own set-up.
#[test]
fn nothing_is_registered_where_the_approval_key_isnt() {
    let _offered = offer_for_tests(true);
    let mut rules = rules(&first());
    read(&mut rules, &none(), None);
    let offer = rules.offer(&public(&first()), NOW).unwrap();
    rules.hold(yes(&offer, &first(), &second()));
    assert_eq!(due(&mut rules, NOW), [WRITE]);
    here_says(&mut rules, Kind::Write, &here(Some(&second())));
    rules.observe_paired(Vec::new());
    assert_eq!(due(&mut rules, NOW), [""; 0]);

    pair(&mut rules, LINK);
    assert_eq!(due(&mut rules, NOW), [READ_THERE]);
    there_says(&mut rules, Kind::Read, &there(None));
    assert_eq!(due(&mut rules, NOW), [WRITE_THERE]);
    let gone = refused("tap_key_refused", "no_approval_key");
    let landed = rules.answered(&at_mac(), LINK, Kind::Write, Err(&gone), NOW);
    assert_eq!(landed, Landed::default());
    assert_eq!(due(&mut rules, NOW + HOUR), [""; 0]);
    assert!(rules.kept().is_some());
    // Its approval key is there again.
    rules.observe_paired(Vec::new());
    pair(&mut rules, LINK);
    assert_eq!(due(&mut rules, NOW), [READ_THERE]);
    there_says(&mut rules, Kind::Read, &there(None));
    assert_eq!(due(&mut rules, NOW), [WRITE_THERE]);

    // While this computer's own is only being read again, nothing goes and
    // no press is enough.
    follow(&mut rules, None);
    there_says(&mut rules, Kind::Write, &there(Some(&second())));
    assert!(
        rules
            .ready(&public(&first()), &Place::Here, EPOCH)
            .is_none()
    );
    follow(&mut rules, Some(&first()));
    assert!(
        rules
            .ready(&public(&first()), &Place::Here, EPOCH)
            .is_some()
    );
}

#[test]
fn it_ends_with_the_approval_key_and_is_offered_anew() {
    let _offered = offer_for_tests(true);
    let set_up = || {
        let mut rules = rules(&first());
        read(&mut rules, &none(), None);
        let offer = rules.offer(&public(&first()), NOW).unwrap();
        rules.tried(NOW);
        rules.hold(yes(&offer, &first(), &second()));
        due(&mut rules, NOW);
        here_says(&mut rules, Kind::Write, &here(Some(&second())));
        assert!(
            rules
                .ready(&public(&first()), &Place::Here, EPOCH)
                .is_some()
        );
        rules
    };
    // Another approval key.
    let mut replaced = set_up();
    assert!(follow(&mut replaced, Some(&next())), "what is kept ended");
    assert!(replaced.kept().is_none());
    for key in [first(), next()] {
        assert!(replaced.ready(&public(&key), &Place::Here, EPOCH).is_none());
    }
    // The vault can still speak of the old one for a moment.
    read(&mut replaced, &held(&first(), &second()), None);
    // The try a moment ago was for the old key, so the new one needn't wait.
    let offer = replaced.offer(&public(&next()), NOW).unwrap();
    let old = body(&held(&first(), &second()));
    assert!(offer.statement(Ok(&old)).is_none(), "it isn't for this key");
    replaced.hold(yes(&offer, &next(), &secret(53)));
    assert_eq!(due(&mut replaced, NOW), [WRITE]);

    // Approvals turned off here.
    let mut off = set_up();
    let turned_off = Now {
        epoch: Some(EPOCH),
        first: None,
        off: true,
    };
    assert!(off.observe_here(turned_off));
    assert!(off.kept().is_none() && off.ready(&public(&first()), &Place::Here, EPOCH).is_none());
    assert!(!off.observe_here(turned_off), "it ends once");
    assert_eq!(due(&mut off, NOW), [""; 0]);

    // The vault lost it.
    let mut lost = set_up();
    lost.check_again();
    assert!(lost.ready(&public(&first()), &Place::Here, EPOCH).is_none());
    assert_eq!(due(&mut lost, NOW), [VAULT, READ]);
    assert!(vault_says(&mut lost, &none()).kept_changed);
    here_says(&mut lost, Kind::Read, &here(None));
    assert!(lost.offer(&public(&first()), NOW).is_none());
    assert!(lost.offer(&public(&first()), NOW + HOUR).is_some());
}

/// After a press that wasn't enough, nothing said before counts, here or on
/// a paired computer.
#[test]
fn a_refused_press_has_every_computer_read_again() {
    let _offered = offer_for_tests(true);
    let mut rules = rules(&first());
    let key = public(&first());
    pair(&mut rules, LINK);
    due(&mut rules, NOW);
    vault_says(&mut rules, &none());
    here_says(&mut rules, Kind::Read, &here(None));
    there_says(&mut rules, Kind::Read, &there(None));
    let offer = rules.offer(&key, NOW).unwrap();
    rules.hold(yes(&offer, &first(), &second()));
    due(&mut rules, NOW);
    here_says(&mut rules, Kind::Write, &here(Some(&second())));
    there_says(&mut rules, Kind::Write, &there(Some(&second())));
    assert!(rules.ready(&key, &at_mac(), LINK).is_some());

    rules.check_again();
    assert!(rules.ready(&key, &at_mac(), LINK).is_none());
    assert_eq!(due(&mut rules, NOW), [VAULT, READ, READ_THERE]);
    vault_says(&mut rules, &held(&first(), &second()));
    here_says(&mut rules, Kind::Read, &here(Some(&second())));
    assert!(rules.ready(&key, &at_mac(), LINK).is_none(), "not said yet");
    there_says(&mut rules, Kind::Read, &there(None));
    assert_eq!(due(&mut rules, NOW), [WRITE_THERE], "it went missing there");
}

#[test]
fn it_is_offered_only_where_it_can_be_set_up_and_not_twice_an_hour() {
    let _offered = offer_for_tests(true);
    let key = public(&first());
    let mut now = rules(&first());
    read(&mut now, &none(), None);
    assert!(
        now.offer(&public(&next()), NOW).is_none(),
        "another key signs"
    );
    now.tried(NOW);
    assert!(now.offer(&key, NOW).is_none());
    assert!(now.offer(&key, NOW + HOUR - 1).is_none());
    assert!(now.offer(&key, NOW + HOUR).is_some());

    for served in [
        Served::default(),
        Served {
            vault: true,
            devices: false,
        },
        Served {
            vault: false,
            devices: true,
        },
    ] {
        let mut older = rules(&first());
        older.observe_served(EPOCH, served);
        assert_eq!(due(&mut older, NOW), [""; 0], "{served:?}");
        assert!(older.offer(&key, NOW).is_none());
    }
    // A list of services from another connection.
    let mut before = Rules::default();
    follow(&mut before, Some(&first()));
    before.observe_served(EPOCH - 1, BOTH);
    assert_eq!(due(&mut before, NOW), [""; 0]);

    // The vault doesn't answer, or has no such call.
    let mut silent = rules(&first());
    due(&mut silent, NOW);
    here_says(&mut silent, Kind::Read, &here(None));
    let later = json!({"result": {"error": {"class": "transient", "code": "store_error"}}});
    assert_eq!(vault_says(&mut silent, &later).again, Some(PAUSES[0]));
    assert!(silent.offer(&key, NOW).is_none());
    assert_eq!(due(&mut silent, NOW + 5_000), [VAULT]);

    // A refused registration isn't sent anywhere else, and a new yes is.
    let mut wrong = rules(&first());
    read(&mut wrong, &none(), None);
    let offer = wrong.offer(&key, NOW).unwrap();
    wrong.tried(NOW);
    wrong.hold(yes(&offer, &first(), &second()));
    due(&mut wrong, NOW);
    let bad = refused("fed_tap_key_refused", "tap_key_signature");
    let landed = wrong.answered(&Place::Here, EPOCH, Kind::Write, Err(&bad), NOW);
    assert!(landed.kept_changed && wrong.kept().is_none());
    assert!(wrong.offer(&key, NOW).is_none());
    let offer = wrong.offer(&key, NOW + HOUR).unwrap();
    wrong.hold(yes(&offer, &first(), &second()));
    assert_eq!(due(&mut wrong, NOW + HOUR), [WRITE]);
}

/// The approval key signs a text that a service hands over, so that text is
/// only ever the one it may be.
#[test]
fn only_the_exact_statement_is_ever_signed() {
    let offer = Offer {
        first: public(&first()),
    };
    let good = held(&first(), &second());
    assert!(offer.statement(Ok(&body(&good))).is_some());
    let text = URL_SAFE_NO_PAD
        .decode(good["result"]["statement_b64url"].as_str().unwrap())
        .unwrap();
    let other = |change: &dyn Fn(&mut Value)| {
        let mut said = good.clone();
        change(&mut said["result"]);
        offer.statement(Ok(&body(&said))).is_some()
    };
    let spaced = [&text[..], b" "].concat();
    assert!(!other(&|said| {
        said["statement_b64url"] = json!(encoded(&spaced));
        said["tap_key_signature_b64url"] = json!(encoded(&sign(&second(), &spaced)));
    }));
    let permission = br#"{"kind":"fleet-signature/v1"}"#;
    assert!(!other(&|said| {
        said["statement_b64url"] = json!(encoded(permission));
        said["tap_key_signature_b64url"] = json!(encoded(&sign(&second(), permission)));
    }));
    // The second key doesn't show that the vault has it.
    assert!(!other(&|said| {
        said["tap_key_signature_b64url"] = json!(encoded(&sign(&next(), &text)));
    }));
    assert!(!other(&|said| {
        said.as_object_mut().unwrap().remove("statement_b64url");
    }));
    // The approval key itself in the place of the second one.
    assert!(
        offer
            .statement(Ok(&body(&held(&first(), &first()))))
            .is_none()
    );
    // A signature by another key registers nothing.
    let statement = offer.statement(Ok(&body(&good))).unwrap();
    let wrong = sign(&next(), statement.text());
    assert!(offer.registration(statement, wrong).is_none());
}

/// The recorded statement of the vault, for its own recorded approval key.
#[test]
fn the_recorded_statement_is_taken_with_the_recorded_signature() {
    let file: Value = serde_json::from_str(fixture!("approver-tap-key-v1/samples.json")).unwrap();
    let decode = |value: &Value| URL_SAFE_NO_PAD.decode(value.as_str().unwrap()).unwrap();
    let point: [u8; 65] = decode(&file["approval_public_key_b64url"])
        .try_into()
        .unwrap();
    let first = ApprovalKey::from_public(ApprovalPublicKey::P256(&point)).unwrap();
    let case = |name: &str| {
        let cases = file["cases"].as_array().unwrap();
        cases.iter().find(|one| one["case"] == name).unwrap()
    };
    let offer = Offer { first };
    let statement = offer
        .statement(Ok(&body(&case("create-again")["body"])))
        .unwrap();
    let signed = &case("first-key-signs-the-statement")["body"]["result"];
    let signature = low_s(&decode(&signed["signature_b64url"])).unwrap();
    assert!(offer.registration(statement, signature).is_some());
}

/// What lies on disk is the public registration alone, and a file that was
/// changed is none.
#[test]
fn only_the_public_registration_is_kept() {
    let _offered = offer_for_tests(true);
    let mut rules = rules(&first());
    read(&mut rules, &none(), None);
    let kept = yes(
        &rules.offer(&public(&first()), NOW).unwrap(),
        &first(),
        &second(),
    );
    let dir = std::env::temp_dir().join(format!("alfonso-everyday-key-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let dir = dir.as_path();
    assert!(Registration::load(dir).unwrap().is_none());
    Registration::save(Some(&kept), dir).unwrap();
    assert!(Registration::load(dir).unwrap() == Some(kept));
    let path = dir.join(FILE);
    let saved: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let members: Vec<_> = saved.as_object().unwrap().keys().collect();
    assert_eq!(members, ["statement", "signature", "tap_key_signature"]);

    let mut changed = saved.clone();
    let text = URL_SAFE_NO_PAD
        .decode(saved["statement"].as_str().unwrap())
        .unwrap();
    let text = String::from_utf8(text).unwrap();
    let named = fingerprint(&first());
    let text = text.replace(&named, &fingerprint(&next()));
    changed["statement"] = json!(encoded(text.as_bytes()));
    std::fs::write(&path, body(&changed)).unwrap();
    assert!(Registration::load(dir).unwrap().is_none());
    std::fs::write(&path, b"not json").unwrap();
    assert!(Registration::load(dir).unwrap().is_none());

    Registration::save(None, dir).unwrap();
    assert!(!path.exists());
    Registration::save(None, dir).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn switched_off_nothing_is_read_or_offered() {
    let mut rules = rules(&first());
    assert_eq!(due(&mut rules, NOW), [""; 0]);
    let _offered = offer_for_tests(true);
    read(&mut rules, &none(), None);
    let key = public(&first());
    assert!(rules.offer(&key, NOW).is_some());
    drop(_offered);
    assert!(rules.offer(&key, NOW).is_none());
}
