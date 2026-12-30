use std::sync::{Arc, atomic::AtomicU64};

use alfonso_core::wire::{Link, health::ModuleNames};
use serde_json::json;
use subc_client_rs::ConnectionState;

use super::*;
use crate::source::settings_reads::WindowDemand;

mod reviews;

const START: i64 = 1_000_000;
const VALID: i64 = 660_000;
const RENEW: i64 = VALID - 30_000;
const A: &str = "000000000000000a";
const B: &str = "000000000000000b";
const FIRST: Owner = Owner(1);
const SECOND: Owner = Owner(2);

fn reply(eligible: Option<bool>, account: Option<&str>, checked: i64) -> Answer {
    remote_builds_eligibility::decode_reply(
        &serde_json::to_vec(&json!({
            "eligible": eligible,
            "account_ref": account,
            "checked_at_ms": checked,
            "valid_until_ms": checked + VALID,
        }))
        .unwrap(),
    )
}

fn positive(account: &str, checked: i64) -> Answer {
    reply(Some(true), Some(account), checked)
}

struct Play {
    data: Data,
    reports: Arc<AtomicU64>,
    origin: Instant,
    clock: Clock,
    epoch: Option<u64>,
    requests: usize,
}

impl Play {
    fn pending() -> Self {
        let origin = Instant::now();
        Self {
            data: Data::new(Link::Connecting),
            reports: Arc::default(),
            origin,
            clock: Clock {
                mono: origin,
                wall_ms: START,
            },
            epoch: Some(1),
            requests: 0,
        }
    }

    fn ready() -> Self {
        let mut play = Self::pending();
        let report = play.publish();
        play.observe(report);
        play
    }

    fn publish(&mut self) -> Report {
        let epoch = self.epoch.unwrap();
        self.data
            .restored_catalog(epoch, ModuleNames::default(), false);
        Report::advance(&self.reports)
    }

    fn observe(&mut self, report: Report) {
        catalog_observed(&mut self.data, self.epoch.unwrap(), report);
    }

    fn tick(&mut self, elapsed: i64) {
        self.clock = Clock {
            wall_ms: START + elapsed,
            mono: self.at(elapsed),
        };
    }

    fn at(&self, elapsed: i64) -> Instant {
        self.origin + Duration::from_millis(elapsed as u64)
    }

    fn frame(&mut self, owners: &[Owner]) -> Option<u64> {
        let mut request = None;
        update(&mut self.data, |read| {
            request = read.poll(self.clock, owners.to_vec(), self.epoch);
        });
        self.requests += usize::from(request.is_some());
        request
    }

    fn answer(&mut self, id: u64, reply: Answer) {
        Shown::quiet(&mut self.data.remote_builds).receive(id, reply);
    }

    fn proof(&self) -> Option<u64> {
        self.data.remote_builds.proof_revision()
    }

    fn deadline(&self) -> Option<Instant> {
        self.data.remote_builds.deadline(self.clock)
    }

    fn open(&mut self) -> u64 {
        let id = self.frame(&[FIRST]).expect("first Settings visit");
        self.answer(id, positive(A, START));
        assert_eq!(self.frame(&[FIRST]), None);
        self.proof().expect("fresh positive is visible")
    }
}

fn window(window: Owner, shown: bool, looks_only: bool) -> WindowDemand {
    WindowDemand {
        window,
        shown,
        looks_only,
        key: None,
        opened_from: None,
        key_row: None,
        level_menu: false,
        model_offers: None,
        model_names: Vec::new(),
        unnamed_projects: false,
        searched: Vec::new(),
        searching: false,
        checking: false,
        budgets: false,
        budgets_key: None,
        level_key: None,
        account_order: None,
    }
}

#[test]
fn only_native_settings_visits_count_not_budgets_sign_ins_or_checking() {
    let mut elsewhere = window(FIRST, false, false).with_budgets(true, None);
    elsewhere.checking = true;
    let picture = window(SECOND, true, true).with_check(true);
    let demand = Demand::of(vec![elsewhere, picture]).with_watch_alone(true);
    assert!(owners_in_settings(&demand).is_empty());

    let demand = Demand::of(vec![
        window(FIRST, true, false).with_check(true),
        window(SECOND, true, true),
    ]);
    assert_eq!(owners_in_settings(&demand), [FIRST]);
}

#[test]
fn simultaneous_entries_share_one_read_and_an_entry_joins_a_pending_answer() {
    let mut play = Play::ready();
    let id = play.frame(&[FIRST, SECOND]).unwrap();
    assert_eq!(play.proof(), None);
    assert_eq!(play.deadline(), None);
    assert_eq!(play.frame(&[SECOND]), None);
    assert_eq!(play.frame(&[FIRST, SECOND]), None);
    assert_eq!(play.frame(&[FIRST]), None);
    play.answer(id, positive(A, START));
    assert_eq!(play.frame(&[FIRST, SECOND]), None);
    assert!(play.proof().is_some());
    assert_eq!(play.deadline(), Some(play.at(RENEW)));
    assert_eq!(play.frame(&[FIRST, SECOND]), None);
    assert_eq!(play.requests, 1);
}

#[test]
fn remote_exit_honors_a_denial_that_arrived_before_the_last_window_left() {
    let mut play = Play::ready();
    let original = play.open();
    play.tick(5);
    let id = play.frame(&[FIRST, SECOND]).unwrap();
    assert_eq!(play.proof(), Some(original));
    play.answer(id, reply(Some(false), Some(A), START + 5));
    assert_eq!(play.frame(&[]), None);
    assert_eq!(play.proof(), None, "the denial was already in the inbox");
    let new = play.frame(&[FIRST]).unwrap();
    play.answer(new, Err(Failure::Timeout));
    assert_eq!(play.frame(&[FIRST]), None);
    assert_eq!(play.proof(), None);
}

/// A reply that arrived before the last window closed is kept for the next
/// poll, which takes it: a denial, or a check from after the wall clock as
/// it reads then, retires the proof. Neither starts a read.
#[test]
fn a_reply_received_before_the_last_window_closed_is_taken_by_the_next_poll() {
    for late in [reply(Some(false), Some(A), START), positive(A, START + 10)] {
        let mut play = Play::ready();
        let original = play.open();
        play.tick(5);
        let id = play.frame(&[FIRST, SECOND]).unwrap();
        play.answer(id, late);
        window_closed(&mut play.data, FIRST);
        window_closed(&mut play.data, SECOND);
        assert_eq!(play.proof(), Some(original));
        assert_eq!(play.frame(&[]), None);
        assert_eq!(play.proof(), None);
        assert_eq!(play.frame(&[]), None);
        assert_eq!(play.requests, 2);
    }
}

/// A reply kept after the last window closed is not taken once its listing
/// ended or the computer's account changed, and a read retired unanswered
/// takes no reply that comes later.
#[test]
fn a_kept_reply_dies_with_its_listing_or_account_and_a_retired_read_takes_none() {
    let changes: [fn(&mut Play); 2] = [
        |play| {
            catalog_suspended(&mut play.data);
            let report = play.publish();
            play.observe(report);
        },
        |play| {
            account_observed(&mut play.data, Some(true), Some("local-a"));
            account_observed(&mut play.data, Some(true), Some("local-b"));
        },
    ];
    for change in changes {
        let mut play = Play::ready();
        play.open();
        let id = play.frame(&[FIRST, SECOND]).unwrap();
        play.answer(id, positive(B, START));
        window_closed(&mut play.data, FIRST);
        window_closed(&mut play.data, SECOND);
        change(&mut play);
        assert_eq!(play.frame(&[]), None);
        assert_eq!(play.proof(), None);

        let retired = play.frame(&[FIRST]).unwrap();
        window_closed(&mut play.data, FIRST);
        play.answer(retired, positive(B, START));
        assert_eq!(play.frame(&[]), None);
        assert_eq!(play.proof(), None);
        assert_eq!(play.requests, 3);
    }
}

#[test]
fn second_visit_and_reopening_keep_the_original_proof_and_deadline() {
    let mut play = Play::ready();
    let proof = play.open();
    play.tick(50);
    let id = play.frame(&[FIRST, SECOND]).expect("second window's visit");
    assert_eq!(play.proof(), Some(proof));
    window_closed(&mut play.data, FIRST);
    play.answer(id, positive(A, START));
    assert_eq!(play.frame(&[SECOND]), None);
    assert_eq!(play.proof(), Some(proof));
    assert_eq!(play.deadline(), Some(play.at(RENEW)));
    // Nothing was presented to the poll between two samples of SECOND.
    assert_eq!(play.frame(&[SECOND]), None);
    window_closed(&mut play.data, SECOND);
    assert_eq!(play.frame(&[]), None);
    assert_eq!(play.proof(), Some(proof));
    assert_eq!(play.deadline(), None);

    play.tick(100);
    let id = play
        .frame(&[FIRST])
        .expect("first window reopened Settings");
    assert_eq!(play.proof(), Some(proof));
    play.answer(id, Err(Failure::Timeout));
    assert_eq!(play.frame(&[FIRST]), None);
    assert_eq!(play.proof(), Some(proof));
    assert_eq!(play.deadline(), Some(play.at(RENEW)));
    assert_eq!(play.requests, 3);
}

#[test]
fn stopping_demand_retires_the_read_and_its_late_success_failure_or_timeout() {
    for late in [
        positive(A, START),
        Err(Failure::Malformed),
        Err(Failure::Timeout),
    ] {
        let mut play = Play::ready();
        let old = play.frame(&[FIRST]).unwrap();
        assert_eq!(play.frame(&[]), None);
        assert_eq!(play.deadline(), None);
        assert!(play.data.remote_builds.flight.is_none());
        let new = play.frame(&[FIRST]).unwrap();
        assert_ne!(old, new);
        play.answer(old, late);
        assert_eq!(play.frame(&[FIRST]), None);
        assert_eq!(play.proof(), None);
        assert_eq!(play.deadline(), None);
        play.answer(new, positive(B, START));
        assert_eq!(play.frame(&[FIRST]), None);
        assert!(play.proof().is_some());
        assert_eq!(play.requests, 2);
    }
}

#[test]
fn only_a_denial_retires_the_display_when_a_read_cannot_supply_proof() {
    for answer in [
        reply(Some(false), Some(A), START),
        reply(None, None, START),
        reply(None, None, 0),
        reply(Some(true), Some(A), 0),
        positive(A, START - VALID),
        positive(A, START + 1),
        remote_builds_eligibility::decode_reply(br#"{"eligible":true}"#),
        Err(Failure::Refused),
        Err(Failure::Unreachable),
    ] {
        let mut play = Play::ready();
        let before = play.open();
        let account = play.data.remote_builds.account_revision();
        let denied = matches!(answer, Ok(reply) if reply.at(START) == Status::Negative);
        let id = play.frame(&[FIRST, SECOND]).unwrap();
        play.answer(id, answer);
        assert_eq!(play.frame(&[FIRST, SECOND]), None);
        assert_eq!(play.proof(), None);
        assert_eq!(
            play.data.remote_builds.account_revision(),
            account.filter(|_| !denied)
        );
        assert_eq!(play.deadline(), None);
        assert_eq!(play.frame(&[FIRST, SECOND]), None);
        assert_eq!(play.requests, 2);
        // A reassertion must have a new reply, and never authorizes a press
        // from the proof before the failure.
        assert_eq!(play.frame(&[FIRST]), None);
        let id = play.frame(&[FIRST, SECOND]).unwrap();
        assert_eq!(play.proof(), None);
        play.answer(id, positive(A, START));
        assert_eq!(play.frame(&[FIRST, SECOND]), None);
        assert_ne!(play.proof().unwrap(), before);
        assert_eq!(play.deadline(), Some(play.at(RENEW)));
        assert_eq!(play.data.remote_builds.account_revision(), account);
    }

    let mut play = Play::ready();
    let id = play.frame(&[FIRST]).unwrap();
    play.answer(id, Err(Failure::Timeout));
    assert_eq!(play.frame(&[FIRST]), None);
    assert_eq!(play.proof(), None);
    assert_eq!(play.deadline(), None);
    assert_eq!(play.requests, 1);
}

#[test]
fn same_account_renewal_is_quiet_but_replacement_retires_the_proof() {
    let mut play = Play::ready();
    let first = play.open();
    let draw = Shown::version(&play.data.remote_builds);
    play.tick(50);
    let id = play.frame(&[FIRST, SECOND]).unwrap();
    play.answer(id, positive(A, START + 50));
    assert_eq!(play.frame(&[FIRST, SECOND]), None);
    assert_eq!(play.proof(), Some(first));
    assert_eq!(play.deadline(), Some(play.at(RENEW + 50)));
    assert_eq!(Shown::version(&play.data.remote_builds), draw);
    assert_eq!(play.frame(&[FIRST]), None);

    let id = play.frame(&[FIRST, SECOND]).unwrap();
    play.answer(id, positive(B, START + 50));
    assert_eq!(play.frame(&[FIRST, SECOND]), None);
    assert_ne!(play.proof().unwrap(), first);
    assert_ne!(Shown::version(&play.data.remote_builds), draw);
    assert_eq!(play.requests, 3);
}

#[test]
fn renewal_starts_before_expiry_but_a_slow_read_does_not_extend_proof() {
    let mut play = Play::ready();
    let first = play.open();
    let account = play.data.remote_builds.account_revision();
    play.tick(RENEW - 1);
    assert_eq!(play.frame(&[FIRST]), None);
    play.tick(RENEW);
    let id = play
        .frame(&[FIRST])
        .expect("renew before the exclusive end");
    assert_eq!(play.deadline(), Some(play.at(VALID)));
    play.tick(VALID - 1);
    assert_eq!(play.frame(&[FIRST]), None);
    assert_eq!(play.proof(), Some(first));
    play.tick(VALID);
    assert_eq!(play.frame(&[FIRST]), None, "there is already a read");
    assert_eq!(play.proof(), None);
    assert_eq!(play.data.remote_builds.account_revision(), account);
    assert_eq!(play.deadline(), None);
    assert_eq!(play.frame(&[FIRST]), None);
    play.answer(id, positive(A, START + VALID));
    assert_eq!(play.frame(&[FIRST]), None);
    assert_ne!(play.proof().unwrap(), first);
    assert_eq!(play.deadline(), Some(play.at(VALID + RENEW)));
    assert_eq!(play.data.remote_builds.account_revision(), account);
    assert_eq!(play.requests, 2);
}

#[test]
fn a_replayed_check_cannot_gain_time_on_a_rolled_back_wall_clock() {
    let mut play = Play::ready();
    play.tick(100);
    let proof = play.open();
    let original = play.at(RENEW);
    assert_eq!(play.deadline(), Some(original));
    play.tick(200);
    play.clock.wall_ms = START + 100;
    let joined = play.frame(&[FIRST, SECOND]).unwrap();
    play.answer(joined, positive(A, START));
    assert_eq!(play.frame(&[FIRST, SECOND]), None);
    assert_eq!(play.proof(), Some(proof));
    assert_eq!(play.deadline(), Some(original));

    play.tick(VALID);
    play.clock.wall_ms = START + 100;
    let id = play.frame(&[FIRST, SECOND]).unwrap();
    assert_eq!(play.proof(), None);
    play.answer(id, positive(A, START));
    assert_eq!(play.frame(&[FIRST, SECOND]), None);
    assert_eq!(play.proof(), None);
    assert_eq!(play.deadline(), None);
    assert_eq!(play.requests, 3);
}

#[test]
fn wall_expiry_after_sleep_cannot_be_undone_and_an_expired_answer_does_not_retry() {
    let mut play = Play::ready();
    play.open();
    play.tick(500);
    play.clock.wall_ms = START + VALID;
    let renewal = play
        .frame(&[FIRST])
        .expect("wall clock has passed the expiry");
    assert_eq!(play.proof(), None);
    play.answer(renewal, positive(A, START));
    assert_eq!(play.frame(&[FIRST]), None);
    assert_eq!(play.deadline(), None);
    assert_eq!(play.frame(&[]), None);

    play.clock.wall_ms = START + 501;
    let id = play.frame(&[FIRST]).unwrap();
    play.answer(id, positive(A, START));
    assert_eq!(play.frame(&[FIRST]), None);
    assert_eq!(play.proof(), None);
    assert_eq!(play.deadline(), None);
    assert_eq!(play.requests, 3);
}

#[test]
fn a_stale_first_reply_cannot_revive_but_a_new_check_past_the_wall_cutoff_can() {
    let mut play = Play::ready();
    play.tick(VALID + 500);
    let stale = positive(A, START);
    let id = play.frame(&[FIRST]).unwrap();
    play.answer(id, stale);
    assert_eq!(play.frame(&[FIRST]), None);
    assert_eq!(play.proof(), None);
    assert_eq!(play.deadline(), None);

    play.tick(VALID + 501);
    play.clock.wall_ms = START + 501;
    let id = play.frame(&[FIRST, SECOND]).unwrap();
    play.answer(id, stale);
    assert_eq!(play.frame(&[FIRST, SECOND]), None);
    assert_eq!(play.proof(), None);
    assert_eq!(play.deadline(), None);

    assert_eq!(play.frame(&[FIRST]), None);
    let id = play.frame(&[FIRST, SECOND]).unwrap();
    play.answer(id, positive(A, START + 501));
    assert_eq!(play.frame(&[FIRST, SECOND]), None);
    assert!(play.proof().is_some());
    assert_eq!(play.deadline(), Some(play.at(VALID + RENEW + 501)));
    assert_eq!(play.requests, 3);
}

#[test]
fn expiry_without_demand_retires_proof_but_does_not_read_until_reentry() {
    let mut play = Play::ready();
    play.open();
    let account = play.data.remote_builds.account_revision();
    assert_eq!(play.frame(&[]), None);
    assert_eq!(play.deadline(), None);
    assert!(play.proof().is_some());
    play.tick(VALID);
    assert_eq!(play.frame(&[]), None);
    assert_eq!(play.proof(), None);
    assert_eq!(play.data.remote_builds.account_revision(), account);
    assert_eq!(play.requests, 1);
    assert!(play.frame(&[SECOND]).is_some());
    assert_eq!(play.proof(), None);
    assert_eq!(play.requests, 2);
}

#[test]
fn a_shared_wake_is_kept_for_the_other_window_and_cancelled_when_demand_stops() {
    let mut play = Play::ready();
    play.open();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut task = None;
    let at = play.at(RENEW);
    Shown::quiet(&mut play.data.remote_builds).schedule_wake(play.clock, |deadline| {
        assert_eq!(deadline, at);
        let pending = runtime.spawn(std::future::pending::<()>());
        let handle = pending.abort_handle();
        task = Some(pending);
        handle
    });
    assert!(play.frame(&[FIRST, SECOND]).is_some());
    window_closed(&mut play.data, FIRST);
    Shown::quiet(&mut play.data.remote_builds).schedule_wake(play.clock, |_| {
        panic!("the other window shares the original expiry wake")
    });
    assert!(play.data.remote_builds.wake.is_some());
    window_closed(&mut play.data, SECOND);
    assert!(play.data.remote_builds.wake.is_none());
    assert!(play.data.remote_builds.flight.is_none());
    assert!(play.proof().is_some());
    let joined = runtime.block_on(task.unwrap());
    assert!(joined.unwrap_err().is_cancelled());
}

#[test]
fn publishing_while_a_watch_is_pending_or_failing_never_restores_eligibility() {
    let mut play = Play::pending();
    for _ in 0..3 {
        play.publish();
        assert_eq!(play.frame(&[FIRST]), None);
        catalog_suspended(&mut play.data);
        assert_eq!(play.frame(&[FIRST]), None);
    }
    let observed = play.publish();
    assert_eq!(play.frame(&[FIRST]), None);
    play.observe(observed);
    assert!(play.frame(&[FIRST]).is_some());
    assert_eq!(play.requests, 1);
}

#[test]
fn an_identical_relist_and_connection_loss_retire_proof_and_older_replies() {
    let mut play = Play::ready();
    let proof = play.open();
    let old = play.frame(&[FIRST, SECOND]).unwrap();
    let stale_report = Report::advance(&play.reports);
    // The superseded report is already unusable before the poll takes the
    // suspension from the watcher.
    assert_eq!(play.proof(), None);
    catalog_suspended(&mut play.data);
    let replacement = play.publish();
    play.observe(stale_report);
    assert_eq!(play.frame(&[FIRST, SECOND]), None);
    play.observe(replacement);
    let during = play.frame(&[FIRST, SECOND]).unwrap();
    play.answer(old, positive(A, START));
    assert_eq!(play.frame(&[FIRST, SECOND]), None);
    assert_eq!(play.proof(), None);
    play.answer(during, positive(A, START));
    assert_eq!(play.frame(&[FIRST, SECOND]), None);
    assert_ne!(play.proof().unwrap(), proof);
    assert_eq!(play.deadline(), Some(play.at(RENEW)));

    assert_eq!(play.frame(&[FIRST]), None);
    let disconnected = play.frame(&[FIRST, SECOND]).unwrap();
    crate::source::connection::connection_changed(&mut play.data, ConnectionState::Dropped);
    play.epoch = None;
    assert_eq!(play.proof(), None);
    assert_eq!(play.frame(&[FIRST, SECOND]), None);
    assert_eq!(play.deadline(), None);
    play.epoch = Some(2);
    crate::source::connection::connection_changed(
        &mut play.data,
        ConnectionState::Restored { epoch: 2 },
    );
    let replacement = play.publish();
    play.observe(replacement);
    let restored = play.frame(&[FIRST, SECOND]).unwrap();
    play.answer(disconnected, Err(Failure::Unreachable));
    play.answer(restored, positive(B, START));
    assert_eq!(play.frame(&[FIRST, SECOND]), None);
    assert!(play.proof().is_some());
    assert_eq!(play.requests, 5);
}

#[test]
fn the_end_of_a_watch_retires_proof_until_a_read_on_the_next_observed_list() {
    let mut play = Play::ready();
    let before = play.open();
    let pending = play.frame(&[FIRST, SECOND]).unwrap();

    let suspended = crate::source::module_catalog::tests::end_watch(&play.reports);
    assert_eq!(play.proof(), None, "the report is no longer current");
    suspended(&mut play.data);
    assert_eq!(play.deadline(), None);

    let published = play.publish();
    assert_eq!(play.frame(&[FIRST, SECOND]), None, "no opening notice yet");
    play.observe(published);
    let reopened = play.frame(&[FIRST, SECOND]).unwrap();
    play.answer(pending, positive(B, START));
    assert_eq!(play.frame(&[FIRST, SECOND]), None);
    assert_eq!(play.proof(), None, "the ended watch's reply cannot show");
    play.answer(reopened, positive(A, START));
    assert_eq!(play.frame(&[FIRST, SECOND]), None);
    assert_ne!(play.proof().unwrap(), before);
    assert_eq!(play.requests, 3);
}

#[test]
fn a_relist_cannot_restart_a_replayed_checks_deadline_after_wall_clock_rollback() {
    let mut play = Play::ready();
    play.tick(100);
    let before = play.open();
    let deadline = play.deadline().unwrap();
    let suspended = crate::source::module_catalog::tests::end_watch(&play.reports);
    suspended(&mut play.data);
    play.tick(200);
    play.clock.wall_ms = START + 101;

    let published = play.publish();
    play.observe(published);
    let reopened = play.frame(&[FIRST]).unwrap();
    play.answer(reopened, positive(A, START));
    assert_eq!(play.frame(&[FIRST]), None);
    assert_ne!(play.proof().unwrap(), before);
    assert_eq!(play.deadline(), Some(deadline));

    play.clock.mono = deadline;
    let renewal = play.frame(&[FIRST]).unwrap();
    assert!(play.proof().is_some(), "renewal begins before expiry");
    play.answer(renewal, positive(A, START));
    assert_eq!(play.frame(&[FIRST]), None);

    let expiry = deadline + Duration::from_millis((VALID - RENEW) as u64);
    assert_eq!(play.deadline(), Some(expiry));
    play.clock.mono = expiry;
    let renewal = play.frame(&[FIRST]).unwrap();
    assert_eq!(play.proof(), None);
    play.answer(renewal, positive(A, START));
    assert_eq!(play.frame(&[FIRST]), None);
    assert_eq!(play.proof(), None);
    assert_eq!(play.deadline(), None);
}

#[test]
fn repeated_inventory_and_unknown_states_are_quiet_but_account_round_trips_retire_reads() {
    let mut play = Play::ready();
    account_observed(&mut play.data, Some(true), Some("local-a"));
    let proof = play.open();
    for _ in 0..3 {
        account_observed(&mut play.data, Some(true), Some("local-a"));
        account_observed(&mut play.data, None, None);
        assert_eq!(play.frame(&[FIRST]), None);
        assert_eq!(play.proof(), Some(proof));
    }
    let old = play.frame(&[FIRST, SECOND]).unwrap();
    account_observed(&mut play.data, Some(true), Some("local-b"));
    account_observed(&mut play.data, Some(true), Some("local-a"));
    assert_eq!(play.proof(), None);
    let id = play.frame(&[FIRST, SECOND]).unwrap();
    play.answer(old, Err(Failure::Timeout));
    play.answer(id, positive(A, START));
    assert_eq!(play.frame(&[FIRST, SECOND]), None);
    assert_ne!(play.proof().unwrap(), proof);
    account_observed(&mut play.data, Some(false), None);
    assert_eq!(play.proof(), None);
    assert_eq!(play.data.remote_builds.account_revision(), None);
    assert!(play.frame(&[FIRST, SECOND]).is_some());
    assert_eq!(play.deadline(), None);
    assert_eq!(play.requests, 4);
}

#[test]
fn only_local_transitions_in_a_drain_of_account_states_retire_the_read() {
    use crate::source::desktop_account;
    use alfonso_fed::RuntimeState;

    let joined = |device_list_revision| RuntimeState::Joined {
        device_list_revision,
        pairing: None,
    };
    let mut play = Play::ready();
    let mut window = crate::screen_tests::window_of((1000., 800.));
    let mut account = desktop_account::Driver::for_test(joined(1));
    account.own = Some("local-a".into());
    account.record_state(joined(1));
    let mut drain = |play: &mut Play, mut states: desktop_account::Driver| {
        window.update(|s, tx| {
            std::mem::swap(&mut states, &mut s.panes.computers.account);
            std::mem::swap(&mut play.data, &mut s.data);
            desktop_account::poll(s, tx);
            std::mem::swap(&mut play.data, &mut s.data);
            std::mem::swap(&mut states, &mut s.panes.computers.account);
        });
        states
    };
    let mut account = drain(&mut play, account);
    let initial = play.open();

    account.queue_states_for_test(vec![(joined(2), vec![]), (joined(3), vec![])]);
    let mut account = drain(&mut play, account);
    assert_eq!(play.proof(), Some(initial));
    assert_eq!(play.frame(&[FIRST]), None);

    let old = play.frame(&[FIRST, SECOND]).unwrap();
    account.own = Some("local-b".into());
    account.queue_states_for_test(vec![(joined(4), vec![])]);
    account.own = Some("local-a".into());
    account.queue_states_for_test(vec![(joined(5), vec![])]);
    let mut account = drain(&mut play, account);
    assert_eq!(play.proof(), None, "local A→B→A still retires the proof");
    let refreshed = play.frame(&[FIRST, SECOND]).unwrap();
    play.answer(old, Err(Failure::Malformed));
    play.answer(refreshed, positive(A, START));
    assert_eq!(play.frame(&[FIRST, SECOND]), None);
    assert_ne!(play.proof().unwrap(), initial);

    account.own = None;
    account.queue_states_for_test(vec![(RuntimeState::NotJoined { reason: None }, vec![])]);
    account.own = Some("local-a".into());
    account.queue_states_for_test(vec![(joined(6), vec![])]);
    drain(&mut play, account);
    assert_eq!(
        play.proof(),
        None,
        "signing back in does not save the proof"
    );
    assert!(play.frame(&[FIRST, SECOND]).is_some());
    assert_eq!(play.requests, 4);
}
