//! An Allow whose press set approvals up first: it signs only the grant that
//! was pressed, shown again by a read that began after the registration.
//!
//! The recorded grants are a paired computer's, while a first Allow is for
//! this computer's own. These rules compare the grant and the key the same
//! way on every route, so the recorded one stands in here; the window tests
//! drive a grant of this computer's own.

use crate::{
    approval_registration::{
        LocalAction, LocalTarget,
        first_allow::{CHAIN, Carried, FirstAllow, Reviewed as _},
    },
    wire::{
        consent::observation::GrantReadMark,
        paired_approval::local::{LocalRegistration, LocalStatus},
    },
};

use super::{super::checks::Displayed, *};

fn shown(fixture: &Fixture, opening: &Opening, release: u64) -> Reviewed {
    let review = fixture.card().signable().unwrap();
    let displayed = Displayed::of(review, &Utc).unwrap();
    Reviewed::new(
        opening.token,
        opening.facts.clone(),
        release,
        Arc::new(displayed),
    )
}

fn key(fixture: &Fixture) -> ApprovalKey {
    let public = URL_SAFE_NO_PAD
        .decode(
            fixture.example["signer_public_key_sec1_b64url"]
                .as_str()
                .unwrap(),
        )
        .unwrap();
    ApprovalKey::from_public(ApprovalPublicKey::P256(
        public.as_slice().try_into().unwrap(),
    ))
    .unwrap()
}

/// This computer's own registration of the same key, off so far.
fn local_off(fixture: &mut Fixture) {
    let rules = &mut fixture.registration;
    rules.observe_local_target(Some(LocalTarget {
        computer: "this computer".into(),
        epoch: 1,
    }));
    rules.observe_local_check(true);
    let Some(LocalAction::Status(ticket, _)) = rules.read_local_status() else {
        panic!("a status read");
    };
    rules.local_status_finished(&ticket, Ok(LocalStatus::Absent { computer: None }));
}

/// One press on what `opening` shows, whose set-up then went through, and
/// the moment that was read.
fn set_up(fixture: &mut Fixture, pressed: Reviewed) -> (Carried<Reviewed>, GrantReadMark, Instant) {
    local_off(fixture);
    let fingerprint = hex::encode(key(fixture).fingerprint());
    let rules = &mut fixture.registration;
    let press = FirstAllow::new(rules.prepare_local_setup().unwrap(), pressed).unwrap();
    let now = Instant::now();
    let mut gate = Gate::settled(now);
    gate.authorize(press.operation(), Press::Direct, now)
        .unwrap();
    let (action, carried) = rules.start_first_allow(press, &mut gate, now).unwrap();
    let LocalAction::Register(ticket, _) = action else {
        panic!("the key is in the store, so it is registered at once");
    };
    let registration = LocalRegistration {
        fingerprint,
        registered_at_ms: 100,
        computer: None,
    };
    let Some(LocalAction::Status(read, _)) =
        rules.local_register_finished(&ticket, Ok(registration.clone()), now)
    else {
        panic!("one read follows the registration");
    };
    rules.local_status_finished(&read, Ok(LocalStatus::Registered(registration)));
    (carried, fixture.approvals.grant_read_mark(), now)
}

struct Pressed {
    fixture: Fixture,
    rules: Rules,
    opening: Opening,
    carried: Carried<Reviewed>,
    since: GrantReadMark,
    now: Instant,
}

fn pressed_first() -> Pressed {
    let mut fixture = Fixture::new(0, true);
    let mut rules = Rules::default();
    let opening = fixture.open(&mut rules, OWNER);
    let reviewed = shown(&fixture, &opening, 0);
    let (carried, since, now) = set_up(&mut fixture, reviewed);
    Pressed {
        fixture,
        rules,
        opening,
        carried,
        since,
        now,
    }
}

impl Pressed {
    fn go(self, now_ms: i64, late: Duration) -> Result<Started, Refusal> {
        let Self {
            fixture,
            mut rules,
            opening,
            carried,
            since,
            now,
        } = self;
        let current = fixture.at(now_ms, &Utc);
        // A review the change ended is opened again, as the window does.
        let opening = if rules.holds(&opening) {
            opening
        } else {
            rules.open(&current, OWNER, &fixture.id)?
        };
        let intent = rules.prepare(&current, &opening, Decision::Allow)?;
        let started = rules.start_carried(&current, carried, intent, &since, now + late);
        match &started {
            Ok(started) => assert!(started.is_reserved()),
            Err(_) => assert!(
                matches!(rules.opening_phase(&opening), None | Some(SlotPhase::Free)),
                "nothing is reserved, so Allow can be pressed again"
            ),
        }
        started
    }
}

#[test]
fn the_pressed_grant_goes_on_into_the_ordinary_signature_after_a_fresh_read() {
    let mut pressed = pressed_first();
    pressed.fixture.relist();
    let started = pressed.go(NOW, Duration::ZERO).unwrap();
    assert!(matches!(started, Started::Sign(_)));
}

#[test]
fn without_a_read_since_the_registration_nothing_is_signed() {
    let pressed = pressed_first();
    assert_eq!(
        pressed.go(NOW, Duration::ZERO).err(),
        Some(Refusal::Unavailable)
    );
}

#[test]
fn a_press_too_long_ago_signs_nothing() {
    let mut pressed = pressed_first();
    pressed.fixture.relist();
    assert_eq!(
        pressed.go(NOW, CHAIN + Duration::from_millis(1)).err(),
        Some(Refusal::NotAuthorized)
    );
}

/// Whatever of the request changed, even one put back again, and whether or
/// not the change can be allowed by itself, the press doesn't cover it.
#[test]
fn a_changed_grant_signs_nothing() {
    type Change = fn(&mut Fixture);
    let changes: [(&str, Change); 4] = [
        ("other terms", |fixture| {
            let mut record = fixture.record();
            edit_fixture(&mut record, |payload, card, _| {
                payload["expires_at_ms"] = json!(NOW + 5_000_000);
                card["expires_at_ms"] = json!(NOW + 5_000_000);
            });
            fixture.list_record(record);
        }),
        ("another member of the request", |fixture| {
            let mut record = fixture.record();
            record["addedLater"] = json!(true);
            fixture.list_record(record);
        }),
        ("gone and filed again", |fixture| {
            fixture.observe(ReadKind::List, &json!({"result": {"records": []}}));
            fixture.relist();
        }),
        ("gone", |fixture| {
            fixture.observe(ReadKind::List, &json!({"result": {"records": []}}));
        }),
    ];
    for (what, change) in changes {
        let mut pressed = pressed_first();
        change(&mut pressed.fixture);
        assert!(pressed.go(NOW, Duration::ZERO).is_err(), "{what}");
    }
    let mut pressed = pressed_first();
    pressed.fixture.relist();
    let end = pressed.opening.facts.deadline_ms;
    assert!(pressed.go(end, Duration::ZERO).is_err(), "expired");
}

/// The same grant opened again in another review is another press.
#[test]
fn another_opening_of_the_same_review_signs_nothing() {
    let mut pressed = pressed_first();
    pressed.fixture.relist();
    let current = pressed.fixture.current();
    pressed.opening = pressed
        .rules
        .open(&current, OWNER, &pressed.fixture.id)
        .unwrap();
    assert_eq!(
        pressed.go(NOW, Duration::ZERO).err(),
        Some(Refusal::NotAuthorized)
    );
}

#[test]
fn a_decline_can_never_take_the_press() {
    let mut pressed = pressed_first();
    pressed.fixture.relist();
    let current = pressed.fixture.current();
    let decline = pressed
        .rules
        .prepare(&current, &pressed.opening, Decision::Decline)
        .unwrap();
    assert_eq!(
        pressed
            .rules
            .start_carried(
                &current,
                pressed.carried,
                decline,
                &pressed.since,
                pressed.now
            )
            .err(),
        Some(Refusal::NotAuthorized)
    );
}

#[test]
fn the_press_names_the_filing_its_round_and_the_digest_of_the_whole_request() {
    let fixture = Fixture::new(0, false);
    let mut rules = Rules::default();
    let opening = fixture.open(&mut rules, OWNER);
    let operation = shown(&fixture, &opening, 0).operation();
    assert_eq!(operation.kind, "grant.answer");
    for part in [COMPUTER, &fixture.id, "0", &opening.token.to_string()] {
        assert!(
            operation.target.contains(&format!("{}:{part}", part.len())),
            "{part} in {}",
            operation.target
        );
    }
    let digest = hex::encode(fixture.card().grant_frame_fingerprint().unwrap());
    assert_eq!(operation.choice, format!("7:approve64:{digest}"));
}
