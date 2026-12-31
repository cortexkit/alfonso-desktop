//! One press on an automation's card: one text for all its keys and
//! connections, the vault first and Approvals only after its yes.

use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    future::poll_fn,
    sync::atomic::AtomicU64,
    task::Poll,
};

use p256::ecdsa::{Signature, SigningKey, signature::Signer as _};
use tokio::sync::oneshot;

use super::signing_tests::{TestSigner, canonical, der, software_p256};
use super::*;
use crate::wire::{
    conn::{CancelWrite, PairedFailure},
    vault_cards::{SignedReply, signed_reply},
};

mod issued;
mod under_way_tests;

/// When the recorded cards were filed and answered.
const FILED: i64 = 1_800_000_000_000;

type Reply = Result<Vec<u8>, PairedError>;

fn book(card: &str) -> Value {
    let text = match card {
        "two-keys" => fixture!("flow-install-grants-v2.3/two-keys.json"),
        "two-keys-and-connection" => {
            fixture!("flow-install-grants-v2.3/two-keys-and-connection.json")
        }
        "one-key" => fixture!("flow-install-grants-v2.3/one-key.json"),
        "one-key-and-connection" => {
            fixture!("flow-install-grants-v2.3/one-key-and-connection.json")
        }
        "real-mixed-flow-and-connection" => {
            fixture!("flow-install-grants-v2.3/real-mixed-flow-and-connection.json")
        }
        "real-two-keys" => fixture!("flow-install-grants-v2.3/real-two-keys.json"),
        "signing-input" => fixture!("flow-install-grants-v2.3/signing-input.json"),
        "rsa-answer" => fixture!("flow-install-grants-v2.3/rsa-answer.json"),
        "refusals" => fixture!("flow-install-grants-v2.3/refusals.json"),
        "member" => fixture!("flow-install-grants-v2.3/signature-list-member.json"),
        "permission-member" => fixture!("grant-card-batch-v2.1-pretag/signature-list-member.json"),
        "vault" => fixture!("secret-approve-digests-v1/cases.json"),
        _ => fixture!("flow-install-grants-v1.6/fleet-connect-only.json"),
    };
    serde_json::from_str(text).unwrap()
}

fn served(card: &str) -> Value {
    book(card)["get"]["reply"].take()
}

fn connections_alone() -> Value {
    book("connections")["routes"]["local-desktop"]["get"]["reply"]["result"].take()
}

fn b64(value: &Value) -> Vec<u8> {
    URL_SAFE_NO_PAD.decode(value.as_str().unwrap()).unwrap()
}

/// `record` listed on the paired computer, with no key registered there.
fn listed_over(record: Value, routes: Routes) -> Fixture {
    let mut fixture = Fixture::with_routes(0, false, routes);
    fixture.id = record["elicitationId"].as_str().unwrap().into();
    fixture.list_record(record);
    fixture
}

fn listed(record: Value) -> Fixture {
    listed_over(record, Routes::default())
}

fn opened(rules: &mut Rules, fixture: &Fixture) -> Opening {
    rules
        .open(&fixture.at(FILED, &Utc), OWNER, &fixture.id)
        .unwrap()
}

fn start(
    rules: &mut Rules,
    current: &Current<'_, Utc>,
    opening: &Opening,
    decision: Decision,
) -> Started {
    let intent = rules.prepare(current, opening, decision).unwrap();
    let (mut gate, now) = pressed(OWNER, &intent);
    rules.start(current, &mut gate, now, intent).unwrap()
}

fn signed(input: &SigningInput<'_>) -> Vec<u8> {
    let key = SigningKey::from_slice(&[42; 32]).unwrap();
    let signature: Signature = key.sign(input.text());
    der(signature)
}

fn allowed(rules: &mut Rules, fixture: &Fixture, opening: &Opening) -> AnswerRequest {
    let current = fixture.at(FILED, &Utc);
    let Started::Sign(job) = start(rules, &current, opening, Decision::Allow) else {
        panic!("this Allow is signed");
    };
    let result = job.run(&TestSigner(|input: SigningInput<'_>| Ok(signed(&input))));
    rules.signing_finished(&current, result).unwrap()
}

fn recorded_key(signing: &Value) -> ApprovalKey {
    let public = b64(&signing["public_key_b64url"]);
    let public = match signing["algorithm"].as_str().unwrap() {
        "p256" => ApprovalPublicKey::P256(public.as_slice().try_into().unwrap()),
        _ => ApprovalPublicKey::Rsa(&public),
    };
    ApprovalKey::from_public(public).unwrap()
}

/// Every recorded device signs the very text this app makes of the card as it
/// is served, once, and its signature gives the recorded call to the vault and
/// the recorded answer to Approvals.
#[test]
fn the_authors_agent_id_decides_nothing_signed_or_sent_for_allow_and_decline() {
    use crate::wire::{Op, consent::card_from_bytes, request};

    let pinned: Value =
        serde_json::from_str(fixture!("basal-flow-install-cards-v1.10/agent.json")).unwrap();
    let v1_10_author = pinned["params"]["flow_install"]["author"].clone();
    let agent_id = v1_10_author["agent_id"].as_str().unwrap();
    assert!(!agent_id.is_empty());

    // Runs the real grant rules for Allow (one signature) and Decline, and
    // returns the exact bytes given to the key store to sign and the exact
    // request bodies `Whole` hands to transport for the vault and Approvals.
    #[derive(Debug, PartialEq, Eq)]
    struct DecisionBytes {
        signed: Vec<Vec<u8>>,
        allow_answer: Vec<u8>,
        allow_vault: Option<Vec<u8>>,
        decline_answer: Vec<u8>,
    }

    fn signed_and_sent(record: &Value) -> DecisionBytes {
        let signer = SigningKey::from_slice(&[42; 32]).unwrap();
        let public = signer.verifying_key().to_encoded_point(false);
        let key = ApprovalKey::from_public(ApprovalPublicKey::P256(
            public.as_bytes().try_into().unwrap(),
        ))
        .unwrap();

        let mut fixture = listed(record.clone());
        fixture.register_key(key);
        let mut rules = Rules::default();
        let opening = opened(&mut rules, &fixture);
        let current = fixture.at(FILED, &Utc);
        let Started::Sign(job) = start(&mut rules, &current, &opening, Decision::Allow) else {
            panic!("Allow on a signed automation card starts a signer job");
        };
        let texts = RefCell::new(Vec::new());
        let result = job.run(&TestSigner(|input: SigningInput<'_>| {
            texts.borrow_mut().push(input.text().to_vec());
            Ok(signed(&input))
        }));
        let allow = rules
            .signing_finished(&current, result)
            .expect("the signature verifies against the registered key");
        let allow_answer = request(Op::ConsentAnswer, allow.params()).2;
        let allow_vault = allow
            .vault_params()
            .map(|params| request(Op::VaultSecretApproveSigned, params).2);

        let mut decline_rules = Rules::default();
        let decline_opening = opened(&mut decline_rules, &fixture);
        let Started::Ready(decline) = start(
            &mut decline_rules,
            &current,
            &decline_opening,
            Decision::Decline,
        ) else {
            panic!("Decline never signs anything");
        };
        let decline_answer = request(Op::ConsentAnswer, decline.params()).2;
        DecisionBytes {
            signed: texts.into_inner(),
            allow_answer,
            allow_vault,
            decline_answer,
        }
    }

    // Both a card of saved keys alone (no vault call) and a card of a saved
    // key and a connection (vault call and Approvals answer).
    for name in ["real-two-keys", "real-mixed-flow-and-connection"] {
        let served = served(name);
        assert_eq!(
            served["flowInstall"]["author"]["scope"], v1_10_author["scope"],
            "{name}: the pinned v1.10 author names this card's scope"
        );

        let mut with_id = served.clone();
        with_id["flowInstall"]["author"] = v1_10_author.clone();
        let mut scope_only = served.clone();
        scope_only["flowInstall"]["author"] = json!({"scope": v1_10_author["scope"].clone()});
        let mut no_author = served.clone();
        no_author["flowInstall"]
            .as_object_mut()
            .unwrap()
            .remove("author");

        // The cards really do differ on `author.agent_id`, as our reader sees.
        let decode = |value: &Value| card_from_bytes(&serde_json::to_vec(value).unwrap()).unwrap();
        assert_eq!(decode(&with_id).author_agent.as_deref(), Some(agent_id));
        assert_eq!(decode(&scope_only).author_agent, None);
        assert_eq!(decode(&no_author).author_agent, None);

        // Everything signed, and everything sent for Allow and Decline, is
        // byte for byte identical across all three.
        let baseline = signed_and_sent(&served);
        assert!(!baseline.signed.is_empty(), "Allow signs text");
        assert!(!baseline.allow_answer.is_empty() && !baseline.decline_answer.is_empty());
        assert_eq!(
            baseline.allow_vault.is_some(),
            name == "real-mixed-flow-and-connection",
            "{name}: the mixed card also sends its signed vault call"
        );
        assert_eq!(signed_and_sent(&with_id), baseline, "{name}: with agent_id");
        assert_eq!(signed_and_sent(&scope_only), baseline, "{name}: scope only");
        assert_eq!(signed_and_sent(&no_author), baseline, "{name}: no author");
    }
}

#[test]
fn the_recorded_cards_give_the_recorded_text_vault_call_and_answer() {
    let signing = book("signing-input");
    let mut checked = 0;
    for (card, question) in [
        ("two-keys", "Approve the automation daily-fetch? (2 keys)"),
        (
            "two-keys-and-connection",
            "Approve the automation daily-fetch? (2 keys, 1 connection)",
        ),
        (
            "one-key-and-connection",
            "Approve the automation daily-fetch? (1 key, 1 connection)",
        ),
        // As Automations really files an install.
        (
            "real-mixed-flow-and-connection",
            "Approve the automation daily-fetch? (1 key, 1 connection)",
        ),
        (
            "real-two-keys",
            "Approve the automation daily-fetch? (2 keys)",
        ),
    ] {
        let book_of = book(card);
        for (device, signing) in signing[card].as_object().unwrap() {
            let recorded = match device.as_str() {
                "paired-desktop-rsa" => book("rsa-answer")[device].take(),
                _ => book_of["approve"][device].clone(),
            };
            let mut fixture = listed(book_of["get"]["reply"].clone());
            fixture.register_key(recorded_key(signing));
            let current = fixture.at(FILED, &Utc);
            let mut rules = Rules::default();
            let opening = opened(&mut rules, &fixture);
            let Started::Sign(job) = start(&mut rules, &current, &opening, Decision::Allow) else {
                panic!("this Allow is signed");
            };
            let asked = Cell::new(0);
            let result = job.run(&TestSigner(|input: SigningInput<'_>| {
                asked.set(asked.get() + 1);
                assert_eq!(input.confirmation().summary(), question);
                assert_eq!(
                    String::from_utf8_lossy(input.text()),
                    String::from_utf8_lossy(&b64(&signing["text_b64url"])),
                    "{card} on {device}"
                );
                Ok(b64(&signing["signature_b64url"]))
            }));
            assert_eq!(asked.get(), 1, "one signature for the whole card");
            let request = rules.signing_finished(&current, result).unwrap();
            assert_eq!(
                canonical(request.params()),
                canonical(&recorded["answer"]["params"]),
                "{card} on {device}"
            );
            match recorded.get("vault_part").filter(|part| !part.is_null()) {
                Some(part) => assert_eq!(
                    canonical(request.vault_params().unwrap()),
                    canonical(&part["call"]["params"]),
                    "{card} on {device}"
                ),
                None => assert_eq!(request.vault_params(), None, "{card} on {device}"),
            }
            checked += 1;
        }
    }
    assert_eq!(checked, 16);
}

#[test]
fn a_paired_vault_envelope_and_a_shared_record_keep_separate_clocks() {
    use crate::wire::consent::served_time::Reading;
    use sha2::{Digest, Sha256};

    let vault_now = FILED + 5_000;
    let sign = |name, skew| {
        let card = served(name);
        let mut fixture = listed(card.clone());
        let _ = software_p256(&mut fixture);
        let clock = &mut fixture.approvals;
        if skew != 0 {
            let reading = Reading::for_tests(vault_now, Instant::now());
            assert!(clock.learn_clock(Some(COMPUTER), Some(reading), vault_now + skew));
        }
        let local_now = clock.clock_on(Some(COMPUTER)).our_time(vault_now);
        let current = fixture.at(local_now, &Utc);
        let mut rules = Rules::default();
        let opening = rules.open(&current, OWNER, &fixture.id).unwrap();
        let Started::Sign(job) = start(&mut rules, &current, &opening, Decision::Allow) else {
            panic!("the paired card signs");
        };
        let signed = job.run(&TestSigner(|input: SigningInput<'_>| Ok(signed(&input))));
        rules.signing_finished(&current, signed).unwrap()
    };

    for skew in [-600_000, 600_000] {
        let card = "one-key-and-connection";
        let served = served(card);
        let record = served["flowInstall"]["secrets"]
            .as_array()
            .unwrap()
            .iter()
            .find_map(|item| item.get("grant"))
            .unwrap();
        let record = b64(&record["record_b64url"]);
        let fields: Value = serde_json::from_slice(&record).unwrap();
        assert_eq!(fields["issued_at_ms"], FILED);

        let mixed = sign(card, skew);
        let vault = mixed.vault_params().unwrap();
        let envelope = b64(&vault["envelope_b64url"]);
        let fields: Value = serde_json::from_slice(&envelope).unwrap();
        assert_eq!(fields["issued_at_ms"], vault_now);
        assert_eq!(
            fields["grant_expires_at_ms"], 0,
            "version grants have no timed end"
        );
        let mut digests = [record, envelope].map(|bytes| hex::encode(Sha256::digest(bytes)));
        digests.sort_unstable();
        assert_eq!(vault["digests"], json!(digests));
        assert_eq!(
            mixed.params()["grantListSignature"]["digests"],
            json!(digests)
        );

        let keys = sign("one-key", skew);
        assert!(keys.vault_params().is_none());
        assert_eq!(keys.params(), sign("one-key", 0).params());
    }
}

/// A card with one key is signed and answered as one record always was.
#[test]
fn one_key_keeps_the_form_it_had() {
    let book_of = book("one-key");
    for (device, recorded) in book_of["approve"].as_object().unwrap() {
        let mut fixture = listed(book_of["get"]["reply"].clone());
        let _ = software_p256(&mut fixture);
        let mut rules = Rules::default();
        let opening = opened(&mut rules, &fixture);
        let request = allowed(&mut rules, &fixture, &opening);
        assert_eq!(request.vault_params(), None);
        let mut expected = recorded["answer"]["params"].clone();
        let ours = &request.params()["grantSignatures"][0];
        let theirs = &mut expected["grantSignatures"][0];
        assert!(theirs["signer"].is_string(), "{device}");
        // The same members in the same places: only who signed is ours.
        theirs["signer"] = ours["signer"].clone();
        theirs["signature_b64url"] = ours["signature_b64url"].clone();
        assert_eq!(
            canonical(request.params()),
            canonical(&expected),
            "{device}"
        );
    }
}

#[test]
fn decline_signs_and_asks_nothing_and_is_the_recorded_answer() {
    for card in [
        "one-key",
        "two-keys",
        "two-keys-and-connection",
        "one-key-and-connection",
        "real-mixed-flow-and-connection",
        "real-two-keys",
    ] {
        let fixture = listed(served(card));
        let mut rules = Rules::default();
        let opening = opened(&mut rules, &fixture);
        let current = fixture.at(FILED, &Utc);
        let Started::Ready(request) = start(&mut rules, &current, &opening, Decision::Decline)
        else {
            panic!("Decline must not create a signing job");
        };
        assert_eq!(request.vault_params(), None);
        assert_eq!(
            canonical(request.params()),
            canonical(&book(card)["decline"]["answer"]["params"]),
            "{card}"
        );
    }
}

/// None of the answers Approvals refused is one this app makes.
#[test]
fn no_recorded_refusal_is_an_answer_this_app_makes() {
    let mut made = Vec::new();
    for card in [
        "two-keys",
        "two-keys-and-connection",
        "one-key-and-connection",
    ] {
        for recorded in book(card)["approve"].as_object().unwrap().values() {
            made.push(canonical(&recorded["answer"]["params"]));
        }
    }
    let refusals = book("refusals");
    let refusals = refusals.as_object().unwrap();
    assert!(refusals.len() > 15);
    for (case, exchange) in refusals {
        assert!(!made.contains(&canonical(&exchange["params"])), "{case}");
        assert!(exchange["error"]["code"].is_string(), "{case}");
    }
}

/// Approvals says on the card whether one signature is taken there. Without
/// its yes, a card with several things to sign can only be declined.
#[test]
fn the_recorded_member_decides_whether_allow_is_offered() {
    for (samples, choice) in [("member", "install"), ("permission-member", "approve")] {
        let cases = book(samples);
        for (case, allows) in [
            ("everything-up-to-date", true),
            ("vault-too-old", false),
            ("connected-devices-too-old", false),
            ("module-list-unreadable", false),
            ("one-signed-thing", true),
        ] {
            let record = cases[case]["get"]["reply"].clone();
            assert_eq!(record["state"], "pending");
            let alone = case == "one-signed-thing";
            assert_eq!(record.get("signatureList").is_none(), alone);
            let mut fixture = listed(record);
            let _ = software_p256(&mut fixture);
            let mut rules = Rules::default();
            let opening = opened(&mut rules, &fixture);
            let current = fixture.at(FILED, &Utc);
            let offered = rules.prepare(&current, &opening, Decision::Allow).is_ok();
            assert_eq!(offered, allows, "{samples}: {case}");
            assert_eq!(rules.needs_update(&current, &opening), !allows, "{case}");
            assert!(rules.prepare(&current, &opening, Decision::Decline).is_ok());
            if allows {
                let request = allowed(&mut rules, &fixture, &opening);
                assert_eq!(request.params()["choiceId"], choice);
            }
        }
        let settled = &cases["settled"]["get"]["reply"];
        assert!(settled.get("signatureList").is_none());
        let fixture = listed(settled.clone());
        assert!(
            Rules::default()
                .open(&fixture.at(FILED, &Utc), OWNER, &fixture.id)
                .is_err(),
            "a settled card takes no answer"
        );
    }
}

/// Every entry of the card changed, removed or doubled once the person has
/// pressed: nothing can be sent.
#[test]
fn an_entry_changed_removed_or_doubled_after_the_press_ends_it() {
    for index in 0..3 {
        for change in ["changed", "removed", "doubled"] {
            let mut fixture = listed(served("two-keys-and-connection"));
            let _ = software_p256(&mut fixture);
            let mut rules = Rules::default();
            let opening = opened(&mut rules, &fixture);
            let current = fixture.at(FILED, &Utc);
            let Started::Sign(job) = start(&mut rules, &current, &opening, Decision::Allow) else {
                panic!("this Allow is signed");
            };
            let result = job.run(&TestSigner(|input: SigningInput<'_>| Ok(signed(&input))));
            let mut now = served("two-keys-and-connection");
            let entries = now["flowInstall"]["secrets"].as_array_mut().unwrap();
            match change {
                "changed" => {
                    let entry = &mut entries[index];
                    let (bytes, member) = if entry.get("grant").is_some() {
                        (&mut entry["grant"]["record_b64url"], "deliver_until_ms")
                    } else {
                        (&mut entry["statement_b64url"], "request_expires_at_ms")
                    };
                    let mut value: Value = serde_json::from_slice(&b64(bytes)).unwrap();
                    value[member] = json!(value[member].as_i64().unwrap() + 1);
                    *bytes = URL_SAFE_NO_PAD.encode(canonical(&value)).into();
                }
                "removed" => {
                    entries.remove(index);
                }
                _ => entries.push(entries[index].clone()),
            }
            fixture.list_record(now);
            assert_eq!(
                rules
                    .signing_finished(&fixture.at(FILED, &Utc), result)
                    .err(),
                Some(Refusal::Unavailable),
                "entry {index} {change}"
            );
        }
    }
}

/// The vault's own replies to a signed approval, from each of its routes, are
/// read as what they say: the grant, or a refusal with its code.
#[test]
fn every_recorded_vault_reply_is_a_grant_or_the_refusal_it_names() {
    let cases = book("vault");
    let mut granted = 0;
    let mut refused = 0;
    for case in cases["cases"].as_array().unwrap() {
        let name = case["case"].as_str().unwrap();
        let statement: Value = serde_json::from_slice(&b64(&case["statement_b64url"])).unwrap();
        let request = statement["request_id"].as_str().unwrap().to_owned();
        if case["reply_frame_type"] == "error" {
            assert_eq!(case["reply"]["code"], "invalid_params", "{name}");
            refused += 1;
            continue;
        }
        let body = serde_json::to_vec(&case["reply"]).unwrap();
        let read = signed_reply(std::slice::from_ref(&request), &body);
        if name.contains("list_of_2") || name.contains("list_of_32") {
            assert_eq!(read, SignedReply::Granted, "{name}");
            granted += 1;
        } else {
            let code = if name.ends_with("removed_key") {
                "pairing_revoked"
            } else {
                "approval_invalid"
            };
            assert_eq!(read, SignedReply::Refused(code.into()), "{name}");
            refused += 1;
        }
        // A grant of another request, or of only some, is no yes to this one.
        assert_ne!(
            signed_reply(&["another".into()], &body),
            SignedReply::Granted
        );
        assert_ne!(
            signed_reply(&[request, "another".into()], &body),
            SignedReply::Granted
        );
    }
    assert_eq!((granted, refused), (9, 26));
}

/// `signature` in the one of its two valid forms that this app sends. The
/// recording program kept whichever its library gave.
fn low_s(signature: Vec<u8>) -> Vec<u8> {
    match Signature::from_der(&signature) {
        Ok(signature) => der(signature),
        Err(_) => signature,
    }
}

/// The text this app makes for a list is the one the vault verified, for each
/// of the recorded devices and for lists of two and of thirty-two.
#[test]
fn the_vaults_recorded_lists_are_the_text_this_app_would_sign() {
    use cortexkit_fleet_records::{Signer, list_signing_input};
    let cases = book("vault");
    let mut checked = 0;
    for case in cases["cases"].as_array().unwrap() {
        let name = case["case"].as_str().unwrap();
        if !(name.ends_with("list_of_2") || name.ends_with("list_of_32")) {
            continue;
        }
        let params = &case["request"]["params"];
        let digests: Vec<String> = serde_json::from_value(params["digests"].clone()).unwrap();
        let envelope = b64(&params["envelope_b64url"]);
        assert!(digests.contains(&crate::wire::upload::sha256(&envelope)));
        let device = &cases["devices"][case["route"].as_str().unwrap()];
        let signer = Signer::Device {
            fingerprint: device["fingerprint"].as_str().unwrap().into(),
        };
        let text = list_signing_input(&digests, &signer).unwrap();
        assert_eq!(
            String::from_utf8(text.clone()).unwrap(),
            case["signed_text"]
        );
        let public = b64(&device["public_key_b64url"]);
        let public = match device["algorithm"].as_str().unwrap() {
            "P-256" => ApprovalPublicKey::P256(public.as_slice().try_into().unwrap()),
            _ => ApprovalPublicKey::Rsa(&public),
        };
        let key = ApprovalKey::from_public(public).unwrap();
        assert!(
            key.verify(&text, &low_s(b64(&params["signature_b64url"]))),
            "{name}"
        );
        checked += 1;
    }
    assert_eq!(checked, 6);
}

/// This computer's own list, whose vault takes no signature over an envelope
/// alone.
struct HereToo(Routes, Arc<AtomicU64>);

impl LiveRoutes for HereToo {
    fn here(&self) -> Option<LiveRoute> {
        Some(LiveRoute::test_here(COMPUTER, &self.1))
    }

    fn paired(&self, computer: &str) -> Option<LiveRoute> {
        self.0.paired(computer)
    }
}

/// Connections alone: a paired computer's vault takes the signed envelope by
/// itself. On this computer nothing is signed, no key is needed, and the vault
/// asks the person itself about the unsigned envelope.
#[test]
fn connections_alone_are_signed_for_a_paired_computer_and_asked_by_the_vault_here() {
    let mut fixture = listed(connections_alone());
    let mut rules = Rules::default();
    let opening = opened(&mut rules, &fixture);
    assert!(
        rules
            .prepare(&fixture.at(FILED, &Utc), &opening, Decision::Allow)
            .is_err(),
        "a paired computer needs the registered key"
    );
    let _ = software_p256(&mut fixture);
    let request = allowed(&mut rules, &fixture, &opening);
    let vault = request.vault_params().unwrap();
    assert_eq!(
        vault.as_object().unwrap().keys().collect::<Vec<_>>(),
        ["envelope_b64url", "signature_b64url"]
    );
    let plain = json!({
        "elicitationId": fixture.id,
        "choiceId": fixture.card().signable().unwrap().allow_choice(),
        "clientFeatures": [
            "secret-use-approval",
            "flow-install-entry-statements",
            "flow-install-fleet-statements",
        ],
    });
    assert_eq!(*request.params(), plain);
    drop(request);

    let mut approvals = Approvals::default();
    let routes = HereToo(Routes::default(), Arc::new(AtomicU64::new(1)));
    let registration = Registration::new(missing_keys());
    let route = routes.here().unwrap();
    let body = serde_json::to_vec(&json!({"result": {"records": [connections_alone()]}})).unwrap();
    approvals.list_for_test(&route, &body, &routes, &registration);
    let current = Current {
        approvals: &approvals,
        registration: &registration,
        routes: &routes,
        zone: &Utc,
        now_ms: FILED,
    };
    let mut rules = Rules::default();
    let opening = rules.open(&current, OWNER, &fixture.id).unwrap();
    assert!(matches!(
        rules.setup_readiness(&current, &opening),
        SetupReadiness::Registered
    ));
    let intent = rules.prepare(&current, &opening, Decision::Allow).unwrap();
    assert!(intent.allow_registration().is_none());
    drop(intent);
    let Started::Ready(request) = start(&mut rules, &current, &opening, Decision::Allow) else {
        panic!("this computer's own vault asks, so nothing is signed here");
    };
    assert_eq!(*request.params(), plain);
    let vault = request.vault_params().unwrap();
    assert_eq!(vault["card_ref"], fixture.id);
    assert!(vault.get("signature_b64url").is_none() && vault.get("digests").is_none());
    let envelope: Value = serde_json::from_slice(&b64(&vault["envelope_b64url"])).unwrap();
    let member = fixture
        .card()
        .signable()
        .unwrap()
        .automation_review()
        .unwrap();
    assert_eq!(
        Some(envelope["device_fingerprint"].as_str().unwrap()),
        member.member_fingerprint.as_deref()
    );
    assert_eq!(envelope["duration"], "version");
    assert_eq!(envelope["items"].as_array().unwrap().len(), 1);
}

/// A computer that answers each write with the next queued reply, or leaves it
/// waiting for the test to answer.
#[derive(Default)]
struct Computer {
    calls: Mutex<Vec<(&'static str, Value)>>,
    replies: Mutex<VecDeque<oneshot::Receiver<Reply>>>,
    /// What each read of the card gives, in order.
    reads: Mutex<VecDeque<Reply>>,
    cancels: Mutex<Vec<CancelWrite>>,
}

impl PairedLink for Computer {
    fn call(&self, _: &'static str, _: Vec<u8>, _: Duration) -> PairedFuture<'_, Reply> {
        let reply = self.reads.lock().unwrap().pop_front();
        let reply = reply.expect("an unexpected read of the card");
        Box::pin(async move { reply })
    }

    fn change<'a>(
        &'a self,
        module: &'static str,
        _: crate::wire::ChangeOrder,
        head: Vec<u8>,
        _: Option<Vec<u8>>,
        _: Duration,
        cancel: &'a CancelWrite,
    ) -> PairedFuture<'a, Reply> {
        let body = serde_json::from_slice(&head).unwrap();
        self.calls.lock().unwrap().push((module, body));
        self.cancels.lock().unwrap().push(cancel.clone());
        let reply = self.replies.lock().unwrap().pop_front();
        let reply = reply.expect("an unexpected write");
        Box::pin(async move { reply.await.unwrap() })
    }

    fn watch(
        &self,
        _: &'static str,
        _: &'static str,
        _: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
        panic!("an answer must not open a watch")
    }
}

impl Computer {
    fn next(&self) -> oneshot::Sender<Reply> {
        let (sender, receiver) = oneshot::channel();
        self.replies.lock().unwrap().push_back(receiver);
        sender
    }

    fn answers(&self, reply: Reply) {
        let _ = self.next().send(reply);
    }

    fn modules(&self) -> Vec<&'static str> {
        let calls = self.calls.lock().unwrap();
        calls.iter().map(|(module, _)| *module).collect()
    }
}

fn computer() -> (Arc<Computer>, Routes) {
    let link = Arc::new(Computer::default());
    let routes = Routes(Conn::Paired {
        fingerprint: COMPUTER.into(),
        name: None,
        link: link.clone(),
    });
    (link, routes)
}

fn vault_says(outcome: Value) -> Reply {
    Ok(serde_json::to_vec(&json!({"result": outcome})).unwrap())
}

fn grants() -> Reply {
    let request = "01MCC5RM000000000000000001";
    vault_says(json!({"results": [{"request_id": request, "outcome": "granted"}]}))
}

fn lost() -> Reply {
    Err(PairedError::Failed(PairedFailure::CannotBeReached))
}

/// The recorded reply to an approval, answered by this very device.
fn accepted(fixture: &Fixture) -> Reply {
    let mut reply =
        book("two-keys-and-connection")["approve"]["paired-desktop"]["answer"]["reply"].take();
    let pairing = fixture.registration.pairing_identity(COMPUTER).unwrap();
    assert!(
        reply["elicitation"].get("signatureList").is_none(),
        "an answered card never says it, which is no word against it"
    );
    reply["elicitation"]["answeredDevice"] = json!(pairing.device_fingerprint());
    vault_says(reply)
}

fn live(fixture: &Fixture) -> SendContext<'_, Utc> {
    SendContext {
        approvals: &fixture.approvals,
        registration: &fixture.registration,
        routes: &fixture.routes,
        zone: &Utc,
    }
}

/// Presses Allow on the card with two keys and a connection and hands the
/// signed answer over.
async fn sent(fixture: &Fixture, rules: &mut Rules, opening: &Opening) -> Handoff {
    let request = allowed(rules, fixture, opening);
    let conn = fixture.routes.0.clone();
    let pending = rules
        .dispatch(&live(fixture), || FILED, conn, request)
        .unwrap();
    let mut pending = Some(pending);
    poll_fn(|cx| {
        let pending = pending.take().unwrap();
        Poll::Ready(rules.handoff(&live(fixture), || FILED, pending, cx))
    })
    .await
}

async fn again(fixture: &Fixture, rules: &mut Rules) -> Option<AnswerOutcome> {
    let conn = fixture.routes.0.clone();
    let handoff = poll_fn(|cx| {
        let resent = rules.resend(
            &live(fixture),
            || FILED,
            conn.clone(),
            (COMPUTER, &fixture.id),
            cx,
        );
        Poll::Ready(resent.map(|(_, handoff)| handoff))
    })
    .await?;
    Some(finished(handoff).await)
}

async fn finished(handoff: Handoff) -> AnswerOutcome {
    match handoff {
        Handoff::Complete(outcome) => outcome,
        Handoff::Pending(rest) => rest.await,
    }
}

fn keyed(routes: Routes) -> Fixture {
    let mut fixture = listed_over(served("two-keys-and-connection"), routes);
    let _ = software_p256(&mut fixture);
    fixture
}

fn phase(rules: &Rules, fixture: &Fixture) -> Option<SlotPhase> {
    rules.slot_phase(COMPUTER, &fixture.id)
}

#[tokio::test]
async fn the_vault_is_asked_first_and_approvals_only_after_its_yes() {
    let (link, routes) = computer();
    let fixture = keyed(routes);
    let mut rules = Rules::default();
    let opening = opened(&mut rules, &fixture);
    let vault = link.next();
    link.answers(accepted(&fixture));
    let Handoff::Pending(rest) = sent(&fixture, &mut rules, &opening).await else {
        panic!("the vault hasn't answered");
    };
    assert_eq!(link.modules(), ["claustrum"], "nothing before its yes");
    vault.send(grants()).unwrap();
    assert_eq!(rest.await, AnswerOutcome::Accepted);
    assert_eq!(link.modules(), ["claustrum", "cingulate"]);
    let calls = link.calls.lock().unwrap();
    let (vault, answer) = (&calls[0].1, &calls[1].1);
    assert_eq!(vault["method"], "secret.approve");
    assert_eq!(answer["method"], "consent.answer");
    let list = &answer["params"]["grantListSignature"];
    assert_eq!(vault["params"]["digests"], list["digests"]);
    assert_eq!(
        vault["params"]["signature_b64url"],
        list["signature_b64url"]
    );
    assert_eq!(phase(&rules, &fixture), Some(SlotPhase::Settled));
}

/// The vault's no, whichever way it says it, ends the press with its reason.
/// Nothing goes to Approvals and the next press asks again.
#[tokio::test]
async fn a_refusal_of_the_vault_stops_before_approvals_and_the_card_stays() {
    let request = "01MCC5RM000000000000000001";
    let error = |code: &str| json!({"error": {"class": "permanent", "code": code}});
    for (reply, words) in [
        (
            vault_says(error("approval_invalid")),
            "Nothing was allowed. The vault refused this approval.",
        ),
        (
            vault_says(json!({"results": [
                {"request_id": request, "outcome": "refused", "code": "pairing_revoked"}
            ]})),
            "Nothing was allowed. The vault refused this approval.",
        ),
        (
            vault_says(json!({"results": [
                {"request_id": request, "outcome": "refused", "code": "superseded"}
            ]})),
            "Nothing was allowed. A newer request has replaced this one.",
        ),
        (
            vault_says(json!({"error": {"class": "transient", "code": "busy"}})),
            crate::wire::BUSY_WRITE,
        ),
    ] {
        let (link, routes) = computer();
        let fixture = keyed(routes);
        let mut rules = Rules::default();
        let opening = opened(&mut rules, &fixture);
        link.answers(reply);
        let handoff = sent(&fixture, &mut rules, &opening).await;
        assert_eq!(finished(handoff).await, AnswerOutcome::VaultRefused(words));
        assert_eq!(link.modules(), ["claustrum"]);
        assert_eq!(phase(&rules, &fixture), Some(SlotPhase::Free));
        assert!(rules.holds(&opening));
        assert!(
            rules
                .prepare(&fixture.at(FILED, &Utc), &opening, Decision::Allow)
                .is_ok()
        );
    }
}

/// A vault refusal carrying `detail.reason` `"vault_hold"` is its own outcome:
/// nothing goes to Approvals, the slot is freed for a press rather than held
/// unfinished for Check again or automatic recovery, and the vault isn't
/// asked again until the person presses. A refusal without that reason keeps
/// the outcomes it had.
#[tokio::test]
async fn a_held_vault_refusal_is_its_own_outcome_and_unheld_ones_stay_as_they_were() {
    fn refused_body(value: &Value) -> Reply {
        Err(PairedError::Refused {
            code: value["code"].as_str().unwrap().into(),
            message: value["message"].as_str().unwrap().into(),
            detail: value.get("detail").filter(|d| !d.is_null()).cloned(),
        })
    }

    let approver: Value =
        serde_json::from_str(fixture!("callosum-desktop-approver-v2.6/cases.json")).unwrap();
    let from_approver: Value =
        serde_json::from_str(approver["vault_hold"]["held"]["reply"].as_str().unwrap()).unwrap();
    let ops: Value = serde_json::from_str(fixture!("remote-pairing-ops-v2/ops.json")).unwrap();
    let from_ops = ops["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["id"] == "vault-hold-dispatch-refused")
        .unwrap()["outcome"]["error"]
        .clone();

    // Both recorded refusals with the reason, each once per fresh card.
    for value in [from_approver, from_ops] {
        let (link, routes) = computer();
        let fixture = keyed(routes);
        let mut rules = Rules::default();
        let opening = opened(&mut rules, &fixture);
        link.answers(refused_body(&value));
        let handoff = sent(&fixture, &mut rules, &opening).await;
        assert_eq!(finished(handoff).await, AnswerOutcome::VaultHeld);
        assert_eq!(link.modules(), ["claustrum"], "nothing goes to Approvals");
        assert_eq!(phase(&rules, &fixture), Some(SlotPhase::Free));
        assert!(rules.holds(&opening));
        assert!(
            rules
                .prepare(&fixture.at(FILED, &Utc), &opening, Decision::Allow)
                .is_ok(),
            "Allow can be pressed again"
        );
        tokio::task::yield_now().await;
        assert_eq!(link.modules(), ["claustrum"], "not asked again by itself");
    }

    // Without the reason: `Module` stays the generic vault refusal and
    // `NotSent` (what a plain `fed_not_exposed` verdict becomes) stays NotSent.
    for (reply, expected) in [
        (
            refused_body(&json!({"code": "fed_not_exposed", "message": "not exposed"})),
            AnswerOutcome::VaultRefused("Nothing was allowed. The vault refused this approval."),
        ),
        (
            Err(PairedError::NotSent(PairedFailure::CannotBeReached)),
            AnswerOutcome::NotSent,
        ),
    ] {
        let (link, routes) = computer();
        let fixture = keyed(routes);
        let mut rules = Rules::default();
        let opening = opened(&mut rules, &fixture);
        link.answers(reply);
        let handoff = sent(&fixture, &mut rules, &opening).await;
        assert_eq!(finished(handoff).await, expected);
        assert_eq!(link.modules(), ["claustrum"]);
        assert_eq!(phase(&rules, &fixture), Some(SlotPhase::Free));
    }
}

/// When the vault's reply is lost, nothing goes again until the person asks.
/// Then exactly the same bytes go, also over a new connection to the same
/// computer, and nobody is asked for another signature.
#[tokio::test]
async fn a_lost_vault_reply_waits_for_a_press_and_sends_the_same_bytes() {
    for reconnected in [false, true] {
        let (link, routes) = computer();
        let mut fixture = keyed(routes);
        let mut rules = Rules::default();
        let opening = opened(&mut rules, &fixture);
        link.answers(lost());
        let handoff = sent(&fixture, &mut rules, &opening).await;
        assert_eq!(finished(handoff).await, AnswerOutcome::Unknown);
        assert_eq!(link.modules(), ["claustrum"], "nothing again by itself");
        assert_eq!(phase(&rules, &fixture), Some(SlotPhase::Unfinished));
        let first = link.calls.lock().unwrap()[0].1.clone();

        let link = if reconnected {
            let (new, routes) = computer();
            fixture.routes = routes;
            let _ = software_p256(&mut fixture);
            fixture.list_record(served("two-keys-and-connection"));
            new
        } else {
            link.calls.lock().unwrap().clear();
            link
        };
        // Busy, or lost once more: still not known, and still to be asked.
        for reply in [
            lost(),
            vault_says(json!({"error": {"class": "transient", "code": "busy"}})),
            Err(PairedError::NotSent(PairedFailure::CannotBeReached)),
        ] {
            link.answers(reply);
            assert_eq!(
                again(&fixture, &mut rules).await,
                Some(AnswerOutcome::Unknown)
            );
            assert_eq!(phase(&rules, &fixture), Some(SlotPhase::Unfinished));
        }
        link.answers(grants());
        link.answers(accepted(&fixture));
        assert_eq!(
            again(&fixture, &mut rules).await,
            Some(AnswerOutcome::Accepted)
        );
        assert_eq!(
            link.modules(),
            [
                "claustrum",
                "claustrum",
                "claustrum",
                "claustrum",
                "cingulate"
            ]
        );
        for (_, call) in &link.calls.lock().unwrap()[..4] {
            assert_eq!(*call, first, "the very same request");
        }
        assert_eq!(phase(&rules, &fixture), Some(SlotPhase::Settled));
        assert_eq!(
            again(&fixture, &mut rules).await,
            None,
            "and only while open"
        );
    }
}

/// A card that changed since is another request: nothing goes for it.
#[tokio::test]
async fn an_unfinished_answer_never_goes_for_a_changed_card() {
    let (link, routes) = computer();
    let mut fixture = keyed(routes);
    let mut rules = Rules::default();
    let opening = opened(&mut rules, &fixture);
    link.answers(lost());
    let handoff = sent(&fixture, &mut rules, &opening).await;
    assert_eq!(finished(handoff).await, AnswerOutcome::Unknown);
    let mut record = served("two-keys-and-connection");
    let entries = record["flowInstall"]["secrets"].as_array_mut().unwrap();
    entries.pop();
    fixture.list_record(record);
    assert_eq!(again(&fixture, &mut rules).await, None);
    assert_eq!(link.modules(), ["claustrum"]);
}

/// The vault granted, and the answer never left: Check again sends both, and
/// the vault's reply stays its yes.
#[tokio::test]
async fn an_answer_that_never_left_after_the_vaults_yes_goes_with_the_next_press() {
    let (link, routes) = computer();
    let fixture = keyed(routes);
    let mut rules = Rules::default();
    let opening = opened(&mut rules, &fixture);
    link.answers(grants());
    link.answers(Err(PairedError::NotSent(PairedFailure::CannotBeReached)));
    let handoff = sent(&fixture, &mut rules, &opening).await;
    assert_eq!(finished(handoff).await, AnswerOutcome::Unknown);
    assert_eq!(phase(&rules, &fixture), Some(SlotPhase::Unfinished));
    link.answers(grants());
    link.answers(accepted(&fixture));
    assert_eq!(
        again(&fixture, &mut rules).await,
        Some(AnswerOutcome::Accepted)
    );
    assert_eq!(
        link.modules(),
        ["claustrum", "cingulate", "claustrum", "cingulate"]
    );
}

/// Reads the card back once, as the app does by itself after a lost answer.
async fn read_back(fixture: &mut Fixture, rules: &mut Rules) {
    let id = fixture.id.clone();
    let read = rules
        .begin_automatic_status(&mut owners(fixture), FILED, COMPUTER, &id)
        .unwrap();
    let result = read.run().await;
    let applied = rules.status_finished(&mut owners(fixture), FILED, result);
    assert!(applied.is_some());
}

fn owners(fixture: &mut Fixture) -> StatusContext<'_, Utc> {
    StatusContext {
        approvals: &mut fixture.approvals,
        registration: &fixture.registration,
        routes: &fixture.routes,
        zone: &Utc,
    }
}

/// An answer that may have arrived is followed by reading the card back, as
/// for any other card: it isn't sent again by itself. If the card still
/// waits, the vault's grant fits only the same bytes, so a new check would
/// lead nowhere: Check again sends those.
#[tokio::test]
async fn an_answer_lost_after_the_vaults_yes_is_read_back_before_it_can_go_again() {
    let (link, routes) = computer();
    let mut fixture = keyed(routes);
    let mut rules = Rules::default();
    let opening = opened(&mut rules, &fixture);
    link.answers(grants());
    link.answers(lost());
    let handoff = sent(&fixture, &mut rules, &opening).await;
    assert_eq!(finished(handoff).await, AnswerOutcome::Unknown);
    assert_eq!(phase(&rules, &fixture), Some(SlotPhase::Checking));
    assert_eq!(again(&fixture, &mut rules).await, None);
    assert_eq!(link.modules(), ["claustrum", "cingulate"]);
    let waiting = vault_says(served("two-keys-and-connection"));
    link.reads.lock().unwrap().push_back(waiting);
    read_back(&mut fixture, &mut rules).await;
    assert_eq!(phase(&rules, &fixture), Some(SlotPhase::Unfinished));
    assert_eq!(link.modules(), ["claustrum", "cingulate"]);
    link.answers(grants());
    link.answers(accepted(&fixture));
    assert_eq!(
        again(&fixture, &mut rules).await,
        Some(AnswerOutcome::Accepted)
    );
    let calls = link.calls.lock().unwrap();
    assert_eq!(calls.len(), 4);
    assert_eq!((&calls[0], &calls[1]), (&calls[2], &calls[3]));
}

/// The person said yes to exactly this, so closing the window between the
/// vault's yes and the answer doesn't hold the answer back.
#[tokio::test]
async fn closing_the_window_after_the_vault_was_asked_does_not_stop_the_answer() {
    let (link, routes) = computer();
    let fixture = keyed(routes);
    let mut rules = Rules::default();
    let opening = opened(&mut rules, &fixture);
    let vault = link.next();
    link.answers(accepted(&fixture));
    let Handoff::Pending(rest) = sent(&fixture, &mut rules, &opening).await else {
        panic!("the vault hasn't answered");
    };
    drop(opening);
    assert!(link.cancels.lock().unwrap()[0].cancelled());
    vault.send(grants()).unwrap();
    let _ = rest.await;
    assert_eq!(link.modules(), ["claustrum", "cingulate"]);
    assert!(!link.cancels.lock().unwrap()[1].cancelled());
    assert_eq!(phase(&rules, &fixture), Some(SlotPhase::Settled));
}
