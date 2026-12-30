use super::*;
use crate::wire::{
    Op,
    consent::{self, AnswerRequest},
};
use cingulate_statements::Envelope;

const LOCAL: &str =
    include_str!("../../../../fixtures/vault-recovery-transfer-served-v1/local-wins.json");

macro_rules! recording {
    ($set:literal, $name:literal) => {
        include_str!(concat!(
            "../../../../fixtures/vault-recovery-transfer-",
            $set,
            "/",
            $name,
            ".json"
        ))
    };
}

fn case(recording: &str, name: &str) -> Value {
    let value: Value = serde_json::from_str(recording).unwrap();
    value["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["case"] == name)
        .unwrap()
        .clone()
}

fn pending() -> Value {
    case(LOCAL, "get-pending-with-both-full-fingerprints")["reply"].clone()
}

#[test]
fn recovery_transfer_ordinary_answers_can_only_decline() {
    let value = pending();
    let card = consent::card(&value).unwrap();
    assert!(!card.can_grant());
    assert!(AnswerRequest::new(&card, ALLOW, Vec::new()).is_err());
    let no = AnswerRequest::new(&card, DECLINE, Vec::new()).unwrap();
    assert!(!String::from_utf8_lossy(no.body()).contains(FEATURE));
    assert!(
        !consent::features_on(consent::Features {
            settings: true,
            ..Default::default()
        })
        .contains(&FEATURE)
    );
    assert!(
        !crate::wire::answer_history::Query::default()
            .params(None)
            .to_string()
            .contains(FEATURE)
    );
}

#[test]
fn recovery_transfer_local_catalog_capability_does_not_cross_epochs() {
    let mut vault = crate::approval_registration::LocalVault::default();
    assert!(!vault.asks_to_give_recovery_key(Some(1)));
    for (generation, provides) in [(1, vec![]), (2, vec![CAPABILITY]), (3, vec![])] {
        // Hand-built module catalogs for an older vault, a capable vault, and its replacement.
        let list = serde_json::from_value(json!({"op":"catalog.list", "generation": generation, "modules":[{
            "module_id":"claustrum", "nonce_verified":true, "ready":true, "roles":[], "control_ops":[],
            "capabilities":{"provides":provides, "requires":[], "must_never_reach":[]}
        }]})).unwrap();
        vault.observe(1, Some(&list));
        assert_eq!(vault.asks_to_give_recovery_key(Some(1)), generation == 2);
        assert!(!vault.asks_to_give_recovery_key(Some(2)));
    }
}

#[test]
fn recovery_transfer_reads_all_seven_replies_from_the_vault_handler() {
    let vectors = include_str!("../../../../fixtures/recovery-transfer-allow-v1-pretag/cases.json");
    let allowed = case(vectors, "allowed");
    let params = &allowed["request"]["params"];
    let statement = Statement::decode_b64url(params["statement_b64url"].as_str().unwrap()).unwrap();
    let Body::RecoveryTransfer(transfer) = statement.body() else {
        panic!("expected a transfer")
    };
    let mut wrapper = pending();
    let card = &mut wrapper["result"];
    card["vaultRecoveryTransfer"]["statement_b64url"] = params["statement_b64url"].clone();
    card["dedupKey"] = json!(transfer.request_id);
    card["expiresAtMs"] = json!(transfer.expires_at_ms);
    let card = consent::card(&wrapper).unwrap();
    let filing = card.recovery_transfer.unwrap();
    assert_eq!(&filing.vault_params(), params);

    let cases = cases(vectors);
    assert_eq!(cases.len(), 7);
    for vector in cases {
        assert_eq!(
            vector["request"]["method"],
            Op::VaultApproverTransferAllow.name()
        );
        assert_eq!(vector["frame"], "Response");
        let body = serde_json::to_vec(&vector["body"]).unwrap();
        let parsed = filing.vault_answer(Ok(&body));
        let refusal = match vector["case"].as_str().unwrap() {
            "allowed" => {
                let approved = parsed.expect("the vault answered for this filing");
                assert_eq!(
                    Some(approved.signature.as_str()),
                    vector["body"]["result"]["signature_b64url"].as_str()
                );
                assert_eq!(
                    Some(approved.envelope.as_str()),
                    vector["body"]["result"]["envelope_b64url"].as_str()
                );
                continue;
            }
            "declined" => VaultRefusal::Declined,
            "presence-unavailable" => VaultRefusal::CheckUnavailable,
            "approvals-unavailable" => VaultRefusal::ApprovalsUnavailable,
            "another-statement" | "noncanonical-base64url" | "ended-card" => {
                VaultRefusal::TextNotSignable
            }
            name => panic!("unhandled recording {name}"),
        };
        assert_eq!(parsed.err(), Some(refusal), "{}", vector["case"]);
    }
}

#[test]
fn recovery_transfer_uses_the_recorded_envelope_and_its_own_receipt() {
    let value = pending();
    let bytes = serde_json::to_vec(&value).unwrap();
    let card = consent::card_from_bytes(&bytes).unwrap();
    let filing = card.recovery_transfer.as_ref().unwrap();
    let sender = &filing.transfer().sender;
    let receiver = &filing.transfer().receiver;
    assert_eq!(sender.name, receiver.name);
    assert!(filing.pending_here(&card, "9a1b770246dc582398a10d395abc782d"));
    assert!(!filing.pending_here(&card, "cc397b399340c1ac6b296d735abc782d"));
    let (from, to) = filing.transfer().short_ids();
    assert_eq!(from, "9a1b770246dc582398a10d395abc782d");
    assert_eq!(to, "cc397b399340c1ac6b296d735abc782d");

    let at = Instant::now();
    let reading = served_time::Reading::of_card(&bytes, at);
    let answer = case(LOCAL, "local-allow-wins");
    let params = &answer["request"]["params"];
    // Hand-built 0.11 reply carrying the two recorded strings.
    let body = serde_json::to_vec(&json!({"envelope_b64url": params["envelope_b64url"], "signature_b64url": params["signature_b64url"]})).unwrap();
    let approved = filing.vault_answer(Ok(&body)).unwrap();
    assert!(filing.can_send(&approved, reading, at));
    assert_eq!(
        outcome(
            filing,
            approved.digest(),
            &serde_json::to_vec(&answer["reply"]).unwrap()
        ),
        Outcome::Ours
    );
    assert_eq!(
        outcome(
            filing,
            &"f".repeat(64),
            &serde_json::to_vec(&answer["reply"]).unwrap()
        ),
        Outcome::Elsewhere
    );
    assert_eq!(outcome(filing, approved.digest(), &bytes), Outcome::Unknown);
    assert_eq!(
        filing.time(reading, at + std::time::Duration::from_millis(1)),
        Time::Ended
    );
    assert_eq!(filing.time(None, at), Time::ReadAgain);
    assert_eq!(
        filing.time(
            Some(served_time::Reading::for_tests(
                filing.transfer().issued_at_ms as i64 - 1,
                at
            )),
            at
        ),
        Time::ClockSetBack
    );
}

#[test]
fn recovery_transfer_refuses_a_statement_for_another_filing() {
    let mut value = pending();
    value["result"]["dedupKey"] = "00000000000000000000000000000000".into();
    let card = consent::card(&value).unwrap();
    assert!(card.recovery_transfer.is_none());
    assert!(AnswerRequest::new(&card, ALLOW, Vec::new()).is_err());
    assert!(AnswerRequest::new(&card, DECLINE, Vec::new()).is_ok());
}

fn cases(recording: &str) -> Vec<Value> {
    let value: Value = serde_json::from_str(recording).unwrap();
    value["cases"].as_array().unwrap().clone()
}

#[test]
fn recovery_transfer_reads_every_recorded_statement_and_refusal() {
    use cingulate_statements::clean_computer_name;

    let mut statements = std::collections::BTreeMap::new();
    for case in cases(recording!("statements-v1", "statements")) {
        let statement =
            Statement::decode_b64url(case["statement_b64url"].as_str().unwrap()).unwrap();
        let Body::RecoveryTransfer(transfer) = statement.body() else {
            panic!("{}", case["name"])
        };
        let (sender, receiver) = transfer.short_ids();
        assert_eq!(case["sha256"], statement.sha256());
        assert_eq!(case["facts"]["sender_display_id"], sender);
        assert_eq!(case["facts"]["receiver_display_id"], receiver);
        assert_eq!(case["facts"]["sender"]["name"], transfer.sender.name);
        assert_eq!(case["facts"]["receiver"]["name"], transfer.receiver.name);
        statements.insert(case["name"].as_str().unwrap().to_owned(), statement);
    }
    for case in cases(recording!("statements-v1", "envelopes")) {
        let statement = &statements[case["statement"].as_str().unwrap()];
        let answer = RecoveryTransferAnswer::decode_b64url(
            case["envelope_b64url"].as_str().unwrap(),
            statement,
        )
        .unwrap();
        let envelope =
            Envelope::recovery_transfer(statement, answer.device(), answer.issued_at_ms).unwrap();
        assert_eq!(case["issued_at_ms"], answer.issued_at_ms);
        assert_eq!(case["sha256"], envelope.sha256());
        assert_eq!(case["envelope_b64url"], envelope.b64url());
    }
    let refusals: Value = serde_json::from_str(recording!("statements-v1", "refusals")).unwrap();
    for refusal in refusals["cases"]["statements"].as_array().unwrap() {
        assert!(
            Statement::decode_b64url(refusal["statement_b64url"].as_str().unwrap()).is_err(),
            "{}",
            refusal["name"]
        );
    }
    for refusal in refusals["cases"]["envelopes"].as_array().unwrap() {
        let statement = &statements[refusal["statement"].as_str().unwrap()];
        assert!(
            RecoveryTransferAnswer::decode_b64url(
                refusal["envelope_b64url"].as_str().unwrap(),
                statement
            )
            .is_err(),
            "{}",
            refusal["name"]
        );
    }
    for case in cases(recording!("statements-v1", "names")) {
        assert_eq!(
            clean_computer_name(case["before"].as_str().unwrap()).as_deref(),
            case["after"].as_str(),
            "{}",
            case["name"]
        );
    }
}

#[test]
fn recovery_transfer_replays_served_cards_and_refusals() {
    const PHONE: &str = recording!("served-v1", "phone-wins");
    const REFUSALS: &str = recording!("served-v1", "no-release");
    let filing_card = consent::card(&case(PHONE, "local-get")["reply"]).unwrap();
    let filing = filing_card.recovery_transfer.unwrap();
    let ours = "a".repeat(64);
    let other = case(PHONE, "local-winner-read");
    assert_eq!(
        outcome(
            &filing,
            &ours,
            &serde_json::to_vec(&other["reply"]).unwrap()
        ),
        Outcome::Elsewhere
    );

    for records in [PHONE, LOCAL, REFUSALS] {
        for case in cases(records) {
            let reply = &case["reply"];
            let result = &reply["result"];
            let name = case["case"].as_str().unwrap();
            let check = |value: &Value| {
                if value["kind"] == KIND && value.get("elicitationId").is_some() {
                    let card =
                        consent::card_from_bytes(&serde_json::to_vec(value).unwrap()).unwrap();
                    assert!(card.recovery_transfer.is_some(), "{name}");
                    assert!(
                        !card.can_grant(),
                        "{name} never goes through ordinary Allow"
                    );
                    assert!(AnswerRequest::new(&card, ALLOW, Vec::new()).is_err());
                }
            };
            check(result);
            check(&result["elicitation"]);
            check(&case["item"]["card"]);
            for record in result["records"].as_array().into_iter().flatten() {
                check(record);
            }
            if name.starts_with("still-open-after-") {
                assert_eq!(result["state"], "pending");
                assert!(
                    result["vaultRecoveryTransfer"]
                        .get("envelope_sha256")
                        .is_none()
                );
            }
            if result["ok"] == false || reply.get("code").is_some() {
                assert_ne!(
                    outcome(&filing, &ours, &serde_json::to_vec(reply).unwrap()),
                    Outcome::Ours,
                    "{name}"
                );
            }
        }
    }

    for records in [
        recording!("served-v1", "hidden-paired-desktop"),
        recording!("served-v1", "hidden-no-served-time"),
        recording!("served-v1", "hidden-unlisted-phone"),
        recording!("served-v1", "hidden-simulator"),
    ] {
        for case in cases(records) {
            assert_ne!(case["item"]["type"], "changed");
            assert!(case["items"].as_array().is_none_or(Vec::is_empty));
            if let Some(reply) = case.get("reply") {
                assert!(consent::card_from_bytes(&serde_json::to_vec(reply).unwrap()).is_err());
                assert_eq!(
                    outcome(&filing, &ours, &serde_json::to_vec(reply).unwrap()),
                    Outcome::Unknown
                );
            }
        }
    }
}

#[test]
fn recovery_transfer_owner_and_older_approvals_do_not_prove_a_local_yes() {
    let pending = consent::card(&pending())
        .unwrap()
        .recovery_transfer
        .unwrap();
    let fake = "a".repeat(64);
    for records in [
        recording!("owner-v1", "lost-reply-allowed"),
        recording!("owner-v1", "lost-reply-declined"),
    ] {
        let before = case(records, "find-before-the-filing");
        assert_eq!(before["reply"]["code"], "elicitation_not_found");
        let waiting = case(records, "find-while-it-waits");
        assert_eq!(waiting["reply"]["result"]["state"], "pending");
        let after = case(records, "find-after-the-answer");
        let card = &after["reply"]["result"];
        let original = Statement::decode_b64url(
            card["vault_recovery_transfer"]["statement_b64url"]
                .as_str()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(card["state"], "answered");
        if card["answered_choice_id"] == ALLOW {
            assert!(
                RecoveryTransferAnswer::decode_b64url(
                    card["envelope_b64url"].as_str().unwrap(),
                    &original
                )
                .is_ok()
            );
        } else {
            assert_eq!(card["answered_choice_id"], DECLINE);
            assert!(card.get("envelope_b64url").is_none());
        }
        assert_eq!(
            outcome(
                &pending,
                &fake,
                &serde_json::to_vec(&after["reply"]).unwrap()
            ),
            Outcome::Unknown
        );
    }
    for records in [
        recording!("undo-1229", "before"),
        recording!("undo-1229", "older"),
        recording!("undo-1229", "again"),
    ] {
        for case in cases(records) {
            assert_eq!(
                outcome(
                    &pending,
                    &fake,
                    &serde_json::to_vec(&case["reply"]).unwrap()
                ),
                Outcome::Unknown,
                "{}",
                case["case"]
            );
        }
    }
    let old = case(recording!("undo-1229", "older"), "open-get");
    assert_eq!(old["reply"]["error"]["code"], "elicitation_not_found");
}

#[test]
fn recovery_transfer_delivery_requires_the_exact_transfer_and_a_delivered_state() {
    use crate::wire::recovery::transfer::decode_status;

    let vectors: Vec<Value> = serde_json::from_str(include_str!(
        "../../../../fixtures/recovery-transfer-v1-pretag/desktop-replies.json"
    ))
    .unwrap();
    let body = |name| {
        serde_json::to_vec(&vectors.iter().find(|row| row["case"] == name).unwrap()["reply"])
            .unwrap()
    };
    let filing = consent::card(&pending())
        .unwrap()
        .recovery_transfer
        .unwrap();
    let transfer = filing.transfer();
    for (name, delivered) in [
        ("status-giving-approved", false),
        ("status-giving-delivered", true),
    ] {
        let mut reply = decode_status(Ok(&body(name))).unwrap();
        assert!(!filing.delivered(&reply), "another transfer never counts");
        let entry = &mut reply.giving[0];
        entry.request_id.clone_from(&transfer.request_id);
        entry.recovery_key_id.clone_from(&transfer.recovery_key_id);
        entry
            .receiver
            .computer
            .clone_from(&transfer.receiver.computer);
        entry
            .receiver
            .machine_id
            .clone_from(&transfer.receiver.machine_id);
        assert_eq!(filing.delivered(&reply), delivered);
    }
    assert!(!filing.delivered(&decode_status(Ok(&body("status-unknown"))).unwrap()));
}
