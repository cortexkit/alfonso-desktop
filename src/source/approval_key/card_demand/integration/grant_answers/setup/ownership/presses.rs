use alfonso_core::grant_approval::SlotPhase;
use rune::{Key, KeyEvent, Mods, PhysicalInput, PhysicalKeyCode};
use subc_client_rs::AppConfirmScreenReaderOutcome as Outcome;

use super::*;
use crate::screen_tests::physical_return;
use crate::source::approval_key::card_demand::integration::grant_answers::{
    assisted, keys as keyboard, lost as lost_answer,
};

fn begin(w: &mut Window) -> String {
    w.until("the review’s footer painted Set up", |s| {
        input::button_key(s, Some(RowAction::SetUp)).is_some()
    });
    input::button_key(w.state(), Some(RowAction::SetUp)).expect("Set up drawn")
}

#[test]
fn grant_setup_and_confirm_use_separate_computer_checks_for_nonhardware_input() {
    let runtime = daemon_runtime();
    let mut w = input::window();
    let (_, opener) = reset_store(&mut w, false);
    let mut daemon = Daemon::install(&mut w, &runtime);
    local_off(&mut w);
    assisted::checking(&mut w, None);
    settle_gate(&mut w);
    let before = daemon.calls();

    w.rt.key(KeyEvent::from(Key::Text("1".into())));
    w.rt.frame(0.);
    assert_eq!(
        assisted::recorder(&w).asks.len(),
        1,
        "unproven key must ask"
    );
    assert!(assisted::answer(
        &mut w,
        0,
        Outcome::Declined {
            reason: "the person said no".into(),
            retry_after_ms: None,
        }
    ));
    assert_eq!(daemon.calls(), before);
    assert!(crate::gate::take_authorized().is_empty());

    let first = begin(&mut w);
    assisted::assisted(&mut w, &first);
    assert_eq!(
        assisted::recorder(&w).asks.len(),
        2,
        "assisted click must ask"
    );
    assert_eq!(daemon.calls(), before, "no setup before the check answers");
    assert!(crate::gate::take_authorized().is_empty());
    assert!(assisted::answer(&mut w, 1, assisted::confirmed()));
    w.until("one assisted registration reached the recorder", |_| {
        daemon.calls().last().is_some_and(|op| op == REGISTER)
    });
    let admitted = crate::gate::take_authorized();
    assert_eq!(admitted.len(), 1);
    assert_eq!(admitted[0].kind, "approval_key.local_setup");

    daemon.release();
    w.until("the typed confirmation", input::confirm_painted);
    daemon.record.lock().unwrap().fingerprint = Some(fingerprint(&opener));
    let confirm = input::button_key(w.state(), Some(RowAction::Confirm)).unwrap();
    assisted::assisted(&mut w, &confirm);
    assert_eq!(assisted::recorder(&w).asks.len(), 3);
    assert!(assisted::recorder(&w).asks.iter().all(|ask| !ask.reuse));
    assert!(crate::gate::take_authorized().is_empty());

    w.rt.update(|s, tx| crate::gate::focus(s, false, tx));
    assert!(assisted::answer(&mut w, 2, assisted::confirmed()));
    assert!(
        crate::gate::take_authorized().is_empty(),
        "the prompt moved focus"
    );
    w.rt.update(|s, tx| crate::gate::focus(s, true, tx));
    w.rt.frame(0.25);
    assert!(
        crate::gate::take_authorized().is_empty(),
        "a quarter second is not the dwell"
    );
    w.rt.frame(0.26);
    w.until(
        "fresh Allow after typed confirmation and a status read",
        allow,
    );
    idle(&mut w);
    assert_eq!(
        crate::gate::take_authorized(),
        admitted,
        "Confirm spends its own press on the existing setup operation"
    );
    assert_eq!(
        daemon.calls(),
        [before, vec![REGISTER.into(), REGISTER.into(), LOCAL.into()]].concat()
    );
}

#[test]
fn grant_setup_cancels_an_assisted_press_when_the_filing_changes_and_changes_back() {
    let runtime = daemon_runtime();
    let mut w = input::window();
    let daemon = Daemon::install(&mut w, &runtime);
    local_off(&mut w);
    assisted::checking(&mut w, None);
    settle_gate(&mut w);
    let first = begin(&mut w);
    assisted::assisted(&mut w, &first);
    assert_eq!(assisted::recorder(&w).asks.len(), 1);
    let before = daemon.calls();
    w.rt.update(|s, _| {
        let kept = s.data.approvals.cards.remove(ID).unwrap();
        s.screen_reader.arrived(&s.data, &s.model);
        s.data.approvals.cards.insert(ID.into(), kept);
        s.screen_reader.arrived(&s.data, &s.model);
    });
    w.rt.frame(0.);
    assert!(
        !assisted::answer(&mut w, 0, assisted::confirmed()),
        "a restored filing must not revive the old check"
    );
    assert_eq!(daemon.calls(), before);
    assert!(crate::gate::take_authorized().is_empty());
    let first = begin(&mut w);
    assisted::assisted(&mut w, &first);
    assert!(assisted::answer(&mut w, 1, assisted::confirmed()));
    w.until("a fresh press can still set up", |_| {
        daemon.calls().last().is_some_and(|op| op == REGISTER)
    });
}

#[test]
fn grant_setup_held_pointer_cannot_follow_a_replaced_action_back_to_setup() {
    let runtime = daemon_runtime();
    let mut w = input::window();
    let daemon = Daemon::install(&mut w, &runtime);
    let there = recorder();
    paired_off(&mut w, &there);
    settle_gate(&mut w);
    let before = begin(&mut w);
    let painted_before = input::paint(w.state(), Some(RowAction::SetUp));
    let [x, y, width, height] = rect_of(&w.rt, &before).unwrap();
    let (x, y) = (x + width / 2., y + height / 2.);
    w.rt.pointer_down(x, y);
    w.rt.frame(0.);

    there.replace_with_refusal(PAIRED, json!({}), REFUSAL);
    w.rt.update(|s, _| assert!(refresh(s, Some(A), false)));
    w.until("Check again takes the primary action’s place", |s| {
        matches!(setup(s), Some(Setup::CheckAgain(_)))
    });
    there.replace_reply_when(PAIRED, json!({}), &off());
    w.rt.update(|s, _| assert!(refresh(s, Some(A), true)));
    w.until("Set up is available again", |s| {
        offer(s) == Some((GrantSetupAction::Paired, A.into()))
    });
    let after = begin(&mut w);
    // The footer keeps the control's own key for focus; it was painted
    // again, under a new revision, since the pointer went down.
    assert_ne!(
        (before, painted_before),
        (
            after.clone(),
            input::paint(w.state(), Some(RowAction::SetUp))
        )
    );
    assert_eq!(
        rect_of(&w.rt, &after),
        Some([x - width / 2., y - height / 2., width, height])
    );
    let read_count = reads(&there);
    w.rt.pointer_up(x, y);
    w.rt.frame(0.);
    idle(&mut w);
    assert!(crate::gate::take_authorized().is_empty());
    assert!(!daemon.calls().contains(&CONFIRM.into()));
    assert_eq!(reads(&there), read_count);

    press(&mut w, &after);
    w.until("a new pointer press starts setup", |_| {
        daemon.calls().contains(&CONFIRM.into())
    });
    assert_eq!(crate::gate::take_authorized().len(), 1);
}

#[test]
fn grant_setup_key_repeat_and_release_cannot_confirm_the_new_action() {
    let runtime = daemon_runtime();
    let mut w = input::window();
    let (_, opener) = reset_store(&mut w, false);
    let mut daemon = Daemon::install(&mut w, &runtime);
    local_off(&mut w);
    settle_gate(&mut w);
    let digit = |w: &mut Window, pressed, repeat| {
        w.rt.physical_key_input(
            PhysicalInput::Key {
                key: PhysicalKeyCode::Digit1,
                mods: Mods::default(),
                text: None,
                consumed_mods: Mods::default(),
                pressed,
                repeat,
            },
            KeyEvent::from(Key::Text("1".into())),
            Some('1'),
        );
        w.rt.frame(0.);
    };
    let _ = crate::gate::take_authorized();
    digit(&mut w, true, false);
    w.until("the first key press starts registration", |_| {
        daemon.calls().contains(&REGISTER.into())
    });
    daemon.release();
    w.until("the replacement action is Confirm", input::confirm_painted);
    daemon.record.lock().unwrap().fingerprint = Some(fingerprint(&opener));
    digit(&mut w, true, true);
    digit(&mut w, false, false);
    idle(&mut w);
    assert!(waiting(w.state()));
    assert_eq!(crate::gate::take_authorized().len(), 1);
    keyboard::physical_number(&mut w, '1');
    w.until("a fresh key press confirms", allow);
    assert_eq!(crate::gate::take_authorized().len(), 1);
}

#[test]
fn grant_setup_key_one_starts_setup_tab_return_cancels_and_key_two_only_declines() {
    let runtime = daemon_runtime();
    let mut w = input::window();
    let mut daemon = Daemon::install(&mut w, &runtime);
    let there = recorder();
    paired_off(&mut w, &there);
    assisted::checking(&mut w, None);
    settle_gate(&mut w);

    keyboard::physical_number(&mut w, '1');
    w.until("setup’s first call reached Connected Devices", |_| {
        daemon.calls().contains(&CONFIRM.into())
    });
    daemon.release();
    w.until(
        "typed challenge waits for another press",
        input::confirm_painted,
    );
    let cancel = input::button_key(w.state(), None).unwrap();
    keyboard::tab_to(&mut w, &cancel);
    physical_return(&mut w.rt);
    w.until("Cancel withdraws the challenge", |s| {
        keys(s).registration.confirmation_summary(A).is_none()
    });
    assert!(answers(&there).is_empty());
    assert_eq!(
        crate::gate::take_authorized().len(),
        1,
        "Cancel authorizes nothing"
    );
    assert!(assisted::recorder(&w).asks.is_empty());
    w.until(
        "the same review offers a new setup after cancellation",
        |s| input::button_key(s, Some(RowAction::SetUp)).is_some(),
    );
    assert!(answers(&there).is_empty());

    there.reply_when(ANSWER, json!({}), declined_here());
    keyboard::physical_number(&mut w, '2');
    w.until("Decline settles the review", |s| opened_serial(s) == 0);
    assert_eq!(answers(&there), [decline_params()]);
    assert_eq!(writes(&there), [ANSWER]);
    assert_eq!(
        daemon
            .calls()
            .into_iter()
            .filter(|op| op != LOCAL)
            .collect::<Vec<_>>(),
        [CONFIRM]
    );
    assert_eq!(crate::gate::take_authorized().len(), 1);
    assert!(assisted::recorder(&w).asks.is_empty());
}

#[test]
fn grant_setup_late_challenge_is_not_recovered_by_the_answer_slot() {
    for phase in [
        SlotPhase::Outstanding,
        SlotPhase::Unconfirmed,
        SlotPhase::Free,
    ] {
        let runtime = daemon_runtime();
        let mut w = input::window();
        let mut daemon = Daemon::install(&mut w, &runtime);
        let there = recorder();
        paired_off(&mut w, &there);
        lost_answer::lose_answers(&there);
        if phase != SlotPhase::Unconfirmed {
            there.reply_when(lost_answer::GET, json!({}), lost_answer::still_pending());
        }
        let answer_in_flight = (phase == SlotPhase::Outstanding).then(|| there.pause_reply(ANSWER));
        press_setup(&mut w, Some(RowAction::SetUp));
        w.until("setup waits on Connected Devices", |_| {
            daemon.calls().contains(&CONFIRM.into())
        });
        keyboard::physical_number(&mut w, '2');
        w.until("one Decline reached the filing computer", |s| {
            answers(&there) == [decline_params()] && lost_answer::phase(s) == Some(phase)
        });
        if phase != SlotPhase::Free {
            assert_eq!(
                setup(w.state()),
                None,
                "no setup controls while the answer owns the footer"
            );
        }

        daemon.release();
        w.until("the late setup result is settled", |s| {
            !keys(s).rules_write_pending(A)
        });
        assert_eq!(lost_answer::phase(w.state()), Some(phase));
        assert_eq!(keys(w.state()).registration.confirmation_summary(A), None);
        if let Some(release) = answer_in_flight {
            release.send(()).unwrap();
            w.until("the lost answer frees the slot after a card read", |s| {
                lost_answer::phase(s) == Some(SlotPhase::Free)
            });
        }
        idle(&mut w);
        assert_eq!(lost_answer::gets(&there), [lost_answer::get_params()]);
        assert_eq!(writes(&there), [ANSWER]);
        assert_eq!(
            daemon
                .calls()
                .into_iter()
                .filter(|op| op != LOCAL)
                .collect::<Vec<_>>(),
            [CONFIRM]
        );
        assert_eq!(crate::gate::take_authorized().len(), 2);
    }
}

#[test]
fn grant_setup_decline_withdraws_a_painted_challenge_and_its_assisted_check() {
    let runtime = daemon_runtime();
    let mut w = input::window();
    let mut daemon = Daemon::install(&mut w, &runtime);
    let there = recorder();
    paired_off(&mut w, &there);
    assisted::checking(&mut w, None);
    press_setup(&mut w, Some(RowAction::SetUp));
    w.until("setup was handed off", |_| {
        daemon.calls().contains(&CONFIRM.into())
    });
    daemon.release();
    w.until("typed challenge is painted", input::confirm_painted);

    let confirm = input::button_key(w.state(), Some(RowAction::Confirm)).unwrap();
    assisted::assisted(&mut w, &confirm);
    assert_eq!(assisted::recorder(&w).asks.len(), 1);
    assert_eq!(
        crate::gate::take_authorized().len(),
        1,
        "only the setup press has passed"
    );
    there.answer_when(
        ANSWER,
        json!({}),
        Err(PairedError::NotSent(PairedFailure::CannotBeReached)),
    );
    keyboard::physical_number(&mut w, '2');
    w.until(
        "Decline reports NotSent and the challenge is withdrawn",
        |s| {
            drawn(s).is_some_and(|d| d.status == Some(Status::NotSent))
                && keys(s).registration.confirmation_summary(A).is_none()
        },
    );
    assert!(!assisted::answer(&mut w, 0, assisted::confirmed()));
    assert_eq!(setup(w.state()), None);
    assert_eq!(writes(&there), [ANSWER]);
    assert_eq!(
        daemon
            .calls()
            .into_iter()
            .filter(|op| op != LOCAL)
            .collect::<Vec<_>>(),
        [CONFIRM]
    );
    assert_eq!(
        crate::gate::take_authorized().len(),
        1,
        "only the Decline press was new"
    );
}

#[test]
fn grant_setup_key_work_still_queued_when_the_answer_slot_is_free_does_not_start() {
    let runtime = daemon_runtime();
    let mut w = input::window();
    let (_, opener) = reset_store(&mut w, true);
    let daemon = Daemon::install(&mut w, &runtime);
    let there = recorder();
    paired_off(&mut w, &there);
    lost_answer::lose_answers(&there);
    there.reply_when(lost_answer::GET, json!({}), lost_answer::still_pending());
    let changes = keys(w.state()).changes.clone();
    let turn = changes.take();
    press_setup(&mut w, Some(RowAction::SetUp));
    w.until("queued key work", |s| setup(s) == Some(Setup::SettingUp));

    keyboard::physical_number(&mut w, '2');
    w.until("the lost answer frees the slot again", |s| {
        lost_answer::phase(s) == Some(SlotPhase::Free)
    });
    drop(turn);
    w.until("the retired attempt’s key work settles", |s| {
        !keys(s).rules_write_pending(A)
    });
    let (observed, _) = store::look(&store::Store::default(), &opener);
    assert!(
        matches!(observed.approval, Slot::Missing),
        "the retired attempt must not start creating a key"
    );
    idle(&mut w);
    assert_eq!(writes(&there), [ANSWER]);
    assert!(
        !daemon.calls().contains(&CONFIRM.into()),
        "no registration follows the retired setup"
    );
    assert_eq!(crate::gate::take_authorized().len(), 2);
}

#[test]
fn grant_setup_lost_vault_reply_is_not_an_answer_or_a_retry() {
    let runtime = daemon_runtime();
    let mut w = input::window();
    let (_, opener) = reset_store(&mut w, false);
    let mut daemon = Daemon::install(&mut w, &runtime);
    let there = recorder();
    paired_off(&mut w, &there);
    there.replace_answer(
        VAULT,
        json!({}),
        Err(PairedError::Failed(PairedFailure::TimedOut)),
    );
    let read_count = reads(&there);
    press_setup(&mut w, Some(RowAction::SetUp));
    w.until("initial registration reaches Connected Devices", |_| {
        daemon.calls().contains(&CONFIRM.into())
    });
    daemon.release();
    w.until("typed confirmation", waiting);
    daemon.record.lock().unwrap().fingerprint = Some(fingerprint(&opener));
    press_setup(&mut w, Some(RowAction::Confirm));
    w.until("vault reply lost and the setup result settled", |s| {
        writes(&there) == [VAULT]
            && reads(&there) == read_count + 1
            && !keys(s).rules_write_pending(A)
            && setup(s) != Some(Setup::SettingUp)
    });
    idle(&mut w);
    assert_eq!(writes(&there), [VAULT]);
    assert_eq!(
        daemon
            .calls()
            .into_iter()
            .filter(|op| op != LOCAL)
            .collect::<Vec<_>>(),
        [CONFIRM, CONFIRM]
    );
    assert_eq!(reads(&there), read_count + 1);
    assert!(lost_answer::gets(&there).is_empty());
    assert_eq!(crate::gate::take_authorized().len(), 2);
}
