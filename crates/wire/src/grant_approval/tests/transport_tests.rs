use std::{collections::VecDeque, future::poll_fn, task::Poll};

use p256::ecdsa::signature::Signer as _;
use tokio::sync::oneshot;

use super::{
    signing_tests::{TestSigner, canonical, der, software_p256},
    *,
};
use crate::wire::conn::{CancelWrite, PairedFailure};

mod status_tests;

type Reply = Result<Vec<u8>, PairedError>;

struct RecordingLink {
    calls: Mutex<Vec<(&'static str, Value)>>,
    reply: Mutex<Option<oneshot::Receiver<Reply>>>,
    cancel: Mutex<Option<CancelWrite>>,
    reads: Mutex<Vec<(&'static str, Value)>>,
    status_replies: Mutex<VecDeque<Reply>>,
}

impl PairedLink for RecordingLink {
    fn call(&self, module: &'static str, body: Vec<u8>, _: Duration) -> PairedFuture<'_, Reply> {
        let body: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(
            body["method"], "consent.get",
            "an answer must use the write transport"
        );
        self.reads.lock().unwrap().push((module, body));
        let reply = self
            .status_replies
            .lock()
            .unwrap()
            .pop_front()
            .expect("unexpected status query");
        Box::pin(async move { reply })
    }

    fn change<'a>(
        &'a self,
        module: &'static str,
        _: crate::wire::ChangeOrder,
        head: Vec<u8>,
        payload: Option<Vec<u8>>,
        _: Duration,
        cancel: &'a CancelWrite,
    ) -> PairedFuture<'a, Reply> {
        assert!(payload.is_none());
        self.calls
            .lock()
            .unwrap()
            .push((module, serde_json::from_slice(&head).unwrap()));
        *self.cancel.lock().unwrap() = Some(cancel.clone());
        let reply = self
            .reply
            .lock()
            .unwrap()
            .take()
            .expect("only one write may start");
        Box::pin(async move { reply.await.unwrap() })
    }

    fn watch(
        &self,
        _: &'static str,
        _: &'static str,
        _: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
        panic!("a consent answer must not open a watch")
    }
}

/// A link that keeps what is sent over it, and the routes that lead over it.
fn recorded(reply: Option<oneshot::Receiver<Reply>>) -> (Arc<RecordingLink>, Routes) {
    let link = Arc::new(RecordingLink {
        calls: Mutex::default(),
        reply: Mutex::new(reply),
        cancel: Mutex::default(),
        reads: Mutex::default(),
        status_replies: Mutex::default(),
    });
    let routes = Routes(Conn::Paired {
        fingerprint: COMPUTER.into(),
        name: None,
        link: link.clone(),
    });
    (link, routes)
}

fn recording(
    index: usize,
    registered: bool,
) -> (Fixture, Arc<RecordingLink>, oneshot::Sender<Reply>) {
    let (sender, receiver) = oneshot::channel();
    let (link, routes) = recorded(Some(receiver));
    (
        Fixture::with_routes(index, registered, routes),
        link,
        sender,
    )
}

fn live<'a, Z>(fixture: &'a Fixture, zone: &'a Z) -> SendContext<'a, Z> {
    SendContext {
        approvals: &fixture.approvals,
        registration: &fixture.registration,
        routes: &fixture.routes,
        zone,
    }
}

fn start(
    rules: &mut Rules,
    current: &Current<'_, impl TimeZone>,
    opening: &Opening,
    decision: Decision,
) -> Result<Started, Refusal> {
    let intent = rules.prepare(current, opening, decision)?;
    let (mut gate, now) = pressed(OWNER, &intent);
    rules.start(current, &mut gate, now, intent)
}

fn answer(
    fixture: &Fixture,
    rules: &mut Rules,
    opening: &Opening,
    decision: Decision,
    now_ms: i64,
) -> AnswerRequest {
    let current = fixture.at(now_ms, &Utc);
    match start(rules, &current, opening, decision).unwrap() {
        Started::Ready(request) => request,
        Started::Sign(job) => {
            let signature = URL_SAFE_NO_PAD
                .decode(
                    fixture.example["approve"]["params"]["grantSignature"]["signature_b64url"]
                        .as_str()
                        .unwrap(),
                )
                .unwrap();
            let result = job.run(&TestSigner(|_: SigningInput<'_>| Ok(signature.clone())));
            rules.signing_finished(&current, result).unwrap()
        }
    }
}

fn dispatch(
    fixture: &Fixture,
    rules: &mut Rules,
    request: AnswerRequest,
    now_ms: i64,
) -> PendingSend {
    rules
        .dispatch(
            &live(fixture, &Utc),
            || now_ms,
            fixture.routes.0.clone(),
            request,
        )
        .unwrap()
}

pub(super) async fn handoff(
    rules: &mut Rules,
    live: &SendContext<'_, impl TimeZone>,
    clock: impl FnOnce() -> i64,
    pending: PendingSend,
) -> Handoff {
    let mut args = Some((clock, pending));
    poll_fn(|cx| {
        let (clock, pending) = args.take().unwrap();
        Poll::Ready(rules.handoff(live, clock, pending, cx))
    })
    .await
}

fn not_sent(outcome: Handoff, link: &RecordingLink, case: &str) {
    assert!(
        matches!(outcome, Handoff::Complete(AnswerOutcome::NotSent)),
        "{case}: handoff must refuse the write"
    );
    assert!(
        link.calls.lock().unwrap().is_empty(),
        "{case}: no transport call may start"
    );
}

#[tokio::test]
async fn handoff_starts_the_served_approvals_before_returning_a_spawnable_continuation() {
    for (index, now_ms) in [(0, NOW), (1, 1_800_000_000_000)] {
        let (fixture, link, reply) = recording(index, true);
        let mut rules = Rules::default();
        let opening = rules
            .open(&fixture.at(now_ms, &Utc), OWNER, &fixture.id)
            .unwrap();
        let answer = answer(&fixture, &mut rules, &opening, Decision::Allow, now_ms);
        let pending = dispatch(&fixture, &mut rules, answer, now_ms);
        assert!(link.calls.lock().unwrap().is_empty(), "dispatch is inert");
        assert_eq!(
            start(
                &mut rules,
                &fixture.at(now_ms, &Utc),
                &opening,
                Decision::Decline
            )
            .err(),
            Some(Refusal::Busy)
        );

        let Handoff::Pending(continuation) =
            handoff(&mut rules, &live(&fixture, &Utc), || now_ms, pending).await
        else {
            panic!("the first poll must wait for the reply");
        };
        {
            let calls = link.calls.lock().unwrap();
            let [(module, body)] = calls.as_slice() else {
                panic!("one change must have started before handoff returns");
            };
            assert_eq!(*module, "cingulate");
            assert_eq!(body.as_object().unwrap().len(), 2);
            assert_eq!(body["method"], fixture.example["approve"]["method"]);
            assert_eq!(
                canonical(&body["params"]),
                canonical(&fixture.example["approve"]["params"])
            );
        }
        let running = tokio::spawn(continuation);
        reply
            .send(Ok(
                serde_json::to_vec(&fixture.example["approve"]["reply"]).unwrap()
            ))
            .unwrap();
        assert_eq!(
            running.await.unwrap(),
            AnswerOutcome::Unknown,
            "the phone reply cannot prove our answer"
        );
        assert_eq!(link.calls.lock().unwrap().len(), 1);
    }
}

#[tokio::test]
async fn an_identical_relist_unrelated_get_and_key_change_leave_decline_unchanged() {
    let (mut fixture, link, reply) = recording(0, true);
    let mut rules = Rules::default();
    let opening = fixture.open(&mut rules, OWNER);
    let request = answer(&fixture, &mut rules, &opening, Decision::Decline, NOW);
    let pending = dispatch(&fixture, &mut rules, request, NOW);
    fixture.relist();
    let mut other = fixture.record();
    other["elicitationId"] = json!("other");
    fixture.observe(ReadKind::Get("other".into()), &json!({"result": other}));
    fixture.registration.observe_keys(missing_keys());

    let Handoff::Pending(mut continuation) =
        handoff(&mut rules, &live(&fixture, &Utc), || NOW, pending).await
    else {
        panic!("the held Decline must still reach transport");
    };
    assert_eq!(
        *link.calls.lock().unwrap(),
        [(
            "cingulate",
            json!({
                "method": "consent.answer",
                "params": {
                    "elicitationId": fixture.id,
                    "choiceId": "decline",
                    "clientFeatures": ["grant-card", "grant-card-groups"],
                }
            })
        )]
    );
    assert!(!link.cancel.lock().unwrap().as_ref().unwrap().cancelled());
    reply
        .send(Err(PairedError::NotSent(PairedFailure::CannotBeReached)))
        .unwrap();
    assert_eq!((&mut continuation).await, AnswerOutcome::NotSent);
    let next = start(&mut rules, &fixture.current(), &opening, Decision::Decline).unwrap();
    drop(continuation);
    assert!(
        next.is_reserved(),
        "dropping a completed continuation cannot affect the new attempt"
    );
    assert_eq!(link.calls.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn handoff_refuses_live_route_card_and_pairing_changes_without_any_call() {
    for decision in [Decision::Allow, Decision::Decline] {
        for case in [
            "removal",
            "failed list",
            "new link at same generation",
            "pairing changed and restored",
            "opening lost",
        ] {
            let (mut fixture, link, _reply) = recording(0, true);
            let mut rules = Rules::default();
            let opening = fixture.open(&mut rules, OWNER);
            let request = answer(&fixture, &mut rules, &opening, decision, NOW);
            let pending = dispatch(&fixture, &mut rules, request, NOW);
            match case {
                "removal" => {
                    fixture
                        .approvals
                        .apply_there(COMPUTER, Update::Removed(fixture.id.clone()));
                }
                "failed list" => {
                    fixture
                        .approvals
                        .apply_there(COMPUTER, Update::Failed("read failed".into()));
                }
                "new link at same generation" => {
                    fixture.routes = Routes::default();
                    fixture.register();
                    fixture.relist();
                }
                "pairing changed and restored" => {
                    fixture.registration.pair(pairing(2));
                    fixture.registration.pair(pairing(1));
                    fixture.register();
                    fixture.relist();
                }
                "opening lost" => drop(opening),
                _ => unreachable!(),
            }
            let outcome = handoff(&mut rules, &live(&fixture, &Utc), || NOW, pending).await;
            not_sent(outcome, &link, case);
        }
    }
}

#[tokio::test]
async fn handoff_samples_the_clock_again_and_refuses_at_the_answer_deadline() {
    for decision in [Decision::Allow, Decision::Decline] {
        let (fixture, link, _reply) = recording(0, true);
        let mut rules = Rules::default();
        let opening = fixture.open(&mut rules, OWNER);
        let expiry = fixture.card().expires_at.unwrap();
        let request = answer(&fixture, &mut rules, &opening, decision, NOW);
        let clock = std::cell::Cell::new(expiry - 1);
        let live = live(&fixture, &Utc);
        let pending = rules
            .dispatch(&live, || clock.get(), fixture.routes.0.clone(), request)
            .unwrap();
        clock.set(expiry);
        let outcome = handoff(&mut rules, &live, || clock.get(), pending).await;
        not_sent(outcome, &link, "answer deadline passed after dispatch");
    }
}

#[tokio::test]
async fn handoff_refuses_allow_after_a_zone_key_or_permission_lifetime_change() {
    for case in ["zone", "approval key", "permission expiry"] {
        let (mut fixture, link, _reply) = recording(0, false);
        let signer = software_p256(&mut fixture);
        let expiry = NOW + 1000;
        let mut record = fixture.record();
        edit_fixture(&mut record, |payload, card, _| {
            payload["expires_at_ms"] = json!(expiry);
            card["expires_at_ms"] = json!(expiry);
        });
        fixture.list_record(record);
        assert!(expiry < fixture.card().expires_at.unwrap());
        let mut rules = Rules::default();
        let opening = fixture.open(&mut rules, OWNER);
        let initial_zone = FixedOffset::east_opt(0).unwrap();
        let current = fixture.at(NOW, &initial_zone);
        let Started::Sign(job) = start(&mut rules, &current, &opening, Decision::Allow).unwrap()
        else {
            panic!("Allow must sign");
        };
        let result = job.run(&TestSigner(|input: SigningInput<'_>| {
            Ok(der(signer.sign(input.text())))
        }));
        let request = rules.signing_finished(&current, result).unwrap();
        let pending = rules
            .dispatch(
                &live(&fixture, &initial_zone),
                || NOW,
                fixture.routes.0.clone(),
                request,
            )
            .unwrap();

        if case == "approval key" {
            fixture.registration.observe_keys(missing_keys());
        }
        let zone = FixedOffset::east_opt(if case == "zone" { 3600 } else { 0 }).unwrap();
        let clock = || {
            if case == "permission expiry" {
                expiry
            } else {
                NOW
            }
        };
        let outcome = handoff(&mut rules, &live(&fixture, &zone), clock, pending).await;
        not_sent(outcome, &link, case);
        assert!(
            start(
                &mut rules,
                &fixture.at(clock(), &zone),
                &opening,
                Decision::Decline
            )
            .is_ok(),
            "a refused handoff frees the slot"
        );
    }
}

#[tokio::test]
async fn dispatch_refuses_expiry_and_a_different_actual_connection() {
    let (fixture, link, _reply) = recording(0, true);
    let mut rules = Rules::default();
    for decision in [Decision::Allow, Decision::Decline] {
        let opening = fixture.open(&mut rules, OWNER);
        let live = live(&fixture, &Utc);
        let request = answer(&fixture, &mut rules, &opening, decision, NOW);
        assert_eq!(
            rules
                .dispatch(&live, || NOW, Routes::default().0, request)
                .err(),
            Some(AnswerOutcome::NotSent)
        );
        let request = answer(&fixture, &mut rules, &opening, decision, NOW);
        let expiry = fixture.card().expires_at.unwrap();
        assert_eq!(
            rules
                .dispatch(&live, || expiry, fixture.routes.0.clone(), request)
                .err(),
            Some(AnswerOutcome::NotSent)
        );
    }
    assert!(link.calls.lock().unwrap().is_empty());
}

#[tokio::test]
async fn abandonment_and_cancellation_before_handoff_release_only_their_attempt() {
    let (fixture, link, _reply) = recording(0, false);
    let mut rules = Rules::default();
    let opening = fixture.open(&mut rules, OWNER);
    let request = answer(&fixture, &mut rules, &opening, Decision::Decline, NOW);
    drop(dispatch(&fixture, &mut rules, request, NOW));

    let request = answer(&fixture, &mut rules, &opening, Decision::Decline, NOW);
    let old = dispatch(&fixture, &mut rules, request, NOW);
    rules.cancel(&fixture.current(), &opening);
    let opening = fixture.open(&mut rules, OWNER);
    let request = answer(&fixture, &mut rules, &opening, Decision::Decline, NOW);
    let next = dispatch(&fixture, &mut rules, request, NOW);
    let outcome = handoff(&mut rules, &live(&fixture, &Utc), || NOW, old).await;
    not_sent(outcome, &link, "cancelled pending send");
    let Handoff::Pending(_continuation) =
        handoff(&mut rules, &live(&fixture, &Utc), || NOW, next).await
    else {
        panic!("the newer attempt must start with an uncancelled flag");
    };
    assert_eq!(link.calls.lock().unwrap().len(), 1);
    assert!(!link.cancel.lock().unwrap().as_ref().unwrap().cancelled());
}

#[tokio::test]
async fn retirement_after_handoff_cancels_the_real_write_but_does_not_release() {
    let (mut fixture, link, reply) = recording(0, true);
    let mut rules = Rules::default();
    let opening = fixture.open(&mut rules, OWNER);
    let request = answer(&fixture, &mut rules, &opening, Decision::Allow, NOW);
    let pending = dispatch(&fixture, &mut rules, request, NOW);
    let Handoff::Pending(continuation) =
        handoff(&mut rules, &live(&fixture, &Utc), || NOW, pending).await
    else {
        panic!("the write should start");
    };
    fixture.registration.observe_keys(missing_keys());
    rules.recheck(&fixture.current());
    assert!(link.cancel.lock().unwrap().as_ref().unwrap().cancelled());
    assert_eq!(
        start(&mut rules, &fixture.current(), &opening, Decision::Decline).err(),
        Some(Refusal::Busy)
    );
    reply
        .send(Err(PairedError::Failed(PairedFailure::CannotBeReached)))
        .unwrap();
    assert_eq!(continuation.await, AnswerOutcome::Unknown);
    assert_eq!(
        start(&mut rules, &fixture.current(), &opening, Decision::Decline).err(),
        Some(Refusal::Busy)
    );
    assert_eq!(link.calls.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn dropping_a_started_continuation_leaves_the_attempt_uncertain() {
    let (fixture, link, _reply) = recording(0, false);
    let mut rules = Rules::default();
    let opening = fixture.open(&mut rules, OWNER);
    let request = answer(&fixture, &mut rules, &opening, Decision::Decline, NOW);
    let pending = dispatch(&fixture, &mut rules, request, NOW);
    let Handoff::Pending(continuation) =
        handoff(&mut rules, &live(&fixture, &Utc), || NOW, pending).await
    else {
        panic!("the write should start");
    };
    drop(continuation);
    assert!(link.cancel.lock().unwrap().as_ref().unwrap().cancelled());
    drop(opening);
    let reopened = fixture.open(&mut rules, OWNER);
    assert_eq!(
        start(&mut rules, &fixture.current(), &reopened, Decision::Decline).err(),
        Some(Refusal::Busy)
    );
    assert_eq!(link.calls.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_second_window_cannot_cancel_or_replace_the_first_windows_answer() {
    let (fixture, link, reply) = recording(0, true);
    let mut rules = Rules::default();
    let first = fixture.open(&mut rules, OWNER);
    let second = fixture.open(&mut rules, OWNER + 1);
    let request = answer(&fixture, &mut rules, &first, Decision::Decline, NOW);
    let pending = dispatch(&fixture, &mut rules, request, NOW);
    rules.cancel(&fixture.current(), &second);
    let second = fixture.open(&mut rules, OWNER + 1);
    assert!(link.calls.lock().unwrap().is_empty());
    let Handoff::Pending(continuation) =
        handoff(&mut rules, &live(&fixture, &Utc), || NOW, pending).await
    else {
        panic!("the first window still owns this answer");
    };
    let intent = rules
        .prepare(&fixture.current(), &second, Decision::Allow)
        .unwrap();
    let (mut gate, now) = pressed(OWNER + 1, &intent);
    assert_eq!(
        rules
            .start(&fixture.current(), &mut gate, now, intent)
            .err(),
        Some(Refusal::Busy)
    );
    drop(second);
    assert!(!link.cancel.lock().unwrap().as_ref().unwrap().cancelled());
    drop(first);
    assert!(link.cancel.lock().unwrap().as_ref().unwrap().cancelled());
    let reopened = fixture.open(&mut rules, OWNER);
    assert_eq!(
        start(&mut rules, &fixture.current(), &reopened, Decision::Allow).err(),
        Some(Refusal::Busy)
    );
    // The transport, not the closing window, can prove the answer never went out.
    reply
        .send(Err(PairedError::NotSent(PairedFailure::CannotBeReached)))
        .unwrap();
    assert_eq!(continuation.await, AnswerOutcome::NotSent);
    assert!(
        start(&mut rules, &fixture.current(), &reopened, Decision::Allow)
            .unwrap()
            .is_reserved()
    );
    assert_eq!(link.calls.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn immediate_cingulate_store_busy_is_not_retried() {
    let (fixture, link, reply) = recording(0, false);
    let mut rules = Rules::default();
    let opening = fixture.open(&mut rules, OWNER);
    let request = answer(&fixture, &mut rules, &opening, Decision::Decline, NOW);
    let pending = dispatch(&fixture, &mut rules, request, NOW);
    reply
        .send(Err(PairedError::Refused {
            code: "store_busy".into(),
            message: "Busy".into(),
            detail: Some(json!({"retry_after_ms": 1})),
        }))
        .unwrap();
    let outcome = handoff(&mut rules, &live(&fixture, &Utc), || NOW, pending).await;
    assert!(matches!(outcome, Handoff::Complete(AnswerOutcome::Unknown)));
    assert_eq!(
        start(&mut rules, &fixture.current(), &opening, Decision::Decline).err(),
        Some(Refusal::Busy)
    );
    assert_eq!(link.calls.lock().unwrap().len(), 1);
}
