use std::{collections::BTreeMap, time::Instant};

use alfonso_core::{
    approval_registration::{
        ApprovalKey, Failure, Keys, LocalAction, LocalTarget, Rules, Slot, Ticket,
    },
    gate::{DWELL, Gate, Operation, Press},
    panes::settings::{
        levels::{Half, ShowTarget},
        shared::{
            Cause, Opening, PairPhase, PairReply, PairTicket, PendingReview, PlanRequest,
            PlanTicket, Preparation, PublishPress, RegistrationIdentity, RegistrationObservation,
            Review, ReviewDraft, ReviewState, StatusPhase, StatusTicket,
        },
    },
    wire::{
        paired_approval::{
            local::{LocalRegistration, LocalStatus},
            registration::ApprovalPublicKey,
        },
        settings::{
            Edit, EditAction, FileError, Level, Schema, Show, ShowPair, decode_schema, decode_show,
        },
    },
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use cortexkit_fleet_records::{SettingSubject, setting_subject_key};
use p256::ecdsa::SigningKey;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use subc_client_rs::CallError;
use subc_control::config::{ConfigFleetPlan, ConfigFleetSubject};
use subc_protocol::ErrorBody;

#[path = "day_start.rs"]
mod day_start;
#[path = "spending.rs"]
mod spending;

const MACHINE: &str = "0123456789abcdef0123456789abcdef";
const TARGET: &str = "c0ffee11d2a94b7e";
const REGISTERED_AT: u64 = 1_700_000_000_000;
const OWNER: u8 = 5;
const REVISION: u64 = 7;
const EPOCH: u64 = 10;
const PREDECESSOR: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const PENDING: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const PLAN_ID: &str = "ffffffffffffffffffffffffffffffff";
const MAP: &str = "/spend_limits/project";

type Pending = PendingReview<u8>;
type Finished = Review<u8>;
type Next = Option<Preparation<u8>>;

fn key(byte: u8) -> ApprovalKey {
    let signer = SigningKey::from_bytes((&[byte; 32]).into()).unwrap();
    let point = signer.verifying_key().to_encoded_point(false);
    ApprovalKey::from_public(ApprovalPublicKey::P256(
        point.as_bytes().try_into().unwrap(),
    ))
    .unwrap()
}

fn registration(key: &ApprovalKey) -> LocalStatus {
    LocalStatus::Registered(LocalRegistration {
        fingerprint: hex::encode(key.fingerprint()),
        registered_at_ms: REGISTERED_AT,
        computer: None,
    })
}

fn local_read(rules: &mut Rules) -> Ticket {
    let Some(LocalAction::Status(ticket, _)) = rules.read_local_status() else {
        panic!("expected a local registration read");
    };
    ticket
}

fn connect(rules: &mut Rules, epoch: u64) {
    rules.observe_local_target(Some(LocalTarget {
        computer: TARGET.into(),
        epoch,
    }));
    assert!(rules.observe_local_check(true));
}

fn registered() -> (Rules, ApprovalKey) {
    let a = key(1);
    let mut rules = Rules::new(Keys {
        approval: Slot::Found(a.clone()),
        deposit: Slot::Missing,
    });
    connect(&mut rules, EPOCH);
    let read = local_read(&mut rules);
    rules.local_status_finished(&read, Ok(registration(&a)));
    (rules, a)
}

fn schema(module: &str, raw: Value) -> Schema {
    decode_schema(
        &serde_json::to_vec(&json!({"module_id":module, "schema_digest":"test", "schema":raw}))
            .unwrap(),
    )
    .unwrap()
}

fn amount_input() -> (Edit, Schema, ShowPair) {
    let schema = schema(
        "spend",
        json!({"properties":{"limit":{"type":"number", "x-ck-fleet":true}}}),
    );
    let mut body = json!({
        "module_id": "spend", "base_generation": 3, "stamped": true, "effective": {"limit":9},
        "sources": {"/limit":"fleet"}, "layers": [
            {"layer":"default", "document":{"limit":1}},
            {"layer":"fleet", "document":{"limit":9}},
            {"layer":"user", "document":{}}
        ]
    });
    let shown = decode_show(&serde_json::to_vec(&body).unwrap()).unwrap();
    body["layers"].as_array_mut().unwrap().pop();
    body["through"] = json!("fleet");
    let above = decode_show(&serde_json::to_vec(&body).unwrap()).unwrap();
    (
        edit("spend", "/limit", json!(12)),
        schema,
        ShowPair { shown, above },
    )
}

fn map_input() -> (Edit, Schema, ShowPair) {
    let schema = schema(
        "demo",
        json!({"properties":{"spend_limits":{"type":"object", "properties":{
            "project":{"type":"object", "x-ck-fleet":true, "additionalProperties": {
                "type":"object", "properties":{"amount":{"type":"number"}, "period":{"type":"string"}}
            }}
        }}}}),
    );
    let edit = edit(
        "demo",
        MAP,
        json!({
            "team":{"amount":10,"period":"month"}, "other":{"amount":20,"period":"month"}
        }),
    );
    (
        edit,
        schema,
        ShowPair {
            shown: recorded_show(include_str!(
                "../../../../fixtures/config-settings-v1/fleet-map-a-absent-show.json"
            )),
            above: recorded_show(include_str!(
                "../../../../fixtures/config-settings-v1/fleet-map-a-absent-show-through-fleet.json"
            )),
        },
    )
}

fn recorded_show(bytes: &str) -> Show {
    let wrapper: Value = serde_json::from_str(bytes).unwrap();
    decode_show(&serde_json::to_vec(&wrapper["reply"]).unwrap()).unwrap()
}

fn edit(module: &str, path: &str, value: Value) -> Edit {
    Edit {
        module_id: module.into(),
        path: path.into(),
        layer: "fleet".into(),
        project_id: None,
        workspace_id: None,
        action: EditAction::Set(value),
    }
}

fn draft((edit, schema, reference): &(Edit, Schema, ShowPair)) -> ReviewDraft<'_> {
    ReviewDraft {
        revision: REVISION,
        edit,
        also: None,
        schema,
        reference,
    }
}

fn pair_reply<'a>(ticket: &'a PairTicket, schema: &'a Schema, pair: &'a ShowPair) -> PairReply<'a> {
    PairReply {
        shown_target: ticket.target(Half::Shown),
        above_target: ticket.target(Half::Above),
        schema,
        pair,
    }
}

fn begin(input: &(Edit, Schema, ShowPair), rules: &Rules) -> (Pending, PairTicket) {
    Pending::begin(OWNER, draft(input), rules, Some(MACHINE)).unwrap_or_else(|review| {
        panic!("expected a pending review, got {:?}", review.state());
    })
}

fn status(next: Next) -> StatusTicket {
    let Some(Preparation::ReadStatus(ticket)) = next else {
        panic!("expected a status read")
    };
    assert_eq!(ticket.filter(), None);
    ticket
}

fn plan(next: Next) -> PlanRequest {
    let Some(Preparation::Plan(request)) = next else {
        panic!("expected one fleet plan request")
    };
    request
}

fn finished(next: Next) -> Finished {
    let Some(Preparation::Finished(review)) = next else {
        panic!("expected the review to finish without more requests")
    };
    review
}

fn ready(review: &Finished) {
    assert!(
        matches!(review.state(), ReviewState::Approvable),
        "expected Approvable, got {:?}",
        review.state()
    );
}

fn rejected(review: &Finished, expected: Cause) {
    let ReviewState::NotApprovable { cause } = review.state() else {
        panic!(
            "expected NotApprovable with cause {expected:?}, got {:?}",
            review.state()
        );
    };
    assert_eq!(
        std::mem::discriminant(cause),
        std::mem::discriminant(&expected),
        "expected {expected:?}, got {cause:?}"
    );
}

fn subject(edit: &Edit) -> String {
    setting_subject_key(&SettingSubject {
        guard: edit.module_id.clone(),
        key: edit.path.clone(),
    })
}

fn wire_row(edit: &Edit, id: &str, generation: u64) -> Value {
    json!({
        "module_id":edit.module_id, "pointer":edit.path, "subject_key":subject(edit),
        "record_id":id, "record_digest":"b".repeat(64), "state":"applied",
        "generation":generation, "overridden":[]
    })
}

fn rows(input: &[Value]) -> Vec<ConfigFleetSubject> {
    serde_json::from_value(json!(input)).unwrap()
}

fn fixture() -> Value {
    serde_json::from_str(include_str!(
        "../../../../fixtures/config-settings-v1/fleet-plan.json"
    ))
    .unwrap()
}

fn fixture_plan() -> ConfigFleetPlan {
    ConfigFleetPlan::from_reply(&serde_json::to_vec(&fixture()["reply"]).unwrap()).unwrap()
}

fn synthetic_plan(
    edit: &Edit,
    generation: u64,
    supersedes: &str,
    payload: &Value,
) -> ConfigFleetPlan {
    let mut plan = fixture_plan();
    let bytes = serde_jcs::to_vec(payload).unwrap();
    plan.payload_b64url = URL_SAFE_NO_PAD.encode(&bytes);
    plan.record["value_digest"] = json!(hex::encode(Sha256::digest(&bytes)));
    plan.record["subject"] = json!({"guard":edit.module_id, "key":edit.path});
    plan.subject_key = subject(edit);
    plan.record["generation"] = json!(generation);
    plan.record["supersedes"] = json!(supersedes);
    plan.record_b64url = URL_SAFE_NO_PAD.encode(serde_jcs::to_vec(&plan.record).unwrap());
    plan
}

fn planning(
    input: &(Edit, Schema, ShowPair),
    rules: &Rules,
    rows: &[ConfigFleetSubject],
) -> (Pending, PlanTicket) {
    let (mut pending, pair) = begin(input, rules);
    let base = status(pending.pair_finished(
        &pair,
        Some(pair_reply(&pair, &input.1, &input.2)),
        rules,
        Some(MACHINE),
    ));
    let plan = plan(pending.status_finished(&base, None, Some(rows), rules, Some(MACHINE)));
    (pending, plan.ticket)
}

fn prepare(input: &(Edit, Schema, ShowPair), rules: &Rules, reply: ConfigFleetPlan) -> Finished {
    let (mut pending, ticket) = planning(input, rules, &[]);
    let post = status(pending.plan_finished(ticket, Ok(reply), rules, Some(MACHINE)));
    let review = finished(pending.status_finished(&post, None, Some(&[]), rules, Some(MACHINE)));
    ready(&review);
    review
}

#[test]
fn one_plan_and_only_its_live_post_plan_read_can_finish_preparation() {
    let (rules, _) = registered();
    let input = amount_input();
    let (pending, pair) = begin(&input, &rules);
    assert_eq!(pair.module(), "spend");
    assert_eq!(pair.level(), &Level::User);
    assert_eq!(pair.phase(), PairPhase::Initial);
    assert_eq!(pair.id().epoch, EPOCH);
    assert_eq!(
        pair.target(Half::Shown),
        &ShowTarget {
            project_id: None,
            through: None
        }
    );
    assert_eq!(
        pair.target(Half::Above),
        &ShowTarget {
            project_id: None,
            through: Some("fleet")
        }
    );

    let operation = Operation::transcribe(4);
    let mut gate = Gate::default();
    let now = Instant::now();
    gate.set_active(OWNER.into(), true, now);
    let settled = now + DWELL;
    gate.authorize(operation.clone(), Press::Direct, settled)
        .unwrap();
    let press = || PublishPress {
        owner: OWNER,
        review: pair.id().review,
        press: Press::Direct,
        now: settled,
    };
    let mut opening = Opening::Preparing(pending);
    assert!(
        opening
            .publish(press(), &mut gate, &rules, Some(MACHINE))
            .is_none()
    );
    let Opening::Preparing(mut pending) = opening else {
        panic!("a press cannot advance a pending review")
    };
    assert!(
        gate.consume(&operation, settled).is_ok(),
        "a pending press must leave another reservation intact"
    );
    assert!(gate.consume(&operation, settled).is_err());

    let base = status(pending.pair_finished(
        &pair,
        Some(pair_reply(&pair, &input.1, &input.2)),
        &rules,
        Some(MACHINE),
    ));
    assert_eq!(base.phase(), StatusPhase::Base);
    assert!(
        pending
            .pair_finished(&pair, None, &rules, Some(MACHINE))
            .is_none()
    );
    let row = rows(&[wire_row(&input.0, PREDECESSOR, 1)]);
    let request = plan(pending.status_finished(&base, None, Some(&row), &rules, Some(MACHINE)));
    assert_eq!(
        request.base_generations,
        BTreeMap::from([("spend".into(), 3)])
    );
    assert_eq!(
        serde_json::to_value(request.edit).unwrap(),
        fixture()["request"]["edits"][0]
    );
    let post =
        status(pending.plan_finished(request.ticket, Ok(fixture_plan()), &rules, Some(MACHINE)));
    assert_eq!(post.phase(), StatusPhase::PostPlan);
    for (index, id) in [pair.id(), base.id(), request.ticket.id(), post.id()]
        .into_iter()
        .enumerate()
    {
        assert_eq!(id.review, pair.id().review);
        assert_eq!(id.epoch, EPOCH);
        assert_eq!(id.sequence, index as u64 + 1);
    }
    assert!(
        pending
            .status_finished(&base, Some("spend"), None, &rules, Some(MACHINE))
            .is_none()
    );
    assert!(
        pending
            .plan_finished(request.ticket, Ok(fixture_plan()), &rules, Some(MACHINE))
            .is_none()
    );
    let review = finished(pending.status_finished(&post, None, Some(&row), &rules, Some(MACHINE)));
    ready(&review);
    assert_eq!(review.id(), pair.id().review);
    assert!(
        pending
            .status_finished(&post, None, Some(&row), &rules, Some(MACHINE))
            .is_none()
    );
    let mut opening = Opening::Reviewed(review);
    let job = opening
        .publish(press(), &mut gate, &rules, Some(MACHINE))
        .expect("the same control starts one check once preparation finishes");
    assert!(
        opening
            .publish(press(), &mut gate, &rules, Some(MACHINE))
            .is_none()
    );
    let _ = job.cancel();
}

#[test]
fn missing_malformed_or_unavailable_registration_makes_zero_plans_and_never_resurrects() {
    let (mut rules, a) = registered();
    let input = amount_input();
    for id in [None, Some(TARGET), Some("0123456789ABCDEF0123456789ABCDEF")] {
        let Err(mut review) = Pending::begin(OWNER, draft(&input), &rules, id) else {
            panic!("a malformed or missing computer id must not start preparation");
        };
        rejected(&review, Cause::Ineligible);
        review.observe_registration(&rules, Some(MACHINE));
        assert!(
            review
                .request_pair_refresh(OWNER, &rules, Some(MACHINE))
                .is_none()
        );
        rejected(&review, Cause::Ineligible);
    }
    let read = local_read(&mut rules);
    let Err(mut review) = Pending::begin(OWNER, draft(&input), &rules, Some(MACHINE)) else {
        panic!("a non-Eligible observation must not start a plan");
    };
    rules.local_status_finished(&read, Ok(registration(&a)));
    review.observe_registration(&rules, Some(MACHINE));
    assert!(
        review
            .request_pair_refresh(OWNER, &rules, Some(MACHINE))
            .is_none()
    );
    rejected(&review, Cause::Ineligible);
}

#[test]
fn the_first_pair_is_a_check_not_the_reference_or_a_later_generation() {
    let (rules, _) = registered();
    let input = amount_input();
    for (case, verified) in [
        ("no reply", false),
        ("wrong actual target", false),
        ("mismatched halves", false),
        ("missing coverage", false),
        ("different generation", true),
    ] {
        let (mut pending, pair) = begin(&input, &rules);
        let mut current = input.2.clone();
        if case == "different generation" {
            current.shown.base_generation += 1;
            current.above.base_generation += 1;
        }
        if case == "mismatched halves" {
            current.shown.base_generation += 1;
        }
        if case == "missing coverage" {
            current.shown.layers.pop();
        }
        let wrong_target = ShowTarget {
            project_id: Some("wrong".into()),
            through: None,
        };
        let mut reply = pair_reply(&pair, &input.1, &current);
        if case == "wrong actual target" {
            reply.shown_target = &wrong_target;
        }
        let review = finished(pending.pair_finished(
            &pair,
            (case != "no reply").then_some(reply),
            &rules,
            Some(MACHINE),
        ));
        rejected(&review, Cause::CheckFailed);
        assert_eq!(review.initial_pair_changed(), verified, "{case}");
        assert!(
            pending
                .pair_finished(
                    &pair,
                    Some(pair_reply(&pair, &input.1, &input.2)),
                    &rules,
                    Some(MACHINE)
                )
                .is_none()
        );
    }
}

#[test]
fn failed_plans_do_not_issue_a_post_plan_status_or_reopen() {
    let (rules, _) = registered();
    let input = amount_input();
    let mut invalid = fixture_plan();
    invalid.record_b64url.clear();
    for reply in [
        Ok(invalid),
        Err(CallError::Module(ErrorBody::new(
            "base_generation_mismatch",
            "settings changed",
        ))),
        Err(CallError::RouteDead(Box::new(ErrorBody::new(
            "unknown_channel",
            "route closed",
        )))),
    ] {
        let refused = reply.as_ref().err().map(ToString::to_string);
        let (mut pending, ticket) = planning(&input, &rules, &[]);
        let mut review = finished(pending.plan_finished(ticket, reply, &rules, Some(MACHINE)));
        let ReviewState::NotApprovable {
            cause: Cause::PlanFailed(why),
        } = review.state()
        else {
            panic!("expected no plan, got {:?}", review.state());
        };
        assert_eq!(
            why.as_ref().map(ToString::to_string),
            refused,
            "what the service said is kept for the page and the log"
        );
        assert!(
            pending
                .plan_finished(ticket, Ok(fixture_plan()), &rules, Some(MACHINE))
                .is_none()
        );
        assert!(
            review
                .request_pair_refresh(OWNER, &rules, Some(MACHINE))
                .is_none()
        );
    }
    let input = map_input();
    let (mut pending, ticket) = planning(&input, &rules, &[]);
    let without_sibling = synthetic_plan(
        &input.0,
        2,
        PREDECESSOR,
        &json!({"set":{"team":{"amount":10,"period":"month"}}}),
    );
    let review =
        finished(pending.plan_finished(ticket, Ok(without_sibling), &rules, Some(MACHINE)));
    rejected(&review, Cause::PlanFailed(None));
}

#[test]
fn one_reviews_late_plan_can_neither_poison_nor_complete_another_review() {
    let (rules, _) = registered();
    let mut input = amount_input();
    let (mut first, first_ticket) = planning(&input, &rules, &[]);
    let review = first.invalidate().unwrap();
    rejected(&review, Cause::Invalidated);
    input.2.shown.base_generation += 1;
    input.2.above.base_generation += 1;
    let (mut second, pair) = begin(&input, &rules);
    assert_ne!(pair.id().review, first_ticket.id().review);
    let base = status(second.pair_finished(
        &pair,
        Some(pair_reply(&pair, &input.1, &input.2)),
        &rules,
        Some(MACHINE),
    ));
    let effect = plan(second.status_finished(&base, None, Some(&[]), &rules, Some(MACHINE)));
    assert_eq!(
        effect.base_generations,
        BTreeMap::from([("spend".into(), 4)])
    );
    assert!(
        first
            .plan_finished(first_ticket, Ok(fixture_plan()), &rules, Some(MACHINE))
            .is_none()
    );
    let late = Err(CallError::Module(ErrorBody::new(
        "base_generation_mismatch",
        "old generation",
    )));
    assert!(
        second
            .plan_finished(first_ticket, late, &rules, Some(MACHINE))
            .is_none()
    );
    assert!(
        second
            .plan_finished(first_ticket, Ok(fixture_plan()), &rules, Some(MACHINE))
            .is_none()
    );
    let post =
        status(second.plan_finished(effect.ticket, Ok(fixture_plan()), &rules, Some(MACHINE)));
    ready(&finished(second.status_finished(
        &post,
        None,
        Some(&[]),
        &rules,
        Some(MACHINE),
    )));
}

#[test]
fn status_scope_is_the_actual_request_filter_not_the_returned_rows() {
    let (rules, _) = registered();
    let input = amount_input();
    let subject = wire_row(&input.0, PREDECESSOR, 1);
    let mut conflicting = wire_row(&input.0, PENDING, 1);
    conflicting["pointer"] = json!("/another");
    let full = rows(&[subject.clone(), conflicting]);
    let compatible = rows(&[subject]);
    for (filter, reply) in [
        (Some("spend"), &full),
        (Some("spend"), &compatible),
        (None, &full),
    ] {
        let (mut pending, ticket) = planning(&input, &rules, &compatible);
        let post = status(pending.plan_finished(ticket, Ok(fixture_plan()), &rules, Some(MACHINE)));
        let review =
            finished(pending.status_finished(&post, filter, Some(reply), &rules, Some(MACHINE)));
        rejected(&review, Cause::CheckFailed);
        assert!(
            pending
                .status_finished(&post, None, Some(&compatible), &rules, Some(MACHINE))
                .is_none()
        );
    }
    let (mut pending, pair) = begin(&input, &rules);
    let base = status(pending.pair_finished(
        &pair,
        Some(pair_reply(&pair, &input.1, &input.2)),
        &rules,
        Some(MACHINE),
    ));
    rejected(
        &finished(pending.status_finished(
            &base,
            Some("spend"),
            Some(&compatible),
            &rules,
            Some(MACHINE),
        )),
        Cause::CheckFailed,
    );
}

#[test]
fn compatible_absent_pending_held_cleared_and_overridden_subjects_pass_the_post_plan_check() {
    let (rules, _) = registered();
    let input = amount_input();
    let applied = wire_row(&input.0, PREDECESSOR, 1);
    let mut waiting = applied.clone();
    waiting["state"] = json!("waiting");
    let mut held = applied.clone();
    held["pending"] = json!({"record_id":PENDING, "record_digest":"c".repeat(64), "generation":3, "state":"refused", "reason":"unsafe"});
    let mut overridden = applied;
    overridden["state"] = json!("applied_overridden");
    overridden["overridden"] = json!(["/limit"]);
    for (base, generation, newest) in [
        (vec![], 2, PREDECESSOR),
        (vec![waiting], 2, PREDECESSOR),
        (vec![held], 4, PENDING),
        (vec![overridden], 2, PREDECESSOR),
    ] {
        let base = rows(&base);
        let (mut pending, ticket) = planning(&input, &rules, &base);
        let answer = synthetic_plan(&input.0, generation, newest, &json!({"set":12}));
        let post = status(pending.plan_finished(ticket, Ok(answer), &rules, Some(MACHINE)));
        ready(&finished(pending.status_finished(
            &post,
            None,
            Some(&base),
            &rules,
            Some(MACHINE),
        )));
    }

    let input = map_input();
    let clear: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/config-settings-v1/fleet-map-c-clear-project-status.json"
    ))
    .unwrap();
    let base = rows(clear["reply"]["subjects"].as_array().unwrap());
    let (mut pending, ticket) = planning(&input, &rules, &base);
    let EditAction::Set(value) = &input.0.action else {
        panic!("expected a whole-map edit")
    };
    let answer = synthetic_plan(
        &input.0,
        2,
        "44444444444444444444444444444444",
        &json!({"set":value}),
    );
    let post = status(pending.plan_finished(ticket, Ok(answer), &rules, Some(MACHINE)));
    ready(&finished(pending.status_finished(
        &post,
        None,
        Some(&base),
        &rules,
        Some(MACHINE),
    )));
}

#[test]
fn changed_or_damaged_post_plan_status_is_not_approval() {
    let (rules, _) = registered();
    let input = amount_input();
    let applied = wire_row(&input.0, PREDECESSOR, 1);
    let mut held = applied.clone();
    held["pending"] = json!({"record_id":PENDING, "record_digest":"c".repeat(64), "generation":2, "state":"waiting"});
    let mut underneath = held.clone();
    underneath["reason"] = json!("changed");
    let mut damaged = applied.clone();
    damaged["record_digest"] = Value::Null;
    let mut wrong_label = applied.clone();
    wrong_label["subject_key"] = json!("00000000000000000000000000000000");
    let mut foreign_plan_id = wire_row(&input.0, PLAN_ID, 1);
    foreign_plan_id["module_id"] = json!("other");
    foreign_plan_id["subject_key"] = json!("00000000000000000000000000000000");
    for (base, newer, generation, newest) in [
        (vec![], vec![applied.clone()], 2, PREDECESSOR),
        (vec![applied.clone()], vec![damaged], 2, PREDECESSOR),
        (vec![applied.clone()], vec![wrong_label], 2, PREDECESSOR),
        (
            vec![applied.clone()],
            vec![wire_row(&input.0, PENDING, 1)],
            2,
            PREDECESSOR,
        ),
        (vec![held], vec![underneath], 3, PENDING),
        (vec![], vec![foreign_plan_id], 2, PREDECESSOR),
    ] {
        let (mut pending, ticket) = planning(&input, &rules, &rows(&base));
        let answer = synthetic_plan(&input.0, generation, newest, &json!({"set":12}));
        let post = status(pending.plan_finished(ticket, Ok(answer), &rules, Some(MACHINE)));
        let review = finished(pending.status_finished(
            &post,
            None,
            Some(&rows(&newer)),
            &rules,
            Some(MACHINE),
        ));
        rejected(&review, Cause::CheckFailed);
    }
    let (mut pending, ticket) = planning(&input, &rules, &[]);
    let post = status(pending.plan_finished(ticket, Ok(fixture_plan()), &rules, Some(MACHINE)));
    rejected(
        &finished(pending.status_finished(&post, None, None, &rules, Some(MACHINE))),
        Cause::CheckFailed,
    );
}

fn refresh(review: &mut Finished, input: &(Edit, Schema, ShowPair), rules: &Rules) {
    let ticket = review
        .request_pair_refresh(OWNER, rules, Some(MACHINE))
        .unwrap();
    review.pair_finished(
        &ticket,
        Some(pair_reply(&ticket, &input.1, &input.2)),
        rules,
        Some(MACHINE),
    );
}

#[test]
fn pair_refresh_is_single_use_and_compares_content_not_the_module_generation() {
    let (rules, _) = registered();
    let mut input = amount_input();
    let mut review = prepare(&input, &rules, fixture_plan());
    assert!(
        review
            .request_pair_refresh(OWNER + 1, &rules, Some(MACHINE))
            .is_none()
    );
    let first = review
        .request_pair_refresh(OWNER, &rules, Some(MACHINE))
        .unwrap();
    assert_eq!(first.phase(), PairPhase::Refresh);
    assert_eq!(first.id().epoch, EPOCH);
    assert!(
        review
            .request_pair_refresh(OWNER, &rules, Some(MACHINE))
            .is_none()
    );
    review.pair_finished(
        &first,
        Some(pair_reply(&first, &input.1, &input.2)),
        &rules,
        Some(MACHINE),
    );
    ready(&review);

    input.2.shown.base_generation += 1;
    input.2.above.base_generation += 1;
    input.2.shown.layers[2].document["limit_similar"] = json!(5);
    input.2.shown.effective["limit_similar"] = json!(5);
    input
        .2
        .shown
        .sources
        .insert("/limit_similar".into(), "user".into());
    input.1.raw["properties"]["limit_similar"] = json!({"type":"number"});
    let second = review
        .request_pair_refresh(OWNER, &rules, Some(MACHINE))
        .unwrap();
    assert_ne!(first.id(), second.id());
    review.pair_finished(&first, None, &rules, Some(MACHINE));
    assert!(
        review
            .request_pair_refresh(OWNER, &rules, Some(MACHINE))
            .is_none()
    );
    review.pair_finished(
        &second,
        Some(pair_reply(&second, &input.1, &input.2)),
        &rules,
        Some(MACHINE),
    );
    ready(&review);

    for half in [&mut input.2.shown, &mut input.2.above] {
        half.layers[1].document["limit"] = json!(10);
        half.effective["limit"] = json!(10);
    }
    refresh(&mut review, &input, &rules);
    rejected(&review, Cause::Invalidated);
}

#[test]
fn file_error_on_either_half_blocks_initial_evidence_and_invalidates_on_refresh() {
    let (rules, _) = registered();
    for shown in [true, false] {
        let mut input = amount_input();
        let mut review = prepare(&input, &rules, fixture_plan());
        let half = if shown {
            &mut input.2.shown
        } else {
            &mut input.2.above
        };
        half.file_error = Some(FileError {
            code: "unreadable".into(),
            message: "file cannot be read".into(),
            layer: None,
            path: None,
            pointer: None,
        });
        refresh(&mut review, &input, &rules);
        rejected(&review, Cause::Invalidated);
        let Err(review) = Pending::begin(OWNER, draft(&input), &rules, Some(MACHINE)) else {
            panic!("a file error must prevent preparation")
        };
        rejected(&review, Cause::CheckFailed);
    }
}

#[test]
fn contradictory_pair_refreshes_and_an_equal_valued_user_copy_invalidate() {
    let (rules, _) = registered();
    for case in [
        "missing source",
        "invented user source",
        "both reads omit the fleet unit",
        "false clear from default",
        "equal local copy",
    ] {
        let mut input = map_input();
        let EditAction::Set(value) = &input.0.action else {
            panic!("expected a whole-map edit")
        };
        let answer = synthetic_plan(&input.0, 2, PREDECESSOR, &json!({"set":value}));
        let mut review = prepare(&input, &rules, answer);
        let path = "/spend_limits/project/team/amount";
        match case {
            "missing source" => assert!(input.2.shown.sources.remove(path).is_some()),
            "invented user source" => assert_eq!(
                input
                    .2
                    .shown
                    .sources
                    .insert(path.into(), "user".into())
                    .as_deref(),
                Some("fleet")
            ),
            "both reads omit the fleet unit" => {
                for half in [&mut input.2.shown, &mut input.2.above] {
                    half.effective["spend_limits"]
                        .as_object_mut()
                        .unwrap()
                        .remove("project")
                        .unwrap();
                    half.sources
                        .retain(|p, _| !p.starts_with("/spend_limits/project/"));
                }
            }
            "false clear from default" => {
                *input.2.shown.effective.pointer_mut(MAP).unwrap() = json!({});
                input
                    .2
                    .shown
                    .sources
                    .retain(|p, _| !p.starts_with("/spend_limits/project/"));
                input.2.shown.sources.insert(MAP.into(), "default".into());
            }
            "equal local copy" => {
                let shown = recorded_show(include_str!(
                    "../../../../fixtures/config-settings-v1/fleet-map-k-first-copy-same-values-show.json"
                ));
                let above = recorded_show(include_str!(
                    "../../../../fixtures/config-settings-v1/fleet-map-k-first-copy-same-values-show-through-fleet.json"
                ));
                assert_eq!(shown.value_at(MAP), input.2.shown.value_at(MAP));
                assert_eq!(shown.base_generation, input.2.shown.base_generation);
                input.2 = ShowPair { shown, above };
            }
            _ => unreachable!(),
        }
        refresh(&mut review, &input, &rules);
        assert!(
            matches!(
                review.state(),
                ReviewState::NotApprovable {
                    cause: Cause::Invalidated
                }
            ),
            "{case}: {:?}",
            review.state()
        );
    }
}

#[test]
fn even_a_still_admissible_declaration_change_invalidates_identical_values() {
    let (rules, _) = registered();
    for path in ["unit", "root", "ancestor", "pattern"] {
        let mut input = map_input();
        let EditAction::Set(value) = &input.0.action else {
            panic!("expected a whole-map edit")
        };
        let answer = synthetic_plan(&input.0, 2, PREDECESSOR, &json!({"set":value}));
        let mut review = prepare(&input, &rules, answer);
        let mut raw = input.1.raw.clone();
        match path {
            "unit" => {
                raw["properties"]["spend_limits"]["properties"]["project"]["x-ck-layers"] =
                    json!(["user"])
            }
            "root" => raw["x-ck-layers"] = json!(["user"]),
            "ancestor" => raw["properties"]["spend_limits"]["x-ck-layers"] = json!(["user"]),
            "pattern" => {
                raw["patternProperties"] =
                    json!({"^spend_limits$":{"properties":{"project":{"type":"object"}}}})
            }
            _ => unreachable!(),
        }
        input.1 = schema("demo", raw);
        assert!(
            alfonso_core::panes::settings::shared::admit_with_pair(&input.1, &input.0, &input.2)
                .is_some(),
            "{path} is still admissible"
        );
        refresh(&mut review, &input, &rules);
        rejected(&review, Cause::Invalidated);
    }
}

#[test]
fn replacing_registration_revokes_idle_and_preparing_reviews_even_after_restoration() {
    let (mut rules, a) = registered();
    let identity = RegistrationIdentity::from_rules(&rules, MACHINE).unwrap();
    let input = amount_input();
    let mut idle = prepare(&input, &rules, fixture_plan());
    let (mut preparing, plan) = planning(&input, &rules, &[]);
    let read = local_read(&mut rules);
    idle.observe_registration(&rules, Some(MACHINE));
    ready(&idle);
    assert!(
        preparing
            .observe_registration(&rules, Some(MACHINE))
            .is_none()
    );

    // The completed daemon read contradicts A although the key store has not
    // changed. Deliver that observation before A comes back.
    rules.local_status_finished(&read, Ok(registration(&key(2))));
    assert!(matches!(
        identity.observe(&rules, MACHINE),
        RegistrationObservation::Replaced
    ));
    idle.observe_registration(&rules, Some(MACHINE));
    let mut stopped = preparing
        .observe_registration(&rules, Some(MACHINE))
        .expect("replacement must end preparation immediately");
    rejected(&idle, Cause::Ineligible);
    rejected(&stopped, Cause::Ineligible);

    let read = local_read(&mut rules);
    idle.observe_registration(&rules, Some(MACHINE));
    assert!(
        preparing
            .observe_registration(&rules, Some(MACHINE))
            .is_none()
    );
    rules.local_status_finished(&read, Ok(registration(&a)));
    assert!(
        matches!(
            identity.observe(&rules, MACHINE),
            RegistrationObservation::Eligible(_)
        ),
        "the classifier describes restored evidence, not the review's history"
    );
    for review in [&mut idle, &mut stopped] {
        review.observe_registration(&rules, Some(MACHINE));
        rejected(review, Cause::Ineligible);
        assert!(
            review
                .request_pair_refresh(OWNER, &rules, Some(MACHINE))
                .is_none()
        );
    }
    assert!(
        preparing
            .plan_finished(plan, Ok(fixture_plan()), &rules, Some(MACHINE))
            .is_none()
    );
}

#[test]
fn unavailable_registration_does_not_stop_preparation_or_idle_approval() {
    let (mut rules, a) = registered();
    let identity = RegistrationIdentity::from_rules(&rules, MACHINE).unwrap();
    let input = amount_input();
    let mut idle = prepare(&input, &rules, fixture_plan());
    let (mut pending, pair) = begin(&input, &rules);
    let read = local_read(&mut rules);
    assert!(matches!(
        identity.observe(&rules, MACHINE),
        RegistrationObservation::Unavailable
    ));
    idle.observe_registration(&rules, Some(MACHINE));
    ready(&idle);
    assert!(
        pending
            .observe_registration(&rules, Some(MACHINE))
            .is_none()
    );
    let base = status(pending.pair_finished(
        &pair,
        Some(pair_reply(&pair, &input.1, &input.2)),
        &rules,
        Some(MACHINE),
    ));
    let request = plan(pending.status_finished(&base, None, Some(&[]), &rules, Some(MACHINE)));
    let post =
        status(pending.plan_finished(request.ticket, Ok(fixture_plan()), &rules, Some(MACHINE)));
    let mut completed =
        finished(pending.status_finished(&post, None, Some(&[]), &rules, Some(MACHINE)));
    ready(&completed);

    rules.local_status_finished(&read, Ok(registration(&a)));
    assert!(matches!(
        identity.observe(&rules, MACHINE),
        RegistrationObservation::Eligible(_)
    ));
    idle.observe_registration(&rules, Some(MACHINE));
    completed.observe_registration(&rules, Some(MACHINE));
    ready(&idle);
    ready(&completed);

    let read = local_read(&mut rules);
    idle.observe_registration(&rules, Some(MACHINE));
    rules.local_status_finished(&read, Err(Failure::Unreachable));
    assert!(
        rules.prepare_local_turn_off().is_some(),
        "Rules still has a cached registration"
    );
    assert!(matches!(
        identity.observe(&rules, MACHINE),
        RegistrationObservation::Unavailable
    ));
    idle.observe_registration(&rules, Some(MACHINE));
    ready(&idle);
}

#[test]
fn a_disconnect_or_new_epoch_retires_tickets_without_inventing_replacement() {
    let (mut rules, a) = registered();
    let identity = RegistrationIdentity::from_rules(&rules, MACHINE).unwrap();
    let input = amount_input();
    let mut idle = prepare(&input, &rules, fixture_plan());
    let refresh = idle
        .request_pair_refresh(OWNER, &rules, Some(MACHINE))
        .unwrap();
    let (mut pending, ticket) = planning(&input, &rules, &[]);
    let post = status(pending.plan_finished(ticket, Ok(fixture_plan()), &rules, Some(MACHINE)));

    rules.observe_local_target(None);
    assert!(matches!(
        identity.observe(&rules, ""),
        RegistrationObservation::Unavailable
    ));
    idle.observe_registration(&rules, None);
    rejected(&idle, Cause::Invalidated);

    connect(&mut rules, EPOCH + 1);
    assert!(matches!(
        identity.observe(&rules, MACHINE),
        RegistrationObservation::Unavailable
    ));
    let invalidated = pending.observe_registration(&rules, Some(MACHINE)).unwrap();
    rejected(&invalidated, Cause::Invalidated);
    assert!(
        pending
            .status_finished(&post, None, Some(&[]), &rules, Some(MACHINE))
            .is_none()
    );

    let read = local_read(&mut rules);
    rules.local_status_finished(&read, Ok(registration(&a)));
    idle.pair_finished(
        &refresh,
        Some(pair_reply(&refresh, &input.1, &input.2)),
        &rules,
        Some(MACHINE),
    );
    rejected(&idle, Cause::Invalidated);
    let (mut new, ticket) = planning(&input, &rules, &[]);
    let new_post = status(new.plan_finished(ticket, Ok(fixture_plan()), &rules, Some(MACHINE)));
    assert_eq!(new_post.id().epoch, EPOCH + 1);
    assert!(
        new.status_finished(&post, None, Some(&[]), &rules, Some(MACHINE))
            .is_none()
    );
    ready(&finished(new.status_finished(
        &new_post,
        None,
        Some(&[]),
        &rules,
        Some(MACHINE),
    )));
}

#[test]
fn a_newer_draft_revision_is_permanent_invalidation() {
    let (rules, _) = registered();
    let input = amount_input();
    let mut idle = prepare(&input, &rules, fixture_plan());
    let (mut pending, ticket) = planning(&input, &rules, &[]);
    idle.edited(REVISION);
    ready(&idle);
    assert!(pending.edited(REVISION).is_none());
    let mut stopped = pending.edited(REVISION + 1).unwrap();
    idle.edited(REVISION + 1);
    for review in [&mut idle, &mut stopped] {
        review.edited(REVISION + 2);
        review.observe_registration(&rules, Some(MACHINE));
        rejected(review, Cause::Invalidated);
        assert!(
            review
                .request_pair_refresh(OWNER, &rules, Some(MACHINE))
                .is_none()
        );
    }
    assert!(
        pending
            .plan_finished(ticket, Ok(fixture_plan()), &rules, Some(MACHINE))
            .is_none()
    );
}

#[test]
fn a_foreign_pair_or_base_reply_does_not_spend_the_other_windows_ticket() {
    let (rules, _) = registered();
    let input = amount_input();
    let (mut one, a) = begin(&input, &rules);
    let Ok((mut two, b)) = Pending::begin(OWNER + 1, draft(&input), &rules, Some(MACHINE)) else {
        panic!("second window")
    };
    assert_ne!(a.id().review, b.id().review);
    assert!(two.pair_finished(&a, None, &rules, None).is_none());
    let first = status(one.pair_finished(
        &a,
        Some(pair_reply(&a, &input.1, &input.2)),
        &rules,
        Some(MACHINE),
    ));
    let second = status(two.pair_finished(
        &b,
        Some(pair_reply(&b, &input.1, &input.2)),
        &rules,
        Some(MACHINE),
    ));
    assert!(
        two.status_finished(&first, Some("spend"), None, &rules, Some(MACHINE))
            .is_none()
    );
    let second_plan = plan(two.status_finished(&second, None, Some(&[]), &rules, Some(MACHINE)));
    assert_eq!(second_plan.ticket.id().review, b.id().review);
    let post = status(two.plan_finished(
        second_plan.ticket,
        Ok(fixture_plan()),
        &rules,
        Some(MACHINE),
    ));
    ready(&finished(two.status_finished(
        &post,
        None,
        Some(&[]),
        &rules,
        Some(MACHINE),
    )));
    rejected(
        &finished(one.status_finished(&first, None, None, &rules, Some(MACHINE))),
        Cause::CheckFailed,
    );
}

#[test]
fn registration_replaced_at_each_preparation_boundary_cannot_be_restored() {
    for boundary in 0..4 {
        let (mut rules, original) = registered();
        let input = amount_input();
        let (mut p, a) = begin(&input, &rules);
        let change = |rules: &mut Rules| {
            rules.observe_keys(Keys {
                approval: Slot::HalfMade(None),
                deposit: Slot::Missing,
            })
        };
        if boundary == 0 {
            change(&mut rules);
        }
        let mut next = p.pair_finished(
            &a,
            Some(pair_reply(&a, &input.1, &input.2)),
            &rules,
            Some(MACHINE),
        );
        if boundary > 0 {
            let base = status(next);
            if boundary == 1 {
                change(&mut rules);
            }
            next = p.status_finished(&base, None, Some(&[]), &rules, Some(MACHINE));
        }
        if boundary > 1 {
            let req = plan(next);
            if boundary == 2 {
                change(&mut rules);
            }
            next = p.plan_finished(req.ticket, Ok(fixture_plan()), &rules, Some(MACHINE));
        }
        if boundary > 2 {
            let post = status(next);
            change(&mut rules);
            next = p.status_finished(&post, None, Some(&[]), &rules, Some(MACHINE));
        }
        let mut stopped = finished(next);
        rejected(&stopped, Cause::Ineligible);
        rules.observe_keys(Keys {
            approval: Slot::Found(original),
            deposit: Slot::Missing,
        });
        assert!(RegistrationIdentity::from_rules(&rules, MACHINE).is_some());
        stopped.observe_registration(&rules, Some(MACHINE));
        rejected(&stopped, Cause::Ineligible);
        assert!(
            stopped
                .request_pair_refresh(OWNER, &rules, Some(MACHINE))
                .is_none()
        );
    }
}

#[test]
fn clearing_exactly_one_shared_period_preserves_the_local_period_and_ignores_a_sibling_change() {
    let (rules, _) = registered();
    let day = "/spend_limits/overall/day_usd";
    let mut edit = edit("demo", day, json!(0));
    edit.action = EditAction::Remove;
    let raw: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/config-settings-v1/fleet-split-h-day-here-plan.json"
    ))
    .unwrap();
    let decl = &raw["reply"]["view"]["plan"]["changeset"]["apply_plan"]["snapshot"][r#"{"Declaration":"demo"}"#]
        ["value"]["value"]["value"]["schema"];
    let mut input = (
        edit,
        schema("demo", decl.clone()),
        ShowPair {
            shown: recorded_show(include_str!(
                "../../../../fixtures/config-settings-v1/fleet-split-h-day-here-show.json"
            )),
            above: recorded_show(include_str!(
                "../../../../fixtures/config-settings-v1/fleet-split-h-day-here-show-through-fleet.json"
            )),
        },
    );
    let (mut pending, pair) = begin(&input, &rules);
    let base = status(pending.pair_finished(
        &pair,
        Some(pair_reply(&pair, &input.1, &input.2)),
        &rules,
        Some(MACHINE),
    ));
    let request = plan(pending.status_finished(&base, None, Some(&[]), &rules, Some(MACHINE)));
    assert_eq!(
        serde_json::to_value(&request.edit).unwrap(),
        json!({"module_id":"demo","layer":"fleet","path":day,"remove":true})
    );
    let reply = synthetic_plan(&input.0, 2, PREDECESSOR, &json!({"clear":true}));
    let post = status(pending.plan_finished(request.ticket, Ok(reply), &rules, Some(MACHINE)));
    let mut review =
        finished(pending.status_finished(&post, None, Some(&[]), &rules, Some(MACHINE)));
    ready(&review);
    let monthly = "/spend_limits/overall/month_usd";
    for half in [&mut input.2.shown, &mut input.2.above] {
        half.base_generation += 1;
        *half.effective.pointer_mut(monthly).unwrap() = json!(2000);
        *half.layers[1].document.pointer_mut(monthly).unwrap() = json!(2000);
    }
    refresh(&mut review, &input, &rules);
    ready(&review);
    assert_eq!(input.2.shown.effective.pointer(day), Some(&json!(75)));
    for half in [&mut input.2.shown, &mut input.2.above] {
        *half.layers[1].document.pointer_mut(day).unwrap() = json!(125);
    }
    *input.2.above.effective.pointer_mut(day).unwrap() = json!(125);
    refresh(&mut review, &input, &rules);
    rejected(&review, Cause::Invalidated);
}
