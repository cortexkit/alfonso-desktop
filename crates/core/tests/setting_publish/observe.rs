use std::{cell::Cell, time::Instant};

use alfonso_core::{
    approval_registration::{ApprovalKey, Failure, Keys, LocalAction, LocalTarget, Rules, Slot},
    gate::{DWELL, Gate, Press},
    panes::settings::{
        levels::Half,
        shared::{
            Cause, DispatchTicket, PairReply, PendingReview, Preparation, PublishPress, Resend,
            Review, ReviewDraft, ReviewState, StatusPhase, StatusTicket,
        },
    },
    vault_card_approval::SignError,
    wire::{
        paired_approval::{local::LocalStatus, registration::ApprovalPublicKey},
        setting_status::{Signer, SigningInput},
        settings::{Edit, EditAction, ShowPair, decode_schema, decode_show},
    },
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use p256::ecdsa::{Signature, SigningKey, signature::Signer as _};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use subc_client_rs::CallError;
use subc_control::config::{ConfigFleetPlan, ConfigFleetSubject};

const MACHINE: &str = "0123456789abcdef0123456789abcdef";
const TARGET: &str = "c0ffee11d2a94b7e";
const EPOCH: u64 = 10;
const OWNER: u8 = 5;
const REVISION: u64 = 7;
const REGISTERED_AT: u64 = 1_700_000_000_000;
const SUBJECT: &str = "bfd6dac74de8b24618f044aebff89998";
const HELD_ID: &str = "ffffffffffffffffffffffffffffffff";

fn encode(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

fn fixture() -> Value {
    let vectors: Value = serde_json::from_slice(include_bytes!(
        "../../../../fixtures/fleet-setting-publish-v1.3/cases.json"
    ))
    .unwrap();
    vectors["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == "daemon-plan-published")
        .unwrap()
        .clone()
}

fn record_digest() -> String {
    let fixture = fixture();
    let bytes = URL_SAFE_NO_PAD
        .decode(
            fixture["request"]["params"]["record_b64url"]
                .as_str()
                .unwrap(),
        )
        .unwrap();
    hex::encode(Sha256::digest(&bytes))
}

fn predecessor() -> Value {
    json!({
        "module_id":"spend", "pointer":"/limit", "subject_key":SUBJECT,
        "record_id":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        "record_digest":"43dd894fc7d7d865849223276c0523a8175ff3cd29a2f20c6d734b23fe87cbfb",
        "state":"applied", "generation":1, "overridden":[],
    })
}

fn held(digest: &str, state: &str) -> Value {
    json!({
        "module_id":"spend", "pointer":"/limit", "subject_key":SUBJECT,
        "record_id":HELD_ID, "record_digest":digest,
        "state":state, "generation":2, "overridden":[],
    })
}

fn rows<const N: usize>(values: [Value; N]) -> [ConfigFleetSubject; N] {
    values.map(|row| serde_json::from_value(row).unwrap())
}

fn prepare(rules: &Rules) -> Review<u8> {
    let edit = Edit {
        module_id: "spend".into(),
        path: "/limit".into(),
        layer: "fleet".into(),
        project_id: None,
        workspace_id: None,
        action: EditAction::Set(json!(12)),
    };
    let schema = decode_schema(&encode(&json!({
        "module_id":"spend", "schema_digest":"test", "schema":{
            "properties":{"limit":{"type":"number", "x-ck-fleet":true}}
        }
    })))
    .unwrap();
    let mut shown = json!({
        "module_id":"spend", "base_generation":3, "stamped":true, "effective":{"limit":11},
        "sources":{"/limit":"fleet"}, "layers":[
            {"layer":"default", "document":{"limit":1}},
            {"layer":"fleet", "document":{"limit":11}},
            {"layer":"user", "document":{}}
        ]
    });
    let shown_half = decode_show(&encode(&shown)).unwrap();
    shown["layers"].as_array_mut().unwrap().pop();
    shown["through"] = json!("fleet");
    let pair = ShowPair {
        shown: shown_half,
        above: decode_show(&encode(&shown)).unwrap(),
    };
    let (mut pending, pair_ticket) = PendingReview::begin(
        OWNER,
        ReviewDraft {
            revision: REVISION,
            edit: &edit,
            also: None,
            schema: &schema,
            reference: &pair,
        },
        rules,
        Some(MACHINE),
    )
    .unwrap_or_else(|review| panic!("expected review preparation, got {:?}", review.state()));
    let Some(Preparation::ReadStatus(base)) = pending.pair_finished(
        &pair_ticket,
        Some(PairReply {
            shown_target: pair_ticket.target(Half::Shown),
            above_target: pair_ticket.target(Half::Above),
            schema: &schema,
            pair: &pair,
        }),
        rules,
        Some(MACHINE),
    ) else {
        panic!("expected the base read");
    };
    let base_rows = rows([predecessor()]);
    let Some(Preparation::Plan(request)) =
        pending.status_finished(&base, None, Some(&base_rows), rules, Some(MACHINE))
    else {
        panic!("expected the plan request");
    };
    let fixture: Value = serde_json::from_slice(include_bytes!(
        "../../../../fixtures/config-settings-v1/fleet-plan.json"
    ))
    .unwrap();
    let plan = ConfigFleetPlan::from_reply(&encode(&fixture["reply"])).unwrap();
    let Some(Preparation::ReadStatus(post)) =
        pending.plan_finished(request.ticket, Ok(plan), rules, Some(MACHINE))
    else {
        panic!("expected the post-plan read");
    };
    let Some(Preparation::Finished(review)) =
        pending.status_finished(&post, None, Some(&base_rows), rules, Some(MACHINE))
    else {
        panic!("expected completed preparation");
    };
    review
}

struct CountedSigner {
    key: SigningKey,
    calls: Cell<u8>,
}

impl Signer for CountedSigner {
    fn sign(&self, input: SigningInput<'_>) -> Result<Vec<u8>, SignError> {
        self.calls.set(self.calls.get() + 1);
        let signature: Signature = self.key.sign(input.as_bytes());
        Ok(signature
            .normalize_s()
            .unwrap_or(signature)
            .to_der()
            .as_bytes()
            .to_vec())
    }
}

fn target(computer: &str, epoch: u64) -> LocalTarget {
    LocalTarget {
        computer: computer.into(),
        epoch,
    }
}

struct Attempt {
    review: Review<u8>,
    rules: Rules,
    dispatch: DispatchTicket,
    signer: CountedSigner,
}

impl Attempt {
    fn new() -> Self {
        let signer = CountedSigner {
            key: SigningKey::from_bytes((&[7u8; 32]).into()).unwrap(),
            calls: Cell::new(0),
        };
        let point = signer.key.verifying_key().to_encoded_point(false);
        let key = ApprovalKey::from_public(ApprovalPublicKey::P256(
            point.as_bytes().try_into().unwrap(),
        ))
        .unwrap();
        let fingerprint = hex::encode(key.fingerprint());
        let mut rules = Rules::new(Keys {
            approval: Slot::Found(key),
            deposit: Slot::Missing,
        });
        rules.observe_local_target(Some(target(TARGET, EPOCH)));
        assert!(rules.observe_local_check(true));
        let Some(LocalAction::Status(ticket, _)) = rules.read_local_status() else {
            panic!("expected a local registration read");
        };
        rules.local_status_finished(&ticket, Ok(registration(fingerprint, REGISTERED_AT)));
        let mut review = prepare(&rules);
        assert!(review.observe(&rules, Some(MACHINE)).is_none());
        let mut gate = Gate::default();
        let start = Instant::now();
        gate.set_active(OWNER.into(), true, start);
        let job = review
            .publish(
                PublishPress {
                    owner: OWNER,
                    review: review.id(),
                    press: Press::Direct,
                    now: start + DWELL,
                },
                &mut gate,
                &rules,
                Some(MACHINE),
            )
            .expect("settled press starts signing");
        let (dispatch, (_, _, body)) = review
            .signing_finished(job.run(&signer), &rules, Some(MACHINE))
            .expect("one publish handoff")
            .into_parts();
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap(),
            fixture()["request"]
        );
        assert!(matches!(review.state(), ReviewState::InFlight));
        Self {
            review,
            rules,
            dispatch,
            signer,
        }
    }

    fn observe(&mut self) -> StatusTicket {
        let ticket = self
            .review
            .observe(&self.rules, Some(MACHINE))
            .expect("explicit observe read");
        self.check_ticket(&ticket);
        ticket
    }

    fn lose(&mut self) -> StatusTicket {
        let ticket = self
            .review
            .publish_unanswered(&self.dispatch)
            .expect("first loss issues an observe read");
        self.check_ticket(&ticket);
        ticket
    }

    fn check_ticket(&self, ticket: &StatusTicket) {
        assert_eq!(ticket.phase(), StatusPhase::Observe);
        assert_eq!(ticket.filter(), None);
        assert_eq!(ticket.id().review, self.review.id());
    }

    fn finish(&mut self, ticket: &StatusTicket, rows: Option<&[ConfigFleetSubject]>) {
        self.review
            .observe_finished(ticket, None, rows, &self.rules, Some(MACHINE));
    }

    fn unknown(&self, expected: Resend) {
        assert!(
            matches!(self.review.state(), ReviewState::Unknown { resend } if resend == expected),
            "expected Unknown with {expected:?}, got {:?}",
            self.review.state()
        );
        assert_eq!(self.signer.calls.get(), 1);
    }

    fn published(&self) {
        let ReviewState::Published {
            record_key,
            revision,
        } = self.review.state()
        else {
            panic!("expected publication, got {:?}", self.review.state());
        };
        assert_eq!(record_key.id(), HELD_ID);
        assert_eq!(record_key.digest(), record_digest());
        assert_eq!(revision, REVISION);
        assert_eq!(self.signer.calls.get(), 1);
    }
}

fn registration(fingerprint: String, registered_at_ms: u64) -> LocalStatus {
    use alfonso_core::wire::paired_approval::local::LocalRegistration;
    LocalStatus::Registered(LocalRegistration {
        fingerprint,
        registered_at_ms,
        computer: None,
    })
}

#[test]
fn a_newer_pending_change_does_not_hide_the_held_record_that_was_published() {
    let mut a = Attempt::new();
    let ticket = a.lose();
    let mut accepted = held(&record_digest(), "applied");
    accepted["pending"] = json!({
        "record_id":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
        "record_digest":"bb".repeat(32), "state":"waiting", "generation":3,
    });
    a.review.edited(REVISION + 1);
    a.unknown(Resend::Revoked);
    a.finish(&ticket, Some(&rows([accepted])));
    a.published();
    assert!(a.review.publish_unanswered(&a.dispatch).is_none());
    a.published();
}

#[test]
fn a_status_check_from_a_different_review_cannot_consume_the_live_read() {
    let mut first = Attempt::new();
    let mut second = Attempt::new();
    let old = first.lose();
    let new = second.lose();
    assert_ne!(old.id().review, new.id().review);
    let proof = rows([held(&record_digest(), "applied")]);
    second.finish(&old, Some(&proof));
    second.unknown(Resend::Held);
    first.finish(&new, Some(&[]));
    first.unknown(Resend::Held);
    assert!(
        second
            .review
            .observe(&second.rules, Some(MACHINE))
            .is_none()
    );
    second.finish(&new, Some(&proof));
    second.published();
    first.finish(&old, Some(&[]));
    first.unknown(Resend::Revoked);
}

#[test]
fn the_first_unanswered_write_issues_one_unfiltered_read_without_an_observe_call() {
    for reply in [
        None,
        Some(Ok(&b"{}"[..])),
        Some(Err(CallError::NotSent("reply channel closed".into()))),
    ] {
        let mut a = Attempt::new();
        let ticket = match reply {
            None => a.lose(),
            Some(reply) => a
                .review
                .publish_finished(&a.dispatch, reply)
                .expect("unknown reply issues an observe read"),
        };
        a.check_ticket(&ticket);
        assert_eq!(ticket.id().epoch, a.dispatch.id().epoch);
        a.unknown(Resend::Held);
        assert!(a.review.publish_unanswered(&a.dispatch).is_none());
        assert!(a.review.observe(&a.rules, Some(MACHINE)).is_none());
        a.finish(&ticket, None);
        assert!(a.review.publish_unanswered(&a.dispatch).is_none());
        assert!(a.review.publish_finished(&a.dispatch, Ok(b"{}")).is_none());
        assert_ne!(a.observe().id(), ticket.id());
    }
}

#[test]
fn a_loss_cannot_replace_an_explicit_read_already_in_flight() {
    let mut a = Attempt::new();
    let ticket = a.observe();
    assert!(a.review.publish_unanswered(&a.dispatch).is_none());
    a.unknown(Resend::Held);
    assert!(a.review.observe(&a.rules, Some(MACHINE)).is_none());
    a.finish(&ticket, Some(&rows([held(&record_digest(), "waiting")])));
    a.published();
}

#[test]
fn explicit_in_flight_proof_settles_before_the_publish_reply_and_cannot_reopen() {
    let mut a = Attempt::new();
    let ticket = a.observe();
    assert!(matches!(a.review.state(), ReviewState::InFlight));
    a.finish(&ticket, Some(&rows([held(&record_digest(), "applied")])));
    a.published();

    assert!(a.review.publish_unanswered(&a.dispatch).is_none());
    for reply in [
        br#"{"result":{"outcome":"hub_unavailable"}}"#.as_slice(),
        &encode(&fixture()["reply"]),
    ] {
        assert!(a.review.publish_finished(&a.dispatch, Ok(reply)).is_none());
        a.published();
    }
    a.finish(&ticket, Some(&[]));
    assert!(a.review.observe(&a.rules, Some(MACHINE)).is_none());
    a.published();
}

#[test]
fn reconcile_on_the_new_connection_only_after_an_explicit_read() {
    let mut a = Attempt::new();
    let old = a.observe();
    a.rules.observe_local_target(None);
    a.review.observe_registration(&a.rules, None);
    a.unknown(Resend::Held);
    assert!(a.review.publish_unanswered(&a.dispatch).is_none());
    assert!(a.review.observe(&a.rules, None).is_none());

    a.rules
        .observe_local_target(Some(target(TARGET, EPOCH + 1)));
    a.review.observe_registration(&a.rules, Some(MACHINE));
    assert!(a.review.publish_unanswered(&a.dispatch).is_none());
    let current = a.observe();
    assert_eq!(current.id().epoch, EPOCH + 1);
    let status = rows([held(&record_digest(), "applied")]);
    a.finish(&old, Some(&status));
    a.unknown(Resend::Held);
    a.finish(&current, Some(&status));
    a.published();
}

#[test]
fn a_loss_without_a_known_machine_does_not_schedule_a_read_for_later() {
    let mut a = Attempt::new();
    a.review.observe_registration(&a.rules, None);
    assert!(a.review.publish_unanswered(&a.dispatch).is_none());
    a.unknown(Resend::Held);
    a.review.observe_registration(&a.rules, Some(MACHINE));
    assert!(a.review.publish_unanswered(&a.dispatch).is_none());
    let current = a.observe();
    a.finish(&current, Some(&rows([held(&record_digest(), "applied")])));
    a.published();
}

#[test]
fn proof_requires_both_machine_id_and_transport_fingerprint() {
    for (machine, computer) in [
        ("11111111111111111111111111111111", TARGET),
        (MACHINE, "deadbeefdeadbeef"),
    ] {
        let mut a = Attempt::new();
        let first = a.lose();
        a.rules
            .observe_local_target(Some(target(computer, EPOCH + 1)));
        let status = rows([held(&record_digest(), "applied")]);
        a.review
            .observe_finished(&first, None, Some(&status), &a.rules, Some(machine));
        a.unknown(Resend::Revoked);
        assert!(a.review.observe(&a.rules, Some(machine)).is_none());

        a.rules
            .observe_local_target(Some(target(TARGET, EPOCH + 2)));
        let current = a.observe();
        a.finish(&current, Some(&status));
        a.published();
    }
}

#[test]
fn proof_uses_the_canonical_record_digest_not_the_payload_digest() {
    let request = fixture()["request"].clone();
    let payload = URL_SAFE_NO_PAD
        .decode(request["params"]["payload_b64url"].as_str().unwrap())
        .unwrap();
    let payload_digest = hex::encode(Sha256::digest(&payload));
    let record_digest = record_digest();
    assert_ne!(payload_digest, record_digest);

    for (digest, expected_proof) in [(&payload_digest, false), (&record_digest, true)] {
        for state in ["waiting", "refused"] {
            let mut underneath = predecessor();
            underneath["pending"] = json!({
                "record_id":HELD_ID, "record_digest":digest, "state":state, "generation":2,
            });
            for row in [underneath, held(digest, state)] {
                let mut a = Attempt::new();
                let ticket = a.lose();
                a.finish(&ticket, Some(&rows([row])));
                if expected_proof {
                    a.published();
                } else {
                    a.unknown(Resend::Revoked);
                }
            }
        }
    }
}

#[test]
fn the_right_digest_under_a_different_id_does_not_prove_publication() {
    let mut a = Attempt::new();
    let ticket = a.lose();
    let mut other = held(&record_digest(), "applied");
    other["record_id"] = json!("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
    a.finish(&ticket, Some(&rows([other])));
    a.unknown(Resend::Revoked);
}

#[test]
fn a_current_incompatible_read_revokes_but_a_timed_out_read_cannot() {
    let mut a = Attempt::new();
    let old = a.lose();
    a.finish(&old, None);
    let current = a.observe();
    let mut changed = predecessor();
    changed["overridden"] = json!(["/limit"]);
    changed["state"] = json!("applied_overridden");
    let incompatible = rows([changed]);
    a.finish(&old, Some(&incompatible));
    a.unknown(Resend::Held);
    a.finish(&current, Some(&incompatible));
    a.unknown(Resend::Revoked);

    let back = a.observe();
    a.finish(&back, Some(&rows([predecessor()])));
    a.unknown(Resend::Revoked);
    let proof = a.observe();
    a.finish(&proof, Some(&rows([held(&record_digest(), "applied")])));
    a.published();
}

#[test]
fn incompatible_status_latches_revocation_without_manufacturing_an_unanswered_write() {
    for reply in [
        None,
        Some(encode(&fixture()["reply"])),
        Some(br#"{"result":{"outcome":"hub_unavailable"}}"#.to_vec()),
    ] {
        let mut a = Attempt::new();
        let ticket = a.observe();
        a.finish(&ticket, Some(&[]));
        assert!(matches!(a.review.state(), ReviewState::InFlight));
        match reply {
            None => {
                a.lose();
                a.unknown(Resend::Revoked);
            }
            Some(reply) => {
                assert!(a.review.publish_finished(&a.dispatch, Ok(&reply)).is_none());
                if reply == encode(&fixture()["reply"]) {
                    a.published();
                } else {
                    assert!(matches!(
                        a.review.state(),
                        ReviewState::NotApprovable {
                            cause: Cause::HubUnavailable
                        }
                    ));
                }
            }
        }
    }
}

#[test]
fn malformed_filtered_and_ambiguous_evidence_never_revokes_or_reconciles() {
    let mut a = Attempt::new();
    let current = a.lose();
    let exact = held(&record_digest(), "applied");
    let foreign_ticket = Attempt::new().observe();
    a.finish(&foreign_ticket, Some(&rows([exact.clone()])));
    a.unknown(Resend::Held);
    a.review.observe_finished(
        &current,
        Some("spend"),
        Some(&rows([exact.clone()])),
        &a.rules,
        Some(MACHINE),
    );
    a.unknown(Resend::Held);
    a.finish(&current, Some(&rows([exact.clone()])));
    a.unknown(Resend::Held);

    let mut damaged = exact.clone();
    damaged.as_object_mut().unwrap().remove("record_digest");
    let mut foreign_claim = exact.clone();
    foreign_claim["module_id"] = json!("other");
    foreign_claim["subject_key"] = json!("7461260667cad97f58d06bc6ca68ce7");
    for evidence in [
        vec![damaged],
        vec![exact.clone(), predecessor()],
        vec![exact.clone(), foreign_claim],
    ] {
        let current = a.observe();
        let rows: Vec<ConfigFleetSubject> = evidence
            .into_iter()
            .map(|value| serde_json::from_value(value).unwrap())
            .collect();
        a.finish(&current, Some(&rows));
        a.unknown(Resend::Held);
    }
}

#[test]
fn fresh_registration_of_the_same_key_revokes_resend_without_erasing_proof() {
    for read_first in [false, true] {
        let mut a = Attempt::new();
        let auto = a.lose();
        a.finish(&auto, None);
        let already_live = read_first.then(|| a.observe());
        let fingerprint = fixture()["request"]["params"]["signer"]
            .as_str()
            .unwrap()
            .to_owned();
        let Some(LocalAction::Status(read, _)) = a.rules.read_local_status() else {
            panic!("expected a local registration read");
        };
        a.review.observe_registration(&a.rules, Some(MACHINE));
        a.rules
            .local_status_finished(&read, Ok(registration(fingerprint, REGISTERED_AT + 1)));
        a.review.observe_registration(&a.rules, Some(MACHINE));
        a.unknown(Resend::Revoked);
        let ticket = already_live.unwrap_or_else(|| a.observe());
        a.finish(&ticket, Some(&rows([held(&record_digest(), "applied")])));
        a.published();
    }
}

#[test]
fn failed_registration_reads_and_changed_review_facts_do_not_block_proof() {
    for edit in [true, false] {
        let mut a = Attempt::new();
        let Some(LocalAction::Status(read, _)) = a.rules.read_local_status() else {
            panic!("expected a local registration read");
        };
        a.review.observe_registration(&a.rules, Some(MACHINE));
        a.rules
            .local_status_finished(&read, Err(Failure::Unreachable));
        a.review.observe_registration(&a.rules, Some(MACHINE));
        let auto = a.lose();
        a.unknown(Resend::Held);
        a.finish(&auto, Some(&rows([predecessor()])));
        a.unknown(Resend::Held);

        if edit {
            a.review.edited(REVISION + 1);
        } else {
            a.review.invalidate();
        }
        a.unknown(Resend::Revoked);
        let ticket = a.observe();
        a.finish(&ticket, Some(&rows([held(&record_digest(), "refused")])));
        a.published();
    }
}
