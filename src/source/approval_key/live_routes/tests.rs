//! The rules' status reads of a paired computer, bound to its link: what
//! makes an answer vouch for a registration there, and what sets a read and
//! what it vouched for aside. The paired computers are recorders standing in
//! for links; the app runs its own poll over them.

use std::{
    cell::Cell,
    collections::BTreeSet,
    rc::Rc,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use alfonso_approval_key::{GuardKind, KeyForm, memory::MemoryStore};
use alfonso_core::{
    approval_registration::{ConnectedDevices, GrantBinding, LiveRoutes, Permission, Slot, Ticket},
    gate::{Gate, Press},
    panes::approval_key::System,
    wire::{bindings::ComputerBindings, paired_approval::PairingFacts},
};
use alfonso_fed::{PairedComputer, RuntimeState};
use rune::Runtime;
use serde_json::json;

use super::super::{
    ApprovalKeys, Planned, TEST_DEVICE_FINGERPRINT, TEST_DEVICE_KEY, owner, presses, store,
};
use crate::{
    screen_tests::window_of,
    shown::Shown,
    source::{
        Live,
        desktop_account::{AccountKey, Driver},
        links::account::{Account, Joined, SameLink},
        reach::fake::Recorder,
    },
    state::App,
};

/// Two paired computers, by fingerprint.
const WORKSHOP: &str = "a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0";
const STUDIO: &str = "b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0";
const STATUS: &str = "callosum.consent_key_status";
const LIMIT: Duration = Duration::from_secs(10);

/// The pairing each computer reports for this desktop.
fn pairing(computer: &str) -> PairingFacts {
    let (key, id) = match computer {
        WORKSHOP => ("01", "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0:1"),
        _ => ("02", "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0:2"),
    };
    PairingFacts {
        computer: key.repeat(32),
        device_fingerprint: TEST_DEVICE_FINGERPRINT.into(),
        pairing_id: id.into(),
    }
}

/// Connected Devices there holds `approval` for this desktop and counts it
/// for permission approvals.
fn registered(facts: &PairingFacts, approval: &str) -> Vec<u8> {
    json!({
        "state": "registered", "computer": facts.computer,
        "device_fingerprint": facts.device_fingerprint, "pairing_id": facts.pairing_id,
        "fingerprint": approval, "fleet_records": true, "fleet_since_ms": 100
    })
    .to_string()
    .into_bytes()
}

/// A paired computer whose Connected Devices answers each status read with
/// this desktop's key registered there.
fn computer(name: &str, approval: &str) -> Arc<Recorder> {
    let recorder = Recorder::new();
    recorder.reply(STATUS, registered(&pairing(name), approval));
    recorder
}

/// A store in memory holding an approval key, and its fingerprint in hex.
fn store_with_key() -> (MemoryStore, String) {
    let memory = MemoryStore::default();
    memory
        .open(KeyForm::P256, GuardKind::BiometryOrPassword)
        .make_approval_if_absent(&store::slot())
        .unwrap();
    let (found, _) = store::look(&store::Store::default(), &opener(&memory));
    let Slot::Found(key) = found.approval else {
        panic!("the key in memory");
    };
    (memory, hex::encode(key.fingerprint()))
}

fn opener(memory: &MemoryStore) -> store::Opener {
    store::Opener::Memory(memory.clone(), KeyForm::P256, GuardKind::BiometryOrPassword)
}

fn joined() -> RuntimeState {
    RuntimeState::Joined {
        device_list_revision: 0,
        pairing: None,
    }
}

fn listed(fingerprint: &str) -> PairedComputer {
    PairedComputer {
        fingerprint: fingerprint.into(),
        box_id: Some(format!("box-{fingerprint}")),
    }
}

/// What the account says of this desktop's key.
fn give_key(s: &mut App, key: AccountKey) {
    s.panes.computers.account.key_for_test = Some(key);
}

fn known() -> AccountKey {
    AccountKey::Known(hex::encode(TEST_DEVICE_KEY))
}

/// What the rules vouch for, comparable in assertions: two are equal only
/// when the rules made the same binding.
#[derive(Clone, PartialEq)]
struct Proof(GrantBinding);

impl std::fmt::Debug for Proof {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "binding at revision {:?}", self.0.revision_numbers())
    }
}

/// The grant binding the rules give `computer`'s current route now.
fn binding(s: &App, computer: &str) -> Option<Proof> {
    let live = s.live.as_ref()?;
    let data = &s.data;
    let device = data.approval_keys.current_device();
    let routes = live.routes(
        &data.sign_ins_transport_epoch,
        Shown::peek(&data.computers),
        Shown::peek(&data.computer_bindings),
        device.as_ref(),
    );
    let route = routes.paired(computer)?;
    data.approval_keys
        .registration
        .grant_binding(&route, &routes)
        .map(Proof)
}

fn keys(s: &App) -> &ApprovalKeys {
    &s.data.approval_keys
}

fn permission(s: &App, computer: &str) -> Option<Permission> {
    keys(s).registration.permission(computer)
}

/// The rules' read bound to `computer`'s link, once the read has gone over
/// that link.
fn sent(s: &App, computer: &str) -> Option<Ticket> {
    let held = keys(s).computers.get(computer)?;
    let read = held.bound.as_ref()?;
    (held.rules_read.as_ref() == Some(&read.ticket)).then(|| read.ticket.clone())
}

fn number(s: &App, computer: &str) -> u64 {
    Shown::peek(&s.data.computer_bindings)
        .get(computer)
        .expect("a binding")
        .number
}

/// How many status reads went to `on`.
fn reads(on: &Recorder) -> usize {
    on.asked()
        .iter()
        .filter(|asked| asked.method == STATUS && !asked.watch)
        .count()
}

/// A window whose desktop is paired with two computers, each read once over
/// its link: this desktop's key is registered at both, and nothing it read
/// vouches for either registration yet.
struct Fleet {
    rt: Runtime<App>,
    workshop: Arc<Recorder>,
    studio: Arc<Recorder>,
    approval: String,
}

fn fleet() -> Fleet {
    let (memory, approval) = store_with_key();
    let workshop = computer(WORKSHOP, &approval);
    let studio = computer(STUDIO, &approval);
    let mut rt = window_of((1200., 900.));
    let links = [
        (WORKSHOP.to_owned(), Some(workshop.link())),
        (STUDIO.to_owned(), Some(studio.link())),
    ];
    let opener = opener(&memory);
    rt.update(move |s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.test_clock = Some(Rc::new(Cell::new(1_800_000_000_000)));
        give_key(s, known());
        s.data
            .links
            .stand_in(&[(WORKSHOP, "box-a"), (STUDIO, "box-b")], links);
        let keys = &mut s.data.approval_keys;
        keys.system = System::Mac;
        keys.opener = opener;
        keys.test_look();
        *s.live = Some(Live::for_avatar_benchmark(Arc::new(|| {})));
    });
    let mut fleet = Fleet {
        rt,
        workshop,
        studio,
        approval,
    };
    fleet.until("both computers read", |s| {
        [WORKSHOP, STUDIO]
            .iter()
            .all(|computer| permission(s, computer) == Some(Permission::Eligible))
    });
    fleet.idle();
    fleet
}

impl Fleet {
    #[track_caller]
    fn until(&mut self, what: &str, ready: impl Fn(&App) -> bool) {
        let deadline = Instant::now() + LIMIT;
        loop {
            self.rt.frame(0.);
            if ready(&self.rt.state) {
                return;
            }
            assert!(Instant::now() < deadline, "never saw {what}");
            thread::sleep(Duration::from_millis(5));
        }
    }

    /// Draws frames for a while, so a call that would go out has gone.
    fn idle(&mut self) {
        for _ in 0..30 {
            self.rt.frame(0.);
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn with<T>(&self, look: impl FnOnce(&App) -> T) -> T {
        look(&self.rt.state)
    }

    /// The rules read `computer` again, as after a lost answer; gives the
    /// read's ticket once it has gone over the link.
    #[track_caller]
    fn read_bound(&mut self, computer: &str) -> Ticket {
        let queued = computer.to_owned();
        self.rt.update(move |s, _| {
            s.data
                .approval_keys
                .planned
                .push(Planned::ReadStatus(queued))
        });
        self.until("the rules' read went", |s| sent(s, computer).is_some());
        self.with(|s| sent(s, computer)).unwrap()
    }

    /// One bound read of `computer` answers, and gives what it vouches for.
    #[track_caller]
    fn prove(&mut self, computer: &str) -> Proof {
        let ticket = self.read_bound(computer);
        self.until("the read vouched for the registration", |s| {
            !keys(s).registration.is_out(&ticket) && binding(s, computer).is_some()
        });
        self.with(|s| binding(s, computer)).unwrap()
    }
}

/// A bound read that answers vouches for exactly that computer's link, and
/// an ordinary background read vouches for nothing: the fleet starts with no
/// binding until the rules' own read answers.
#[test]
fn only_the_rules_bound_read_vouches_for_a_registration() {
    let mut w = fleet();
    assert_eq!(w.with(|s| binding(s, WORKSHOP)), None);
    let workshop = w.prove(WORKSHOP);
    assert_eq!(w.with(|s| binding(s, STUDIO)), None);
    let studio = w.prove(STUDIO);
    assert_ne!(workshop, studio);
    assert_eq!(w.with(|s| binding(s, WORKSHOP)), Some(workshop));
}

/// The account reports a state without the Workshop and then one with it
/// again, both before the next poll: its link and binding number end as
/// they were, yet the loss was seen. The Workshop's registration is read
/// again and what was read before no longer vouches for it; the Studio
/// keeps exactly what it had and is not read again.
#[test]
fn a_computer_lost_and_back_within_one_drain_is_read_again_and_no_other() {
    let mut w = fleet();
    let workshop = w.prove(WORKSHOP);
    let studio = w.prove(STUDIO);
    w.rt.update(|s, _| {
        let mut account = Driver::for_test(joined());
        account.key_for_test = Some(known());
        account.queue_states_for_test(vec![(joined(), vec![listed(WORKSHOP), listed(STUDIO)])]);
        s.panes.computers.account = account;
    });
    w.idle();
    assert_eq!(
        w.with(|s| binding(s, WORKSHOP)),
        Some(workshop.clone()),
        "a first state lists both and loses none"
    );
    let at = w.with(|s| number(s, WORKSHOP));
    let (workshop_reads, studio_reads) = (reads(&w.workshop), reads(&w.studio));
    w.rt.update(|s, _| {
        s.panes.computers.account.queue_states_for_test(vec![
            (joined(), vec![listed(STUDIO)]),
            (joined(), vec![listed(WORKSHOP), listed(STUDIO)]),
        ])
    });
    w.rt.frame(0.);
    assert_eq!(
        w.with(|s| binding(s, WORKSHOP)),
        None,
        "no approval evidence should survive a loss observed by the window in this frame"
    );
    assert_eq!(w.with(|s| number(s, WORKSHOP)), at, "the same binding");
    assert_eq!(w.with(|s| binding(s, STUDIO)), Some(studio.clone()));
    let recorder = w.workshop.clone();
    w.until("the Workshop read again", |s| {
        reads(&recorder) == workshop_reads + 1
            && permission(s, WORKSHOP) == Some(Permission::Eligible)
    });
    w.idle();
    assert_eq!(reads(&w.workshop), workshop_reads + 1, "read once");
    assert_eq!(reads(&w.studio), studio_reads, "the Studio wasn't read");
    assert_eq!(
        w.with(|s| binding(s, WORKSHOP)),
        None,
        "a background read vouches for nothing"
    );
    assert_eq!(w.with(|s| binding(s, STUDIO)), Some(studio));
    let again = w.prove(WORKSHOP);
    assert_ne!(again, workshop, "a new read vouches anew");
}

/// The Workshop's link is replaced by another under the same binding number
/// while the rules' read over the old one is out: that read is retired, the
/// row doesn't stay Reading because of it, what Connected Devices holds is
/// as it was, Check again reads, and the old read's late answer settles
/// nothing. The Studio is neither read again nor loses what it vouched for.
#[test]
fn another_link_at_the_same_number_retires_the_read_over_the_old_one() {
    let mut w = fleet();
    let studio = w.prove(STUDIO);
    let at = w.with(|s| number(s, WORKSHOP));
    let devices = w.with(|s| keys(s).registration.connected_devices(WORKSHOP));
    let saved = w.with(|s| keys(s).test_last_status(WORKSHOP));
    w.workshop.hold();
    let old = w.read_bound(WORKSHOP);
    let studio_reads = reads(&w.studio);
    let replacement = computer(WORKSHOP, &w.approval);
    let links = [
        (WORKSHOP.to_owned(), Some(replacement.link())),
        (STUDIO.to_owned(), Some(w.studio.link())),
    ];
    w.rt.update(move |s, _| {
        s.data
            .links
            .stand_in(&[(WORKSHOP, "box-a"), (STUDIO, "box-b")], links);
        // A new owner of the bindings numbers from the start again.
        Shown::apply(&mut s.data.computer_bindings, |held| {
            *held = ComputerBindings::default();
            true
        });
    });
    w.rt.frame(0.);
    assert_eq!(w.with(|s| number(s, WORKSHOP)), at, "the same number");
    assert!(!w.with(|s| keys(s).registration.is_out(&old)));
    assert!(w.with(|s| keys(s).computers[WORKSHOP].bound.is_none()));
    let new = replacement.clone();
    w.until("the new link read and answered", |s| {
        reads(&new) == 1 && permission(s, WORKSHOP) == Some(Permission::Eligible)
    });
    assert_eq!(
        w.with(|s| keys(s).registration.connected_devices(WORKSHOP)),
        devices
    );
    check_again(&mut w, WORKSHOP);
    let new = replacement.clone();
    w.until("Check again's read over the new link", |s| {
        reads(&new) == 2 && permission(s, WORKSHOP) == Some(Permission::Eligible)
    });
    w.workshop.answer();
    let late = w.workshop.clone();
    w.until("the old link's answer", |_| late.answered(STATUS) >= 2);
    w.idle();
    assert_eq!(
        w.with(|s| permission(s, WORKSHOP)),
        Some(Permission::Eligible)
    );
    assert_eq!(
        w.with(|s| keys(s).registration.connected_devices(WORKSHOP)),
        devices
    );
    assert_eq!(w.with(|s| keys(s).test_last_status(WORKSHOP)), saved);
    assert_eq!(w.with(|s| binding(s, WORKSHOP)), None);
    assert_eq!(reads(&w.studio), studio_reads, "the Studio wasn't read");
    assert_eq!(w.with(|s| binding(s, STUDIO)), Some(studio));
}

/// A different answering device is a readable, but unverified, registration.
#[test]
fn a_bound_reply_naming_another_device_cannot_vouch_for_this_one() {
    let mut w = fleet();
    w.prove(WORKSHOP);
    let mut other = pairing(WORKSHOP);
    other.device_fingerprint = "cd".repeat(TEST_DEVICE_FINGERPRINT.len() / 2);
    assert_ne!(other.device_fingerprint, TEST_DEVICE_FINGERPRINT);
    w.workshop
        .replace_reply_when(STATUS, json!({}), &registered(&other, &w.approval));
    let ticket = w.read_bound(WORKSHOP);
    w.until("mismatched reply retired", |s| {
        !keys(s).registration.is_out(&ticket)
    });
    assert_eq!(w.with(|s| binding(s, WORKSHOP)), None);
    assert_eq!(
        w.with(|s| permission(s, WORKSHOP)),
        Some(Permission::Unverified)
    );
}

/// An answer that names another pairing than the one the rules hold sets
/// its read aside without applying it: the row, what Connected Devices
/// holds and the saved answer stay as they were, and Check again reads.
#[test]
fn an_answer_about_another_pairing_is_set_aside_unapplied() {
    let mut w = fleet();
    let devices = w.with(|s| keys(s).registration.connected_devices(WORKSHOP));
    let saved = w.with(|s| keys(s).test_last_status(WORKSHOP));
    let mut other = pairing(WORKSHOP);
    other.pairing_id = "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0:9".into();
    w.workshop
        .replace_reply_when(STATUS, json!({}), &registered(&other, &w.approval));
    let ticket = w.read_bound(WORKSHOP);
    w.until("the read set aside", |s| {
        !keys(s).registration.is_out(&ticket) && keys(s).paired_answers.is_empty()
    });
    assert_eq!(
        w.with(|s| permission(s, WORKSHOP)),
        Some(Permission::Eligible)
    );
    assert_eq!(
        w.with(|s| keys(s).registration.connected_devices(WORKSHOP)),
        devices
    );
    assert_eq!(w.with(|s| keys(s).test_last_status(WORKSHOP)), saved);
    assert_eq!(w.with(|s| binding(s, WORKSHOP)), None);
    let before = reads(&w.workshop);
    check_again(&mut w, WORKSHOP);
    let recorder = w.workshop.clone();
    w.until("Check again’s read", |_| reads(&recorder) == before + 1);
}

/// Check again on `computer`'s row, which must not be held up.
fn check_again(w: &mut Fleet, computer: &'static str) {
    w.rt.update(move |s, _| {
        let keys = &mut s.data.approval_keys;
        let check = keys.registration_changed(|rules| rules.check_again(computer));
        assert!(check.is_some(), "Check again isn't held up");
        keys.plan(check);
    });
}

/// This desktop's account key goes while the rules' read of the Workshop is
/// out, then the same key comes back: the read is retired at once, its late
/// answer vouches for nothing, and a new read vouches anew.
#[test]
fn the_account_key_going_during_a_read_retires_it_for_good() {
    let mut w = fleet();
    let before = w.prove(WORKSHOP);
    w.workshop.hold();
    let old = w.read_bound(WORKSHOP);
    let answered = w.workshop.answered(STATUS);
    w.rt.update(|s, _| give_key(s, AccountKey::Gone));
    w.rt.frame(0.);
    assert!(!w.with(|s| keys(s).registration.is_out(&old)), "retired");
    assert!(w.with(|s| keys(s).computers[WORKSHOP].bound.is_none()));
    assert_eq!(w.with(|s| binding(s, WORKSHOP)), None);
    w.rt.update(|s, _| give_key(s, known()));
    w.rt.frame(0.);
    assert_eq!(
        w.with(|s| binding(s, WORKSHOP)),
        None,
        "the same key back vouches for nothing read before"
    );
    w.workshop.answer();
    let late = w.workshop.clone();
    w.until("the late answer", |s| {
        late.answered(STATUS) > answered && keys(s).paired_answers.is_empty()
    });
    w.idle();
    assert!(!w.with(|s| keys(s).registration.is_out(&old)));
    assert_eq!(w.with(|s| binding(s, WORKSHOP)), None);
    let fresh = w.prove(WORKSHOP);
    assert_ne!(fresh, before);
}

/// What a read vouched for stays set aside when this desktop's account key
/// goes and the same key comes back before anything is read again.
#[test]
fn the_same_account_key_back_never_restores_what_was_vouched_for() {
    let mut w = fleet();
    let before = w.prove(WORKSHOP);
    w.workshop.hold();
    w.studio.hold();
    w.rt.update(|s, _| give_key(s, AccountKey::Gone));
    w.rt.frame(0.);
    w.rt.update(|s, _| give_key(s, known()));
    w.rt.frame(0.);
    assert_eq!(w.with(|s| binding(s, WORKSHOP)), None);
    w.workshop.answer();
    w.studio.answer();
    w.until("both read again", |s| {
        [WORKSHOP, STUDIO]
            .iter()
            .all(|computer| permission(s, computer) == Some(Permission::Eligible))
    });
    w.idle();
    assert_eq!(w.with(|s| binding(s, WORKSHOP)), None);
    let fresh = w.prove(WORKSHOP);
    assert_ne!(fresh, before);
}

/// Set-up's confirmation is out when this desktop's account key goes: it
/// ends as unconfirmed, as when the link goes, and that computer is read
/// again, which it isn't while the key stays.
#[test]
fn the_account_key_going_ends_a_set_up_under_way_as_unconfirmed() {
    let mut rt = window_of((900., 700.));
    rt.update(|s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        let link = Recorder::new();
        let ready = vec![(STUDIO.to_owned(), 1, link.conn(STUDIO))];
        let keys = &mut s.data.approval_keys;
        keys.test_bind(STUDIO, &pairing(STUDIO), false);
        keys.follow_links(&ready, &BTreeSet::new(), false);
        let seat = owner::Seat {
            window: s.windows.first_id(),
            surface: owner::Surface::Row(1),
            control: "row".into(),
        };
        presses::set_up(s, seat, STUDIO, Press::Direct);
        let keys = &mut s.data.approval_keys;
        let confirm = keys.planned.iter().find_map(|work| match work {
            Planned::Run(action) => Some(action.ticket().clone()),
            _ => None,
        });
        let confirm = confirm.expect("set-up confirms first");
        assert!(keys.registration.is_out(&confirm));
        keys.follow_links(&ready, &BTreeSet::new(), false);
        assert_eq!(
            keys.computers[STUDIO].read_for,
            Some(1),
            "nothing to read again while the key stays"
        );
        keys.follow_links(&ready, &BTreeSet::new(), true);
        keys.registration_changed(|rules| rules.observe_links([(STUDIO, 1)]));
        assert!(!keys.registration.is_out(&confirm), "the set-up ended");
        assert_eq!(
            keys.registration.connected_devices(STUDIO),
            Some(ConnectedDevices::ConfirmOutcomeUnknown)
        );
        assert_eq!(
            keys.registration.permission(STUDIO),
            Some(Permission::SetupUnconfirmed)
        );
        // The poll drops the queued confirmation, which no longer goes.
        keys.planned.clear();
        assert_eq!(
            keys.reads_due(&[(STUDIO.into(), 1)], 0).len(),
            1,
            "read again"
        );
    });
}

/// An account link, told apart by its number.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Fake(u32);

impl SameLink for Fake {
    fn same(&self, other: &Self) -> bool {
        self == other
    }
}

/// The account's own changes say which computer's link went: one left out
/// of its list, all of them when it isn't joined, and one whose link is
/// replaced. Each is named once until taken, and the same link given again
/// loses nothing.
#[test]
fn the_account_names_each_computer_whose_link_went_once() {
    let made = |_: &Fake| Recorder::new().link();
    let mut account = Account::<Fake>::default();
    account.set_state(Joined::Yes, vec![listed(WORKSHOP), listed(STUDIO)]);
    account.take_link(WORKSHOP.into(), Fake(1), made);
    account.take_link(STUDIO.into(), Fake(1), made);
    account.take_link(WORKSHOP.into(), Fake(1), made);
    assert!(account.take_lost().is_empty());
    account.take_link(WORKSHOP.into(), Fake(2), made);
    assert_eq!(account.take_lost(), BTreeSet::from([WORKSHOP.to_owned()]));
    account.set_state(Joined::Yes, vec![listed(STUDIO)]);
    account.set_state(Joined::Yes, vec![listed(WORKSHOP), listed(STUDIO)]);
    assert_eq!(account.take_lost(), BTreeSet::from([WORKSHOP.to_owned()]));
    assert!(account.take_lost().is_empty(), "taken once");
    account.set_state(Joined::NotYet, vec![listed(WORKSHOP), listed(STUDIO)]);
    assert_eq!(account.take_lost(), BTreeSet::from([STUDIO.to_owned()]));
}

/// After the account gave this desktop's key, a look at it fails, as while
/// the account is busy leaving (which may still fail) or couldn't read what
/// it saved, and then the account gives a key that isn't one: neither says
/// the key went. No read is bound to the kept key meanwhile, but nothing is
/// forgotten: a Turn off out at the Studio still waits for its answer,
/// nothing is read again, and once the account gives the same key the
/// Workshop's registration is vouched for exactly as before.
#[test]
fn a_failed_look_at_the_account_key_forgets_nothing() {
    let mut w = fleet();
    let workshop = w.prove(WORKSHOP);
    w.studio.hold();
    let mut removal = None;
    w.rt.update(|s, _| {
        let which = s.windows.first_id();
        presses::turn_off(s, which, STUDIO, "row", Press::Direct);
        removal = s
            .data
            .approval_keys
            .planned
            .iter()
            .find_map(|work| match work {
                Planned::Run(action) => Some(action.ticket().clone()),
                _ => None,
            });
    });
    let removal = removal.expect("Turn off removes");
    let studio = w.studio.clone();
    w.until("the removal went", |_| {
        studio.asked().iter().any(|asked| asked.write)
    });
    let (workshop_reads, studio_reads) = (reads(&w.workshop), reads(&w.studio));
    for failed in [AccountKey::Unread, AccountKey::Known("not a key".into())] {
        w.rt.update(move |s, _| give_key(s, failed));
        w.idle();
        assert!(
            w.with(|s| keys(s).registration.is_out(&removal)),
            "abandoned"
        );
        assert_eq!(w.with(|s| binding(s, WORKSHOP)), None, "a read bound");
        assert_eq!(
            w.with(|s| permission(s, WORKSHOP)),
            Some(Permission::Eligible)
        );
    }
    w.rt.update(|s, _| give_key(s, known()));
    w.idle();
    assert_eq!(w.with(|s| binding(s, WORKSHOP)), Some(workshop));
    assert!(w.with(|s| keys(s).registration.is_out(&removal)));
    assert_eq!(reads(&w.workshop), workshop_reads, "read again");
    assert_eq!(reads(&w.studio), studio_reads, "read again");
    let writes = w.studio.asked().iter().filter(|asked| asked.write).count();
    assert_eq!(writes, 1, "the removal went once");
    // The account saying this desktop isn't joined does forget it.
    w.rt.update(|s, _| give_key(s, AccountKey::Gone));
    w.rt.frame(0.);
    assert!(!w.with(|s| keys(s).registration.is_out(&removal)));
    w.rt.update(|s, _| give_key(s, known()));
    w.rt.frame(0.);
    assert_eq!(w.with(|s| binding(s, WORKSHOP)), None);
}

/// The account library's own answer: only its word that this desktop isn't
/// joined says the key is gone.
#[test]
fn only_the_account_saying_it_isnt_joined_counts_as_the_key_gone() {
    use alfonso_fed::RuntimeError;
    assert_eq!(Driver::default().account_key(), AccountKey::Unread);
    assert_eq!(
        AccountKey::of(Ok("ab".into())),
        AccountKey::Known("ab".into())
    );
    for gone in [RuntimeError::NotJoined, RuntimeError::CleanupRequired] {
        assert_eq!(AccountKey::of(Err(gone)), AccountKey::Gone, "{gone:?}");
    }
    for unread in [
        RuntimeError::Closed,
        RuntimeError::Busy,
        RuntimeError::Unavailable,
    ] {
        assert_eq!(
            AccountKey::of(Err(unread)),
            AccountKey::Unread,
            "{unread:?}"
        );
    }
}
