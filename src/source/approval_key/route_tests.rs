//! The registration routes as the window's poll runs them. This computer's
//! own registration goes over a stand-in for its own connection that records
//! each call with the epoch it went at and answers as the test says. Paired
//! computers' status reads run through the same bookkeeping the poll uses,
//! with their answers fed back as their calls would bring them. Keys live in
//! a store in memory; nothing leaves the test.

use std::cell::Cell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use alfonso_approval_key::{
    GuardKind, KeyForm, KeyKind as StoredKind,
    memory::{Failure as Injected, MemoryStore},
};
use alfonso_core::approval_registration::{LocalNote, LocalState, Permission};
use alfonso_core::gate::{Gate, Press};
use alfonso_core::panes::computers::LOCAL_ROW;
use alfonso_core::wire::computers::Inventory;
use alfonso_core::wire::paired_approval::PairingFacts;
use alfonso_core::wire::paired_approval::local::LocalPlan;
use alfonso_core::wire::paired_approval::registration::{ConfirmReply, RegisteredFacts};
use alfonso_core::wire::{Link, Op};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use rune::Runtime;
use serde_json::{Value, json};
use subc_client_rs::ConnectionState;
use tokio::sync::oneshot;

use super::here::{Call, HereLink, Step};
use super::*;
use crate::screen_tests::window_of;
use crate::source::connection::{connection_changed, testing::LinkControl};
use crate::state::App;

/// This computer as its inventory names it.
const HERE: &str = "c0ffee00c0ffee00c0ffee00c0ffee00";
const VM: &str = "test-vm-fingerprint";

/// This computer's own connection as a test stands it in: its epoch, the
/// calls made over it with the epoch each was made for, and the answers it
/// gives, a missing one standing for an answer that was lost.
struct FakeHere {
    epoch: AtomicU64,
    asked: Mutex<Vec<(Step, u64)>>,
    status: Mutex<Option<Value>>,
    register: Mutex<Option<Value>>,
    remove: Mutex<Option<Value>>,
    /// What the vault was told, in order, and its answers, the first one
    /// next; with none left it takes what it is told.
    vault: Mutex<Vec<(Op, Value)>>,
    vault_answers: Mutex<VecDeque<Value>>,
    /// While set, each call waits for [`FakeHere::release`] before it answers.
    holding: AtomicBool,
    held: Mutex<Vec<oneshot::Sender<()>>>,
}

impl FakeHere {
    fn new(status: Value) -> Arc<Self> {
        Arc::new(Self {
            epoch: AtomicU64::new(1),
            asked: Mutex::default(),
            status: Mutex::new(Some(status)),
            register: Mutex::default(),
            remove: Mutex::default(),
            vault: Mutex::default(),
            vault_answers: Mutex::default(),
            holding: AtomicBool::new(false),
            held: Mutex::default(),
        })
    }

    fn asked(&self) -> Vec<(Step, u64)> {
        self.asked.lock().unwrap().clone()
    }

    fn told(&self) -> Vec<(Op, Value)> {
        self.vault.lock().unwrap().clone()
    }

    fn hold(&self) {
        self.holding.store(true, Ordering::SeqCst);
    }

    /// Lets every call waiting so far answer, and later ones answer at once.
    fn release(&self) {
        self.holding.store(false, Ordering::SeqCst);
        for held in self.held.lock().unwrap().drain(..) {
            let _ = held.send(());
        }
    }

    fn answer(&self, step: Step, answer: Value) {
        let slot = match step {
            Step::Status => &self.status,
            Step::Register => &self.register,
            Step::Remove => &self.remove,
            Step::Vault => {
                return self.vault_answers.lock().unwrap().push_back(answer);
            }
            other => panic!("{other:?} is answered in the vault's own tests"),
        };
        *slot.lock().unwrap() = Some(answer);
    }
}

impl HereLink for FakeHere {
    fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::SeqCst)
    }

    fn call(&self, step: Step, plan: LocalPlan, epoch: u64) -> Call<'_> {
        if step == Step::Vault {
            let (op, params) = plan.for_test_connection(None).unwrap();
            self.vault.lock().unwrap().push((op, params.clone()));
            let answer = self.vault_answers.lock().unwrap().pop_front();
            let answer = answer.unwrap_or_else(|| json!({"result": {"state": "registered"}}));
            return Box::pin(async move { Ok(serde_json::to_vec(&answer).unwrap()) });
        }
        // The vault says that it keeps no key itself. It is asked about a
        // registered key that the store doesn't hold.
        if step == Step::VaultStatus {
            let none = json!({"result": {"state": "none"}});
            return Box::pin(async move { Ok(serde_json::to_vec(&none).unwrap()) });
        }
        self.asked.lock().unwrap().push((step, epoch));
        let wait = self.holding.load(Ordering::SeqCst).then(|| {
            let (send, wait) = oneshot::channel();
            self.held.lock().unwrap().push(send);
            wait
        });
        let answer = match step {
            Step::Status => self.status.lock().unwrap().clone(),
            Step::Register => self.register.lock().unwrap().clone(),
            Step::Remove => self.remove.lock().unwrap().clone(),
            other => panic!("{other:?} for a computer whose store keeps its key"),
        };
        Box::pin(async move {
            if let Some(wait) = wait {
                let _ = wait.await;
            }
            answer
                .map(|answer| serde_json::to_vec(&answer).unwrap())
                .ok_or_else(|| CallError::OutcomeUnknown("the answer was lost".into()))
        })
    }
}

/// The status reply when no key is registered (`registered: false`), as
/// Connected Devices' recorded `status_absent` case gives it.
fn absent() -> Value {
    json!({"registered": false})
}

/// A registration of the key with `fingerprint`, shaped as the recorded
/// `status` reply.
fn registered(fingerprint: &str) -> Value {
    json!({"registered": true, "fingerprint": fingerprint, "registered_at_ms": 100})
}

/// What the approval slot holds when the window starts.
#[derive(Clone, Copy, PartialEq)]
enum Kept {
    Found,
    Missing,
    /// A key is there, but the first look can't open it.
    Locked,
}

/// A store in memory holding what `slot` says, and the approval key's
/// fingerprint in hex when there is one.
fn store(slot: Kept) -> (MemoryStore, Option<String>) {
    let memory = MemoryStore::default();
    if slot == Kept::Missing {
        return (memory, None);
    }
    let opened = memory.open(KeyForm::P256, GuardKind::BiometryOrPassword);
    opened.make_approval_if_absent(&store::slot()).unwrap();
    let opener =
        store::Opener::Memory(memory.clone(), KeyForm::P256, GuardKind::BiometryOrPassword);
    let (found, _) = store::look(&store::Store::default(), &opener);
    let Slot::Found(key) = found.approval else {
        panic!("the key in memory");
    };
    if slot == Kept::Locked {
        memory
            .fail_next(
                &store::slot(),
                StoredKind::Approval,
                Injected::FindUnavailable,
            )
            .unwrap();
    }
    (memory, Some(hex::encode(key.fingerprint())))
}

mod second_key;
mod vault_kept;

struct Window {
    rt: Runtime<App>,
    here: Arc<FakeHere>,
    _link: LinkControl,
}

/// A connected window on `system` whose keys are in `memory`, with `here`
/// standing in for this computer's connection at epoch 1.
fn window(system: System, memory: MemoryStore, here: &Arc<FakeHere>) -> Window {
    let (rt, link) = connected(system, memory, here.clone());
    Window {
        rt,
        here: here.clone(),
        _link: link,
    }
}

/// The window of [`window`], with `stand_in` for this computer's connection.
fn connected(
    system: System,
    memory: MemoryStore,
    stand_in: Arc<dyn HereLink>,
) -> (Runtime<App>, LinkControl) {
    let mut rt = window_of((1200., 900.));
    let (live, link) = LinkControl::start();
    rt.update(move |s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.test_clock = Some(Rc::new(Cell::new(1_800_000_000_000)));
        s.data.computers.inventory = Some(Inventory {
            fingerprint: Some(HERE.into()),
            name: Some("Mac Studio".into()),
            devices: Vec::new(),
            unpaired_hub: None,
            local_network_refused: false,
            ..Inventory::default()
        });
        let keys = &mut s.data.approval_keys;
        keys.system = system;
        keys.here_for_test = Some(stand_in);
        keys.opener = store::Opener::Memory(memory, KeyForm::P256, GuardKind::BiometryOrPassword);
        let (found, password_only) = store::look(&keys.store, &keys.opener);
        keys.looked = true;
        keys.looked_at(found, password_only);
        connection_changed(&mut s.data, ConnectionState::Restored { epoch: 1 });
        *s.live = Some(live);
    });
    link.attempt()
        .send(Link::Connected {
            modules: 4,
            ready: 4,
        })
        .unwrap();
    link.wait_for_wake();
    rt.frame(0.);
    (rt, link)
}

impl Window {
    /// Draws frames until `ready` holds, for at most ten seconds: the calls
    /// and the key work run on the connection's own threads.
    fn until(&mut self, what: &str, ready: impl Fn(&Window) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            self.rt.frame(0.);
            if ready(self) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "never saw {what}: asked {:?}, state {:?}",
                self.here.asked(),
                self.state()
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Draws frames for a while, so a call that would go out has gone.
    fn idle(&mut self) {
        for _ in 0..30 {
            self.rt.frame(0.);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn state(&self) -> Option<LocalState> {
        self.rt.state.data.approval_keys.registration.local_state()
    }

    /// The connection to this computer is replaced by one at `epoch`, as
    /// the connection callback reports it.
    fn reconnect(&mut self, epoch: u64) {
        self.here.epoch.store(epoch, Ordering::SeqCst);
        self.rt.update(move |s, _| {
            connection_changed(&mut s.data, ConnectionState::Restored { epoch })
        });
    }
}

/// Set up on this computer's row, as its press will start it: the gate
/// lets the drawn operation through once, then the rules start the work.
fn set_up(s: &mut App) {
    let which = s.windows.first_id();
    let prepared = s
        .data
        .approval_keys
        .registration
        .prepare_local_setup()
        .expect("Set up is offered");
    assert!(super::presence_ui::authorize(
        s,
        which,
        "row",
        &prepared.operation(),
        Press::Direct
    ));
    let now = crate::gate::now(s);
    let keys = &mut s.data.approval_keys;
    let gate = &mut s.windows.get_mut(which).gate;
    let action = keys
        .registration
        .start_local(prepared, gate, now)
        .expect("set-up starts");
    keys.plan_local(Some(action));
}

/// Check again on this computer's row: the slot is looked at afresh, with
/// no prompt, and the status read once, with no write.
fn check_again(s: &mut App) {
    let keys = &mut s.data.approval_keys;
    let read = keys.registration.check_local_again();
    keys.plan_local(read);
    keys.planned.push(Planned::Look);
}

fn writes(here: &FakeHere) -> usize {
    here.asked()
        .iter()
        .filter(|(step, _)| *step != Step::Status)
        .count()
}

/// The vault hears the registered key once per connection, as Connected
/// Devices heard it, with no press: that repairs a set-up made before this
/// app told it.
#[test]
fn the_vault_hears_the_registered_key_once_per_connection() {
    let (memory, ours) = store(Kept::Found);
    let here = FakeHere::new(registered(ours.as_deref().unwrap()));
    let mut w = window(System::Mac, memory, &here);
    w.until("the vault told", |w| !w.here.told().is_empty());
    w.idle();
    let told = here.told();
    let [(Op::VaultDesktopKeyRegister, params)] = &told[..] else {
        panic!("{told:?}");
    };
    let key = URL_SAFE_NO_PAD
        .decode(params["public_key_b64url"].as_str().unwrap())
        .unwrap();
    assert_eq!(key.len(), 65, "the uncompressed point");
    assert_eq!(
        hex::encode(alfonso_core::approval_registration::fingerprint(&key)),
        ours.unwrap()
    );
    assert_eq!(params.as_object().unwrap().len(), 1);
    w.reconnect(2);
    w.until("the vault told again", |w| w.here.told().len() == 2);
    w.idle();
    assert_eq!(here.told(), [told[0].clone(), told[0].clone()]);
    assert_eq!(writes(&here), 0, "nothing else was written");
}

/// A key registered nowhere here, or another program's, is none the vault
/// has to know.
#[test]
fn the_vault_hears_of_no_key_that_isnt_registered_here() {
    for status in [absent(), registered(&"a".repeat(64))] {
        let (memory, _) = store(Kept::Found);
        let here = FakeHere::new(status);
        let mut w = window(System::Mac, memory, &here);
        w.until("the status", |w| {
            matches!(w.state(), Some(LocalState::Off | LocalState::DifferentKey))
        });
        w.idle();
        assert_eq!(here.told(), []);
    }
}

/// The vault hears of a key as soon as it is set up here, is asked again
/// while it can't look, and hears when the key is turned off.
#[test]
fn a_setup_reaches_the_vault_and_so_does_its_end() {
    let (memory, ours) = store(Kept::Found);
    let ours = ours.unwrap();
    let here = FakeHere::new(absent());
    here.answer(Step::Register, registered(&ours));
    for code in ["keybook_unavailable", "store_error"] {
        here.answer(
            Step::Vault,
            json!({"result": {"error": {"code": code, "class": "transient"}}}),
        );
    }
    let mut w = window(System::Mac, memory, &here);
    w.until("this computer off", |w| w.state() == Some(LocalState::Off));
    w.idle();
    assert_eq!(here.told(), []);
    here.answer(Step::Status, registered(&ours));
    w.rt.update(|s, _| set_up(s));
    w.until("the vault told a third time", |w| w.here.told().len() == 3);
    w.idle();
    assert_eq!(here.told().len(), 3, "then it holds the key");

    here.answer(Step::Remove, json!({"removed": true}));
    here.answer(Step::Status, absent());
    w.rt.update(|s, _| s.test_local_turn_off());
    w.until("the vault told of the end", |w| w.here.told().len() == 4);
    w.idle();
    assert_eq!(here.told()[3..], [(Op::VaultDesktopKeyRemove, json!({}))]);
}

/// A new connection reads this computer once, over that connection, and
/// frames with nothing new read nothing more.
#[test]
fn this_computer_is_read_once_per_connection_and_never_per_frame() {
    let (memory, ours) = store(Kept::Found);
    let here = FakeHere::new(registered(ours.as_deref().unwrap()));
    let mut w = window(System::Mac, memory, &here);
    w.until("this computer on", |w| w.state() == Some(LocalState::On));
    w.idle();
    assert_eq!(here.asked(), [(Step::Status, 1)]);

    w.reconnect(2);
    w.until("the new connection read", |w| {
        w.here.asked().len() == 2 && w.state() == Some(LocalState::On)
    });
    w.idle();
    assert_eq!(here.asked(), [(Step::Status, 1), (Step::Status, 2)]);
}

/// The first read over a new connection can meet Connected Devices while it
/// starts, as during an update of CortexKit. It is read again without a
/// press, and once it has answered no more.
#[test]
fn a_read_that_failed_is_made_again_until_one_answers() {
    let (memory, ours) = store(Kept::Found);
    let here = FakeHere::new(absent());
    *here.status.lock().unwrap() = None;
    let mut w = window(System::Mac, memory, &here);
    let later = |w: &mut Window, seconds: i64| {
        let clock = w.rt.state.test_clock.clone().unwrap();
        clock.set(clock.get() + seconds * 1_000);
    };
    w.until("the failed read", |w| {
        w.state() == Some(LocalState::CheckFailed)
    });
    w.idle();
    assert_eq!(here.asked().len(), 1, "asked again before the pause");
    later(&mut w, 2);
    w.until("the second read", |w| w.here.asked().len() == 2);
    w.until("its failure", |w| {
        w.state() == Some(LocalState::CheckFailed)
    });
    here.answer(Step::Status, registered(ours.as_deref().unwrap()));
    later(&mut w, 5);
    w.until("this computer on", |w| w.state() == Some(LocalState::On));
    later(&mut w, 600);
    w.idle();
    assert_eq!(here.asked().len(), 3, "read on after an answer");
}

/// A registration queued for one connection never goes once the
/// connection changed before it was sent: the new connection is read
/// afresh and nothing is written.
#[test]
fn a_registration_queued_before_the_connection_changed_is_never_sent() {
    let (memory, _) = store(Kept::Found);
    let here = FakeHere::new(absent());
    let mut w = window(System::Mac, memory, &here);
    w.until("this computer off", |w| w.state() == Some(LocalState::Off));
    w.rt.frame(1.);
    let fake = here.clone();
    w.rt.update(move |s, _| {
        set_up(s);
        fake.epoch.store(2, Ordering::SeqCst);
        connection_changed(&mut s.data, ConnectionState::Restored { epoch: 2 });
    });
    w.until("the new connection read", |w| {
        w.here.asked().len() == 2 && w.state() == Some(LocalState::Off)
    });
    w.idle();
    assert_eq!(here.asked(), [(Step::Status, 1), (Step::Status, 2)]);
    assert_eq!(
        w.rt.state.data.approval_keys.registration.local_note(),
        None
    );
}

/// A lost revoke needs a list read, not a second write. An unrelated
/// registration queued on the same connection must not follow it across.
#[test]
fn one_disconnect_retires_both_the_queued_setup_and_the_outstanding_removal() {
    use alfonso_core::panes::permissions::NOT_CONFIRMED;
    use alfonso_core::wire::permissions::{self, RemovalScope, Scoped};

    let (memory, _) = store(Kept::Found);
    let here = FakeHere::new(absent());
    let mut w = window(System::Mac, memory, &here);
    w.until("local status", |w| w.state() == Some(LocalState::Off));
    let recording: Value = serde_json::from_str(include_str!(
        "../../../fixtures/permissions-fleet-v1.7/served-list-applied.json"
    ))
    .unwrap();
    w.rt.frame(1.);
    let fake = here.clone();
    w.rt.update(move |s, _| {
        let reply = &recording["reply"];
        s.data
            .apply_permission_inventory(permissions::inventory(reply));
        let grant = s.data.permissions.inventory.as_ref().unwrap().grants[0].clone();
        let identity = grant.identity().unwrap();
        let computers = grant
            .shared
            .as_ref()
            .unwrap()
            .computers
            .iter()
            .map(|computer| computer.machine_id.clone())
            .collect();
        let old = s.data.sending_shared_revoke(&identity);
        s.data
            .permission_removals
            .press(&grant, RemovalScope::AllComputers, computers);
        set_up(s);
        assert_eq!(
            s.data.approval_keys.registration.local_state(),
            Some(LocalState::SettingUp)
        );
        connection_changed(&mut s.data, ConnectionState::Dropped);
        assert_eq!(s.data.approval_keys.registration.local_state(), None);
        assert!(s.data.begin_permission_read(false).is_none());
        fake.epoch.store(2, Ordering::SeqCst);
        connection_changed(&mut s.data, ConnectionState::Restored { epoch: 2 });
        s.data
            .shared_revoked(old, &identity, Scoped::Accepted(None));
        assert_eq!(
            s.data.permission_removals.message(&identity),
            Some(NOT_CONFIRMED)
        );
        let (ticket, list) = s.data.begin_permission_read(false).expect("one fresh list");
        assert_eq!(list.since, None);
        s.data
            .permission_read_landed(ticket, permissions::inventory(reply));
        assert!(s.data.begin_permission_read(false).is_none());
        assert!(!s.data.permission_removals.blocks(&identity));
    });
    w.until("the replacement connection's status", |w| {
        w.state() == Some(LocalState::Off)
    });
    w.idle();
    assert_eq!(here.asked(), [(Step::Status, 1), (Step::Status, 2)]);
    assert_eq!(writes(&here), 0);
}

/// A registration's answer that comes back after the connection changed
/// settles nothing: no read follows it over the old connection, the new one
/// is read once, and only that read says what is registered.
#[test]
fn a_registrations_answer_over_an_earlier_connection_settles_nothing() {
    let (memory, ours) = store(Kept::Found);
    let ours = ours.unwrap();
    let here = FakeHere::new(absent());
    here.answer(Step::Register, registered(&ours));
    let mut w = window(System::Mac, memory, &here);
    w.until("this computer off", |w| w.state() == Some(LocalState::Off));
    here.hold();
    w.rt.frame(1.);
    w.rt.update(|s, _| set_up(s));
    w.until("the registration sent", |w| {
        w.here.asked().contains(&(Step::Register, 1))
    });
    assert_eq!(w.state(), Some(LocalState::SettingUp));
    here.answer(Step::Status, registered(&ours));
    w.reconnect(2);
    w.rt.frame(0.);
    // The new connection starts from no answer, its read held for now.
    assert_eq!(w.state(), Some(LocalState::Reading));
    here.release();
    w.until("the new connection read", |w| {
        w.state() == Some(LocalState::On)
    });
    w.idle();
    assert_eq!(
        here.asked(),
        [(Step::Status, 1), (Step::Register, 1), (Step::Status, 2)]
    );
}

/// While the connection is dropped nothing is sent and nothing is known; a
/// registration's answer that arrives then settles nothing, and the next
/// connection is read afresh.
#[test]
fn a_dropped_connection_sends_nothing_and_its_late_answer_settles_nothing() {
    let (memory, ours) = store(Kept::Found);
    let ours = ours.unwrap();
    let here = FakeHere::new(absent());
    here.answer(Step::Register, registered(&ours));
    let mut w = window(System::Mac, memory, &here);
    w.until("this computer off", |w| w.state() == Some(LocalState::Off));
    here.hold();
    w.rt.frame(1.);
    w.rt.update(|s, _| set_up(s));
    w.until("the registration sent", |w| {
        w.here.asked().contains(&(Step::Register, 1))
    });
    w.rt.update(|s, _| connection_changed(&mut s.data, ConnectionState::Dropped));
    w.rt.frame(0.);
    assert_eq!(w.state(), None, "nothing known while dropped");
    here.release();
    w.idle();
    assert_eq!(w.state(), None);
    assert_eq!(here.asked(), [(Step::Status, 1), (Step::Register, 1)]);
    assert!(w.rt.state.data.approval_keys.daemon.is_none());

    here.answer(Step::Status, registered(&ours));
    w.reconnect(2);
    w.until("the next connection read", |w| {
        w.state() == Some(LocalState::On)
    });
    assert_eq!(
        here.asked(),
        [(Step::Status, 1), (Step::Register, 1), (Step::Status, 2)]
    );
}

/// On Linux the daemon checks the person: without its check advertised on
/// the current connection this computer is never ready, and a new
/// connection starts without one. A Mac's own check needs no daemon.
#[test]
fn on_linux_only_the_current_connections_check_makes_this_computer_ready() {
    let (memory, ours) = store(Kept::Found);
    let here = FakeHere::new(registered(ours.as_deref().unwrap()));
    let mut w = window(System::Linux, memory, &here);
    w.until("the check unavailable", |w| {
        w.state() == Some(LocalState::CheckUnavailable)
    });
    w.rt.update(|s, _| *s.data.app_confirm_advertised = Some(true));
    w.until("this computer on", |w| w.state() == Some(LocalState::On));

    // The connection changes; the daemon's catalog is read again before its
    // check counts.
    w.rt.update(|s, _| *s.data.app_confirm_advertised = None);
    w.reconnect(2);
    w.until("the new connection read", |w| {
        w.here.asked().len() == 2 && w.state() == Some(LocalState::CheckUnavailable)
    });
    w.rt.update(|s, _| *s.data.app_confirm_advertised = Some(false));
    w.idle();
    assert_eq!(w.state(), Some(LocalState::CheckUnavailable));
    w.rt.update(|s, _| *s.data.app_confirm_advertised = Some(true));
    w.until("this computer on again", |w| {
        w.state() == Some(LocalState::On)
    });
    assert_eq!(writes(&here), 0);

    let (memory, ours) = store(Kept::Found);
    let here = FakeHere::new(registered(ours.as_deref().unwrap()));
    let mut w = window(System::Mac, memory, &here);
    w.until("a Mac on with no daemon check", |w| {
        w.state() == Some(LocalState::On)
    });
}

/// A registration waiting to go when the check went away is not sent, not
/// even once the check comes back: it ends as not confirmed.
#[test]
fn a_queued_registration_that_lost_the_check_is_never_sent() {
    let (memory, _) = store(Kept::Found);
    let here = FakeHere::new(absent());
    let mut w = window(System::Linux, memory, &here);
    w.rt.update(|s, _| *s.data.app_confirm_advertised = Some(true));
    w.until("this computer off", |w| w.state() == Some(LocalState::Off));
    w.rt.frame(1.);
    w.rt.update(|s, _| {
        set_up(s);
        *s.data.app_confirm_advertised = None;
    });
    w.rt.frame(0.);
    w.rt.update(|s, _| *s.data.app_confirm_advertised = Some(true));
    w.idle();
    assert_eq!(here.asked(), [(Step::Status, 1)]);
    let registration = &w.rt.state.data.approval_keys.registration;
    assert_eq!(registration.local_note(), Some(LocalNote::NotConfirmed));
    assert_eq!(registration.local_state(), Some(LocalState::Off));
}

/// Set up with no key makes one off the window's thread, in the store's
/// turn, and registers exactly the key the store now holds; a read follows
/// and says it is on.
#[test]
fn set_up_with_no_key_makes_one_and_registers_only_that_key() {
    let (memory, _) = store(Kept::Missing);
    let here = FakeHere::new(absent());
    let mut w = window(System::Mac, memory.clone(), &here);
    w.until("this computer off", |w| w.state() == Some(LocalState::Off));
    here.hold();
    w.rt.frame(1.);
    w.rt.update(|s, _| set_up(s));
    w.until("the registration sent", |w| {
        w.here.asked().contains(&(Step::Register, 1))
    });
    let made = w.rt.state.data.approval_keys.test_fingerprint();
    let opener = store::Opener::Memory(memory, KeyForm::P256, GuardKind::BiometryOrPassword);
    let (found, _) = store::look(&store::Store::default(), &opener);
    let Slot::Found(key) = found.approval else {
        panic!("set-up made the key");
    };
    assert_eq!(hex::encode(key.fingerprint()), made);
    here.answer(Step::Register, registered(&made));
    here.answer(Step::Status, registered(&made));
    here.release();
    w.until("this computer on", |w| w.state() == Some(LocalState::On));
    assert_eq!(
        here.asked(),
        [(Step::Status, 1), (Step::Register, 1), (Step::Status, 1)]
    );
}

/// A locked key makes the row say the key is unavailable; once it is
/// unlocked, Check again looks at it afresh and reads once, and the row is
/// on with nothing written.
#[test]
fn check_again_after_the_key_unlocks_shows_on_without_a_write() {
    let (memory, ours) = store(Kept::Locked);
    let here = FakeHere::new(registered(ours.as_deref().unwrap()));
    let mut w = window(System::Mac, memory, &here);
    w.until("the key unavailable", |w| {
        matches!(
            w.state(),
            Some(LocalState::KeyUnavailable | LocalState::CheckUnavailable)
        )
    });
    let _ = crate::gate::take_authorized();
    w.rt.update(|s, _| check_again(s));
    w.until("this computer on", |w| w.state() == Some(LocalState::On));
    w.idle();
    assert_eq!(here.asked(), [(Step::Status, 1), (Step::Status, 1)]);
    assert!(crate::gate::take_authorized().is_empty());
}

/// Opening this computer's row in sight reads it once; leaving it open
/// reads nothing more, and opening it again reads once more. A window a
/// script drives reads nothing by showing it.
#[test]
fn opening_this_computers_row_reads_it_once() {
    let (memory, ours) = store(Kept::Found);
    let here = FakeHere::new(registered(ours.as_deref().unwrap()));
    let mut w = window(System::Mac, memory, &here);
    w.until("this computer on", |w| w.state() == Some(LocalState::On));
    w.rt.update(|s, tx| crate::panes::computers::open_on(s, LOCAL_ROW, tx));
    w.until("the row's read", |w| w.here.asked().len() == 2);
    w.idle();
    assert_eq!(here.asked().len(), 2);

    w.rt.update(|s, tx| s.open_view_keyed(crate::views::SETTINGS_PLACE, tx));
    w.idle();
    assert_eq!(here.asked().len(), 2, "leaving reads nothing");
    w.rt.update(|s, tx| crate::panes::computers::open_on(s, LOCAL_ROW, tx));
    w.until("the row's read on coming back", |w| {
        w.here.asked().len() == 3
    });

    w.rt.update(|s, tx| {
        s.windows.first_mut().gate.look_only();
        s.open_view_keyed(crate::views::SETTINGS_PLACE, tx);
    });
    w.idle();
    w.rt.update(|s, tx| crate::panes::computers::open_on(s, LOCAL_ROW, tx));
    w.idle();
    assert_eq!(here.asked().len(), 3, "a look-only window read it");
    assert_eq!(writes(&here), 0);
}

fn facts() -> PairingFacts {
    PairingFacts {
        computer: "01".repeat(32),
        device_fingerprint: TEST_DEVICE_FINGERPRINT.into(),
        pairing_id: "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0:0".into(),
    }
}

/// This desktop's keys in memory and its account key, with Test VM paired
/// and nothing read from it yet.
fn paired_keys() -> ApprovalKeys {
    let mut keys = ApprovalKeys::default();
    let (memory, _) = store(Kept::Found);
    keys.opener = store::Opener::Memory(memory, KeyForm::P256, GuardKind::BiometryOrPassword);
    let (found, password_only) = store::look(&keys.store, &keys.opener);
    keys.looked = true;
    keys.looked_at(found, password_only);
    keys.device_key = Some(TEST_DEVICE_KEY);
    keys
}

/// The poll with Test VM's link at binding `link`: the rules learn it, and
/// the background reads due go out. Gives each read's number.
fn poll(keys: &mut ApprovalKeys, link: u64, now: i64) -> Vec<u64> {
    keys.registration.observe_links([(VM, link)]);
    keys.reads_due(&[(VM.to_owned(), link)], now)
        .into_iter()
        .map(|(computer, read)| {
            assert_eq!(computer, VM);
            read
        })
        .collect()
}

fn none_there() -> Result<StatusObservation, Failure<StatusRefusal>> {
    Ok(unverified(StatusReply::None(facts())))
}

fn ours_there(keys: &ApprovalKeys) -> Result<StatusObservation, Failure<StatusRefusal>> {
    Ok(unverified(StatusReply::Registered(RegisteredFacts {
        pairing: facts(),
        approval_key_fingerprint: keys.test_fingerprint(),
    })))
}

/// An answer to a read that was set aside changes nothing at all: not the
/// saved status, not the read under way, not the pause before the next.
/// That holds after Test VM is unpaired and paired again too.
#[test]
fn an_answer_to_a_read_set_aside_changes_nothing_even_after_pairing_again() {
    let mut keys = paired_keys();
    let [first] = poll(&mut keys, 1, 0)[..] else {
        panic!("one read over the first link");
    };
    keys.forget_unpaired(&[]);
    assert!(!keys.computers.contains_key(VM));
    let [second] = poll(&mut keys, 1, 0)[..] else {
        panic!("one read once paired again");
    };
    for old in [Err(Failure::Unreachable), ours_there(&keys)] {
        keys.status_read(VM, first, old, 0);
        let held = &keys.computers[VM];
        assert!(held.last_status.is_none());
        assert_eq!(held.read_for, None);
        assert_eq!(held.status_retry, None);
        assert_eq!(held.replay, None);
        assert_eq!(held.reading.map(|read| read.number), Some(second));
        assert_eq!(keys.registration.permission(VM), None);
    }
    keys.status_read(VM, second, none_there(), 0);
    assert_eq!(keys.computers[VM].read_for, Some(1));
    assert_eq!(keys.registration.permission(VM), Some(Permission::Off));
}

/// In one poll, a new link's read goes out at once, and the old link's read
/// answering in the same poll, before or after, never counts: only the new
/// link's answer does.
#[test]
fn an_old_answer_and_a_new_links_read_in_the_same_poll() {
    // The old answer arrives after the new read went out.
    let mut keys = paired_keys();
    let [old] = poll(&mut keys, 1, 0)[..] else {
        panic!("one read over the first link");
    };
    let [new] = poll(&mut keys, 2, 0)[..] else {
        panic!("the new link is read at once");
    };
    keys.status_read(VM, old, ours_there(&keys), 0);
    assert!(
        keys.computers[VM].last_status.is_none(),
        "the old link's answer"
    );
    assert_eq!(
        keys.computers[VM].reading.map(|read| read.number),
        Some(new)
    );
    assert!(
        poll(&mut keys, 2, 0).is_empty(),
        "a second read with one out"
    );
    keys.status_read(VM, new, none_there(), 0);
    assert_eq!(keys.computers[VM].read_for, Some(2));
    assert_eq!(keys.registration.permission(VM), Some(Permission::Off));

    // The old link's read failed just before the link changed: the new link
    // is read at once, not after the pause the failure set.
    let mut keys = paired_keys();
    let [old] = poll(&mut keys, 1, 0)[..] else {
        panic!("one read over the first link");
    };
    keys.status_read(VM, old, Err(Failure::Unreachable), 0);
    assert!(keys.computers[VM].status_retry.is_some());
    assert!(
        poll(&mut keys, 1, 0).is_empty(),
        "the pause holds on that link"
    );
    let [new] = poll(&mut keys, 2, 0)[..] else {
        panic!("the new link is read at once");
    };
    keys.status_read(VM, old, ours_there(&keys), 0);
    assert!(keys.computers[VM].last_status.is_none());
    keys.status_read(VM, new, none_there(), 0);
    assert_eq!(keys.registration.permission(VM), Some(Permission::Off));
}

/// A row that opens reads its computer once, whatever the pause after a
/// failed read, and staying open reads nothing more.
#[test]
fn a_paired_row_that_opens_reads_once_whatever_the_pause() {
    let mut keys = paired_keys();
    let [read] = poll(&mut keys, 1, 0)[..] else {
        panic!("one read");
    };
    keys.status_read(VM, read, Err(Failure::Unreachable), 0);
    assert!(poll(&mut keys, 1, 10).is_empty());
    keys.computers.get_mut(VM).unwrap().wanted = true;
    let [read] = poll(&mut keys, 1, 10)[..] else {
        panic!("the opened row's read");
    };
    assert!(poll(&mut keys, 1, 20).is_empty());
    keys.status_read(VM, read, none_there(), 20);
    assert!(poll(&mut keys, 1, 30).is_empty(), "no read per frame");
}

#[test]
fn a_failed_refresh_after_an_answer_actually_uses_its_retry_wake() {
    let mut keys = paired_keys();
    let [first] = poll(&mut keys, 1, 0)[..] else {
        panic!("initial read")
    };
    keys.status_read(VM, first, none_there(), 0);
    keys.computers.get_mut(VM).unwrap().wanted = true;
    let [refresh] = poll(&mut keys, 1, 10)[..] else {
        panic!("refresh")
    };
    keys.status_read(VM, refresh, Err(Failure::Unreachable), 10);
    let due = keys.test_status_retry(VM).expect("retry scheduled").0;
    assert!(poll(&mut keys, 1, due - 1).is_empty());
    let retry = poll(&mut keys, 1, due);
    assert_eq!(retry.len(), 1, "the earlier success suppressed the retry");
    keys.status_read(VM, retry[0], none_there(), due);
    assert_eq!(keys.registration.permission(VM), Some(Permission::Off));
    assert!(poll(&mut keys, 1, due + 60_000).is_empty());
}

#[test]
fn opening_a_second_view_does_not_duplicate_a_queued_check_again() {
    let mut keys = paired_keys();
    let [first] = poll(&mut keys, 1, 0)[..] else {
        panic!("initial read")
    };
    keys.status_read(VM, first, none_there(), 0);
    keys.computers.get_mut(VM).unwrap().wanted = true;
    let [refresh] = poll(&mut keys, 1, 10)[..] else {
        panic!("refresh")
    };
    keys.status_read(VM, refresh, Err(Failure::Unreachable), 10);
    keys.planned.clear();
    let check = keys.registration.check_again(VM);
    keys.plan(check);
    // The poll starts background reads before it dispatches the queue.
    keys.computers.get_mut(VM).unwrap().wanted = true;
    let background = poll(&mut keys, 1, 20);
    assert_eq!(keys.test_planned(), ["status"]);
    assert!(
        background.is_empty(),
        "extra read before the queued check left"
    );
}

/// The poll's turn for Test VM's queued read, as it runs it: a read the
/// rules make after a lost answer is made now, and any read waits while a
/// background read of Test VM is out. Gives the ticket of the read that
/// went, none while it waits.
fn send_queued_read(keys: &mut ApprovalKeys) -> Option<Ticket> {
    if let Some(at) = keys
        .planned
        .iter()
        .position(|work| matches!(work, Planned::ReadStatus(computer) if computer == VM))
    {
        keys.planned.remove(at);
        let read = keys.registration.read_status(VM).expect("the rules read");
        keys.planned.insert(at, Planned::Run(read));
    }
    let at = keys
        .planned
        .iter()
        .position(|work| matches!(work, Planned::Run(Action::ReadStatus(..))))?;
    if keys.background_read_out(VM) {
        return None;
    }
    let Planned::Run(Action::ReadStatus(ticket, _)) = keys.planned.remove(at) else {
        unreachable!()
    };
    keys.rules_read_sent(&ticket);
    Some(ticket)
}

/// The rules' read with `ticket` answers `reply`, as its call came back.
fn answer_rules_read(
    keys: &mut ApprovalKeys,
    ticket: &Ticket,
    reply: Result<StatusObservation, Failure<StatusRefusal>>,
) {
    keys.rules_read_answered(ticket, &reply);
    let next = keys.registration.status_finished(ticket, reply);
    keys.settled(next);
}

/// Check again pressed while a background read is out waits for it and
/// then goes, the one read out at a time; a row opening meanwhile starts
/// none, and once Check again has answered nothing more is read.
#[test]
fn check_again_beside_a_background_read_goes_after_it_and_only_once() {
    let mut keys = paired_keys();
    let [first] = poll(&mut keys, 1, 0)[..] else {
        panic!("initial read")
    };
    keys.status_read(VM, first, none_there(), 0);
    keys.computers.get_mut(VM).unwrap().wanted = true;
    let [out] = poll(&mut keys, 1, 10)[..] else {
        panic!("a background read")
    };
    let check = keys.registration.check_again(VM);
    keys.plan(check);
    assert!(
        send_queued_read(&mut keys).is_none(),
        "beside the other read"
    );
    keys.computers.get_mut(VM).unwrap().wanted = true;
    assert!(poll(&mut keys, 1, 20).is_empty());
    keys.status_read(VM, out, Err(Failure::Unreachable), 30);
    assert!(poll(&mut keys, 1, 30).is_empty());
    let check = send_queued_read(&mut keys).expect("Check again's read goes now");
    assert!(poll(&mut keys, 1, 40).is_empty());
    answer_rules_read(&mut keys, &check, none_there());
    assert_eq!(keys.registration.permission(VM), Some(Permission::Off));
    assert!(poll(&mut keys, 1, 100_000).is_empty());
}

/// After a lost Turn off, the read that settles it waits for a background
/// read sent before the removal; that older read's answer settles nothing
/// and starts no other read, a row opening meanwhile adds none, and once
/// the recovery read has answered nothing more is read.
#[test]
fn a_lost_turn_offs_read_waits_for_an_older_read_and_is_the_only_one() {
    let mut rt = paired_window(true);
    rt.frame(1.);
    rt.update(|s, _| {
        let keys = &mut s.data.approval_keys;
        keys.computers.get_mut(VM).unwrap().wanted = true;
        let [older] = poll(keys, 1, 0)[..] else {
            panic!("a background read")
        };
        let which = s.windows.first_id();
        presses::turn_off(s, which, VM, "row", Press::Direct);
        let keys = &mut s.data.approval_keys;
        keys.test_removal_lost(VM);
        assert_eq!(keys.test_planned(), ["read status"]);
        keys.computers.get_mut(VM).unwrap().wanted = true;
        assert!(poll(keys, 1, 0).is_empty(), "a read beside the queued one");
        assert!(send_queued_read(keys).is_none(), "beside the older read");
        assert!(poll(keys, 1, 0).is_empty());
        let before = ours_there(keys);
        keys.status_read(VM, older, before, 0);
        assert_eq!(
            keys.registration.connected_devices(VM),
            Some(ConnectedDevices::Unknown),
            "a read from before the removal settled it"
        );
        assert!(
            poll(keys, 1, 0).is_empty(),
            "the older answer started a read"
        );
        let recovery = send_queued_read(keys).expect("the recovery read goes now");
        assert!(poll(keys, 1, 0).is_empty());
        answer_rules_read(keys, &recovery, none_there());
        assert_eq!(
            keys.registration.connected_devices(VM),
            Some(ConnectedDevices::NotRegistered)
        );
        assert!(poll(keys, 1, 60_000).is_empty(), "a read after it answered");
    });
}

/// A lost write gets one status check of its own. If that check fails,
/// the person decides when to check again. A new link still reads at once.
#[test]
fn a_failed_check_after_an_unanswered_removal_does_not_poll() {
    let mut rt = paired_window(true);
    rt.frame(1.);
    rt.update(|s, _| {
        let which = s.windows.first_id();
        presses::turn_off(s, which, VM, "row", Press::Direct);
        let keys = &mut s.data.approval_keys;
        keys.test_removal_lost(VM);
        assert_eq!(keys.test_planned(), ["read status"]);
        assert!(poll(keys, 1, 0).is_empty());
        let read = send_queued_read(keys).expect("the one recovery read");
        answer_rules_read(keys, &read, Err(Failure::Unreachable));
        assert!(keys.test_status_retry(VM).is_none());
        assert_eq!(keys.details_readiness(VM, Some(1)), Approval::Unknown);
        assert!(
            poll(keys, 1, 65_000).is_empty(),
            "the failed recovery read started another read on its own"
        );
        assert_eq!(poll(keys, 2, 65_001).len(), 1, "a new link reads once");
    });
}

/// After a failed read, Check again reads once, with no key or earlier
/// answer needed, and a fresh answer that nothing is there shows Off.
#[test]
fn a_failed_paired_read_then_check_again_shows_off() {
    let mut keys = paired_keys();
    let [read] = poll(&mut keys, 1, 0)[..] else {
        panic!("one read");
    };
    keys.status_read(VM, read, none_there(), 0);
    keys.computers.get_mut(VM).unwrap().wanted = true;
    let [read] = poll(&mut keys, 1, 0)[..] else {
        panic!("a second read");
    };
    keys.status_read(VM, read, Err(Failure::Unreachable), 0);
    assert_eq!(
        keys.registration.permission(VM),
        Some(Permission::CheckFailed)
    );
    // The wake for the next background try, after the pause.
    keys.planned.clear();
    let check = keys.registration.check_again(VM);
    keys.plan(check);
    assert_eq!(keys.test_planned(), ["status"]);
    let Some(Action::ReadStatus(ticket, _)) = keys.test_take_action() else {
        panic!("Check again reads");
    };
    // While that read is out, as the poll records it once sent, a row that
    // opens starts no second read.
    let held = keys.computers.get_mut(VM).unwrap();
    held.rules_read = Some(ticket.clone());
    held.wanted = true;
    assert!(
        poll(&mut keys, 1, 0).is_empty(),
        "a background read beside it"
    );
    let next = keys.registration.status_finished(&ticket, none_there());
    keys.settled(next);
    assert_eq!(keys.registration.permission(VM), Some(Permission::Off));
    assert!(keys.test_planned().is_empty(), "nothing written");
}

/// A window whose desktop is paired with Test VM over its link 1, not set
/// up there, with presses let through.
fn paired_window(registered: bool) -> Runtime<App> {
    let mut rt = window_of((900., 700.));
    rt.update(|s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.test_clock = Some(Rc::new(Cell::new(1_800_000_000_000)));
        let keys = &mut s.data.approval_keys;
        keys.registration.observe_links([(VM, 1)]);
        keys.test_bind(VM, &facts(), registered);
        keys.system = System::Mac;
    });
    rt.frame(0.);
    rt
}

/// Whether the first planned paired step would still go out, as the poll
/// decides before it runs one: only while the rules wait for it.
fn goes_out(keys: &ApprovalKeys) -> bool {
    keys.planned.iter().any(
        |work| matches!(work, Planned::Run(action) if keys.registration.is_out(action.ticket())),
    )
}

/// A confirmation that answers in the same poll as Test VM's link is
/// replaced leaves no vault registration to go over the new link, and the
/// registration it made stands. A Turn off queued before the link changed
/// is not sent either; since it can't be known whether the registration is
/// still there, the keys stay protected until a read says.
#[test]
fn a_write_queued_before_its_computers_link_changed_is_never_sent() {
    let mut rt = paired_window(false);
    rt.update(|s, _| {
        let seat = super::owner::Seat {
            window: s.windows.first_id(),
            surface: super::owner::Surface::Row(1),
            control: "row".into(),
        };
        presses::set_up(s, seat, VM, Press::Direct);
    });
    rt.update(|s, _| {
        let keys = &mut s.data.approval_keys;
        let Some(Action::Confirm(ticket, _)) = keys.test_take_action() else {
            panic!("set-up confirms first");
        };
        let fingerprint = keys.test_fingerprint();
        keys.test_confirmed(
            &ticket,
            Ok(ConfirmReply::Registered(RegisteredFacts {
                pairing: facts(),
                approval_key_fingerprint: fingerprint,
            })),
        );
        assert_eq!(keys.test_planned(), ["vault"]);
        assert!(goes_out(keys));
        keys.registration.observe_links([(VM, 2)]);
        assert!(!goes_out(keys), "the vault registration went");
        assert!(
            keys.test_registered(VM).is_some(),
            "the registration stands"
        );
    });

    let mut rt = paired_window(true);
    rt.frame(1.);
    rt.update(|s, _| {
        let which = s.windows.first_id();
        presses::turn_off(s, which, VM, "row", Press::Direct);
        let keys = &mut s.data.approval_keys;
        assert_eq!(keys.test_planned(), ["remove"]);
        assert!(goes_out(keys));
        keys.registration.observe_links([(VM, 2)]);
        assert!(!goes_out(keys), "the removal went");
        assert_eq!(
            keys.registration.connected_devices(VM),
            Some(ConnectedDevices::Unknown)
        );
        assert!(keys.registration.queue_cleanup([VM]).is_none());
    });
}

/// A saved answer from before a write whose outcome is unknown is not
/// applied again by the next look at the key store: a lost Turn off stays
/// unknown, not registered, until a read answers.
#[test]
fn a_look_at_the_store_never_restores_what_a_lost_write_made_unknown() {
    let mut rt = paired_window(true);
    rt.frame(1.);
    rt.update(|s, _| {
        let which = s.windows.first_id();
        presses::turn_off(s, which, VM, "row", Press::Direct);
        let keys = &mut s.data.approval_keys;
        keys.test_removal_lost(VM);
        assert_eq!(
            keys.registration.connected_devices(VM),
            Some(ConnectedDevices::Unknown)
        );
        let (found, password_only) = store::look(&keys.store, &keys.opener);
        keys.looked_at(found, password_only);
        assert_eq!(
            keys.registration.connected_devices(VM),
            Some(ConnectedDevices::Unknown),
            "the saved answer from before the Turn off was applied again"
        );
    });
}
