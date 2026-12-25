use std::cell::{Cell, RefCell};

use cingulate_grant::canonicalize;
use p256::ecdsa::{Signature, SigningKey, signature::Signer as _};
use sha2::{Digest, Sha256};

use super::*;
use crate::wire::{
    Op,
    consent::{card_from_bytes, observation::WatchItem},
};

/// Signs a card's one text.
pub(super) struct TestSigner<F>(pub(super) F);

impl<F> Signer for TestSigner<F>
where
    F: Fn(SigningInput<'_>) -> Result<Vec<u8>, SignError>,
{
    fn sign(&self, input: SigningInput<'_>) -> Result<Vec<u8>, SignError> {
        (self.0)(input)
    }
}

fn start(rules: &mut Rules, current: &Current<'_, impl TimeZone>, intent: Intent) -> Started {
    let (mut gate, now) = pressed(OWNER, &intent);
    rules.start(current, &mut gate, now, intent).unwrap()
}

fn job(rules: &mut Rules, current: &Current<'_, impl TimeZone>, intent: Intent) -> SigningJob {
    let Started::Sign(job) = start(rules, current, intent) else {
        panic!("Allow did not start a signer job");
    };
    job
}

fn allow(rules: &mut Rules, fixture: &Fixture, opening: &Opening) -> SigningJob {
    let current = fixture.current();
    let intent = rules.prepare(&current, opening, Decision::Allow).unwrap();
    job(rules, &current, intent)
}

pub(super) fn der(signature: Signature) -> Vec<u8> {
    signature
        .normalize_s()
        .unwrap_or(signature)
        .to_der()
        .as_bytes()
        .to_vec()
}

pub(super) fn canonical(value: &Value) -> Vec<u8> {
    canonicalize(&serde_json::to_vec(value).unwrap()).unwrap()
}

fn check_prompt(facts: &ConfirmationFacts, targets: Value, summary: &str) {
    let action = crate::wire::app_confirm::approve_bot_permissions(facts);
    let body = serde_json::to_value(subc_control::AppConfirmRequest::new(action)).unwrap();
    assert_eq!(
        body,
        json!({
            "op": "app.confirm", "action": "approve_grant",
            "targets": targets, "summary": summary,
        })
    );
}

fn assert_named(facts: &ConfirmationFacts, title: &str, rows: usize, names: &[&str]) {
    assert_eq!(facts.title(), title);
    assert_eq!(facts.row_count(), rows);
    assert_eq!(facts.computers(), names);
    let ConfirmationTargets::Names(fixed) = facts.targets() else {
        panic!("the confirmation did not name the computers");
    };
    assert_eq!(fixed, names);
}

#[test]
fn the_served_bot_signatures_verify_unchanged_and_produce_exact_request_params() {
    for (index, now_ms, rows, title, names, der_len) in [
        (
            0,
            NOW,
            1,
            "Allow this access?",
            &["Unknown computer ‹00000000›"][..],
            70,
        ),
        (
            1,
            1_800_000_000_000,
            37,
            "Keep what your bots can do today?",
            &["Unknown computer ‹10000000›", "Unknown computer ‹20000000›"][..],
            71,
        ),
    ] {
        let mut fixture = Fixture::new(index, true);
        let expected = fixture.example["approve"]["params"].clone();
        let encoded = &expected["grantSignature"];
        let signature = URL_SAFE_NO_PAD
            .decode(encoded["signature_b64url"].as_str().unwrap())
            .unwrap();
        assert_eq!(signature.len(), der_len);
        let parsed = Signature::from_der(&signature).expect("the served signature is DER");
        assert_eq!(parsed.to_der().as_bytes(), signature);
        assert!(
            parsed.normalize_s().is_none(),
            "the served signature is already low-S"
        );
        let public = URL_SAFE_NO_PAD
            .decode(
                fixture.example["signer_public_key_sec1_b64url"]
                    .as_str()
                    .unwrap(),
            )
            .unwrap();
        assert_eq!((public.len(), public[0]), (65, 4));
        assert_eq!(encoded["signer"], hex::encode(Sha256::digest(&public)));
        let key = ApprovalKey::from_public(ApprovalPublicKey::P256(
            public.as_slice().try_into().unwrap(),
        ))
        .unwrap();

        let get = fixture.example["paired_desktop_get"]["reply"].clone();
        fixture.observe(ReadKind::Get(fixture.id.clone()), &get);
        let change = &fixture.example["paired_desktop_watch"]["items"][1];
        assert_eq!(change["type"], "changed");
        let card =
            card_from_bytes(&serde_json::to_vec(&json!({"result": change["card"]})).unwrap())
                .unwrap();
        let route = fixture.routes.paired(COMPUTER).unwrap();
        fixture
            .approvals
            .watch_item(
                &route,
                route.conn().unwrap(),
                WatchItem::Changed(Box::new(card)),
                &fixture.routes,
                &fixture.registration,
            )
            .unwrap();

        let current = fixture.at(now_ms, &Utc);
        let mut rules = Rules::default();
        let opening = rules.open(&current, OWNER, &fixture.id).unwrap();
        let intent = rules.prepare(&current, &opening, Decision::Allow).unwrap();
        let held = intent.choice.clone();
        let job = job(&mut rules, &current, intent);
        let result = job.run(&TestSigner(|input: SigningInput<'_>| {
            assert_named(input.confirmation(), title, rows, names);
            let summary = match index {
                0 => "Allow this access? (1 permission)",
                1 => "Keep what your bots can do today? (37 permissions)",
                _ => unreachable!(),
            };
            check_prompt(input.confirmation(), json!(names), summary);
            assert_eq!(input.public(), key.public());
            assert!(input.confirmation() == &held.allow().unwrap().displayed.confirmation);
            assert!(key.verify(input.text(), &signature));
            Ok(signature.clone())
        }));
        let request = rules.signing_finished(&current, result).unwrap();
        assert_eq!(
            Op::ConsentAnswer.name(),
            fixture.example["approve"]["method"]
        );
        assert_eq!(canonical(request.params()), canonical(&expected));
    }
}

/// Each read of a card says when it was read. That is no part of the card:
/// one read again between the proof and the press, and between the press and
/// the signature, is still the card that was reviewed, and what is signed
/// and sent is what a card read without that time gives.
#[test]
fn a_permission_read_again_at_another_time_stays_answerable_and_signs_the_same_bytes() {
    let sign = |times: Option<[i64; 4]>| {
        let mut fixture = Fixture::new(0, true);
        let told = |mut card: Value, read: usize| {
            if let Some(times) = times {
                card["servedAtMs"] = json!(times[read]);
            }
            card
        };
        let record = fixture.record();
        let get = |fixture: &Fixture| ReadKind::Get(fixture.id.clone());
        fixture.observe(get(&fixture), &json!({"result": told(record.clone(), 0)}));
        let change = &fixture.example["paired_desktop_watch"]["items"][1];
        let changed = json!({"result": told(change["card"].clone(), 1)});
        let card = card_from_bytes(&serde_json::to_vec(&changed).unwrap()).unwrap();
        let route = fixture.routes.paired(COMPUTER).unwrap();
        fixture
            .approvals
            .watch_item(
                &route,
                route.conn().unwrap(),
                WatchItem::Changed(Box::new(card)),
                &fixture.routes,
                &fixture.registration,
            )
            .unwrap();

        let mut rules = Rules::default();
        let opening = fixture.open(&mut rules, OWNER);
        let intent = rules
            .prepare(&fixture.current(), &opening, Decision::Allow)
            .unwrap();
        fixture.observe(get(&fixture), &json!({"result": told(record.clone(), 2)}));
        let job = job(&mut rules, &fixture.current(), intent);
        fixture.list_record(told(record, 3));
        let recorded = &fixture.example["approve"]["params"];
        let signature = URL_SAFE_NO_PAD
            .decode(
                recorded["grantSignature"]["signature_b64url"]
                    .as_str()
                    .unwrap(),
            )
            .unwrap();
        let signed = RefCell::new(Vec::new());
        let result = job.run(&TestSigner(|input: SigningInput<'_>| {
            signed.borrow_mut().extend_from_slice(input.text());
            Ok(signature.clone())
        }));
        let request = rules
            .signing_finished(&fixture.current(), result)
            .expect("still the card that was reviewed");
        assert_eq!(canonical(request.params()), canonical(recorded));
        signed.into_inner()
    };
    let without = sign(None);
    assert!(!without.is_empty());
    assert_eq!(
        sign(Some([NOW, NOW + 1, NOW + 2_000, NOW + 9_000])),
        without
    );
}

pub(super) fn listed_computers(fixture: &Fixture, labels: &[String]) -> Value {
    let mut outer = fixture.record();
    edit_fixture(&mut outer, |payload, card, record| {
        let ids: Vec<_> = (1..=labels.len())
            .map(|n| format!("{n:08x}{n:024x}"))
            .collect();
        let listed: Vec<_> = ids
            .iter()
            .zip(labels)
            .map(|(id, name)| {
                json!({
                    "machine_id": id,
                    "short_id": &id[..8],
                    "name": name,
                    "name_source": "paired",
                    "clash": labels.iter().filter(|n| *n == name).count() > 1,
                })
            })
            .collect();
        card["computers"] = json!(listed);
        payload["computers"] = json!(ids);
        record["computers"] = json!(ids);
    });
    outer["prompt"] = json!("The requester's prompt is not confirmation text.");
    outer
}

#[test]
fn confirmation_at_the_job_keeps_all_names_in_checked_order() {
    for count in [2, 3, 4, 5, 6, 7, 64] {
        let mut fixture = Fixture::new(0, true);
        let mut labels: Vec<_> = (1..=count)
            .rev()
            .map(|n| format!("Computer {n:02}"))
            .collect();
        labels[0] = "Twin".into();
        labels[count - 1] = "Twin".into();
        fixture.list_record(listed_computers(&fixture, &labels));
        labels[0] = "Twin · 00000001".into();
        labels[count - 1] = format!("Twin · {count:08x}");
        let mut rules = Rules::default();
        let opening = fixture.open(&mut rules, OWNER);
        let intent = rules
            .prepare(&fixture.current(), &opening, Decision::Allow)
            .unwrap();
        let held = intent.choice.clone();
        let calls = Cell::new(0);
        let result = job(&mut rules, &fixture.current(), intent).run(&TestSigner(
            |input: SigningInput<'_>| {
                calls.set(calls.get() + 1);
                let facts = input.confirmation();
                assert!(facts == &held.allow().unwrap().displayed.confirmation);
                assert_eq!(facts.computers(), labels);
                assert_eq!(facts.title(), "Allow this access?");
                assert_eq!(facts.row_count(), 1);
                match facts.targets() {
                    ConfirmationTargets::Names(names) if count <= 6 => assert_eq!(names, labels),
                    ConfirmationTargets::Count(n) if count > 6 => assert_eq!(n, count),
                    _ => panic!("the confirmation used the wrong kind of target"),
                }
                let expected = if count <= 6 {
                    json!(labels)
                } else {
                    json!({"count": count})
                };
                check_prompt(facts, expected, "Allow this access? (1 permission)");
                Err(SignError::Cancelled)
            },
        ));
        assert_eq!(calls.get(), 1);
        assert_eq!(
            rules.signing_finished(&fixture.current(), result).err(),
            Some(Refusal::Signing(SignError::Cancelled))
        );
    }
}

#[test]
fn a_disambiguated_label_may_have_64_scalars_but_is_never_truncated() {
    let mut fixture = Fixture::new(0, true);
    let mut rules = Rules::default();
    for length in [53, 54] {
        let name = "é".repeat(length);
        fixture.list_record(listed_computers(&fixture, &[name.clone(), name.clone()]));
        assert!(
            fixture.card().grant_review().is_some(),
            "the long labels remain readable"
        );
        let opening = fixture.open(&mut rules, OWNER);
        if length == 53 {
            let result = allow(&mut rules, &fixture, &opening).run(&TestSigner(
                |input: SigningInput<'_>| {
                    assert_eq!(
                        input.confirmation().computers(),
                        [format!("{name} · 00000001"), format!("{name} · 00000002")]
                    );
                    assert_eq!(input.confirmation().computers()[0].chars().count(), 64);
                    Err(SignError::Cancelled)
                },
            ));
            assert_eq!(
                rules.signing_finished(&fixture.current(), result).err(),
                Some(Refusal::Signing(SignError::Cancelled))
            );
        } else {
            assert_eq!(
                rules
                    .prepare(&fixture.current(), &opening, Decision::Allow)
                    .err(),
                Some(Refusal::Unavailable)
            );
            assert!(
                rules
                    .prepare(&fixture.current(), &opening, Decision::Decline)
                    .is_ok()
            );
        }
    }
}

#[test]
fn decline_makes_only_an_unsigned_request_without_registration() {
    let fixture = Fixture::new(0, false);
    let mut rules = Rules::default();
    let opening = fixture.open(&mut rules, OWNER);
    let intent = rules
        .prepare(&fixture.current(), &opening, Decision::Decline)
        .unwrap();
    assert!(intent.confirmation().is_none());
    let Started::Ready(request) = start(&mut rules, &fixture.current(), intent) else {
        panic!("Decline must not create a signing job");
    };
    assert_eq!(
        *request.params(),
        json!({
            "elicitationId": fixture.id,
            "clientFeatures": ["grant-card", "grant-card-groups"],
            "choiceId": "decline",
        })
    );
}

pub(super) fn software_p256(fixture: &mut Fixture) -> SigningKey {
    let signer = SigningKey::from_slice(&[42; 32]).unwrap();
    let public = signer.verifying_key().to_encoded_point(false);
    let key = ApprovalKey::from_public(ApprovalPublicKey::P256(
        public.as_bytes().try_into().unwrap(),
    ))
    .unwrap();
    fixture.register_key(key);
    signer
}

#[test]
fn retired_jobs_skip_the_signer_and_in_flight_replies_cannot_use_a_new_opening() {
    let mut fixture = Fixture::new(0, false);
    let software = software_p256(&mut fixture);
    let mut rules = Rules::default();

    let opening = fixture.open(&mut rules, OWNER);
    let queued = allow(&mut rules, &fixture, &opening);
    drop(opening);
    let opening = fixture.open(&mut rules, OWNER);
    let live = allow(&mut rules, &fixture, &opening);
    let result = queued.run(&TestSigner(|_: SigningInput<'_>| {
        panic!("retired job called the signer")
    }));
    assert_eq!(
        rules.signing_finished(&fixture.current(), result).err(),
        Some(Refusal::Unavailable)
    );

    let opening = RefCell::new(Some(opening));
    let result = live.run(&TestSigner(|input: SigningInput<'_>| {
        // The confirmation may outlive the review it was for.
        drop(opening.take());
        Ok(der(software.sign(input.text())))
    }));
    let replacement = fixture.open(&mut rules, OWNER);
    let live = allow(&mut rules, &fixture, &replacement);
    assert_eq!(
        rules.signing_finished(&fixture.current(), result).err(),
        Some(Refusal::Unavailable)
    );
    let signed = live.run(&TestSigner(|input: SigningInput<'_>| {
        Ok(der(software.sign(input.text())))
    }));
    assert!(
        rules.signing_finished(&fixture.current(), signed).is_ok(),
        "a stale result cannot release a newer reservation"
    );
}

#[test]
fn signing_completion_rechecks_projection_time_and_registration() {
    let mut fixture = Fixture::new(0, false);
    let software = software_p256(&mut fixture);
    let sign = TestSigner(|input: SigningInput<'_>| Ok(der(software.sign(input.text()))));
    let finite_expiry = NOW + 1000;
    let mut record = fixture.record();
    edit_fixture(&mut record, |payload, card, _| {
        payload["expires_at_ms"] = json!(finite_expiry);
        card["expires_at_ms"] = json!(finite_expiry);
    });
    fixture.list_record(record);

    let mut rules = Rules::default();
    let opening = fixture.open(&mut rules, OWNER);
    let result = allow(&mut rules, &fixture, &opening).run(&sign);
    let shifted = FixedOffset::east_opt(3600).unwrap();
    assert_eq!(
        rules
            .signing_finished(&fixture.at(NOW, &shifted), result)
            .err(),
        Some(Refusal::Unavailable)
    );

    let result = allow(&mut rules, &fixture, &opening).run(&sign);
    assert_eq!(
        rules
            .signing_finished(&fixture.at(finite_expiry, &Utc), result)
            .err(),
        Some(Refusal::Unavailable)
    );

    let result = allow(&mut rules, &fixture, &opening).run(&sign);
    fixture.registration.observe_keys(missing_keys());
    let _ = software_p256(&mut fixture);
    assert_eq!(
        rules.signing_finished(&fixture.current(), result).err(),
        Some(Refusal::Unavailable)
    );
    let result = allow(&mut rules, &fixture, &opening).run(&sign);
    assert!(rules.signing_finished(&fixture.current(), result).is_ok());
}

#[test]
fn p256_refuses_a_bad_encoding_key_or_record_and_releases_the_press() {
    let mut fixture = Fixture::new(0, false);
    let software = software_p256(&mut fixture);
    let alternate = SigningKey::from_slice(&[43; 32]).unwrap();
    let key = ApprovalKey::from_public(ApprovalPublicKey::P256(
        software
            .verifying_key()
            .to_encoded_point(false)
            .as_bytes()
            .try_into()
            .unwrap(),
    ))
    .unwrap();
    let earlier_bytes = fixture
        .card()
        .signable()
        .unwrap()
        .unsigned(&key, NOW)
        .unwrap()
        .text;
    let mut record = fixture.record();
    edit_fixture(&mut record, |_, _, record| {
        record["deliver_until_ms"] = json!(record["deliver_until_ms"].as_i64().unwrap() + 1_000);
    });
    fixture.list_record(record);

    let mut rules = Rules::default();
    let opening = fixture.open(&mut rules, OWNER);
    for mode in 0..4 {
        let result =
            allow(&mut rules, &fixture, &opening).run(&TestSigner(|input: SigningInput<'_>| {
                let signature: Signature = software.sign(input.text());
                Ok(match mode {
                    0 => {
                        let low = signature.normalize_s().unwrap_or(signature);
                        let (r, s) = low.split_scalars();
                        let high = Signature::from_scalars(r.to_bytes(), (-*s.as_ref()).to_bytes())
                            .unwrap();
                        assert!(high.normalize_s().is_some());
                        high.to_der().as_bytes().to_vec()
                    }
                    1 => signature.to_bytes().to_vec(),
                    2 => der(alternate.sign(input.text())),
                    _ => {
                        assert_ne!(input.text(), earlier_bytes);
                        der(software.sign(&earlier_bytes))
                    }
                })
            }));
        assert_eq!(
            rules.signing_finished(&fixture.current(), result).err(),
            Some(Refusal::UnverifiedSignature),
            "invalid signature control {mode}"
        );
    }
    let failed = allow(&mut rules, &fixture, &opening)
        .run(&TestSigner(|_: SigningInput<'_>| Err(SignError::Failed)));
    assert_eq!(
        rules.signing_finished(&fixture.current(), failed).err(),
        Some(Refusal::Signing(SignError::Failed))
    );
    let valid =
        allow(&mut rules, &fixture, &opening).run(&TestSigner(|input: SigningInput<'_>| {
            Ok(der(software.sign(input.text())))
        }));
    assert!(rules.signing_finished(&fixture.current(), valid).is_ok());
}

#[test]
fn rsa_fingerprints_the_full_windows_spki_and_verifies_the_grant_signature() {
    let public =
        include_bytes!("../../../../../fixtures/claustrum-vault-app-approval-v2/public.spki");
    let private =
        include_bytes!("../../../../../fixtures/claustrum-vault-app-approval-v2/key.pkcs8");
    let key = ApprovalKey::from_public(ApprovalPublicKey::Rsa(public)).unwrap();
    assert_eq!(key.public().len(), 294);
    let expected = "8c05934853568af562c16fe6ab8b2d33dfe58303d63144531b6517a396f7fa00";
    assert_eq!(hex::encode(key.fingerprint()), expected);
    assert_ne!(hex::encode(Sha256::digest(&public[24..])), expected);

    let mut fixture = Fixture::new(0, false);
    fixture.register_key(key);
    let mut rules = Rules::default();
    let opening = fixture.open(&mut rules, OWNER);
    let result =
        allow(&mut rules, &fixture, &opening).run(&TestSigner(|input: SigningInput<'_>| {
            let bytes: Value = serde_json::from_slice(input.text()).unwrap();
            assert_eq!(bytes["signer"]["fingerprint"], expected);
            let mut signature = vec![0; 256];
            ring::signature::RsaKeyPair::from_pkcs8(private)
                .unwrap()
                .sign(
                    &ring::signature::RSA_PKCS1_SHA256,
                    &ring::rand::SystemRandom::new(),
                    input.text(),
                    &mut signature,
                )
                .unwrap();
            Ok(signature)
        }));
    let request = rules.signing_finished(&fixture.current(), result).unwrap();
    assert_eq!(request.params()["grantSignature"]["signer"], expected);
}

#[test]
fn the_served_plexus_control_never_reaches_a_signing_job_or_request() {
    let mut fixture = Fixture::new(0, true);
    let record = fixture.example["old_watch"]["items"][1]["card"].clone();
    assert_eq!(record["requesterLabel"], "reserved:plexus");
    let id = record["elicitationId"].as_str().unwrap().to_owned();
    fixture.list_record(record);
    assert!(fixture.approvals.cards[&id].grant_review().is_some());
    assert_eq!(
        Rules::default().open(&fixture.current(), OWNER, &id).err(),
        Some(Refusal::Unavailable)
    );
}
