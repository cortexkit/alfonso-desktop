//! Registration reads for the private permission review. Nothing in these
//! tests starts setup; the recorders answer only reads and the separate grant.

use alfonso_approval_key::CheckOutcome;
use alfonso_core::{
    approval_registration::{Failure, GrantSetupAction, Keys, Permission},
    grant_review::edit_fixture,
};

use super::served::{idle, list_of, list_reply, writes};
use super::signing::{approved_here, prompt};
use super::*;
use crate::source::approval_key::grant::{Setup, setup::StatusNote};

mod ownership;

pub(super) fn off() -> Vec<u8> {
    serde_json::to_vec(&json!({
        "state": "none",
        "computer": "01".repeat(32),
        "device_fingerprint": TEST_DEVICE_FINGERPRINT,
        "pairing_id": PAIRING,
    }))
    .unwrap()
}

fn lost(approval: &str) -> Vec<u8> {
    let mut body: Value = serde_json::from_slice(&positive(approval)).unwrap();
    body["fleet_records"] = json!(false);
    body["fleet_since_ms"] = Value::Null;
    serde_json::to_vec(&body).unwrap()
}

fn setup(s: &App) -> Option<Setup> {
    drawn(s).and_then(|d| d.setup)
}

fn offer(s: &App) -> Option<(GrantSetupAction, String)> {
    match setup(s)? {
        Setup::Offer(offer) => Some((offer.0.action(), offer.0.computer().to_owned())),
        _ => None,
    }
}

#[test]
fn setup_uses_the_filing_route_and_a_bound_read_even_when_the_key_is_missing() {
    for slot in [Slot::Missing, Slot::HalfMade(None)] {
        let (mut w, a, b) = Window::paired(true);
        let b = b.unwrap();
        let prompt = prompt(&mut w);
        let _ = crate::gate::take_authorized();
        let half_made = matches!(slot, Slot::HalfMade(_));
        w.rt.update(|s, _| {
            s.data.approval_keys.looked_at(
                Keys {
                    approval: slot,
                    deposit: Slot::Missing,
                },
                None,
            );
        });
        a.replace_reply_when(PAIRED, json!({}), &off());
        w.want_row();
        w.until("an ordinary Off observation without a key", |s| {
            reads(&a) == 2
                && settled(s, A)
                && keys(s).registration.permission(A) == Some(Permission::Off)
        });
        assert_eq!(proof(w.state(), Some(A)), None);
        if half_made {
            w.list(Some(A), &[ID]);
            w.open(ID);
            w.until("a partial key is unavailable for permission setup", |s| {
                setup(s) == Some(Setup::KeyUnavailable)
                    && drawn(s).is_some_and(|d| d.decline.is_some() && d.allow.is_none())
            });
            w.no_card_read(&a, 2);
            assert_eq!(reads(&b), 1);
            assert_eq!(prompt.asked(), 0);
            assert!(crate::gate::take_authorized().is_empty());
            assert_read_only_transcript(&a, 0);
            assert_read_only_transcript(&b, 0);
            continue;
        }
        let release = a.pause_reply(PAIRED);
        w.list(Some(A), &[ID]);
        w.open(ID);
        w.until(
            "one read on the filing route and Decline while it waits",
            |s| {
                reads(&a) == 3
                    && setup(s) == Some(Setup::Checking)
                    && drawn(s).is_some_and(|d| d.decline.is_some() && d.allow.is_none())
            },
        );
        assert_eq!(offer(w.state()), None);
        release.send(()).unwrap();
        w.until("the bound Off observation", |s| {
            offer(s) == Some((GrantSetupAction::Paired, A.into()))
        });
        assert_eq!(drawn(w.state()).unwrap().allow, None);
        w.no_card_read(&a, 3);
        assert_eq!(reads(&b), 1, "no recipient or other computer is checked");
        assert_eq!(prompt.asked(), 0);
        assert!(crate::gate::take_authorized().is_empty());
        assert_read_only_transcript(&a, 0);
        assert_read_only_transcript(&b, 0);
    }
}

#[test]
fn paired_setup_distinguishes_same_key_lost_mismatch_and_failed_status() {
    for (case, timed_out) in [
        (Permission::Lost, false),
        (Permission::RegisteredElsewhere, false),
        (Permission::CheckFailed, false),
        (Permission::CheckFailed, true),
    ] {
        let runtime = daemon_runtime();
        let (mut w, a, _) = Window::paired(false);
        let daemon = local_daemon(&runtime, &w.approval);
        local_registration_route(&mut w, &daemon);
        match case {
            Permission::Lost => a.replace_reply_when(PAIRED, json!({}), &lost(&w.approval)),
            Permission::RegisteredElsewhere => {
                a.replace_reply_when(PAIRED, json!({}), &positive(&"33".repeat(32)))
            }
            Permission::CheckFailed if timed_out => {
                a.replace_answer(
                    PAIRED,
                    json!({}),
                    Err(PairedError::Failed(PairedFailure::TimedOut)),
                );
            }
            Permission::CheckFailed => a.replace_with_refusal(PAIRED, json!({}), REFUSAL),
            _ => unreachable!(),
        }
        w.list(Some(A), &[ID]);
        w.open(ID);
        w.until(
            "the exact setup projection after the read",
            |s| match case {
                Permission::Lost => offer(s) == Some((GrantSetupAction::Again, A.into())),
                Permission::RegisteredElsewhere => {
                    setup(s) == Some(Setup::Status(StatusNote::PairedKey { gone: false }))
                }
                _ => setup(s) == Some(Setup::CheckAgain(StatusNote::Paired(case))),
            },
        );
        assert_eq!(drawn(w.state()).unwrap().allow, None);
        assert!(drawn(w.state()).unwrap().decline.is_some());
        w.no_card_read(&a, 2);
        assert_local_registration_probe(&daemon);
        assert_read_only_transcript(&a, 0);
    }
}

#[test]
fn an_open_menu_blocks_the_initial_status_read_until_the_menu_closes() {
    let (mut w, a, _) = Window::paired(false);
    a.replace_reply_when(PAIRED, json!({}), &off());
    w.list(Some(A), &[ID]);
    w.open(ID);
    w.rt.update(|s, _| {
        *s.windows.first_mut().menu = Some(crate::menu::Opened::new(
            "permission-body".into(),
            "Options",
            Vec::new(),
        ));
        crate::source::approval_key::card_demand::poll(s, NOW);
        assert_eq!(drawn(s), None);
        assert!(!keys(s).card_read_out(A));
        *s.windows.first_mut().menu = None;
    });
    assert_eq!(reads(&a), 1);
    w.until(
        "setup after the menu closes and the status read answers",
        |s| offer(s) == Some((GrantSetupAction::Paired, A.into())),
    );
    w.no_card_read(&a, 2);
    assert_read_only_transcript(&a, 0);
}

#[test]
fn a_late_status_while_covered_only_offers_setup_after_reveal_under_a_fresh_binding() {
    let runtime = daemon_runtime();
    let (mut w, a, _) = Window::paired(false);
    let daemon = local_daemon(&runtime, &w.approval);
    local_registration_route(&mut w, &daemon);
    a.replace_reply_when(PAIRED, json!({}), &off());
    let release = a.pause_reply(PAIRED);
    w.list(Some(A), &[ID, SECOND]);
    w.open(ID);
    w.until("the first opening waiting on status", |s| {
        reads(&a) == 2 && setup(s) == Some(Setup::Checking)
    });
    let prior = drawn(w.state()).unwrap();
    w.cover();
    w.until("the covered opening is no longer held", |s| {
        drawn(s).is_none()
    });
    release.send(()).unwrap();
    w.until("status answers while the opening is covered", |s| {
        !keys(s).card_read_out(A) && keys(s).registration.permission(A) == Some(Permission::Off)
    });
    assert_eq!(drawn(w.state()), None);

    w.close();
    w.until("Off is offered on reveal", |s| {
        offer(s) == Some((GrantSetupAction::Paired, A.into()))
    });
    let revealed = drawn(w.state()).unwrap();
    assert_eq!(revealed.serial, prior.serial);
    assert_ne!(revealed.decline, prior.decline);
    let original_offer = revealed.setup.unwrap();
    w.open_other(SECOND);
    w.until("a distinct offer for the other opening", |s| {
        let first = s.windows.number(s.windows.first_id());
        s.windows.numbered().any(|(number, window)| {
            let Some(Dialog::Ask(opened)) = Shown::peek(&window.dialog) else {
                return false;
            };
            number != first
                && keys(s)
                    .grant_drawn(number, opened.serial())
                    .is_some_and(|d| {
                        matches!(d.setup, Some(Setup::Offer(_)))
                            && d.setup.as_ref() != Some(&original_offer)
                    })
        })
    });

    a.replace_reply_when(PAIRED, json!({}), &lost(&w.approval));
    let release = a.pause_reply(PAIRED);
    w.rt.update(|s, _| {
        assert!(refresh(s, Some(A), true));
    });
    w.until(
        "the old offer is retired while the new status is out",
        |s| reads(&a) == 3 && setup(s) == Some(Setup::Checking),
    );
    release.send(()).unwrap();
    w.until(
        "the revised permission read offers only Set up again",
        |s| offer(s) == Some((GrantSetupAction::Again, A.into())),
    );
    assert_eq!(drawn(w.state()).unwrap().allow, None);
    w.no_card_read(&a, 3);
    assert_local_registration_probe(&daemon);
    assert_read_only_transcript(&a, 0);
}

fn local_registration_route(w: &mut Window, daemon: &StatusService) {
    w.rt.update(|s, _| {
        install_local(s, daemon);
        report(s, daemon.consumer.current_epoch());
    });
    w.await_proof(None);
}

fn assert_local_registration_probe(daemon: &StatusService) {
    assert_eq!(daemon.asked(LOCAL), 1);
    let operations = daemon.operations();
    assert!(
        operations.iter().all(|op| matches!(
            op.as_str(),
            LOCAL
                | "server.describe"
                | DEVICES
                | COMPUTERS
                | "route.open"
                | "callosum.pairing_candidates_watch"
                | "callosum.pairing_candidates_read"
        )),
        "unexpected local operations: {operations:?}"
    );
}

#[test]
fn a_same_number_re_pair_retires_off_setup_and_discards_the_old_routes_reply() {
    use crate::source::desktop_account::Driver;
    use alfonso_fed::{PairedComputer, RuntimeState};

    let joined = || RuntimeState::Joined {
        device_list_revision: 0,
        pairing: None,
    };
    let listed = || PairedComputer {
        fingerprint: A.into(),
        box_id: Some("box-a".into()),
    };
    let (mut w, a, _) = Window::paired(false);
    w.rt.update(|s, _| {
        let mut driver = Driver::for_test(joined());
        driver.key_for_test = Some(known());
        driver.queue_states_for_test(vec![(joined(), vec![listed()])]);
        s.panes.computers.account = driver;
    });
    w.rt.frame(0.);
    a.replace_reply_when(PAIRED, json!({}), &off());
    w.list(Some(A), &[ID]);
    w.open(ID);
    w.until("Off for the original pairing", |s| {
        offer(s) == Some((GrantSetupAction::Paired, A.into()))
    });
    let original = setup(w.state());
    let at = number(w.state(), A);
    let count = reads(&a);
    let old_route = route(w.state(), Some(A));
    let old_pairing = keys(w.state()).registration.pairing_identity(A).unwrap();
    let old_losses = held(w.state(), A).losses;
    a.replace_reply_when(PAIRED, json!({}), &lost(&w.approval));
    let late = a.pause_reply(PAIRED);
    w.rt.update(|s, _| {
        assert!(refresh(s, Some(A), true));
    });
    w.until("the previous pairing's read is out", |_| {
        reads(&a) == count + 1
    });

    a.replace_reply_when(PAIRED, json!({}), &off());
    w.rt.update(|s, _| {
        s.panes
            .computers
            .account
            .queue_states_for_test(vec![(joined(), vec![]), (joined(), vec![listed()])]);
    });
    w.rt.frame(0.);
    assert_eq!(number(w.state(), A), at);
    assert_eq!(
        offer(w.state()),
        None,
        "no setup authority in the frame taking the loss"
    );
    w.until("the ordinary read of the repaired link", |s| {
        reads(&a) == count + 2 && settled(s, A)
    });
    w.rt.update(|s, _| {
        assert!(!s.live.as_ref().unwrap().read_review_status(
            &mut s.data,
            &old_route,
            Some((old_pairing.stamp(), old_losses)),
            true,
        ));
    });
    let taken = keys(w.state()).paired_answers_taken;
    late.send(()).unwrap();
    w.until("discarded reply from the old pairing", |s| {
        keys(s).paired_answers_taken == taken + 1
    });
    w.no_card_read(&a, count + 2);
    assert_eq!(offer(w.state()), None);

    w.close();
    w.list(Some(A), &[ID]);
    w.open(ID);
    w.until("fresh review and bound status on the repaired link", |s| {
        offer(s) == Some((GrantSetupAction::Paired, A.into())) && setup(s) != original
    });
    w.no_card_read(&a, count + 3);
    assert_read_only_transcript(&a, 0);
}

#[test]
fn local_off_is_available_without_a_second_read_or_keyboard_focus() {
    let runtime = daemon_runtime();
    let mut w = Window::new();
    let daemon = StatusService::start(&runtime, json!({"registered": false}));
    daemon.hold();
    w.rt.update(|s, tx| {
        install_local(s, &daemon);
        report(s, daemon.consumer.current_epoch());
        crate::windows::focus(s, false, tx);
    });
    w.until("the route's discovery read", |_| daemon.asked(LOCAL) == 1);
    w.list(None, &[ID]);
    w.open(ID);
    w.until("Decline while discovery is outstanding", |s| {
        setup(s) == Some(Setup::Checking) && drawn(s).is_some_and(|d| d.decline.is_some())
    });
    assert!(!*w.state().windows.first().window_active);
    daemon.release(0);
    w.until("local Off on the same opening", |s| {
        offer(s) == Some((GrantSetupAction::Local, HERE.into()))
    });
    assert_eq!(drawn(w.state()).unwrap().allow, None);
    idle(&mut w);
    local_status_only(&daemon, 1);
}

#[test]
fn a_wake_past_the_deadline_retires_off_setup_without_any_retry() {
    let (mut w, a, _) = Window::paired(false);
    a.replace_reply_when(PAIRED, json!({}), &off());
    w.list(Some(A), &[ID]);
    w.open(ID);
    w.until("Off before the answer deadline", |s| {
        offer(s) == Some((GrantSetupAction::Paired, A.into()))
    });
    idle(&mut w);
    let before = keys(w.state()).grant.projections;
    let deadline = w.state().data.approvals.cards[ID].expires_at.unwrap();
    w.rt.update(|s, _| s.test_clock.as_ref().unwrap().set(deadline + 1));
    w.rt.frame(0.);
    assert_eq!(setup(w.state()), None);
    assert!(drawn(w.state()).is_none_or(|d| d.decline.is_none()));
    assert!(keys(w.state()).grant.projections > before);
    let after = keys(w.state()).grant.projections;
    w.no_card_read(&a, 2);
    assert_eq!(
        keys(w.state()).grant.projections,
        after,
        "no work after expiry"
    );
    assert_read_only_transcript(&a, 0);
}

#[test]
fn a_decline_takes_the_footer_from_off_setup_as_soon_as_it_is_admitted() {
    let (mut w, a, _) = Window::paired(false);
    a.replace_reply_when(PAIRED, json!({}), &off());
    w.list(Some(A), &[ID]);
    w.open(ID);
    w.until("Off and Decline before the press", |s| {
        offer(s) == Some((GrantSetupAction::Paired, A.into()))
            && drawn(s).is_some_and(|d| d.decline.is_some())
    });
    let prompt = prompt(&mut w);
    settle_gate(&mut w);
    let _ = crate::gate::take_authorized();
    a.reply_when(ANSWER, json!({}), declined_here());
    let release = a.pause_reply(ANSWER);
    press(&mut w, "permission-answer-2");
    w.until("the frame that shows Sending", |s| {
        drawn(s).is_some_and(|d| d.status == Some(Status::Sending))
    });
    let sending = drawn(w.state()).unwrap();
    assert_eq!(sending.status, Some(Status::Sending));
    assert_eq!(sending.setup, None);
    assert_eq!(sending.allow, None);
    assert_eq!(sending.decline, None);
    w.until("one Decline in transport", |_| {
        answers(&a) == [decline_params()]
    });
    assert_eq!(prompt.asked(), 0);
    release.send(()).unwrap();
    w.until("accepted Decline", |s| opened_serial(s) == 0);
    assert_eq!(writes(&a), [ANSWER]);
    assert_eq!(crate::gate::take_authorized().len(), 1);
    w.no_card_read(&a, 2);
}

fn route(s: &App, computer: Option<&str>) -> LiveRoute {
    let data = &s.data;
    let device = keys(s).current_device();
    let routes = s.live.as_ref().unwrap().routes(
        &data.sign_ins_transport_epoch,
        Shown::peek(&data.computers),
        Shown::peek(&data.computer_bindings),
        device.as_ref(),
    );
    match computer {
        Some(computer) => routes.paired(computer),
        None => routes.here(),
    }
    .expect("a current filing route")
}

fn refresh(s: &mut App, computer: Option<&str>, check_again: bool) -> bool {
    let route = route(s, computer);
    let pairing = computer.map(|computer| {
        (
            keys(s).registration.pairing_identity(computer).unwrap(),
            held(s, computer).losses,
        )
    });
    s.live.as_ref().unwrap().read_review_status(
        &mut s.data,
        &route,
        pairing.as_ref().map(|(p, losses)| (p.stamp(), *losses)),
        check_again,
    )
}

#[test]
fn paired_bound_refresh_after_spent_visit_needs_a_separate_allow_press() {
    let (mut w, a, _) = Window::paired(false);
    a.replace_reply_when(PAIRED, json!({}), &off());
    w.list(Some(A), &[ID, SECOND]);
    w.open(ID);
    w.until("paired Off after the initial visit", |s| {
        offer(s) == Some((GrantSetupAction::Paired, A.into()))
    });
    let initial = drawn(w.state()).unwrap();
    let prompt = prompt(&mut w);
    let _ = crate::gate::take_authorized();

    // A real, successful status read by the ordinary row isn't proof for
    // Allow. It doesn't rearm the completed visit, either.
    a.replace_reply_when(PAIRED, json!({}), &positive(&w.approval));
    w.want_row();
    w.until("ordinary row's success", |s| {
        reads(&a) == 3
            && settled(s, A)
            && keys(s).registration.permission(A) == Some(Permission::Eligible)
    });
    w.no_card_read(&a, 3);
    assert_eq!(drawn(w.state()).unwrap().allow, None);

    // The setup owner will use this path for an explicit, bound refresh.
    // Exercise the real read without starting a setup change.
    let release = a.pause_reply(PAIRED);
    w.open_other(SECOND);
    w.rt.update(|s, _| {
        assert!(refresh(s, Some(A), false));
        assert!(refresh(s, Some(A), false), "share its read owner");
    });
    w.until("the one bound refresh", |s| {
        reads(&a) == 4 && setup(s) == Some(Setup::Checking)
    });
    assert_eq!(drawn(w.state()).unwrap().allow, None);
    assert_eq!(drawn(w.state()).unwrap().decline, initial.decline);
    assert!(writes(&a).is_empty());
    release.send(()).unwrap();
    w.until("fresh binding without closing the review", |s| {
        drawn(s).is_some_and(|d| d.serial == initial.serial && d.allow.is_some())
    });
    assert_eq!(prompt.asked(), 0);
    assert!(crate::gate::take_authorized().is_empty());
    assert!(answers(&a).is_empty());

    settle_gate(&mut w);
    a.reply_when(ANSWER, json!({}), approved_here());
    press(&mut w, "permission-answer-1");
    w.until("one signature prompt", |_| prompt.asked() == 1);
    assert!(answers(&a).is_empty());
    assert_eq!(setup(w.state()), None, "the answer owns the footer");
    prompt.answer(CheckOutcome::Approved);
    w.until("accepted answer", |s| opened_serial(s) == 0);
    assert_eq!(writes(&a), [ANSWER]);
    let sent = answers(&a);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["elicitationId"], ID);
    assert_eq!(sent[0]["choiceId"], "approve");
    assert_eq!(sent[0]["grantSignature"]["signer"], w.approval);
    assert_eq!(prompt.asked(), 1);
    assert_eq!(crate::gate::take_authorized().len(), 1);
    w.no_card_read(&a, 4);
}

#[test]
fn local_bound_refresh_replaces_unbound_status_without_reopening_the_review() {
    let runtime = daemon_runtime();
    let mut w = Window::new();
    let mut settled = card(ID);
    settled["state"] = json!("answered");
    settled["answeredChoiceId"] = json!("approve");
    settled["answeredAtMs"] = json!(NOW);
    settled["answeredSurface"] = json!("operator_app");
    let daemon = StatusService::with_gets(
        &runtime,
        json!({"registered": true, "fingerprint": w.approval, "registered_at_ms": 100}),
        vec![Some(
            serde_json::to_vec(&json!({"result": settled})).unwrap(),
        )],
    );
    w.rt.update(|s, _| {
        install_local(s, &daemon);
        report(s, daemon.consumer.current_epoch());
    });
    w.await_proof(None);
    w.list(None, &[ID]);
    w.open(ID);
    w.until("the first Allow in this opening", |s| {
        drawn(s).is_some_and(|d| d.allow.is_some())
    });
    let initial = drawn(w.state()).unwrap();
    let prompt = prompt(&mut w);
    let _ = crate::gate::take_authorized();

    let taken = keys(w.state()).test_local_answers();
    w.rt.update(|s, _| s.test_local_check_again());
    w.until("the ordinary unbound local Check again", |s| {
        keys(s).test_local_answers() == taken + 1
    });
    idle(&mut w);
    local_status_only(&daemon, 2);
    let after_unbound = drawn(w.state()).unwrap();
    assert_eq!(after_unbound.allow, None);
    assert_eq!(after_unbound.decline, initial.decline);

    daemon.hold();
    w.rt.update(|s, _| {
        assert!(refresh(s, None, true));
        assert!(refresh(s, None, true), "share its read owner");
    });
    w.until("the one local bound refresh", |s| {
        daemon.asked(LOCAL) == 3 && setup(s) == Some(Setup::Checking)
    });
    assert_eq!(drawn(w.state()).unwrap().allow, None);
    daemon.release(0);
    w.until("fresh local Allow in the same opening", |s| {
        drawn(s).is_some_and(|d| {
            d.serial == initial.serial && d.allow.is_some() && d.allow != initial.allow
        })
    });
    assert_eq!(prompt.asked(), 0);
    assert!(crate::gate::take_authorized().is_empty());
    local_status_only(&daemon, 3);

    settle_gate(&mut w);
    press(&mut w, "permission-answer-1");
    w.until("one signature prompt", |_| prompt.asked() == 1);
    assert_eq!(daemon.asked(ANSWER), 0);
    prompt.answer(CheckOutcome::Approved);
    w.until("the one local answer", |_| daemon.asked(ANSWER) == 1);
    daemon.lose_answer();
    w.until("the local answer confirmed by its filing record", |s| {
        keys(s).grant_phase(HERE, ID) == Some(alfonso_core::grant_approval::SlotPhase::Settled)
    });
    idle(&mut w);
    let sent = daemon.params(ANSWER);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["elicitationId"], ID);
    assert_eq!(sent[0]["choiceId"], "approve");
    assert_eq!(sent[0]["grantSignature"]["signer"], w.approval);
    assert_eq!(prompt.asked(), 1);
    assert_eq!(crate::gate::take_authorized().len(), 1);
    assert_eq!(daemon.asked(LOCAL), 3);
    assert_eq!(daemon.asked("consent.get"), 1);
    assert!(daemon.operations().iter().all(|op| {
        matches!(
            op.as_str(),
            LOCAL | ANSWER | "consent.get" | "route.open" | "server.describe" | DEVICES | COMPUTERS
        )
    }));
}

fn too_wide() -> Vec<u8> {
    let mut record = card(ID);
    edit_fixture(&mut record, |_, card, _| {
        card["computers"][0]["name"] = json!("é".repeat(65));
        card["computers"][0]["name_source"] = json!("paired");
    });
    assert!(
        decode(&record).grant_review().is_some(),
        "a real corroboratable review"
    );
    list_of(&record)
}

fn assert_cannot_fit(s: &App) {
    let d = drawn(s).expect("the oversized review is held");
    assert_eq!(d.setup, Some(Setup::CannotFit));
    assert_eq!(d.allow, None);
    assert_eq!(d.check_again, None);
    assert!(d.decline.is_some());
}

#[test]
fn an_oversized_review_never_adds_a_registration_read_in_any_paired_state() {
    let (mut w, a, _) = Window::paired(false);
    let body = too_wide();
    let prompt = prompt(&mut w);
    let _ = crate::gate::take_authorized();
    w.rt.update(|s, _| assert_eq!(list_reply(s, Some(A), &body), ID));
    w.open(ID);
    w.rt.frame(0.);
    assert_cannot_fit(w.state());
    w.no_card_read(&a, 1);

    let registered = positive(&w.approval);
    let lost = lost(&w.approval);
    let wrong = positive(&"33".repeat(32));
    for (index, (permission, reply)) in [
        (Permission::Off, Some(off())),
        (Permission::Eligible, Some(registered)),
        (Permission::Lost, Some(lost)),
        (Permission::RegisteredElsewhere, Some(wrong)),
        (Permission::CheckFailed, None),
    ]
    .into_iter()
    .enumerate()
    {
        if let Some(reply) = reply {
            a.replace_reply_when(PAIRED, json!({}), &reply);
        } else {
            a.replace_with_refusal(PAIRED, json!({}), REFUSAL);
        }
        let release = a.pause_reply(PAIRED);
        // A Computers read can still run; the held review must never start
        // or join a status read on behalf of setup, even as these facts move.
        w.rt.update(|s, _| {
            s.data
                .approval_keys
                .planned
                .push(Planned::ReadStatus(A.into()))
        });
        let count = index + 2;
        w.until("one independent Computers read", |_| reads(&a) == count);
        assert_eq!(keys(w.state()).registration.busy(A), Some(Busy::Checking));
        assert_cannot_fit(w.state());
        assert!(!keys(w.state()).card_read_out(A));
        release.send(()).unwrap();
        w.until("the Computers status settles", |s| {
            !keys(s).rules_read_waiting(A) && keys(s).registration.permission(A) == Some(permission)
        });
        assert_cannot_fit(w.state());
        w.no_card_read(&a, count);
    }
    assert_eq!(prompt.asked(), 0);
    assert!(crate::gate::take_authorized().is_empty());
    assert_read_only_transcript(&a, 0);
}

#[test]
fn an_oversized_review_cannot_fit_even_when_a_local_change_is_unconfirmed() {
    let runtime = daemon_runtime();
    let mut w = Window::new();
    let daemon = local_daemon(&runtime, &w.approval);
    w.rt.update(|s, _| {
        install_local(s, &daemon);
        report(s, daemon.consumer.current_epoch());
    });
    w.await_proof(None);
    w.rt.update(|s, _| {
        // Model a previous Computers removal whose reply and subsequent
        // read were lost. Its outcome is real registration state, without
        // dispatching a write, taking the review's gate, or altering its fit.
        let registration = &mut s.data.approval_keys.registration;
        let prepared = registration.prepare_local_turn_off().unwrap();
        let now = Instant::now();
        let mut gate = Gate::settled(now);
        gate.authorize(prepared.operation(), alfonso_core::gate::Press::Direct, now)
            .unwrap();
        let LocalAction::Remove(ticket, _) =
            registration.start_local(prepared, &mut gate, now).unwrap()
        else {
            panic!("a Computers removal");
        };
        let Some(LocalAction::Status(read, _)) =
            registration.local_remove_finished(&ticket, Err(Failure::Malformed))
        else {
            panic!("the read after the lost removal reply");
        };
        registration.local_status_finished(&read, Err(Failure::Unreachable));
        assert_eq!(registration.local_state(), Some(LocalState::Unconfirmed));
    });
    w.list(None, &[ID]);
    w.open(ID);
    w.until("local recheck and Decline after a lost change", |s| {
        setup(s)
            == Some(Setup::CheckAgain(StatusNote::Local(
                LocalState::Unconfirmed,
            )))
            && drawn(s).is_some_and(|d| d.decline.is_some() && d.allow.is_none())
    });
    idle(&mut w);
    local_status_only(&daemon, 1);
    w.close();
    w.rt.update(|s, _| assert_eq!(list_reply(s, None, &too_wide()), ID));
    w.open(ID);
    w.rt.frame(0.);
    assert_cannot_fit(w.state());
    idle(&mut w);
    local_status_only(&daemon, 1);
}
