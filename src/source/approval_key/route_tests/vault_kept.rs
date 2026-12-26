//! A computer whose approval key the Credential Vault keeps, as the window's
//! poll runs it: which calls leave, in which order, and that a computer with
//! a key store of its own makes none of the vault's.

use super::*;

/// The vault's fixed test key, from its recorded samples.
fn sample(name: &str) -> String {
    let samples: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/approver-key-v1/samples.json"
    ))
    .unwrap();
    samples[name].as_str().unwrap().to_owned()
}

/// Connected Devices and the vault of one computer, as far as they bear on
/// its approval key.
#[derive(Default)]
struct Services {
    calls: Mutex<Vec<&'static str>>,
    registered: Mutex<Option<String>>,
    held: AtomicBool,
}

impl Services {
    fn calls(&self) -> Vec<&'static str> {
        self.calls.lock().unwrap().clone()
    }

    fn since(&self, from: usize) -> Vec<&'static str> {
        self.calls()[from..].to_vec()
    }

    fn asked_the_vault(&self) -> bool {
        self.calls().iter().any(|op| op.starts_with("approver."))
    }

    fn answer(&self, op: Op, params: &Value) -> Value {
        let mut registered = self.registered.lock().unwrap();
        let vaults = sample("key_fingerprint");
        let state = |held: bool| {
            if held {
                json!({"result": {
                    "state": "held", "public_key_b64url": sample("public_key_b64url"),
                }})
            } else {
                json!({"result": {"state": "none"}})
            }
        };
        match op {
            Op::CallosumLocalApprovalKeyStatus => {
                registered.as_deref().map_or_else(absent, super::registered)
            }
            Op::CallosumLocalApprovalKeyRegister => {
                let key = URL_SAFE_NO_PAD
                    .decode(params["public_key_b64url"].as_str().unwrap())
                    .unwrap();
                let print = hex::encode(alfonso_core::approval_registration::fingerprint(&key));
                *registered = Some(print.clone());
                super::registered(&print)
            }
            Op::CallosumLocalApprovalKeyRemove => {
                json!({"removed": registered.take().is_some()})
            }
            Op::VaultDesktopKeyRegister => json!({"result": {"state": "registered"}}),
            Op::VaultDesktopKeyRemove => json!({"result": {"state": "none"}}),
            Op::VaultApproverKeyStatus => {
                state(self.held.load(Ordering::SeqCst) && registered.as_deref() == Some(&vaults))
            }
            Op::VaultApproverKeyCreate => {
                assert!(registered.is_none(), "made over another registration");
                *registered = Some(vaults);
                self.held.store(true, Ordering::SeqCst);
                state(true)
            }
            Op::VaultApproverKeyDelete => {
                self.held.store(false, Ordering::SeqCst);
                *registered = None;
                state(false)
            }
            other => panic!("{other:?} has no part in this"),
        }
    }
}

impl HereLink for Services {
    fn epoch(&self) -> u64 {
        1
    }

    fn call(&self, _: Step, plan: LocalPlan, _: u64) -> Call<'_> {
        let (op, params) = plan.for_test_connection(None).unwrap();
        self.calls.lock().unwrap().push(op.name());
        let answer = self.answer(op, params);
        Box::pin(async move { Ok(serde_json::to_vec(&answer).unwrap()) })
    }
}

struct Kept {
    rt: Runtime<App>,
    services: Arc<Services>,
    _link: LinkControl,
}

fn start(system: System, memory: MemoryStore, services: Services) -> Kept {
    let services = Arc::new(services);
    let (rt, link) = connected(system, memory, services.clone());
    Kept {
        rt,
        services,
        _link: link,
    }
}

fn no_store() -> MemoryStore {
    let memory = MemoryStore::default();
    memory.have_no_store(true).unwrap();
    memory
}

impl Kept {
    fn state(&self) -> Option<LocalState> {
        self.rt.state.data.approval_keys.registration.local_state()
    }

    #[track_caller]
    fn until(&mut self, state: LocalState) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while self.state() != Some(state) {
            assert!(
                Instant::now() < deadline,
                "never {state:?}: {:?} after {:?}",
                self.state(),
                self.services.calls()
            );
            self.rt.frame(0.);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn idle(&mut self) {
        for _ in 0..30 {
            self.rt.frame(0.);
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

const STATUS: &str = "callosum.local_approval_key_status";
const HOLDS: &str = "approver.key_status";

/// Set up asks the vault once and the system's store never, and the vault
/// isn't told of its own key.
#[test]
fn set_up_and_turn_off_without_a_store_go_through_the_vault() {
    let mut w = start(System::Linux, no_store(), Services::default());
    w.until(LocalState::Off);
    w.idle();
    assert_eq!(w.services.calls(), [STATUS, HOLDS]);
    w.rt.update(|s, _| set_up(s));
    w.until(LocalState::On);
    w.idle();
    assert_eq!(w.services.since(2), ["approver.key_create", STATUS, HOLDS]);
    assert!(w.rt.state.data.approval_keys.here_view().vault);

    w.rt.update(|s, _| s.test_local_turn_off());
    w.until(LocalState::Off);
    w.idle();
    assert_eq!(w.services.since(5), ["approver.key_delete", STATUS, HOLDS]);
}

/// Not one of the vault's calls is made where the system's store works, or
/// is only locked.
#[test]
fn a_store_of_its_own_never_leads_to_the_vault() {
    let (memory, _) = store(super::Kept::Found);
    let mut w = start(System::Windows, memory, Services::default());
    w.until(LocalState::Off);
    w.idle();
    w.rt.update(|s, _| set_up(s));
    w.until(LocalState::On);
    w.idle();
    w.rt.update(|s, _| s.test_local_turn_off());
    w.until(LocalState::Off);
    w.idle();
    assert!(!w.services.asked_the_vault(), "{:?}", w.services.calls());

    let (memory, ours) = store(super::Kept::Locked);
    let services = Services::default();
    *services.registered.lock().unwrap() = ours;
    let mut w = start(System::Windows, memory, services);
    w.until(LocalState::KeyUnavailable);
    w.idle();
    let rules = &w.rt.state.data.approval_keys.registration;
    assert!(
        rules.prepare_local_replace().is_none(),
        "it may have the key"
    );
    assert!(!w.services.asked_the_vault(), "{:?}", w.services.calls());
}

/// The person set up a keyring or Windows Hello after the vault made the
/// key: the registered key stays this computer's, and one question finds it.
#[test]
fn a_store_that_came_later_leaves_the_vaults_key_in_use() {
    let services = Services::default();
    services.held.store(true, Ordering::SeqCst);
    *services.registered.lock().unwrap() = Some(sample("key_fingerprint"));
    let mut w = start(System::Windows, MemoryStore::default(), services);
    w.until(LocalState::On);
    for _ in 0..3 {
        w.rt.update(|s, _| check_again(s));
        w.idle();
    }
    assert_eq!(w.state(), Some(LocalState::On));
    let asked = w.services.calls().iter().filter(|op| **op == HOLDS).count();
    assert_eq!(asked, 1, "one question for one registration");
    assert!(!w.services.calls().contains(&"fleet.desktop_key_register"));
}

/// Set up again on this computer's row, as its press starts it.
fn set_up_again(s: &mut App) {
    let which = s.windows.first_id();
    let rules = &s.data.approval_keys.registration;
    let prepared = rules.prepare_local_replace().expect("Set up again");
    assert!(super::super::presence_ui::authorize(
        s,
        which,
        "row",
        &prepared.operation(),
        Press::Direct
    ));
    let now = crate::gate::now(s);
    let keys = &mut s.data.approval_keys;
    let gate = &mut s.windows.get_mut(which).gate;
    let action = keys.registration.start_local(prepared, gate, now).unwrap();
    keys.plan_local(Some(action));
}

/// A computer with a store whose key is gone: Set up again makes one key and
/// registers it over the old one in one call, with nothing removed, and the
/// vault is told of it as after a first set-up.
#[test]
fn set_up_again_with_a_store_registers_the_new_key_over_the_old_one() {
    let services = Services::default();
    *services.registered.lock().unwrap() = Some("ab".repeat(32));
    let mut w = start(System::Windows, MemoryStore::default(), services);
    w.until(LocalState::KeyGone);
    w.idle();
    let from = w.services.calls().len();
    let _ = crate::gate::take_authorized();
    w.rt.update(|s, _| set_up_again(s));
    w.until(LocalState::On);
    w.idle();
    assert_eq!(
        w.services.since(from),
        [
            STATUS,
            "callosum.local_approval_key_register",
            STATUS,
            "fleet.desktop_key_register",
        ]
    );
    assert_eq!(crate::gate::take_authorized().len(), 1, "one press");
    let made = w.rt.state.data.approval_keys.test_fingerprint();
    assert_eq!(*w.services.registered.lock().unwrap(), Some(made));
}

/// A key from a keyring that is gone: Set up again removes exactly that one
/// and has the vault make the new one.
#[test]
fn set_up_again_replaces_a_key_nobody_here_has() {
    let services = Services::default();
    *services.registered.lock().unwrap() = Some("ab".repeat(32));
    let mut w = start(System::Linux, no_store(), services);
    w.until(LocalState::DifferentKey);
    w.idle();
    let from = w.services.calls().len();
    w.rt.update(|s, _| set_up_again(s));
    w.until(LocalState::On);
    w.idle();
    assert_eq!(
        w.services.since(from),
        [
            STATUS,
            "callosum.local_approval_key_remove",
            STATUS,
            "approver.key_create",
            STATUS,
            HOLDS,
        ]
    );
}
