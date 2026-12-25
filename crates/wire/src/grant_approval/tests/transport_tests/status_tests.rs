use super::*;

mod automatic_tests;

fn status_context(fixture: &mut Fixture) -> StatusContext<'_, Utc> {
    StatusContext {
        approvals: &mut fixture.approvals,
        registration: &fixture.registration,
        routes: &fixture.routes,
        zone: &Utc,
    }
}

fn begin(rules: &mut Rules, fixture: &mut Fixture) -> StatusRead {
    let id = fixture.id.clone();
    rules
        .begin_status(&mut status_context(fixture), NOW, COMPUTER, &id)
        .unwrap()
}

fn finish(rules: &mut Rules, fixture: &mut Fixture, status: StatusResult) -> Option<bool> {
    rules.status_finished(&mut status_context(fixture), NOW, status)
}

fn queue(link: &RecordingLink, record: &Value) {
    link.status_replies
        .lock()
        .unwrap()
        .push_back(Ok(serde_json::to_vec(&json!({"result": record})).unwrap()));
}

fn busy(rules: &mut Rules, fixture: &Fixture, opening: &Opening, decision: Decision) {
    assert_eq!(
        start(rules, &fixture.current(), opening, decision).err(),
        Some(Refusal::Busy)
    );
}

async fn start_write(rules: &mut Rules, fixture: &Fixture, opening: &Opening) -> Continuation {
    let request = answer(fixture, rules, opening, Decision::Decline, NOW);
    let pending = dispatch(fixture, rules, request, NOW);
    let Handoff::Pending(continuation) =
        handoff(rules, &live(fixture, &Utc), || NOW, pending).await
    else {
        panic!("expected a started write waiting on transport");
    };
    continuation
}

#[tokio::test]
async fn setup_stays_unavailable_while_a_decline_may_have_arrived() {
    let (mut fixture, _, reply) = recording(0, false);
    super::super::setup_tests::fresh_off(&mut fixture);
    let mut rules = Rules::default();
    let opening = fixture.open(&mut rules, OWNER);
    assert!(matches!(
        rules.setup_readiness(&fixture.current(), &opening),
        SetupReadiness::Offer(_)
    ));
    let sent = start_write(&mut rules, &fixture, &opening).await;
    assert_eq!(rules.opening_phase(&opening), Some(SlotPhase::Outstanding));
    assert!(matches!(
        rules.setup_readiness(&fixture.current(), &opening),
        SetupReadiness::Unavailable
    ));
    reply
        .send(Err(PairedError::Failed(PairedFailure::CannotBeReached)))
        .unwrap();
    assert_eq!(sent.await, AnswerOutcome::Unknown);
    assert_eq!(rules.opening_phase(&opening), Some(SlotPhase::Checking));
    assert!(matches!(
        rules.setup_readiness(&fixture.current(), &opening),
        SetupReadiness::Unavailable
    ));
}

#[tokio::test]
async fn only_a_status_read_issued_after_loss_releases_and_requires_a_fresh_press() {
    for abandon in [false, true] {
        let (mut fixture, link, reply) = recording(0, false);
        let mut rules = Rules::default();
        let opening = fixture.open(&mut rules, OWNER);
        let continuation = start_write(&mut rules, &fixture, &opening).await;
        let early = begin(&mut rules, &mut fixture);

        // A cancelled or dropped first call never supplies a reusable token.
        rules.cancel(&fixture.current(), &opening);
        if abandon {
            drop(continuation);
        } else {
            reply
                .send(Err(PairedError::Failed(PairedFailure::CannotBeReached)))
                .unwrap();
            assert_eq!(continuation.await, AnswerOutcome::Unknown);
        }
        assert!(link.cancel.lock().unwrap().as_ref().unwrap().cancelled());
        queue(&link, &fixture.record());
        assert!(finish(&mut rules, &mut fixture, early.run().await).is_some());
        let reopened = fixture.open(&mut rules, OWNER);
        busy(&mut rules, &fixture, &reopened, Decision::Decline);

        let stale_intent = rules
            .prepare(&fixture.current(), &reopened, Decision::Decline)
            .unwrap();
        let (mut gate, now) = pressed(OWNER, &stale_intent);
        let newer = begin(&mut rules, &mut fixture);
        queue(&link, &fixture.record());
        assert!(finish(&mut rules, &mut fixture, newer.run().await).is_some());
        assert_eq!(
            rules
                .start(&fixture.current(), &mut gate, now, stale_intent)
                .err(),
            Some(Refusal::NotAuthorized)
        );
        assert!(
            start(&mut rules, &fixture.current(), &reopened, Decision::Decline)
                .unwrap()
                .is_reserved()
        );
        assert_eq!(link.calls.lock().unwrap().len(), 1);
        let expected = json!({"method": "consent.get", "params": {
            "elicitationId": fixture.id,
            "clientFeatures": ["grant-card", "grant-card-groups", "grant-card-secrets", "grant-card-batch", "grant-card-alternatives", "served-time"]
        }});
        assert_eq!(
            *link.reads.lock().unwrap(),
            vec![("cingulate", expected.clone()), ("cingulate", expected)]
        );
    }
}

#[tokio::test]
async fn immediate_unknown_is_stamped_before_handoff_returns() {
    for lost in [false, true] {
        let (mut fixture, link, reply) = recording(0, false);
        let mut rules = Rules::default();
        let opening = fixture.open(&mut rules, OWNER);
        let request = answer(&fixture, &mut rules, &opening, Decision::Decline, NOW);
        let pending = dispatch(&fixture, &mut rules, request, NOW);
        let route = fixture.routes.paired(COMPUTER).unwrap();
        let conn = route.conn().unwrap();
        let earlier = fixture
            .approvals
            .begin_read(
                &route,
                conn,
                ReadKind::Get(fixture.id.clone()),
                &fixture.routes,
                &fixture.registration,
            )
            .unwrap();
        reply
            .send(if lost {
                Err(PairedError::Failed(PairedFailure::CannotBeReached))
            } else {
                Ok(b"{}".to_vec())
            })
            .unwrap();
        assert!(matches!(
            handoff(&mut rules, &live(&fixture, &Utc), || NOW, pending).await,
            Handoff::Complete(AnswerOutcome::Unknown)
        ));
        let body = serde_json::to_vec(&json!({"result": fixture.record()})).unwrap();
        let parsed = earlier.parse_get(Some(&body)).unwrap();
        assert!(
            fixture
                .approvals
                .apply_observed(
                    &route,
                    conn,
                    earlier,
                    parsed,
                    &fixture.routes,
                    &fixture.registration,
                )
                .is_some()
        );
        busy(&mut rules, &fixture, &opening, Decision::Decline);
        let status = begin(&mut rules, &mut fixture);
        queue(&link, &fixture.record());
        assert!(finish(&mut rules, &mut fixture, status.run().await).is_some());
        assert!(
            start(&mut rules, &fixture.current(), &opening, Decision::Decline)
                .unwrap()
                .is_reserved()
        );
        assert_eq!(link.calls.lock().unwrap().len(), 1);
    }
}

#[tokio::test]
async fn status_older_than_a_new_carrier_list_neither_changes_the_card_nor_releases() {
    let (mut fixture, link, _reply) = recording(0, false);
    let mut rules = Rules::default();
    let opening = fixture.open(&mut rules, OWNER);
    drop(start_write(&mut rules, &fixture, &opening).await);
    let delayed = begin(&mut rules, &mut fixture);
    queue(&link, &fixture.record());
    let delayed = delayed.run().await;

    let mut new_carrier = fixture.record();
    edit_fixture(&mut new_carrier, |payload, card, _| {
        payload["expires_at_ms"] = json!(NOW + 1000);
        card["expires_at_ms"] = json!(NOW + 1000);
    });
    fixture.list_record(new_carrier);
    let replacement = fixture.card().grant_frame_fingerprint().unwrap();
    assert_eq!(finish(&mut rules, &mut fixture, delayed), None);
    assert_eq!(fixture.card().grant_frame_fingerprint(), Some(replacement));
    let reopened = fixture.open(&mut rules, OWNER);
    busy(&mut rules, &fixture, &reopened, Decision::Decline);
}

#[tokio::test]
async fn ambiguous_pending_cannot_release_but_answered_settles_without_credit() {
    let (mut fixture, link, _reply) = recording(0, true);
    let mut rules = Rules::default();
    let opening = fixture.open(&mut rules, OWNER);
    drop(start_write(&mut rules, &fixture, &opening).await);

    let mut ambiguous = fixture.record();
    let answered = answered_decline(&fixture);
    for key in ["answeredChoiceId", "answeredAtMs", "answeredDevice"] {
        ambiguous[key] = answered[key].clone();
    }
    let read = begin(&mut rules, &mut fixture);
    queue(&link, &ambiguous);
    assert_eq!(
        finish(&mut rules, &mut fixture, read.run().await),
        Some(false)
    );
    assert_eq!(
        rules
            .prepare(&fixture.current(), &opening, Decision::Allow)
            .err(),
        Some(Refusal::Unavailable)
    );
    for (field, nested, value) in [
        ("answeredChoiceId", false, json!("decline")),
        ("answeredAtMs", false, json!(NOW)),
        ("answeredDevice", false, json!("a device")),
        ("answeredSurface", false, json!("operator_app")),
        ("error", false, json!({"code": "elicitation_not_found"})),
        ("ok", true, json!(true)),
        ("alreadyAnswered", true, json!(false)),
        ("code", true, json!("conflict")),
        ("elicitation", true, json!({})),
    ] {
        let read = begin(&mut rules, &mut fixture);
        let mut reply = json!({"result": fixture.record()});
        if nested {
            reply["result"][field] = value;
        } else {
            reply[field] = value;
        }
        link.status_replies
            .lock()
            .unwrap()
            .push_back(Ok(serde_json::to_vec(&reply).unwrap()));
        assert_eq!(
            finish(&mut rules, &mut fixture, read.run().await),
            Some(false),
            "{field}"
        );
    }
    fixture.relist();
    let reopened = fixture.open(&mut rules, OWNER);
    busy(&mut rules, &fixture, &reopened, Decision::Allow);

    let earlier = begin(&mut rules, &mut fixture);
    queue(&link, &fixture.record());
    let earlier = earlier.run().await;
    let read = begin(&mut rules, &mut fixture);
    queue(&link, &answered);
    assert!(finish(&mut rules, &mut fixture, read.run().await).is_some());
    assert_eq!(finish(&mut rules, &mut fixture, earlier), None);
    assert_eq!(
        rules
            .prepare(&fixture.current(), &reopened, Decision::Decline)
            .err(),
        Some(Refusal::Unavailable)
    );
    fixture.relist();
    let reopened = fixture.open(&mut rules, OWNER);
    for choice in [Decision::Allow, Decision::Decline] {
        busy(&mut rules, &fixture, &reopened, choice);
    }
    assert_eq!(link.calls.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_shorter_pending_release_replaces_the_old_deadline_before_the_next_press() {
    let (mut fixture, link, _reply) = recording(0, false);
    let mut rules = Rules::default();
    let opening = fixture.open(&mut rules, OWNER);
    drop(start_write(&mut rules, &fixture, &opening).await);

    let old = fixture.card().expires_at.unwrap();
    let shorter = NOW + 100;
    assert!(shorter < old);
    let mut pending = fixture.record();
    pending["expiresAtMs"] = json!(shorter);
    let read = begin(&mut rules, &mut fixture);
    queue(&link, &pending);
    assert!(finish(&mut rules, &mut fixture, read.run().await).is_some());
    assert_eq!(fixture.card().expires_at, Some(shorter));
    let reopened = fixture.open(&mut rules, OWNER);
    let intent = rules
        .prepare(&fixture.current(), &reopened, Decision::Decline)
        .unwrap();
    let (mut gate, now) = pressed(OWNER, &intent);
    assert_eq!(
        rules
            .start(&fixture.at(shorter, &Utc), &mut gate, now, intent)
            .err(),
        Some(Refusal::Unavailable)
    );
    assert_eq!(link.calls.lock().unwrap().len(), 1);
}

fn answered_decline(fixture: &Fixture) -> Value {
    let mut record = fixture.record();
    let device = fixture.registration.pairing_identity(COMPUTER).unwrap();
    record["state"] = json!("answered");
    record["answeredDevice"] = json!(device.device_fingerprint());
    record["answeredChoiceId"] = json!("decline");
    record["answeredAtMs"] = json!(NOW);
    record
}

#[tokio::test]
async fn completed_continuations_settle_or_release_without_running_the_drop_guard() {
    for (retired, expected) in [
        (false, AnswerOutcome::Accepted),
        (true, AnswerOutcome::Unknown),
        (false, AnswerOutcome::Refused),
    ] {
        let (fixture, link, reply) = recording(0, false);
        let mut rules = Rules::default();
        let opening = fixture.open(&mut rules, OWNER);
        let mut continuation = start_write(&mut rules, &fixture, &opening).await;
        if retired {
            rules.cancel(&fixture.current(), &opening);
        }
        let body = if expected == AnswerOutcome::Refused {
            json!({"error": {"code": "elicitation_invalid_answer", "message": "Bad answer"}})
        } else {
            json!({"result": {"ok": true, "alreadyAnswered": false, "elicitation": answered_decline(&fixture)}})
        };
        reply.send(Ok(serde_json::to_vec(&body).unwrap())).unwrap();
        assert_eq!((&mut continuation).await, expected);
        drop(continuation);

        let reopened = fixture.open(&mut rules, OWNER);
        if expected == AnswerOutcome::Refused {
            assert!(
                start(&mut rules, &fixture.current(), &reopened, Decision::Decline)
                    .unwrap()
                    .is_reserved()
            );
        } else {
            busy(&mut rules, &fixture, &reopened, Decision::Decline);
            assert!(
                rules
                    .state
                    .lock()
                    .unwrap()
                    .status_basis(&reopened.facts.key)
                    .is_none(),
                "confirmed replies settle even after an opening retires"
            );
        }
        assert_eq!(link.calls.lock().unwrap().len(), 1);
    }
}

#[tokio::test]
async fn only_matching_checked_receipts_extend_retention_and_never_shorten_it() {
    for (extends, matching) in [(true, true), (false, true), (true, false)] {
        let (mut fixture, _link, reply) = recording(0, false);
        let mut rules = Rules::default();
        let mut pending = fixture.record();
        let longest = pending["expiresAtMs"].as_i64().unwrap();
        let original = NOW + 100;
        assert!(original < longest);
        pending["expiresAtMs"] = json!(original);
        // The constructor listed the recorded long deadline. Start with a
        // reader that has only observed the short one.
        fixture.approvals = Approvals::default();
        fixture.list_record(pending);
        let opening = fixture.open(&mut rules, OWNER);
        let continuation = start_write(&mut rules, &fixture, &opening).await;
        let mut receipt = answered_decline(&fixture);
        receipt["expiresAtMs"] = json!(if extends { longest } else { NOW + 50 });
        if !matching {
            receipt["grant"]["record_b64url"] = json!("YQ");
        }
        // The old answer deadline retires the opening, but an in-flight reply
        // can still establish a longer hold for the same card and carrier.
        if extends && matching {
            rules.recheck(&fixture.at(original, &Utc));
        }
        let body =
            json!({"result": {"ok": true, "alreadyAnswered": false, "elicitation": receipt}});
        reply.send(Ok(serde_json::to_vec(&body).unwrap())).unwrap();
        let expected = if matching && !extends {
            AnswerOutcome::Accepted
        } else {
            AnswerOutcome::Unknown
        };
        assert_eq!(continuation.await, expected);

        let expected_deadline = if extends && matching {
            longest
        } else {
            original
        };
        let key = &opening.facts.key;
        let held = rules.state.lock().unwrap().retention_deadline(key);
        assert_eq!(held, Some(expected_deadline));
        rules.recheck(&fixture.at(expected_deadline, &Utc));
        let held = rules.state.lock().unwrap().retention_deadline(key);
        assert_eq!(held, None);
    }
}

#[tokio::test]
async fn a_disappeared_extension_still_sets_the_retention_limit() {
    let (mut fixture, link, _reply) = recording(0, true);
    let mut rules = Rules::default();
    let original = fixture.record();
    let longest = original["expiresAtMs"].as_i64().unwrap();
    assert!(NOW + 300 < longest);
    let mut shorter = original.clone();
    shorter["expiresAtMs"] = json!(NOW + 100);
    fixture.approvals = Approvals::default();
    fixture.list_record(shorter);
    let opening = fixture.open(&mut rules, OWNER);
    drop(start_write(&mut rules, &fixture, &opening).await);

    // The rules never see the extension in the public map before it vanishes.
    fixture.list_record(original.clone());
    fixture
        .approvals
        .apply_there(COMPUTER, Update::Removed(fixture.id.clone()));
    let mut relisted = original;
    relisted["expiresAtMs"] = json!(NOW + 300);
    fixture.list_record(relisted);
    let between = fixture.at(NOW + 200, &Utc);
    let reopened = rules.open(&between, OWNER, &fixture.id).unwrap();
    for choice in [Decision::Allow, Decision::Decline] {
        assert_eq!(
            start(&mut rules, &between, &reopened, choice).err(),
            Some(Refusal::Busy)
        );
    }
    rules.recheck(&fixture.at(longest - 1, &Utc));
    assert!(
        rules
            .state
            .lock()
            .unwrap()
            .status_basis(&reopened.facts.key)
            .is_some()
    );
    rules.recheck(&fixture.at(longest, &Utc));
    assert!(
        rules
            .state
            .lock()
            .unwrap()
            .status_basis(&reopened.facts.key)
            .is_none()
    );
    assert_eq!(link.calls.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn removed_lost_answers_expire_individually_without_losing_a_later_one() {
    let (mut fixture, link, mut reply) = recording(0, false);
    let mut rules = Rules::default();
    let mut issued = Vec::new();
    for number in 1..=16 {
        fixture.id = format!("el_{number:032x}");
        let mut row = fixture.record();
        let deadline = NOW + number * 100;
        row["elicitationId"] = json!(fixture.id);
        row["expiresAtMs"] = json!(deadline);
        fixture.list_record(row);
        let opening = fixture.open(&mut rules, OWNER);
        drop(start_write(&mut rules, &fixture, &opening).await);
        fixture
            .approvals
            .apply_there(COMPUTER, Update::Removed(fixture.id.clone()));
        issued.push((opening.facts.key.clone(), deadline));
        let (sender, receiver) = oneshot::channel();
        assert!(link.reply.lock().unwrap().replace(receiver).is_none());
        assert!(reply.is_closed());
        reply = sender;
    }
    assert_eq!(link.calls.lock().unwrap().len(), issued.len());
    assert!(link.reads.lock().unwrap().is_empty());
    for at in [NOW, NOW + 800, NOW + 1600] {
        rules.recheck(&fixture.at(at, &Utc));
        let state = rules.state.lock().unwrap();
        for (key, deadline) in &issued {
            let held = (*deadline > at).then_some(*deadline);
            assert_eq!(state.retention_deadline(key), held);
            assert_eq!(fixture.approvals.grant_deadline_ms(COMPUTER, &key.id), held);
        }
    }
}

#[tokio::test]
async fn status_requires_the_same_link_and_pairing_and_does_not_restore_list_freshness() {
    let (mut fixture, link, _reply) = recording(0, false);
    let mut rules = Rules::default();
    let opening = fixture.open(&mut rules, OWNER);
    drop(start_write(&mut rules, &fixture, &opening).await);
    let status = begin(&mut rules, &mut fixture);
    queue(&link, &fixture.record());
    let status = status.run().await;
    let original_link = std::mem::take(&mut fixture.routes);
    assert_eq!(finish(&mut rules, &mut fixture, status), None);
    assert!(
        rules
            .begin_status(
                &mut status_context(&mut fixture),
                NOW,
                COMPUTER,
                &opening.facts.key.id
            )
            .is_none()
    );
    fixture.routes = original_link;

    let status = begin(&mut rules, &mut fixture);
    queue(&link, &fixture.record());
    let status = status.run().await;
    fixture.registration.pair(pairing(2));
    // Even changing back to the same device key is not the same pairing.
    fixture.registration.pair(pairing(1));
    assert_eq!(finish(&mut rules, &mut fixture, status), None);
    fixture.relist();
    let reopened = fixture.open(&mut rules, OWNER);
    busy(&mut rules, &fixture, &reopened, Decision::Decline);

    // Use a separate attempt for the failed-list case so its pairing is still live.
    let (mut fixture, link, _reply) = recording(0, false);
    let mut rules = Rules::default();
    let opening = fixture.open(&mut rules, OWNER);
    drop(start_write(&mut rules, &fixture, &opening).await);
    fixture
        .approvals
        .apply_there(COMPUTER, Update::Failed("read failed".into()));
    let status = begin(&mut rules, &mut fixture);
    queue(&link, &fixture.record());
    assert!(finish(&mut rules, &mut fixture, status.run().await).is_some());
    assert_eq!(
        rules.open(&fixture.current(), OWNER, &fixture.id).err(),
        Some(Refusal::Unavailable)
    );
    fixture.relist();
    let reopened = fixture.open(&mut rules, OWNER);
    assert!(
        start(&mut rules, &fixture.current(), &reopened, Decision::Decline)
            .unwrap()
            .is_reserved()
    );
}
