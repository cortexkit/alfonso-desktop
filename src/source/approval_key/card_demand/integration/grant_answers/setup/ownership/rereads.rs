//! A permission review whose own paired setup used up its proof of what
//! the paired computer holds, and then ended with nothing changed there (a
//! cancelled or expired typed confirmation), reads that computer's status
//! once more before it offers setup again. Only the opening that pressed
//! Set up reads, only on the route and pairing it pressed on, and only
//! once: a failed read is not tried again, and a status read that already
//! settled the attempt counts as that one read.

use super::*;

/// How a typed confirmation ends without being given.
#[derive(Clone, Copy, Debug)]
enum End {
    Cancel,
    Expire,
}

impl End {
    fn apply(self, w: &mut Window) {
        match self {
            Self::Cancel => press_setup(w, None),
            Self::Expire => expire(w),
        }
    }
}

fn expire(w: &mut Window) {
    w.rt.update(|s, _| {
        s.data
            .approval_keys
            .expire_setup_challenges(Instant::now() + Duration::from_secs(121));
    });
}

/// The calls this computer's Connected Devices took, besides its own status.
fn confirmations(daemon: &Daemon) -> Vec<String> {
    daemon
        .calls()
        .into_iter()
        .filter(|op| op != LOCAL)
        .collect()
}

/// Opens the review of a card filed by a paired computer whose status
/// says this desktop's key lost its voucher, so Set up again is offered.
pub(super) fn paired_lost(w: &mut Window, there: &Arc<Recorder>, key: &str) {
    there.reply(PAIRED, lost(key));
    w.rt.update(|s, _| links(s, there, None));
    w.until("ordinary paired registration status", |s| settled(s, A));
    w.list(Some(A), &[ID]);
    w.open(ID);
    w.until("same-key Lost", |s| {
        offer(s) == Some((GrantSetupAction::Again, A.into()))
    });
}

/// Presses the review's setup control for `action` and waits for its
/// typed confirmation.
fn challenged(w: &mut Window, daemon: &mut Daemon, action: RowAction) {
    let _ = crate::gate::take_authorized();
    press_setup(w, Some(action));
    w.until("setup’s confirmation reached Connected Devices", |_| {
        daemon.calls().contains(&CONFIRM.into())
    });
    daemon.release();
    w.until("the typed confirmation", waiting);
}

#[test]
fn paired_off_setup_ended_unconfirmed_reads_once_and_offers_setup_again() {
    for end in [End::Cancel, End::Expire] {
        let runtime = daemon_runtime();
        let mut w = input::window();
        let mut daemon = Daemon::install(&mut w, &runtime);
        let there = recorder();
        paired_off(&mut w, &there);
        let serial = opened_serial(w.state());
        let first = setup(w.state());
        let before = reads(&there);
        challenged(&mut w, &mut daemon, RowAction::SetUp);
        assert_eq!(reads(&there), before, "{end:?}: no read while it waits");

        end.apply(&mut w);
        w.until("Set up offered again on a fresh proof", |s| {
            offer(s) == Some((GrantSetupAction::Paired, A.into())) && setup(s) != first
        });
        assert_eq!(opened_serial(w.state()), serial, "{end:?}");
        assert_eq!(reads(&there), before + 1, "{end:?}: one read");
        w.no_card_read(&there, before + 1);
        idle(&mut w);
        assert_eq!(reads(&there), before + 1, "{end:?}: no read per frame");
        assert!(writes(&there).is_empty(), "{end:?}");
        assert!(answers(&there).is_empty(), "{end:?}");
        assert_eq!(confirmations(&daemon), [CONFIRM], "{end:?}");
        assert_eq!(
            crate::gate::take_authorized().len(),
            1,
            "{end:?}: only the Set up press"
        );
    }
}

#[test]
fn paired_lost_setup_again_ended_unconfirmed_reads_once_and_offers_it_again() {
    for end in [End::Cancel, End::Expire] {
        let runtime = daemon_runtime();
        let mut w = input::window();
        let (_, opener) = reset_store(&mut w, false);
        let key = fingerprint(&opener);
        let mut daemon = Daemon::install(&mut w, &runtime);
        let there = recorder();
        paired_lost(&mut w, &there, &key);
        let first = setup(w.state());
        let before = reads(&there);
        challenged(&mut w, &mut daemon, RowAction::SetUpAgain);

        end.apply(&mut w);
        w.until("Set up again offered on a fresh proof", |s| {
            offer(s) == Some((GrantSetupAction::Again, A.into())) && setup(s) != first
        });
        assert_eq!(reads(&there), before + 1, "{end:?}: one read");
        w.no_card_read(&there, before + 1);
        idle(&mut w);
        assert_eq!(reads(&there), before + 1, "{end:?}: no read per frame");
        assert!(writes(&there).is_empty(), "{end:?}");
        assert_eq!(confirmations(&daemon), [CONFIRM], "{end:?}");
        assert_eq!(fingerprint(&opener), key, "{end:?}");
        assert_eq!(crate::gate::take_authorized().len(), 1, "{end:?}");
    }
}

#[test]
fn a_failed_read_after_an_unconfirmed_setup_is_not_tried_again() {
    let runtime = daemon_runtime();
    let mut w = input::window();
    let mut daemon = Daemon::install(&mut w, &runtime);
    let there = recorder();
    paired_off(&mut w, &there);
    let before = reads(&there);
    challenged(&mut w, &mut daemon, RowAction::SetUp);
    there.replace_with_refusal(PAIRED, json!({}), REFUSAL);

    press_setup(&mut w, None);
    w.until("the one read failed", |s| {
        reads(&there) == before + 1 && matches!(setup(s), Some(Setup::CheckAgain(_)))
    });
    w.no_card_read(&there, before + 1);
    idle(&mut w);
    assert_eq!(reads(&there), before + 1, "a failure is not retried");
    assert_eq!(offer(w.state()), None);
    assert!(writes(&there).is_empty());
    assert_eq!(confirmations(&daemon), [CONFIRM]);
}

#[test]
fn a_set_up_again_settled_by_its_own_read_asks_for_no_other() {
    let runtime = daemon_runtime();
    let mut w = input::window();
    let (_, opener) = reset_store(&mut w, false);
    let key = fingerprint(&opener);
    let mut daemon = Daemon::install(&mut w, &runtime);
    let there = recorder();
    paired_lost(&mut w, &there, &key);
    let before = reads(&there);
    challenged(&mut w, &mut daemon, RowAction::SetUpAgain);
    daemon.record.lock().unwrap().fingerprint = Some(key.clone());
    // The confirmation goes through, and the read that settles it fails.
    there.replace_with_refusal(PAIRED, json!({}), REFUSAL);

    press_setup(&mut w, Some(RowAction::Confirm));
    w.until("the settling read failed", |s| {
        reads(&there) == before + 1
            && !keys(s).rules_write_pending(A)
            && matches!(setup(s), Some(Setup::CheckAgain(_)))
    });
    w.no_card_read(&there, before + 1);
    idle(&mut w);
    assert_eq!(
        reads(&there),
        before + 1,
        "the settling read was the attempt's one read"
    );
    assert!(writes(&there).is_empty());
    assert_eq!(confirmations(&daemon), [CONFIRM, CONFIRM]);
    assert_eq!(crate::gate::take_authorized().len(), 2);
}

#[test]
fn only_the_opening_that_pressed_set_up_reads_and_only_once_it_is_in_front() {
    let runtime = daemon_runtime();
    let mut w = input::window();
    let mut daemon = Daemon::install(&mut w, &runtime);
    let there = recorder();
    paired_off(&mut w, &there);
    let serial = opened_serial(w.state());
    // A second review of the same card, whose own visit is spent on the
    // same proof.
    w.open_other(ID);
    idle(&mut w);
    let before = reads(&there);
    challenged(&mut w, &mut daemon, RowAction::SetUp);

    w.cover();
    expire(&mut w);
    w.until("the attempt is over", |s| {
        keys(s).registration.confirmation_summary(A).is_none() && !keys(s).rules_write_pending(A)
    });
    idle(&mut w);
    assert_eq!(
        reads(&there),
        before,
        "neither the covered owner nor another opening reads"
    );

    w.close();
    w.until("the owner reads once it is in front again", |s| {
        offer(s) == Some((GrantSetupAction::Paired, A.into()))
    });
    assert_eq!(opened_serial(w.state()), serial);
    assert_eq!(reads(&there), before + 1);
    idle(&mut w);
    assert_eq!(reads(&there), before + 1);
    assert_eq!(confirmations(&daemon), [CONFIRM]);
}

#[test]
fn a_replaced_route_gets_no_read_and_no_setup_from_the_ended_attempt() {
    for end in [End::Cancel, End::Expire] {
        let runtime = daemon_runtime();
        let mut w = input::window();
        let mut daemon = Daemon::install(&mut w, &runtime);
        let there = recorder();
        paired_off(&mut w, &there);
        let before = reads(&there);
        challenged(&mut w, &mut daemon, RowAction::SetUp);
        // The reread goes out and its answer waits; meanwhile the link to
        // the paired computer is replaced.
        let late = there.pause_reply(PAIRED);
        end.apply(&mut w);
        w.until("the reread is out", |_| reads(&there) == before + 1);

        let replacement = recorder();
        replacement.reply(PAIRED, off());
        w.rt.update(|s, _| links(s, &replacement, None));
        w.until("the replacement link’s ordinary status", |s| {
            settled(s, A)
        });
        let ordinary = reads(&replacement);
        let taken = keys(w.state()).paired_answers_taken;
        late.send(()).unwrap();
        w.until("the late answer was set aside", |s| {
            keys(s).paired_answers_taken > taken
        });
        w.no_card_read(&replacement, ordinary);
        idle(&mut w);
        assert_eq!(offer(w.state()), None, "{end:?}: no setup on the old proof");
        assert_eq!(reads(&there), before + 1, "{end:?}");
        assert_eq!(reads(&replacement), ordinary, "{end:?}");
        assert!(writes(&there).is_empty() && writes(&replacement).is_empty());
        assert_eq!(confirmations(&daemon), [CONFIRM], "{end:?}");
    }
}

#[test]
fn a_route_replaced_while_the_confirmation_waits_gets_no_reread() {
    let runtime = daemon_runtime();
    let mut w = input::window();
    let mut daemon = Daemon::install(&mut w, &runtime);
    let there = recorder();
    paired_off(&mut w, &there);
    let before = reads(&there);
    challenged(&mut w, &mut daemon, RowAction::SetUp);

    let replacement = recorder();
    replacement.reply(PAIRED, off());
    w.rt.update(|s, _| links(s, &replacement, None));
    w.until("the replacement link’s ordinary status", |s| {
        settled(s, A) && keys(s).registration.confirmation_summary(A).is_none()
    });
    let ordinary = reads(&replacement);
    w.no_card_read(&replacement, ordinary);
    idle(&mut w);
    assert_eq!(offer(w.state()), None);
    assert_eq!(reads(&there), before);
    assert_eq!(reads(&replacement), ordinary);
    assert_eq!(confirmations(&daemon), [CONFIRM]);
}
