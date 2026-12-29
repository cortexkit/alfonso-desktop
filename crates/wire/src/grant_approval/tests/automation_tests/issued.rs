//! The hour starts when the person approves, not when the app reads the
//! list. Repeating a lost answer must not start another hour.

use super::*;
use crate::approval_registration::LocalAction;
use crate::wire::paired_approval::local::{LocalRegistration, LocalStatus};

fn card_for(route: &str, login: bool) -> Value {
    let book: Value = serde_json::from_str(if login {
        fixture!("grant-hour-v1/login-card-in-its-last-hour.json")
    } else {
        fixture!("grant-hour-v1/key-card.json")
    })
    .unwrap();
    book[route]["get"]["reply"]["result"].clone()
}

fn observe(
    approvals: &mut Approvals,
    routes: &impl LiveRoutes,
    route: &LiveRoute,
    registration: &Registration,
    card: &Value,
) {
    let id = card["elicitationId"].as_str().unwrap();
    let list = serde_json::to_vec(&json!({"result":{"records":[card]}})).unwrap();
    approvals.list_for_test(route, &list, routes, registration);
    let body = serde_json::to_vec(&json!({"result":card})).unwrap();
    approvals.timed_get_for_test(route, id, &body, routes, registration);
}

fn issue(
    rules: &mut Rules,
    current: &Current<'_, Utc>,
    card: &Value,
    signer: &SigningKey,
) -> (Opening, AnswerRequest) {
    let id = card["elicitationId"].as_str().unwrap();
    let pick = card["grant"]["hour"]["grant_id"].as_str().unwrap();
    let opening = rules.open_picked(current, OWNER, id, Some(pick)).unwrap();
    let intent = rules.prepare(current, &opening, Decision::Allow).unwrap();
    let (mut gate, now) = pressed(OWNER, &intent);
    let Started::Sign(job) = rules.start(current, &mut gate, now, intent).unwrap() else {
        panic!("the hour must be signed")
    };
    let asked = Cell::new(0);
    let signed = job.run(&TestSigner(|input: SigningInput<'_>| {
        asked.set(asked.get() + 1);
        Ok(der(signer.sign(input.text())))
    }));
    assert_eq!(asked.get(), 1);
    let answer = rules.signing_finished(current, signed).unwrap();
    let params = answer.params();
    assert_eq!(params["choiceId"], format!("grant:{pick}"));
    assert_eq!(params["grantSignatures"][0]["grant_id"], pick);
    assert_eq!(params["grantSignatures"].as_array().unwrap().len(), 1);
    let issued = params["issuedAtMs"].as_i64().unwrap();
    assert!(issued >= card["servedAtMs"].as_i64().unwrap());
    assert!(issued < card["expiresAtMs"].as_i64().unwrap());
    assert!(
        params["clientFeatures"]
            .as_array()
            .unwrap()
            .contains(&json!("grant-hour"))
    );
    (opening, answer)
}

#[test]
fn a_local_hour_uses_the_registered_key_and_the_current_card() {
    for login in [false, true] {
        let card = card_for("local-desktop", login);
        let mut fixture = Fixture::new(0, false);
        let signer = software_p256(&mut fixture);
        let routes = HereToo(Routes::default(), Arc::new(AtomicU64::new(5)));
        fixture.registration.observe_local_consumer(&routes);
        fixture.registration.observe_local_check(true);
        let (_, LocalAction::Status(ticket, _)) =
            fixture.registration.read_local_status_on(&routes).unwrap()
        else {
            panic!("expected a local status read")
        };
        let public = signer.verifying_key().to_encoded_point(false);
        let key = ApprovalKey::from_public(ApprovalPublicKey::P256(
            public.as_bytes().try_into().unwrap(),
        ))
        .unwrap();
        let status = LocalStatus::Registered(LocalRegistration {
            fingerprint: hex::encode(key.fingerprint()),
            registered_at_ms: 100,
            computer: None,
        });
        fixture
            .registration
            .local_status_finished_on(&routes, &ticket, Ok(status));
        assert!(
            fixture
                .registration
                .grant_binding(&routes.here().unwrap(), &routes)
                .is_some()
        );
        let mut approvals = Approvals::default();
        observe(
            &mut approvals,
            &routes,
            &routes.here().unwrap(),
            &fixture.registration,
            &card,
        );
        let current = Current {
            approvals: &approvals,
            registration: &fixture.registration,
            routes: &routes,
            zone: &Utc,
            now_ms: card["servedAtMs"].as_i64().unwrap(),
        };
        let mut rules = Rules::default();
        let (_open, answer) = issue(&mut rules, &current, &card, &signer);
        assert!(answer.vault_params().is_none());
    }
}

#[tokio::test]
async fn a_lost_paired_hour_checks_first_then_repeats_the_same_signed_bytes() {
    let (link, routes) = computer();
    let card = card_for("paired-desktop", false);
    let at = card["servedAtMs"].as_i64().unwrap();
    let mut fixture = Fixture::with_routes(0, false, routes);
    let signer = software_p256(&mut fixture);
    fixture.id = card["elicitationId"].as_str().unwrap().into();
    observe(
        &mut fixture.approvals,
        &fixture.routes,
        &fixture.routes.paired(COMPUTER).unwrap(),
        &fixture.registration,
        &card,
    );
    let mut rules = Rules::default();
    let (_opening, answer) = issue(&mut rules, &fixture.at(at, &Utc), &card, &signer);
    let original = answer.params().clone();
    let pending = rules
        .dispatch(&live(&fixture), || at, fixture.routes.0.clone(), answer)
        .unwrap();
    link.answers(lost());
    let handoff =
        super::super::transport_tests::handoff(&mut rules, &live(&fixture), || at, pending).await;
    assert_eq!(finished(handoff).await, AnswerOutcome::Unknown);
    assert_eq!(phase(&rules, &fixture), Some(SlotPhase::Checking));
    let retry = |rules: &mut Rules, fixture: &Fixture, cx: &mut std::task::Context<'_>| {
        rules.resend(
            &live(fixture),
            || at + 1_000,
            fixture.routes.0.clone(),
            (COMPUTER, &fixture.id),
            cx,
        )
    };
    assert!(
        poll_fn(|cx| Poll::Ready(retry(&mut rules, &fixture, cx)))
            .await
            .is_none()
    );
    let mut refreshed = card.clone();
    refreshed["servedAtMs"] = json!(at + 1_000);
    link.reads.lock().unwrap().push_back(vault_says(refreshed));
    let id = fixture.id.clone();
    let read = rules
        .begin_automatic_status(&mut owners(&mut fixture), at + 1_000, COMPUTER, &id)
        .unwrap();
    let result = read.run().await;
    assert!(
        rules
            .status_finished(&mut owners(&mut fixture), at + 1_000, result)
            .is_some()
    );
    assert_eq!(phase(&rules, &fixture), Some(SlotPhase::Unfinished));
    assert_eq!(link.modules(), ["cingulate"]);
    link.answers(lost());
    let (_, sent) = poll_fn(|cx| Poll::Ready(retry(&mut rules, &fixture, cx)))
        .await
        .unwrap();
    assert_eq!(finished(sent).await, AnswerOutcome::Unknown);
    let calls = link.calls.lock().unwrap();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].1["params"], original);
    assert_eq!(calls[0], calls[1]);
}
