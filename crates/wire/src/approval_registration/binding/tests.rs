use std::sync::atomic::{AtomicU64, Ordering};

use super::*;
use crate::{
    gate::Press,
    wire::{
        conn::{Conn, PairedError, PairedFuture, PairedLink, PairedStream},
        paired_approval::local::{LocalRegistration, LocalStatus},
    },
};

const HERE: &str = "local inventory id";
const THERE: &str = "paired transport fingerprint";
const LINK: u64 = 7;
const EPOCH: u64 = 3;
const DEVICE: &str = "e802086ad6a1e16b78352ad7296d2aab";

struct Routes {
    consumer: Arc<AtomicU64>,
    link: Arc<dyn PairedLink>,
    link_number: u64,
}

impl Default for Routes {
    fn default() -> Self {
        Self {
            consumer: Arc::new(EPOCH.into()),
            link: Arc::new(NoTransport),
            link_number: LINK,
        }
    }
}

impl LiveRoutes for Routes {
    fn here(&self) -> Option<LiveRoute> {
        Some(LiveRoute::test_here(HERE, &self.consumer))
    }

    fn paired(&self, fingerprint: &str) -> Option<LiveRoute> {
        (fingerprint == THERE).then(|| {
            LiveRoute::paired(
                self.link_number,
                Conn::Paired {
                    fingerprint: THERE.into(),
                    name: None,
                    link: self.link.clone(),
                },
            )
            .unwrap()
        })
    }
}

struct NoTransport;

impl PairedLink for NoTransport {
    fn call(
        &self,
        _: &'static str,
        _: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
        panic!("registration rules do not send")
    }

    fn watch(
        &self,
        _: &'static str,
        _: &'static str,
        _: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
        panic!("registration rules do not subscribe")
    }
}

fn keys() -> Keys {
    let mut synthetic = [42; 65];
    synthetic[0] = 4;
    Keys {
        approval: Slot::Found(
            ApprovalKey::from_public(ApprovalPublicKey::P256(&synthetic)).unwrap(),
        ),
        deposit: Slot::Missing,
    }
}

fn pairing() -> Pairing {
    Pairing {
        computer: THERE.into(),
        remote_static_key: "remote static key".into(),
        pairing_id: "pairing id".into(),
        device_key: [6; 32],
    }
}

fn rules() -> Rules {
    let mut rules = Rules::new(keys());
    rules.pair(pairing());
    rules.observe_links([(THERE, LINK)]);
    rules
}

fn registered_here() -> LocalStatus {
    LocalStatus::Registered(LocalRegistration {
        fingerprint: hex::encode(keys().approval.found().unwrap().fingerprint()),
        registered_at_ms: 100,
        computer: None,
    })
}

fn registered_there() -> StatusObservation {
    StatusObservation {
        reply: StatusReply::Registered(RegisteredFacts {
            pairing: PairingFacts {
                computer: pairing().remote_static_key,
                pairing_id: pairing().pairing_id,
                device_fingerprint: DEVICE.into(),
            },
            approval_key_fingerprint: hex::encode(keys().approval.found().unwrap().fingerprint()),
        }),
        eligibility: wire::Eligibility::Eligible { since_ms: 200 },
    }
}

fn local_ticket(rules: &mut Rules, routes: &Routes) -> Ticket {
    let (route, LocalAction::Status(ticket, _)) = rules.read_local_status_on(routes).unwrap()
    else {
        panic!("expected a local status read")
    };
    assert_eq!(
        ticket.epoch(),
        match route.generation() {
            RouteGeneration::Here(epoch) => Some(epoch),
            _ => None,
        }
    );
    ticket
}

fn paired_ticket(rules: &mut Rules, routes: &Routes) -> Ticket {
    let (route, Action::ReadStatus(ticket, _)) = rules.read_status_on(THERE, routes).unwrap()
    else {
        panic!("expected a paired status read")
    };
    assert_eq!(ticket.link(), Some(routes.link_number));
    assert!(route.matches_conn(route.conn().unwrap()));
    ticket
}

fn prove_local(rules: &mut Rules, routes: &Routes) -> GrantBinding {
    let ticket = local_ticket(rules, routes);
    rules.local_status_finished_on(routes, &ticket, Ok(registered_here()));
    rules
        .grant_binding(&routes.here().unwrap(), routes)
        .unwrap()
}

fn prove_paired(rules: &mut Rules, routes: &Routes) -> GrantBinding {
    let ticket = paired_ticket(rules, routes);
    rules.status_finished_on(routes, &ticket, Ok(registered_there()));
    rules
        .grant_binding(&routes.paired(THERE).unwrap(), routes)
        .unwrap()
}

#[test]
fn local_reregistration_of_the_same_key_always_changes_the_binding() {
    let mut rules = rules();
    let routes = Routes::default();
    rules.observe_local_consumer(&routes);
    assert!(rules.observe_local_check(true));
    let first = prove_local(&mut rules, &routes);
    assert!(
        prove_local(&mut rules, &routes) == first,
        "identical local status must leave the binding alone"
    );

    let LocalStatus::Registered(original) = registered_here() else {
        panic!("expected a registered key");
    };
    let mut previous = first.clone();
    for registered_at_ms in [original.registered_at_ms + 1, original.registered_at_ms] {
        let ticket = local_ticket(&mut rules, &routes);
        rules.local_status_finished_on(
            &routes,
            &ticket,
            Ok(LocalStatus::Registered(LocalRegistration {
                registered_at_ms,
                ..original.clone()
            })),
        );
        assert_eq!(rules.local_state(), Some(LocalState::On));
        let binding = rules
            .grant_binding(&routes.here().unwrap(), &routes)
            .unwrap();
        assert!(binding.approval_key() == first.approval_key());
        assert!(
            binding != previous && binding != first,
            "a different registration time must retire the binding, even with the same key"
        );
        assert!(binding.revision_numbers() > previous.revision_numbers());
        previous = binding;
    }
}

#[test]
fn a_replaced_consumer_cannot_restore_either_budgets_or_grant_eligibility() {
    let mut rules = rules();
    let mut routes = Routes::default();
    rules.observe_local_consumer(&routes);
    assert!(rules.observe_local_check(true));
    let _binding = prove_local(&mut rules, &routes);
    assert_eq!(
        rules.local_evidence().registration,
        Some(&registered_here())
    );

    let old = local_ticket(&mut rules, &routes);
    assert!(rules.local_evidence().read_pending);
    routes.consumer = Arc::new(EPOCH.into());
    rules.local_status_finished_on(&routes, &old, Ok(registered_here()));
    assert!(rules.local_evidence().registration.is_none());
    assert!(!rules.local_evidence().read_pending);
    assert!(
        rules
            .grant_binding(&routes.here().unwrap(), &routes)
            .is_none()
    );

    assert!(rules.observe_local_check(true));
    let current = local_ticket(&mut rules, &routes);
    rules.local_status_finished_on(&routes, &old, Ok(LocalStatus::Absent { computer: None }));
    assert!(rules.local_evidence().read_pending);
    rules.local_status_finished_on(&routes, &current, Ok(registered_here()));
    assert_eq!(
        rules.local_evidence().registration,
        Some(&registered_here())
    );
    assert!(
        rules
            .grant_binding(&routes.here().unwrap(), &routes)
            .is_some()
    );
}

#[test]
fn same_epoch_on_a_replacement_consumer_requires_its_own_ticket() {
    let mut rules = rules();
    let mut routes = Routes::default();
    rules.observe_local_target(Some(LocalTarget {
        computer: HERE.into(),
        epoch: EPOCH,
    }));
    assert!(rules.observe_local_check(true));
    let LocalAction::Status(legacy, _) = rules.read_local_status().unwrap() else {
        panic!("expected legacy status read")
    };
    rules.local_status_finished(&legacy, Ok(registered_here()));
    assert_eq!(rules.local_state(), Some(LocalState::On));
    assert!(
        rules
            .grant_binding(&routes.here().unwrap(), &routes)
            .is_none()
    );

    rules.observe_local_consumer(&routes);
    assert!(rules.observe_local_check(true));
    let first = prove_local(&mut rules, &routes);
    assert!(first.approval_key() == keys().approval.found().unwrap());
    let old_ticket = local_ticket(&mut rules, &routes);
    let old_route = routes.here().unwrap();
    routes.consumer = Arc::new(EPOCH.into());
    assert!(rules.grant_binding(&old_route, &routes).is_none());
    rules.local_status_finished_on(&routes, &old_ticket, Ok(registered_here()));
    assert_eq!(
        rules.local_state(),
        Some(LocalState::Reading),
        "a read on a replaced consumer must not restore registration at the same epoch"
    );
    assert!(rules.observe_local_check(true));
    let replacement = prove_local(&mut rules, &routes);
    rules.local_status_finished_on(
        &routes,
        &old_ticket,
        Ok(LocalStatus::Absent { computer: None }),
    );
    assert!(rules.grant_binding(&routes.here().unwrap(), &routes) == Some(replacement.clone()));
    assert!(replacement.revision_numbers() > first.revision_numbers());
}

#[test]
fn local_work_and_epoch_changes_revoke_a_binding_but_identical_reads_do_not() {
    let mut rules = rules();
    let routes = Routes::default();
    rules.observe_local_consumer(&routes);
    rules.observe_local_check(true);
    let first = prove_local(&mut rules, &routes);
    let read = local_ticket(&mut rules, &routes);
    let route = routes.here().unwrap();
    assert!(
        rules.grant_binding(&route, &routes).is_none(),
        "a pending read cannot prove a settled local registration"
    );
    rules.local_status_finished_on(&routes, &read, Ok(registered_here()));
    assert!(rules.grant_binding(&route, &routes) == Some(first.clone()));
    rules.observe_local_check(false);
    rules.observe_local_check(true);
    let restored = rules.grant_binding(&route, &routes).unwrap();
    assert!(restored.revision_numbers() > first.revision_numbers());

    routes.consumer.store(EPOCH + 1, Ordering::Relaxed);
    assert!(rules.grant_binding(&route, &routes).is_none());
    assert!(
        rules
            .grant_binding(&routes.here().unwrap(), &routes)
            .is_none()
    );
    rules.observe_local_consumer(&routes);
    rules.observe_local_check(true);
    let fresh = prove_local(&mut rules, &routes);
    assert!(fresh.revision_numbers() > restored.revision_numbers());

    let now = Instant::now();
    let prepared = rules.prepare_local_turn_off().unwrap();
    let mut gate = Gate::settled(now);
    gate.authorize(prepared.operation(), Press::Direct, now)
        .unwrap();
    let LocalAction::Remove(ticket, _) = rules.start_local(prepared, &mut gate, now).unwrap()
    else {
        panic!("expected removal")
    };
    assert!(
        rules
            .grant_binding(&routes.here().unwrap(), &routes)
            .is_none()
    );
    rules.local_remove_finished(&ticket, Err(Failure::Refused(ConfirmRefusal::Busy)));
    let after = rules
        .grant_binding(&routes.here().unwrap(), &routes)
        .unwrap();
    assert!(after.revision_numbers() > fresh.revision_numbers());
}

#[test]
fn paired_same_number_replacement_cannot_inherit_eligibility() {
    let mut rules = rules();
    let mut routes = Routes::default();
    let original = prove_paired(&mut rules, &routes);
    let old_ticket = paired_ticket(&mut rules, &routes);
    let old_route = routes.paired(THERE).unwrap();
    routes.link = Arc::new(NoTransport);
    let replacement = routes.paired(THERE).unwrap();
    assert!(
        replacement
            .conn()
            .unwrap()
            .same_connection(old_route.conn().unwrap())
    );
    assert_eq!(rules.permission(THERE), Some(Permission::Eligible));
    assert!(
        rules.grant_binding(&replacement, &routes).is_none(),
        "eligibility must not follow the fingerprint and link number to a different allocation"
    );
    rules.status_finished_on(&routes, &old_ticket, Ok(registered_there()));
    assert_ne!(rules.permission(THERE), Some(Permission::Eligible));
    let fresh = prove_paired(&mut rules, &routes);
    assert!(fresh.revision_numbers() > original.revision_numbers());
    rules.status_finished_on(&routes, &old_ticket, Err(Failure::Malformed));
    assert!(rules.grant_binding(&replacement, &routes) == Some(fresh));
}

#[test]
fn paired_permission_read_requires_the_issued_ticket_and_rejects_unticketed_refreshes() {
    let mut rules = rules();
    let routes = Routes::default();
    let route = routes.paired(THERE).unwrap();
    let observation = registered_there();
    rules.observe_fresh_status(THERE, LINK, &Ok(observation.clone()));
    assert_eq!(rules.permission(THERE), Some(Permission::Eligible));
    assert!(rules.grant_binding(&route, &routes).is_none());

    let (_, Action::ReadStatus(ticket, _)) = rules.check_again_on(THERE, &routes).unwrap() else {
        panic!("expected a permission read")
    };
    let mut another = self::rules();
    let foreign = paired_ticket(&mut another, &routes);
    rules.status_finished_on(&routes, &foreign, Ok(observation.clone()));
    rules.status_finished(&ticket, Ok(observation.clone()));
    assert!(rules.grant_binding(&route, &routes).is_none());
    rules.status_finished_on(&routes, &ticket, Ok(observation.clone()));
    let first = rules.grant_binding(&route, &routes).unwrap();
    assert!(prove_paired(&mut rules, &routes) == first);

    rules.observe_fresh_status(THERE, LINK, &Ok(observation.clone()));
    assert_eq!(rules.permission(THERE), Some(Permission::Eligible));
    assert!(rules.grant_binding(&route, &routes).is_none());
    let refreshed = prove_paired(&mut rules, &routes);
    assert!(refreshed.revision_numbers() > first.revision_numbers());
    rules.observe_status(THERE, &observation.reply);
    assert!(rules.grant_binding(&route, &routes).is_none());
    assert!(prove_paired(&mut rules, &routes).revision_numbers() > refreshed.revision_numbers());
}

#[test]
fn paired_status_failure_and_each_ineligible_result_keep_their_distinction() {
    let mut rules = rules();
    let routes = Routes::default();
    let route = routes.paired(THERE).unwrap();
    let first = prove_paired(&mut rules, &routes);
    let ticket = paired_ticket(&mut rules, &routes);
    let mut wrong_device = registered_there();
    let StatusReply::Registered(facts) = &mut wrong_device.reply else {
        unreachable!()
    };
    facts.pairing.device_fingerprint = "the remote machine is not the answering device".into();
    rules.status_finished_on(&routes, &ticket, Ok(wrong_device));
    assert_eq!(rules.permission(THERE), Some(Permission::Unverified));
    assert!(rules.grant_binding(&route, &routes).is_none());

    for (reply, permission) in [
        (
            Ok(StatusObservation {
                eligibility: wire::Eligibility::Lost,
                ..registered_there()
            }),
            Permission::Lost,
        ),
        (
            Ok(StatusObservation {
                reply: StatusReply::None(PairingFacts {
                    computer: pairing().remote_static_key,
                    pairing_id: pairing().pairing_id,
                    device_fingerprint: DEVICE.into(),
                }),
                eligibility: wire::Eligibility::Unverified,
            }),
            Permission::Off,
        ),
        (Err(Failure::Malformed), Permission::CheckFailed),
    ] {
        let ticket = paired_ticket(&mut rules, &routes);
        rules.status_finished_on(&routes, &ticket, reply);
        assert_eq!(rules.permission(THERE), Some(permission));
        assert!(rules.grant_binding(&route, &routes).is_none());
    }
    let restored = prove_paired(&mut rules, &routes);
    assert!(restored.revision_numbers() > first.revision_numbers());

    let mut changed = keys();
    changed.approval = Slot::Missing;
    rules.observe_keys(changed);
    assert!(rules.grant_binding(&route, &routes).is_none());
    rules.observe_keys(keys());
    assert!(
        rules
            .grant_binding(&route, &routes)
            .unwrap()
            .revision_numbers()
            > restored.revision_numbers()
    );
}

#[test]
fn answering_device_identity_changes_on_device_rotation_and_repair_without_a_key() {
    let mut rules = rules();
    let routes = Routes::default();
    let route = routes.paired(THERE).unwrap();
    let first = rules.pairing_identity(THERE).unwrap();
    let binding = prove_paired(&mut rules, &routes);
    assert_eq!(first.device_fingerprint(), DEVICE);
    rules.pair(pairing());
    assert!(rules.grant_binding(&route, &routes) == Some(binding.clone()));
    let old_ticket = paired_ticket(&mut rules, &routes);
    rules.observe_keys(Keys {
        approval: Slot::Missing,
        deposit: Slot::Missing,
    });
    assert!(rules.pairing_identity(THERE) == Some(first.clone()));
    rules.pair(Pairing {
        device_key: [8; 32],
        ..pairing()
    });
    let rotated = rules.pairing_identity(THERE).unwrap();
    assert_eq!(rotated.pairing_id(), first.pairing_id());
    assert_eq!(rotated.remote_static_key(), first.remote_static_key());
    assert_ne!(rotated.device_fingerprint(), first.device_fingerprint());
    assert!(rotated.incarnation() > first.incarnation());

    rules.pair(pairing());
    let restored = rules.pairing_identity(THERE).unwrap();
    assert!(restored.stamp() != first.stamp());
    assert_eq!(restored.device_fingerprint(), first.device_fingerprint());
    rules.observe_keys(keys());
    rules.status_finished_on(&routes, &old_ticket, Ok(registered_there()));
    assert!(rules.grant_binding(&route, &routes).is_none());
    assert!(prove_paired(&mut rules, &routes).revision_numbers() > binding.revision_numbers());
    rules.unpair(THERE);
    assert!(rules.pairing_identity(THERE).is_none());
    rules.pair(pairing());
    assert!(rules.pairing_identity(THERE).unwrap().incarnation() > restored.incarnation());
    assert!(rules.grant_binding(&route, &routes).is_none());
}

fn off_there() -> StatusObservation {
    let StatusReply::Registered(facts) = registered_there().reply else {
        unreachable!()
    };
    StatusObservation {
        reply: StatusReply::None(facts.pairing),
        eligibility: wire::Eligibility::Unverified,
    }
}

#[test]
fn setup_requires_an_explicit_off_reply_on_the_current_paired_route() {
    let mut rules = rules();
    let mut routes = Routes::default();
    let route = routes.paired(THERE).unwrap();
    let view = |rules: &Rules, routes: &Routes| {
        rules.grant_setup_on(&routes.paired(THERE).unwrap().identity(), routes)
    };
    rules.observe_fresh_status(THERE, LINK, &Ok(off_there()));
    assert_eq!(rules.permission(THERE), Some(Permission::Off));
    assert!(matches!(
        view(&rules, &routes),
        SetupRegistration::NoStatusProof
    ));
    let ticket = paired_ticket(&mut rules, &routes);
    assert!(matches!(
        view(&rules, &routes),
        SetupRegistration::NoStatusProof
    ));
    rules.status_finished_on(&routes, &ticket, Ok(off_there()));
    let SetupRegistration::Offer(proof) = view(&rules, &routes) else {
        panic!("expected paired Off offer")
    };
    assert_eq!(proof.action(), GrantSetupAction::Paired);
    assert!(rules.grant_binding(&route, &routes).is_none());

    let ticket = paired_ticket(&mut rules, &routes);
    assert!(
        matches!(view(&rules, &routes), SetupRegistration::NoStatusProof),
        "no setup from an Off observation while a new read is in flight"
    );
    rules.status_finished_on(&routes, &ticket, Err(Failure::Malformed));
    assert!(matches!(
        view(&rules, &routes),
        SetupRegistration::NoStatusProof
    ));
    let ticket = paired_ticket(&mut rules, &routes);
    let mut wrong_device = off_there();
    let StatusReply::None(pairing) = &mut wrong_device.reply else {
        unreachable!()
    };
    pairing.device_fingerprint = "a different device".into();
    rules.status_finished_on(&routes, &ticket, Ok(wrong_device));
    assert!(matches!(
        view(&rules, &routes),
        SetupRegistration::Unavailable
    ));

    rules.observe_links([]);
    rules.observe_links([(THERE, LINK)]);
    let ticket = paired_ticket(&mut rules, &routes);
    rules.status_finished_on(&routes, &ticket, Ok(off_there()));
    assert!(
        !proof.holds(&rules, &routes),
        "restoring the selected link must not restore a setup chain"
    );
    routes.link = Arc::new(NoTransport);
    assert!(matches!(
        view(&rules, &routes),
        SetupRegistration::NoStatusProof
    ));
}

#[test]
fn setup_again_requires_lost_eligibility_for_the_same_approval_key() {
    let mut rules = rules();
    let routes = Routes::default();
    rules.observe_local_consumer(&routes);
    let route = routes.paired(THERE).unwrap();
    let view = |rules: &Rules| rules.grant_setup_on(&route.identity(), &routes);
    let ticket = paired_ticket(&mut rules, &routes);
    let mut lost = registered_there();
    lost.eligibility = wire::Eligibility::Lost;
    rules.status_finished_on(&routes, &ticket, Ok(lost.clone()));
    let SetupRegistration::Offer(proof) = view(&rules) else {
        panic!("expected paired same-key Lost offer")
    };
    assert_eq!(proof.action(), GrantSetupAction::Again);
    assert!(rules.grant_binding(&route, &routes).is_none());
    let ticket = paired_ticket(&mut rules, &routes);
    let StatusReply::Registered(facts) = &mut lost.reply else {
        unreachable!()
    };
    facts.approval_key_fingerprint = "2a".repeat(32);
    rules.status_finished_on(&routes, &ticket, Ok(lost));
    assert!(matches!(view(&rules), SetupRegistration::Unavailable));

    let ticket = paired_ticket(&mut rules, &routes);
    rules.status_finished_on(&routes, &ticket, Ok(off_there()));
    rules.observe_keys(Keys {
        approval: Slot::HalfMade(None),
        deposit: Slot::Missing,
    });
    assert!(matches!(view(&rules), SetupRegistration::Unavailable));
    rules.observe_keys(keys());
    assert!(
        !proof.holds(&rules, &routes),
        "replacing and restoring the key must not restore a setup chain"
    );
    let SetupRegistration::Offer(proof) = view(&rules) else {
        panic!("expected paired Off offer")
    };
    rules.unpair(THERE);
    rules.pair(pairing());
    let ticket = paired_ticket(&mut rules, &routes);
    rules.status_finished_on(&routes, &ticket, Ok(off_there()));
    assert!(
        !proof.holds(&rules, &routes),
        "identical pairing facts after unpairing are a new pairing"
    );
}

#[test]
fn setup_local_off_needs_a_bound_read_and_its_own_missing_key_creation() {
    let routes = Routes::default();
    let route = routes.here().unwrap();
    let view = |rules: &Rules| rules.grant_setup_on(&route.identity(), &routes);
    for (own_creation, changed_back) in [(false, false), (true, false), (true, true)] {
        let mut rules = Rules::new(Keys {
            approval: Slot::Missing,
            deposit: Slot::Missing,
        });
        rules.observe_local_consumer(&routes);
        rules.observe_local_check(true);
        let LocalAction::Status(unbound, _) = rules.read_local_status().unwrap() else {
            unreachable!()
        };
        rules.local_status_finished(&unbound, Ok(LocalStatus::Absent { computer: None }));
        assert_eq!(rules.local_state(), Some(LocalState::Off));
        assert!(matches!(view(&rules), SetupRegistration::NoStatusProof));
        let ticket = local_ticket(&mut rules, &routes);
        rules.local_status_finished_on(
            &routes,
            &ticket,
            Ok(LocalStatus::Absent { computer: None }),
        );
        let SetupRegistration::Offer(mut proof) = view(&rules) else {
            panic!("expected local Off offer")
        };
        assert_eq!(proof.action(), GrantSetupAction::Local);
        assert!(rules.grant_binding(&route, &routes).is_none());

        let now = Instant::now();
        let mut gate = Gate::settled(now);
        let prepared = rules.prepare_local_setup().unwrap();
        gate.authorize(prepared.operation(), Press::Direct, now)
            .unwrap();
        let LocalAction::Key(creation, KeyAction::MakeIfAbsent) =
            rules.start_local(prepared, &mut gate, now).unwrap()
        else {
            panic!("expected local key creation first");
        };
        assert!(proof.track_creation(&rules, &routes, &creation));
        assert!(proof.holds(&rules, &routes));
        let found = keys();
        let key = found.approval.found().unwrap().clone();
        // Unlike a paired setup, a local creation can still be in flight
        // when a key appears and disappears before the result arrives.
        if changed_back {
            rules.observe_keys(found.clone());
            rules.observe_keys(Keys {
                approval: Slot::Missing,
                deposit: Slot::Missing,
            });
        }
        rules.observe_keys(found);
        assert!(!proof.holds(&rules, &routes));
        if own_creation {
            assert_eq!(
                proof.key_created(&rules, &routes, &creation, &key),
                !changed_back
            );
            if changed_back {
                assert!(!proof.holds(&rules, &routes));
                continue;
            }
            assert!(matches!(
                rules.local_key_finished(&creation, Ok(MadeKey::Approval(key))),
                Some(LocalAction::Register(..))
            ));
        }
        assert_eq!(proof.holds(&rules, &routes), own_creation);
    }
}

#[test]
fn local_setup_settlement_binds_exactly_one_post_write_read() {
    let routes = Routes::default();
    let mut rules = rules();
    let ordinary = local_ticket(&mut rules, &routes);
    assert!(
        rules
            .bind_local_status_after_setup(&ordinary, &routes)
            .is_none()
    );
    rules.local_status_finished_on(
        &routes,
        &ordinary,
        Ok(LocalStatus::Absent { computer: None }),
    );
    rules.observe_local_check(true);
    let now = Instant::now();
    let mut gate = Gate::settled(now);
    let prepared = rules.prepare_local_setup().unwrap();
    gate.authorize(prepared.operation(), Press::Direct, now)
        .unwrap();
    let LocalAction::Register(register, _) = rules.start_local(prepared, &mut gate, now).unwrap()
    else {
        panic!("registration")
    };
    let LocalStatus::Registered(receipt) = registered_here() else {
        unreachable!()
    };
    let Some(LocalAction::Status(read, _)) =
        rules.local_register_finished(&register, Ok(receipt), now)
    else {
        panic!("post-registration read")
    };
    assert!(
        rules
            .bind_local_status_after_setup(&register, &routes)
            .is_none()
    );
    let replacement = Routes::default();
    assert!(
        rules
            .bind_local_status_after_setup(&read, &replacement)
            .is_none()
    );
    assert!(
        rules
            .bind_local_status_after_setup(&read, &routes)
            .is_some()
    );
    assert!(
        rules
            .bind_local_status_after_setup(&read, &routes)
            .is_none()
    );
    rules.local_status_finished_on(&routes, &read, Ok(registered_here()));
    let route = routes.here().unwrap();
    assert!(rules.grant_binding(&route, &routes).is_some());
    rules.local_status_finished_on(&routes, &read, Ok(LocalStatus::Absent { computer: None }));
    assert!(
        rules.grant_binding(&route, &routes).is_some(),
        "late duplicate has no read to settle"
    );
    rules.observe_local_consumer(&replacement);
    rules.local_status_finished_on(&replacement, &read, Ok(registered_here()));
    let route = replacement.here().unwrap();
    assert!(rules.grant_binding(&route, &replacement).is_none());
}

#[test]
fn paired_setup_settlement_is_not_an_ordinary_check_or_a_replacement_read() {
    let mut rules = rules();
    let mut routes = Routes::default();
    rules.observe_local_consumer(&routes);
    let ordinary = rules.check_again(THERE).unwrap().ticket().clone();
    let pairing_stamp = rules.pairing_identity(THERE).unwrap().stamp().clone();
    assert!(
        rules
            .bind_paired_status_after_setup(&ordinary, &pairing_stamp, &routes)
            .is_none()
    );
    rules.cancel(&ordinary);
    let mut lost = registered_there();
    lost.eligibility = wire::Eligibility::Lost;
    let ticket = paired_ticket(&mut rules, &routes);
    rules.status_finished_on(&routes, &ticket, Ok(lost));
    let now = Instant::now();
    let mut gate = Gate::settled(now);
    let prepared = rules.prepare_setup_again(THERE).unwrap();
    gate.authorize(prepared.operation(), Press::Direct, now)
        .unwrap();
    let register = rules.start_setup_again(prepared, &mut gate, now).unwrap();
    let StatusReply::Registered(receipt) = registered_there().reply else {
        unreachable!()
    };
    let read = rules
        .confirm_finished(
            register.ticket(),
            Ok(ConfirmReply::Registered(receipt)),
            now,
        )
        .unwrap();
    let read = read.ticket();
    assert!(
        rules
            .bind_paired_status_after_setup(register.ticket(), &pairing_stamp, &routes)
            .is_none()
    );
    let link = std::mem::replace(&mut routes.link, Arc::new(NoTransport));
    assert!(
        rules
            .bind_paired_status_after_setup(read, &pairing_stamp, &routes)
            .is_none()
    );
    routes.link = link;
    assert!(
        rules
            .bind_paired_status_after_setup(read, &pairing_stamp, &routes)
            .is_some()
    );
    assert!(
        rules
            .bind_paired_status_after_setup(read, &pairing_stamp, &routes)
            .is_none()
    );
    rules.status_finished_on(&routes, read, Ok(registered_there()));
    let route = routes.paired(THERE).unwrap();
    assert!(rules.grant_binding(&route, &routes).is_some());

    rules.unpair(THERE);
    rules.pair(pairing());
    assert!(
        rules
            .bind_paired_status_after_setup(read, &pairing_stamp, &routes)
            .is_none()
    );
    rules.status_finished_on(&routes, read, Ok(registered_there()));
    assert!(
        rules.grant_binding(&route, &routes).is_none(),
        "a late reply cannot transfer to the new pairing"
    );
}

/// While the Credential Vault's key is the registered one it signs this
/// computer's own requests, whatever the system's store holds, and never a
/// paired computer's. A key the vault has lost signs nothing from then on.
#[test]
fn the_vaults_key_binds_this_computers_requests_alone() {
    use crate::wire::paired_approval::vault_kept::KeyState;
    let mut point = [17; 65];
    point[0] = 4;
    let vaults = ApprovalKey::from_public(ApprovalPublicKey::P256(&point)).unwrap();
    for store in [Slot::Blocked(KeyFailure::NoStore), Slot::Missing] {
        let mut rules = rules();
        let routes = Routes::default();
        rules.observe_keys(Keys {
            approval: store,
            deposit: Slot::Missing,
        });
        rules.observe_local_consumer(&routes);
        rules.observe_local_check(true);
        let ticket = local_ticket(&mut rules, &routes);
        let registered = LocalStatus::Registered(LocalRegistration {
            fingerprint: hex::encode(vaults.fingerprint()),
            registered_at_ms: 100,
            computer: None,
        });
        rules.local_status_finished_on(&routes, &ticket, Ok(registered));
        let here = routes.here().unwrap();
        assert!(
            rules.grant_binding(&here, &routes).is_none(),
            "not before the vault names the same key"
        );
        let Some(LocalAction::VaultStatus(ticket, _)) = rules.read_vault_key() else {
            panic!("the vault is asked")
        };
        rules.vault_key_finished(&ticket, Ok(KeyState::Held(Box::new(point))));
        let binding = rules.grant_binding(&here, &routes).expect("On");
        assert!(binding.is_the_vaults());
        assert!(*binding.approval_key() == vaults);
        let off = local::vault_kept::switch_signing(false);
        assert!(rules.grant_binding(&here, &routes).is_none());
        drop(off);
        assert!(rules.still_registered(&binding));

        // Without a key in the store a paired computer isn't even asked.
        assert!(rules.read_status_on(THERE, &routes).is_none());
        let there = routes.paired(THERE).unwrap();
        assert!(rules.grant_binding(&there, &routes).is_none());

        rules.vault_key_gone();
        assert!(rules.grant_binding(&here, &routes).is_none());
        assert!(!rules.still_registered(&binding));
    }
}
