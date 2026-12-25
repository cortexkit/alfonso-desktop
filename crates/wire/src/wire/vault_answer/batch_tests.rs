//! Approving a flow card through the vault's batch: one item per statement,
//! the card's id on the first, one computer check for all of them, and the
//! card answered only once the vault applied the whole batch.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::{Value, json};

use super::*;
use crate::wire::consent::card;
use crate::wire::vault_approval::CONFIRMING;
use crate::wire::vault_cards::{ApprovalReply, ConfirmationRefusal};

fn batch_sample(name: &str) -> Value {
    let bytes: &[u8] = match name {
        "approved" => fixture_bytes!("connect-flow-v1/batch-approved.json"),
        "stale" => fixture_bytes!("connect-flow-v1/batch-stale.json"),
        "declined" => fixture_bytes!("connect-flow-v1/batch-declined.json"),
        "already-decided" => fixture_bytes!("connect-flow-v1/batch-already-decided.json"),
        "off" => fixture_bytes!("connect-flow-v1/batch-off.json"),
        "invalid-params" => fixture_bytes!("connect-flow-v1/batch-invalid-params.json"),
        _ => unreachable!("{name}"),
    };
    serde_json::from_slice(bytes).unwrap()
}

/// A Basal flow card with two vault statements, as Cingulate served it.
fn flow_card() -> Card {
    let sample: Value = serde_json::from_slice(fixture_bytes!(
        "desktop-dev-cards-v1/flow-install-list.json"
    ))
    .unwrap();
    card(&sample["reply"]["result"]["records"][0]).unwrap()
}

fn flow_answer() -> VaultAnswer {
    let confirm = Authority::Confirm(CONFIRMING.into());
    VaultAnswer::new(
        &flow_card(),
        "install",
        &[],
        None,
        1_700_000_000_000,
        &confirm,
    )
    .unwrap()
}

fn decoded(envelope: &Value) -> Value {
    let bytes = URL_SAFE_NO_PAD.decode(envelope.as_str().unwrap()).unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

/// How the vault's reply comes back: a Response frame's body, or an Error
/// frame the connection hands over as the module's refusal.
fn delivered(sample: &Value) -> Result<Vec<u8>, CallError> {
    match sample["frame"].as_str().unwrap() {
        "Response" => Ok(serde_json::to_vec(&sample["body"]).unwrap()),
        "Error" => Err(CallError::Module(
            serde_json::from_value(sample["body"].clone()).unwrap(),
        )),
        other => panic!("a frame these tests don't know: {other}"),
    }
}

fn run(
    answer: &mut VaultAnswer,
    vault: Result<Vec<u8>, CallError>,
) -> (Result<Answered, Stopped>, Vec<Op>, usize) {
    let sent = std::cell::RefCell::new(Vec::new());
    let answers = std::cell::Cell::new(0);
    let taken: Value = serde_json::from_slice(fixture_bytes!(
        "desktop-dev-cards-v1/flow-install-allow.json"
    ))
    .unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let outcome = runtime.block_on(answer.send(
        |op, _| {
            sent.borrow_mut().push(op);
            async { vault }
        },
        |_| {
            answers.set(answers.get() + 1);
            async move { Ok(serde_json::to_vec(&taken["reply"]).unwrap()) }
        },
    ));
    (outcome, sent.into_inner(), answers.get())
}

/// The vault's recorded success, applied to as many items as this card has.
fn applied(count: usize) -> Result<Vec<u8>, CallError> {
    let mut body = batch_sample("approved")["body"].clone();
    body["result"]["applied"] = json!(count);
    Ok(serde_json::to_vec(&body).unwrap())
}

#[test]
fn a_flow_card_goes_to_the_vault_as_one_batch_shaped_as_recorded() {
    let card = flow_card();
    let VaultCard::FlowSecrets { items, .. } = card.vault.as_ref().unwrap().as_ref().unwrap()
    else {
        panic!("a flow card");
    };
    assert_eq!(items.len(), 2);
    let answer = flow_answer();
    let request = answer.vault_request();
    assert_eq!(request.op, Op::VaultSecretApproveBatch);
    assert_eq!(request.op.name(), "secret.approve_batch");
    let sent = request.params["items"].as_array().unwrap();
    let recorded = batch_sample("approved")["params"]["items"].clone();
    assert_eq!(sent.len(), items.len());
    for (at, (item, statement)) in sent.iter().zip(items).enumerate() {
        // The same members as the recorded flow items: the card's id on the
        // first only.
        let keys = |value: &Value| {
            let mut keys: Vec<String> = value.as_object().unwrap().keys().cloned().collect();
            keys.sort();
            keys
        };
        assert_eq!(keys(item), keys(&recorded[at]), "item {at}");
        assert_eq!(item["kind"], "flow");
        assert_eq!(
            item.get("card_ref"),
            (at == 0).then(|| Value::String(card.id.clone())).as_ref()
        );
        // Each envelope names its one statement, until the flow's next
        // version, as the recorded flow envelopes do.
        let envelope = decoded(&item["envelope_b64url"]);
        let recorded_envelope = decoded(&recorded[at]["envelope_b64url"]);
        assert_eq!(keys(&envelope), keys(&recorded_envelope));
        assert_eq!(envelope["v"], "ck-secret-use-envelope/v1");
        assert_eq!(envelope["duration"], "version");
        assert_eq!(envelope["grant_expires_at_ms"], 0);
        assert_eq!(envelope["device_fingerprint"], CONFIRMING);
        assert_eq!(
            envelope["items"],
            json!([{"request_id": statement.request_id, "statement_sha256": statement.sha256}])
        );
    }
    assert!(answer.waits_for_confirmation());
}

/// The recorded success reads as the whole batch applied, and only when it
/// names exactly the items sent.
#[test]
fn the_recorded_success_reads_as_applied() {
    let approved = batch_sample("approved");
    let stale = batch_sample("stale");
    let flow = |sample: &Value, at: usize| {
        sample["params"]["items"][at]["envelope_b64url"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    // Three flow envelopes naming three different requests.
    let envelopes = [flow(&approved, 0), flow(&approved, 1), flow(&stale, 2)];
    let request =
        crate::wire::vault_cards::secret_batch_request(&envelopes, "card-fixture").unwrap();
    let body = serde_json::to_vec(&approved["body"]).unwrap();
    assert_eq!(request.reply(&body), Ok(ApprovalReply::Batch));
    let two =
        crate::wire::vault_cards::secret_batch_request(&envelopes[..2], "card-fixture").unwrap();
    assert!(two.reply(&body).is_err(), "applied names three items");
    // The request's first two items are the recorded ones, byte for byte.
    assert_eq!(
        two.params["items"],
        Value::Array(approved["params"]["items"].as_array().unwrap()[..2].to_vec())
    );
}

#[test]
fn the_card_is_answered_only_after_the_vault_applied_the_batch() {
    let mut answer = flow_answer();
    let (outcome, sent, answers) = run(&mut answer, applied(2));
    assert_eq!(outcome, Ok(Answered::Taken));
    assert_eq!(sent, [Op::VaultSecretApproveBatch]);
    assert_eq!(answers, 1);
    assert_eq!(answer.step(), Step::Done);
}

/// Every recorded refusal applied nothing, so the card is never answered,
/// and each reads in its own words.
#[test]
fn each_recorded_refusal_leaves_the_card_unanswered() {
    for (name, expected) in [
        ("stale", Stopped::Stale),
        (
            "declined",
            Stopped::ConfirmationRefused(ConfirmationRefusal::Declined {
                reason: "person",
                retry_after_ms: None,
            }),
        ),
        (
            "already-decided",
            Stopped::NothingAllowed(ALREADY_DECIDED.into()),
        ),
        (
            "off",
            Stopped::NothingAllowed(
                "Nothing was allowed. Approving vault requests on this computer is off. \
                 Answer this on your phone."
                    .into(),
            ),
        ),
        (
            "invalid-params",
            Stopped::NothingAllowed(BATCH_REFUSED.into()),
        ),
    ] {
        let mut answer = flow_answer();
        let (outcome, sent, answers) = run(&mut answer, delivered(&batch_sample(name)));
        assert_eq!(outcome, Err(expected), "{name}");
        assert_eq!(sent, [Op::VaultSecretApproveBatch], "{name}");
        assert_eq!(answers, 0, "{name}: the card is never answered");
        assert_eq!(answer.step(), Step::Vault, "{name}");
    }
    assert_eq!(
        Stopped::Stale.message(),
        "Something changed while you were checking, so nothing was approved. You can approve \
         again."
    );
    assert!(!Stopped::Stale.hides_decline());
}

/// A lost reply may hide an applied batch: the card isn't answered, and the
/// next press sends the very same batch again.
#[test]
fn a_lost_batch_reply_resends_the_same_batch() {
    let mut answer = flow_answer();
    let first = answer.vault_request().params.clone();
    let (outcome, _, answers) = run(
        &mut answer,
        Err(CallError::OutcomeUnknown("lost reply".into())),
    );
    assert_eq!(outcome, Err(Stopped::Unconfirmed));
    assert_eq!(answers, 0);
    assert_eq!(answer.vault_request().params, first);
    let (outcome, sent, answers) = run(&mut answer, applied(2));
    assert_eq!(outcome, Ok(Answered::Taken));
    assert_eq!((sent.len(), answers), (1, 1));
}

/// A card that needs no vault permission never goes to the vault: it is
/// answered through Cingulate alone, which runs the computer's check itself.
#[test]
fn a_card_without_vault_permissions_goes_to_cingulate_alone() {
    let served: Value = serde_json::from_slice(fixture_bytes!(
        "basal-flow-install-cards-served-v1.2/agent-new-desktop-get.json"
    ))
    .unwrap();
    let card = card(&served).unwrap();
    assert!(card.vault.is_none());
    let grant = card
        .options
        .iter()
        .find(|option| option.effect == "grant")
        .unwrap();
    let confirm = Authority::Confirm(CONFIRMING.into());
    assert!(VaultAnswer::new(&card, &grant.id, &[], None, 0, &confirm).is_err());
    assert!(crate::wire::consent::AnswerRequest::new(&card, &grant.id, Vec::new()).is_ok());
}
