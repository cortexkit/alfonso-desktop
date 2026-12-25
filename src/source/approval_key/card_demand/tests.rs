use std::cell::Cell;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use alfonso_approval_key::{GuardKind, KeyForm, memory::MemoryStore};
use alfonso_core::approval_registration::{DeviceFailure, LocalTarget, Slot};
use alfonso_core::gate::Gate;
use alfonso_core::panes::approval_key::System;
use alfonso_core::wire::consent::{self, Update, observation::ReadKind};
use alfonso_core::wire::paired_approval::local::LocalStatus;
use alfonso_core::wire::paired_approval::registration::{Eligibility, StatusObservation};
use alfonso_fed::{PairedComputer, RuntimeState};
use rune::Runtime;
use serde_json::{Value, json};

use super::super::{StatusReply, TEST_DEVICE_FINGERPRINT, TEST_DEVICE_KEY, status_result, store};
use super::integration::{LIST, assert_read_only_transcript, list_calls};
use super::*;
use crate::dialog::one_holder::By;
use crate::panes::ask_dialog;
use crate::screen_tests::window_of;
use crate::source::desktop_account::{AccountKey, Driver};
use crate::source::reach::fake::Recorder;

const COMPUTER: &str = "a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0";
const PAIRING: &str = "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0:1";
const STATUS: &str = "callosum.consent_key_status";
const REFUSAL: &[u8] = br#"{"code":"fed_busy","message":"busy"}"#;
const ID: &str = "registration-review";
const NOW: i64 = 1_800_000_000_000;

fn card() -> Value {
    let vectors: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/grant-card-v2.3/cases.json"
    ))
    .unwrap();
    let mut record = vectors["cases"][2]["get"]["reply"]["result"].clone();
    record["elicitationId"] = json!(ID);
    let decoded = consent::card_from_bytes(&serde_json::to_vec(&record).unwrap()).unwrap();
    assert!(decoded.grant_review().is_some());
    assert!(decoded.expires_at.unwrap() > NOW);
    record
}

fn status(approval: &str, pairing: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "state": "registered",
        "computer": "01".repeat(32),
        "device_fingerprint": TEST_DEVICE_FINGERPRINT,
        "pairing_id": pairing,
        "fingerprint": approval,
        "fleet_records": true,
        "fleet_since_ms": 100
    }))
    .unwrap()
}

fn known() -> AccountKey {
    AccountKey::Known(hex::encode(TEST_DEVICE_KEY))
}

fn joined() -> RuntimeState {
    RuntimeState::Joined {
        device_list_revision: 0,
        pairing: None,
    }
}

fn listed() -> Vec<PairedComputer> {
    vec![PairedComputer {
        fingerprint: COMPUTER.into(),
        box_id: Some("box".into()),
    }]
}

fn list(s: &mut App, authoritative: bool) {
    let record = card();
    let data = &mut s.data;
    if authoritative {
        let keys = &data.approval_keys;
        let device = keys.current_device();
        let routes = s.live.as_ref().unwrap().routes(
            &data.sign_ins_transport_epoch,
            Shown::peek(&data.computers),
            Shown::peek(&data.computer_bindings),
            device.as_ref(),
        );
        let route = routes.paired(COMPUTER).unwrap();
        let conn = route.conn().unwrap();
        let start = data
            .approvals
            .begin_read(&route, conn, ReadKind::List, &routes, &keys.registration)
            .unwrap();
        let body = serde_json::to_vec(&json!({"result": {"records": [record]}})).unwrap();
        let parsed = start.parse_list(&[&body]).unwrap();
        assert!(
            data.approvals
                .apply_observed(&route, conn, start, parsed, &routes, &keys.registration)
                .is_some()
        );
        assert!(
            data.approvals
                .observed_grant(&route, ID, &routes, &keys.registration)
                .is_some()
        );
    } else {
        let display = consent::card_from_bytes(&serde_json::to_vec(&record).unwrap()).unwrap();
        data.approvals
            .apply_there(COMPUTER, Update::All(vec![display]));
    }
    s.model.asks = crate::source::model(data, s.model.now).asks;
}

fn open(rt: &mut Runtime<App>) {
    rt.update(|s, tx| {
        assert!(ask_dialog::open(s, By::Press(tx), ID));
    });
}

fn keys(s: &App) -> &ApprovalKeys {
    &s.data.approval_keys
}

fn binding(s: &App) -> bool {
    let keys = keys(s);
    let device = keys.current_device();
    let routes = s.live.as_ref().unwrap().routes(
        &s.data.sign_ins_transport_epoch,
        Shown::peek(&s.data.computers),
        Shown::peek(&s.data.computer_bindings),
        device.as_ref(),
    );
    routes
        .paired(COMPUTER)
        .is_some_and(|route| keys.registration.grant_binding(&route, &routes).is_some())
}

struct Window {
    rt: Runtime<App>,
    recorder: Arc<Recorder>,
    approval: String,
    wakes: Arc<AtomicUsize>,
}

impl Window {
    fn new() -> Self {
        let memory = MemoryStore::default();
        memory
            .open(KeyForm::P256, GuardKind::BiometryOrPassword)
            .make_approval_if_absent(&store::slot())
            .unwrap();
        let opener = store::Opener::Memory(memory, KeyForm::P256, GuardKind::BiometryOrPassword);
        let (found, _) = store::look(&store::Store::default(), &opener);
        let Slot::Found(key) = found.approval else {
            panic!("the approval key in memory")
        };
        let approval = hex::encode(key.fingerprint());
        let recorder = Recorder::new();
        recorder.reply(STATUS, status(&approval, PAIRING));
        recorder.events("callosum.presence_watch", Vec::new());
        recorder.events("consent.watch_pending", Vec::new());
        let link = recorder.link();
        let wakes = Arc::new(AtomicUsize::new(0));
        let received = wakes.clone();
        let mut rt = window_of((1200., 900.));
        rt.update(move |s, _| {
            *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
            s.test_clock = Some(Rc::new(Cell::new(NOW)));
            s.panes.computers.account.key_for_test = Some(known());
            s.data
                .links
                .stand_in(&[(COMPUTER, "box")], [(COMPUTER.into(), Some(link))]);
            let keys = &mut s.data.approval_keys;
            keys.system = System::Mac;
            keys.opener = opener;
            keys.test_look();
            s.test_poll_waker = Some(Arc::new(move || {
                received.fetch_add(1, Ordering::SeqCst);
            }));
            *s.live = Some(Live::for_avatar_benchmark(Arc::new(|| {})));
        });
        let mut window = Self {
            rt,
            recorder,
            approval,
            wakes,
        };
        window.until("only the ordinary status is known", |s| {
            keys(s).registration.permission(COMPUTER) == Some(Permission::Eligible)
                && keys(s).computers[COMPUTER].watch.is_some()
        });
        assert!(!binding(&window.rt.state));
        assert_eq!(window.reads(), 1);
        window
    }

    fn reads(&self) -> usize {
        self.recorder
            .asked()
            .iter()
            .filter(|call| call.method == STATUS && !call.watch)
            .count()
    }

    #[track_caller]
    fn until(&mut self, what: &str, ready: impl Fn(&App) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !ready(&self.rt.state) {
            assert!(Instant::now() < deadline, "never saw {what}");
            self.rt.frame(0.);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn close(&mut self) {
        self.rt.update(|s, _| s.close_dialog(s.windows.first_id()));
    }

    fn list(&mut self, authoritative: bool) {
        self.rt.update(|s, _| list(s, authoritative));
    }
}

#[test]
fn a_replaced_listing_under_a_cover_needs_a_new_visit_even_when_the_bytes_return() {
    let mut w = Window::new();
    w.list(true);
    open(&mut w.rt);
    w.rt.update(|s, _| {
        s.cover_with_reader(
            s.windows.first_id(),
            Dialog::SettingsProtection("cover".into()),
            None,
        )
    });
    w.rt.frame(0.);
    w.list(false);
    w.list(true);
    w.close();
    for _ in 0..3 {
        w.rt.frame(0.);
    }
    assert_eq!(
        w.reads(),
        1,
        "the opening that saw the old listing read the replacement"
    );
    assert!(!binding(&w.rt.state));
    assert!(!keys(&w.rt.state).card_read_out(COMPUTER));
    if w.rt.state.windows.first().dialog.is_some() {
        w.close();
    }
    open(&mut w.rt);
    w.until("new listing and fresh opening", binding);
    assert_eq!(w.reads(), 2);
    assert_read_only_transcript(&w.recorder, 0);
}

#[test]
fn device_unread_during_the_held_call_retires_it_even_with_an_identical_returning_device() {
    let mut w = Window::new();
    w.list(true);
    w.recorder.hold();
    open(&mut w.rt);
    let recorder = w.recorder.clone();
    w.until("the status reached the paired computer", |_| {
        recorder
            .asked()
            .iter()
            .filter(|c| !c.watch && c.method == STATUS)
            .count()
            == 2
    });
    w.until("the review status call", |s| {
        keys(s).card_read_out(COMPUTER)
    });
    let read = keys(&w.rt.state).computers[COMPUTER]
        .rules_read
        .clone()
        .unwrap();
    w.rt.update(|s, _| s.panes.computers.account.key_for_test = Some(AccountKey::Unread));
    w.rt.frame(0.);
    assert!(!keys(&w.rt.state).registration.is_out(&read));
    w.rt.update(|s, _| s.panes.computers.account.key_for_test = Some(known()));
    w.rt.frame(0.);
    w.rt.update(|s, _| {
        let approval = w.approval.clone();
        assert!(s.live.as_ref().unwrap().out.change(move |data| {
            data.approval_keys
                .paired_answered(read, status_result(Ok(status(&approval, PAIRING))));
        }));
    });
    w.rt.frame(0.);
    assert!(!binding(&w.rt.state));
    assert!(!keys(&w.rt.state).card_read_out(COMPUTER));
    w.recorder.answer();
    w.close();
    w.list(true);
    open(&mut w.rt);
    w.until("new visit after the device came back", binding);
    assert_eq!(w.reads(), 3);
}

#[test]
fn a_visible_review_wakes_the_window_but_only_an_observed_listing_can_read() {
    let mut w = Window::new();
    w.list(false);
    let before = w.wakes.load(Ordering::SeqCst);
    open(&mut w.rt);
    assert!(
        w.wakes.load(Ordering::SeqCst) > before,
        "opening the permission dialog must wake the poll"
    );
    assert_eq!(
        w.reads(),
        1,
        "opening the dialog itself never issues a read"
    );
    let recorder = w.recorder.clone();
    for reply in [false, true] {
        if reply {
            recorder.reply(LIST, br#"{"result":{"records":[]}}"#.to_vec());
            open(&mut w.rt);
        }
        let count = usize::from(reply) + 1;
        w.until("the list settled without corroborating the review", |s| {
            list_calls(&recorder) == count && keys(s).grant_lists.is_empty()
        });
        assert_eq!(w.reads(), 1);
        assert!(!keys(&w.rt.state).card_read_out(COMPUTER));
        assert!(!binding(&w.rt.state));
        w.close();
    }

    w.list(true);
    w.rt.frame(0.);
    assert_eq!(w.reads(), 1, "a listing with no opening is not demand");
    let before = w.wakes.load(Ordering::SeqCst);
    open(&mut w.rt);
    assert!(w.wakes.load(Ordering::SeqCst) > before);
    w.until("the observed review's bound status", binding);
    assert_eq!(w.reads(), 2);
    w.close();
    open(&mut w.rt);
    w.rt.frame(0.);
    assert!(!keys(&w.rt.state).card_read_out(COMPUTER));
    assert_eq!(w.reads(), 2, "the fresh binding needs no additional read");
    assert_read_only_transcript(&w.recorder, 2);
}

#[test]
fn an_opening_after_identity_loss_needs_a_new_listing_even_if_the_same_device_returns() {
    let mut w = Window::new();
    assert!(keys(&w.rt.state).current_device().is_some());
    w.list(true);
    w.rt.update(|s, _| s.panes.computers.account.key_for_test = Some(AccountKey::Unread));
    w.rt.frame(0.);
    assert!(keys(&w.rt.state).current_device().is_none());
    open(&mut w.rt);
    w.rt.frame(0.);
    assert!(!keys(&w.rt.state).card_read_out(COMPUTER));
    assert_eq!(w.reads(), 1);
    assert_eq!(list_calls(&w.recorder), 0);
    let recorder = w.recorder.clone();
    recorder.reply(
        LIST,
        serde_json::to_vec(&json!({"result": {"records": [card()]}})).unwrap(),
    );
    let reply = recorder.pause_reply(LIST);
    w.rt.update(|s, _| s.panes.computers.account.key_for_test = Some(known()));
    w.until("a new list on the same device identity", |s| {
        keys(s).current_device().is_some() && list_calls(&recorder) == 1
    });
    w.rt.frame(0.);
    assert!(!binding(&w.rt.state));
    assert!(!keys(&w.rt.state).card_read_out(COMPUTER));
    assert_eq!(w.reads(), 1, "the pre-loss listing started a status read");
    // The dialog opened after the loss, so it can still wait for the
    // complete list that proves the grant on this visit.
    reply.send(()).unwrap();
    w.until("the deferred review's status", binding);
    assert_eq!(w.reads(), 2);
    assert_read_only_transcript(&w.recorder, 1);
}

#[test]
fn a_covered_unserved_review_does_not_follow_a_lost_link_even_after_relisting() {
    let mut w = Window::new();
    w.list(true);
    open(&mut w.rt);
    w.rt.update(|s, _| {
        s.cover_with_reader(
            s.windows.first_id(),
            Dialog::SettingsProtection("cover".into()),
            None,
        )
    });
    w.rt.frame(0.);
    assert_eq!(w.reads(), 1);
    // The account saw the link go and return even though the same allocation
    // is in the binding at the end of the drain.
    w.rt.update(|s, _| s.data.approval_keys.links_lost(&[COMPUTER.into()].into()));
    w.until("the replacement's ordinary status", |s| {
        let held = &keys(s).computers[COMPUTER];
        held.reading.is_none() && held.read_for.is_some()
    });
    assert_eq!(w.reads(), 2);
    w.list(true);
    w.close();
    w.rt.frame(0.);
    assert!(!keys(&w.rt.state).card_read_out(COMPUTER));
    assert!(!binding(&w.rt.state));
    assert_eq!(w.reads(), 2, "the old visit ended even under a cover");
    w.close();
    open(&mut w.rt);
    w.until("the fresh visit's status", binding);
    assert_eq!(w.reads(), 3);
}

#[test]
fn a_refused_cleanup_defers_the_same_review_until_the_store_turn_ends() {
    let mut w = Window::new();
    w.list(true);
    let changes = keys(&w.rt.state).changes.clone();
    let turn = changes.take();
    w.rt.update(|s, _| {
        let keys = &mut s.data.approval_keys;
        let Some(StatusReply::Registered(before)) = keys.computers[COMPUTER].last_status.clone()
        else {
            panic!("the ordinary read settled")
        };
        let link = keys.computers[COMPUTER].read_for.unwrap();
        let cleanup = keys.registration_changed(|rules| {
            // Put a real cleanup in the queue, then a later status says a
            // registration still exists. The worker must decline the cleanup.
            rules.observe_local_target(Some(LocalTarget {
                computer: "here".into(),
                epoch: 1,
            }));
            let Some(LocalAction::Status(read, _)) = rules.read_local_status() else {
                panic!("local status")
            };
            rules.local_status_finished(&read, Ok(LocalStatus::Absent { computer: None }));
            let absent = StatusReply::None(before.pairing.clone());
            rules.observe_status(COMPUTER, &absent);
            rules.observe_fresh_status(
                COMPUTER,
                link,
                &Ok(StatusObservation {
                    reply: absent,
                    eligibility: Eligibility::Unverified,
                }),
            );
            let cleanup = rules
                .queue_cleanup([COMPUTER])
                .expect("cleanup queued while no keys are in use");
            rules.observe_status(COMPUTER, &StatusReply::Registered(before));
            cleanup
        });
        keys.planned.push(Planned::DeleteKeys(cleanup));
    });
    open(&mut w.rt);
    w.rt.frame(0.);
    assert!(
        keys(&w.rt.state).cleanup_out.strong_count() != 0,
        "the cleanup is waiting for its turn"
    );
    assert!(
        !keys(&w.rt.state).card_read_out(COMPUTER),
        "a review cannot read with a cleanup out"
    );
    drop(turn);
    w.until("the review after cleanup declines to delete", binding);
    assert_eq!(keys(&w.rt.state).cleanup_out.strong_count(), 0);
    assert_eq!(w.reads(), 2);
}

#[test]
fn a_conflicting_card_answer_changes_neither_the_fleet_nor_saved_status() {
    let mut w = Window::new();
    w.list(true);
    let held = &keys(&w.rt.state).computers[COMPUTER];
    let original = (held.last_status.clone(), held.replay, held.read_for);
    w.recorder.replace_reply_when(
        STATUS,
        json!({}),
        &status(&w.approval, "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0:2"),
    );
    w.recorder.hold();
    open(&mut w.rt);
    w.until("the card ticket", |s| keys(s).card_read_out(COMPUTER));
    let read = keys(&w.rt.state).computers[COMPUTER]
        .rules_read
        .clone()
        .unwrap();
    assert_eq!(
        keys(&w.rt.state).registration.permission(COMPUTER),
        Some(Permission::Eligible)
    );
    w.recorder.answer();
    w.until("the conflicting answer is set aside", |s| {
        !keys(s).registration.is_out(&read)
    });
    let keys = keys(&w.rt.state);
    let held = &keys.computers[COMPUTER];
    assert!(held.rules_read.is_none());
    assert_eq!(
        keys.registration.permission(COMPUTER),
        Some(Permission::Eligible)
    );
    assert_eq!(
        (held.last_status.clone(), held.replay, held.read_for),
        original
    );
    assert!(!binding(&w.rt.state));
    w.rt.frame(0.);
    assert_eq!(w.reads(), 2);
}

#[test]
fn a_card_failure_releases_the_row_request_but_never_retries_the_visit() {
    let mut w = Window::new();
    w.list(true);
    w.recorder.replace_with_refusal(STATUS, json!({}), REFUSAL);
    w.recorder.hold();
    open(&mut w.rt);
    w.until("the card ticket", |s| keys(s).card_read_out(COMPUTER));
    w.rt.update(|s, _| {
        s.data
            .approval_keys
            .computers
            .get_mut(COMPUTER)
            .unwrap()
            .wanted = true
    });
    w.rt.frame(0.);
    let held = &keys(&w.rt.state).computers[COMPUTER];
    assert!(held.wanted, "the card has not yet satisfied the row");
    assert!(
        held.reading.is_none(),
        "the row cannot overlap the card flight"
    );
    w.recorder.answer();
    w.until("the failed card read yields to the requested row", |s| {
        matches!(
            keys(s).registration.connected_devices(COMPUTER),
            Some(ConnectedDevices::Failed(DeviceFailure::ReadStatus(_)))
        ) && !keys(s).card_read_out(COMPUTER)
    });
    w.until("the ordinary row status read settled", |s| {
        keys(s).computers[COMPUTER].status_retry.is_some()
    });
    assert!(keys(&w.rt.state).computers[COMPUTER].replay.is_none());
    assert!(!binding(&w.rt.state));
    w.rt.frame(0.);
    assert_eq!(w.reads(), 3, "initial, card and one ordinary row read");
}

#[test]
fn a_refused_card_read_preserves_the_background_retry_deadline() {
    let mut w = Window::new();
    w.recorder.replace_with_refusal(STATUS, json!({}), REFUSAL);
    w.rt.update(|s, _| {
        s.data
            .approval_keys
            .computers
            .get_mut(COMPUTER)
            .unwrap()
            .wanted = true;
    });
    w.until("an ordinary read's retry deadline", |s| {
        keys(s).computers[COMPUTER].status_retry.is_some()
    });
    let baseline = &keys(&w.rt.state).computers[COMPUTER];
    let retry = baseline.status_retry.unwrap();
    let read_for = baseline.read_for;
    assert!(
        keys(&w.rt.state)
            .registration
            .presence_binding(COMPUTER)
            .is_some()
    );

    w.list(true);
    open(&mut w.rt);
    w.until("a typed card refusal", |s| {
        matches!(
            keys(s).registration.connected_devices(COMPUTER),
            Some(ConnectedDevices::Failed(DeviceFailure::ReadStatus(_)))
        )
    });
    let after = &keys(&w.rt.state).computers[COMPUTER];
    assert_eq!(after.status_retry, Some(retry));
    assert_eq!(after.read_for, read_for);
    assert!(after.replay.is_none());
    assert!(
        keys(&w.rt.state)
            .registration
            .presence_binding(COMPUTER)
            .is_none()
    );
    assert_eq!(w.reads(), 3);

    w.recorder
        .replace_reply_when(STATUS, json!({}), &status(&w.approval, PAIRING));
    w.rt.update(|s, _| s.test_clock.as_ref().unwrap().set(retry.0 - 1));
    w.rt.frame(0.);
    assert!(keys(&w.rt.state).computers[COMPUTER].reading.is_none());
    w.rt.update(|s, _| s.test_clock.as_ref().unwrap().set(retry.0));
    w.until("the ordinary retry at its original deadline", |s| {
        keys(s).computers[COMPUTER].status_retry.is_none()
    });
    assert!(
        !binding(&w.rt.state),
        "the ordinary retry is not bound evidence"
    );
    assert_eq!(w.reads(), 4);
}

#[test]
fn a_loss_already_queued_when_the_card_reply_arrives_precedes_settlement() {
    let mut w = Window::new();
    w.rt.update(|s, _| {
        let mut account = Driver::for_test(joined());
        account.key_for_test = Some(known());
        account.queue_states_for_test(vec![(joined(), listed())]);
        s.panes.computers.account = account;
    });
    w.rt.frame(0.);
    w.list(true);
    w.recorder.hold();
    open(&mut w.rt);
    w.until("the card read is out", |s| keys(s).card_read_out(COMPUTER));
    let held = &keys(&w.rt.state).computers[COMPUTER];
    let before = held.last_status.clone();
    let ticket = held.rules_read.clone().unwrap();
    let old = ticket.clone();
    w.rt.update(|s, _| {
        s.panes
            .computers
            .account
            .queue_states_for_test(vec![(joined(), Vec::new()), (joined(), listed())]);
        // Replay the matching negative reply through the same arrivals queue
        // as a real call, with the account's loss queued for the same frame.
        assert!(s.live.as_ref().unwrap().out.change(move |data| {
            data.approval_keys
                .paired_answered(old, status_result(Ok(status(&"02".repeat(32), PAIRING))));
        }));
    });
    w.rt.frame(0.);
    let after = keys(&w.rt.state);
    assert!(!after.registration.is_out(&ticket));
    assert_eq!(
        after.computers[COMPUTER].last_status, before,
        "the old-owner reply must not enter saved status before the loss is applied"
    );
    assert!(
        after.background_read_out(COMPUTER),
        "only the new ordinary read is out"
    );
    assert!(!after.card_read_out(COMPUTER));
    w.recorder.answer();
    w.until("the replacement status", |s| {
        !keys(s).background_read_out(COMPUTER)
    });
    assert_eq!(w.reads(), 3);
    assert!(!binding(&w.rt.state));
}

#[test]
fn an_arrival_reporting_loss_of_daemon_check_closes_an_active_deletion_hold() {
    use alfonso_core::panes::computers::deletion::Step as DeletionStep;

    let mut w = Window::new();
    w.rt.update(|s, _| {
        *s.data.app_confirm_advertised = Some(true);
        s.panes.computers.account.deletion.step = DeletionStep::Hold { retry: None };
        assert!(s.live.as_ref().unwrap().out.change(|data| {
            *data.app_confirm_advertised = Some(false);
        }));
    });
    w.rt.frame(0.);
    assert_eq!(*w.rt.state.data.app_confirm_advertised, Some(false));
    assert_eq!(
        w.rt.state.panes.computers.account.deletion.step,
        DeletionStep::Offered { cancelled: false }
    );
}
