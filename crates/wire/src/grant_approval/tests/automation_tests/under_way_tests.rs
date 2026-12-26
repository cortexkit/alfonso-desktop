//! A permission card with connections when the app closes between the vault's
//! call and the answer, and what an entry that isn't this app's own can do:
//! nothing.

use super::*;
use crate::approvals_under_way::disk::Disk;

fn kept_on(disk: &Disk) -> Rules {
    let mut rules = Rules::default();
    rules.keep_in(disk.start(FILED));
    rules
}

fn stage(stage: &str) -> Vec<(String, String)> {
    vec![("permission".into(), stage.into())]
}

/// Presses Allow over `replies` and closes the app at the first call that
/// gets none. Returns the calls that went.
async fn closed_after(replies: Vec<Reply>, disk: &Disk) -> Vec<(&'static str, Value)> {
    let (link, routes) = computer();
    let fixture = keyed(routes);
    let mut rules = kept_on(disk);
    let opening = opened(&mut rules, &fixture);
    for reply in replies {
        link.answers(reply);
    }
    let _never = link.next();
    let handoff = sent(&fixture, &mut rules, &opening).await;
    let Handoff::Pending(mut rest) = handoff else {
        panic!("a call hangs");
    };
    poll_fn(|cx| {
        assert!(std::pin::Pin::new(&mut rest).poll(cx).is_pending());
        Poll::Ready(())
    })
    .await;
    // What stands on the disk now is what the next start finds: nothing the
    // dropped task does counts, as a closed app does nothing more.
    let held = disk.entries();
    drop(rest);
    disk.plant(&held);
    link.calls.lock().unwrap().clone()
}

/// The next start with the card listed again over a new connection.
fn started(disk: &Disk) -> (Arc<Computer>, Fixture, Rules, bool) {
    let (link, routes) = computer();
    let fixture = keyed(routes);
    let mut rules = kept_on(disk);
    let back = rules.take_back(&fixture.at(FILED, &Utc));
    let slot = (COMPUTER.to_owned(), fixture.id.clone());
    assert!(back.is_empty() || back == [slot]);
    let back = !back.is_empty();
    (link, fixture, rules, back)
}

/// Whichever call was under way, the card comes back with neither answer to
/// press, and one press sends the very bytes of before to both, with nobody
/// asked for a signature. Then nothing is kept.
#[tokio::test]
async fn a_delivery_under_way_comes_back_after_a_start_and_sends_the_same_bytes() {
    for (replies, reached) in [(vec![], "asked"), (vec![grants()], "granted")] {
        let disk = Disk::default();
        let sent = closed_after(replies, &disk).await;
        assert_eq!(disk.stages(), stage(reached));
        let (link, fixture, mut rules, back) = started(&disk);
        assert!(back, "{reached}");
        assert_eq!(phase(&rules, &fixture), Some(SlotPhase::Unfinished));
        let opening = opened(&mut rules, &fixture);
        let current = fixture.at(FILED, &Utc);
        for decision in [Decision::Allow, Decision::Decline] {
            let intent = rules.prepare(&current, &opening, decision).unwrap();
            assert!(!rules.intent_valid(&current, &intent), "{decision:?}");
        }
        assert!(rules.take_back(&current).is_empty(), "once");
        drop(opening);
        assert_eq!(phase(&rules, &fixture), Some(SlotPhase::Unfinished));

        link.answers(grants());
        link.answers(accepted(&fixture));
        let outcome = again(&fixture, &mut rules).await;
        assert_eq!(outcome, Some(AnswerOutcome::Accepted));
        let calls = link.calls.lock().unwrap();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[..sent.len()], sent[..], "the same bytes");
        assert!(disk.entries().is_empty(), "{reached}: the answer arrived");
    }
}

/// An answer whose reply was lost may have arrived. The next start offers
/// the same two calls, which change nothing if it did.
#[tokio::test]
async fn an_answer_lost_before_a_start_comes_back_too() {
    let disk = Disk::default();
    let (link, routes) = computer();
    let fixture = keyed(routes);
    let mut rules = kept_on(&disk);
    let opening = opened(&mut rules, &fixture);
    link.answers(grants());
    link.answers(lost());
    let handoff = sent(&fixture, &mut rules, &opening).await;
    assert_eq!(finished(handoff).await, AnswerOutcome::Unknown);
    assert_eq!(disk.stages(), stage("granted"));
    assert!(started(&disk).3);
}

/// Approvals not taking the answer doesn't undo the vault's grant, so the
/// card offers no Decline and the entry stays. The vault's own no ends both.
#[tokio::test]
async fn only_a_refusal_of_the_vault_frees_the_card() {
    let disk = Disk::default();
    let (link, routes) = computer();
    let fixture = keyed(routes);
    let mut rules = kept_on(&disk);
    let opening = opened(&mut rules, &fixture);
    link.answers(grants());
    link.answers(Err(PairedError::Refused {
        code: "elicitation_invalid_answer".into(),
        message: "no".into(),
        detail: None,
    }));
    let handoff = sent(&fixture, &mut rules, &opening).await;
    assert_eq!(finished(handoff).await, AnswerOutcome::Refused);
    assert_eq!(phase(&rules, &fixture), Some(SlotPhase::Unfinished));
    assert_eq!(disk.stages(), stage("granted"));

    link.answers(vault_says(json!({"results": [
        {"request_id": "01MCC5RM000000000000000001", "outcome": "refused", "code": "approval_invalid"}
    ]})));
    assert_eq!(
        again(&fixture, &mut rules).await,
        Some(AnswerOutcome::VaultRefused(
            "Nothing was allowed. Allow it again."
        ))
    );
    assert_eq!(phase(&rules, &fixture), Some(SlotPhase::Free));
    assert!(disk.entries().is_empty());
}

/// Nothing comes back for a card that changed, for an entry past its time, or
/// for one that another program wrote: with a Decline, another card's answer,
/// or a signature that isn't this computer's.
#[tokio::test]
async fn a_changed_card_and_a_planted_entry_bring_nothing_back() {
    let disk = Disk::default();
    closed_after(vec![grants()], &disk).await;
    let kept = disk.entries().remove(0);
    let edited = |member: &str, edit: &dyn Fn(&mut Value)| {
        let mut entry = kept.clone();
        let mut body: Value = serde_json::from_str(entry[member].as_str().unwrap()).unwrap();
        edit(&mut body["params"]);
        entry[member] = json!(body.to_string());
        entry
    };
    let foreign = {
        let key = SigningKey::from_slice(&[43; 32]).unwrap();
        let signature: Signature = key.sign(b"another text");
        json!(URL_SAFE_NO_PAD.encode(der(signature)))
    };
    let mut both = edited("answer", &|p| {
        p["grantListSignature"]["signature_b64url"] = foreign.clone();
    });
    both["request"] =
        edited("request", &|p| p["signature_b64url"] = foreign.clone())["request"].clone();
    let mut here = kept.clone();
    here["computer"] = Value::Null;
    let mut elsewhere = kept.clone();
    elsewhere["digest"] = json!("ab".repeat(32));
    for (why, planted) in [
        (
            "a Decline",
            edited("answer", &|p| p["choiceId"] = json!("decline")),
        ),
        (
            "another card's answer",
            edited("answer", &|p| p["elicitationId"] = json!("another")),
        ),
        (
            "a member of its own",
            edited("answer", &|p| p["always"] = json!(true)),
        ),
        ("a foreign signature", both),
        ("this computer's list", here),
        ("another card", elsewhere),
    ] {
        disk.plant(&[planted]);
        let (link, fixture, mut rules, back) = started(&disk);
        assert!(!back, "{why}");
        assert_eq!(phase(&rules, &fixture), None, "{why}");
        assert!(!rules.waits_for_key(&fixture.at(FILED, &Utc), &fixture.id));
        assert_eq!(again(&fixture, &mut rules).await, None, "{why}");
        assert!(link.modules().is_empty());
    }

    disk.plant(std::slice::from_ref(&kept));
    let mut fixture = keyed(Routes::default());
    let mut record = served("two-keys-and-connection");
    record["flowInstall"]["secrets"]
        .as_array_mut()
        .unwrap()
        .pop();
    fixture.list_record(record);
    let mut rules = kept_on(&disk);
    assert!(rules.take_back(&fixture.at(FILED, &Utc)).is_empty());
    assert_eq!(disk.entries().len(), 1, "a changed card's entry waits");
    let until = kept["until"].as_i64().unwrap();
    assert_eq!(
        until,
        fixture.card().expires_at.unwrap() + crate::approvals_under_way::AFTER_DEADLINE_MS
    );
    let mut rules = Rules::default();
    rules.keep_in(disk.start(until));
    assert!(
        rules
            .take_back(&keyed(Routes::default()).at(FILED, &Utc))
            .is_empty()
    );
    assert!(disk.entries().is_empty(), "past its time");
}

/// The signature can't be checked before the registered key is known, and the
/// rules say so, so that nobody can decline meanwhile. A key registered since
/// isn't the one that signed: the card is then as any other.
#[tokio::test]
async fn a_delivery_waits_for_the_key_that_signed_it() {
    let disk = Disk::default();
    closed_after(vec![grants()], &disk).await;
    let mut fixture = listed(served("two-keys-and-connection"));
    let mut rules = kept_on(&disk);
    assert!(rules.take_back(&fixture.at(FILED, &Utc)).is_empty());
    assert!(rules.waits_for_key(&fixture.at(FILED, &Utc), &fixture.id));
    let _ = software_p256(&mut fixture);
    assert_eq!(rules.take_back(&fixture.at(FILED, &Utc)).len(), 1);
    assert!(!rules.waits_for_key(&fixture.at(FILED, &Utc), &fixture.id));

    let mut fixture = listed(served("two-keys-and-connection"));
    fixture.register_key(recorded_key(
        &book("signing-input")["two-keys-and-connection"]["paired-desktop"],
    ));
    let mut rules = kept_on(&disk);
    assert!(rules.take_back(&fixture.at(FILED, &Utc)).is_empty());
    assert!(!rules.waits_for_key(&fixture.at(FILED, &Utc), &fixture.id));
}

/// Connections alone on this computer carry no signature: its vault asks the
/// person itself, also for an entry nobody here wrote.
#[test]
fn connections_alone_here_come_back_without_a_key() {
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
    let id = connections_alone()["elicitationId"]
        .as_str()
        .unwrap()
        .to_owned();
    let mut rules = Rules::default();
    let opening = rules.open(&current, OWNER, &id).unwrap();
    let Started::Ready(request) = start(&mut rules, &current, &opening, Decision::Allow) else {
        panic!("the vault asks itself");
    };
    let whole = super::super::transport::Whole::of(request.vault, &request.params);
    let entry = request.reservation.facts.entry(&whole).unwrap();
    assert_eq!(entry.computer, None);
    let disk = Disk::default();
    disk.start(FILED).asked(entry);
    let mut rules = kept_on(&disk);
    assert!(!rules.waits_for_key(&current, &id));
    assert_eq!(
        rules.take_back(&current),
        [(COMPUTER.to_owned(), id.clone())]
    );
    assert_eq!(rules.slot_phase(COMPUTER, &id), Some(SlotPhase::Unfinished));
}
