//! The second key as the window's poll runs it: what is read, registered here
//! and brought to a paired computer, over which connection, and that none of
//! it goes before it may.

use alfonso_core::second_key::{FILE, Served};

use super::*;
use crate::source::approval_key::second_key::played::Services;
use crate::source::reach::fake::Recorder;

/// The clock of a window made by [`connected`].
const TEST_CLOCK: i64 = 1_800_000_000_000;
const READ: [&str; 2] = ["approver.tap_key_status", "callosum.local_tap_key_status"];
const REGISTER: &str = "callosum.local_tap_key_register";
const STATUS_THERE: &str = "callosum.tap_key_status";
const REGISTER_THERE: &str = "callosum.tap_key_register";
const PAIRING: &str = "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0:0";

/// This computer's services: the approval key registered here or not, and
/// everything about the second key.
struct Computer {
    first: Mutex<Option<String>>,
    second: Arc<Services>,
}

impl HereLink for Computer {
    fn epoch(&self) -> u64 {
        1
    }

    fn call(&self, step: Step, plan: LocalPlan, epoch: u64) -> Call<'_> {
        if matches!(step, Step::SecondKey | Step::VaultSign) {
            return self.second.call(step, plan, epoch);
        }
        let answer = match step {
            Step::Status => {
                let first = self.first.lock().unwrap().clone();
                first.as_deref().map_or_else(absent, registered)
            }
            Step::Vault => json!({"result": {"state": "registered"}}),
            other => panic!("{other:?} has no part in this"),
        };
        Box::pin(async move { Ok(serde_json::to_vec(&answer).unwrap()) })
    }
}

struct Pair {
    rt: Runtime<App>,
    here: Arc<Computer>,
    vm: Arc<Recorder>,
    first: String,
    _link: LinkControl,
}

/// The paired computer's answers: this desktop's approval key counts there
/// or isn't there, and no second key yet.
fn answers(vm: &Recorder, first: Option<&str>, second: Option<&str>) {
    let pairing = |state: &str, key: Option<&str>| {
        let mut said = json!({"state": state, "computer": "01".repeat(32),
            "device_fingerprint": TEST_DEVICE_FINGERPRINT, "pairing_id": PAIRING});
        if let Some(key) = key {
            said["fingerprint"] = json!(key);
        }
        said
    };
    let mut status = pairing(first.map_or("none", |_| "registered"), first);
    if first.is_some() {
        status["fleet_records"] = json!(true);
        status["fleet_since_ms"] = json!(1);
    }
    let body = |value: &Value| serde_json::to_vec(value).unwrap();
    vm.reply("callosum.consent_key_status", body(&status))
        .reply(STATUS_THERE, body(&pairing("none", None)));
    if let Some(second) = second {
        vm.reply(REGISTER_THERE, body(&pairing("registered", Some(second))));
    }
}

/// This computer with its approval key registered, paired with one whose
/// answers `answers` gives, both with services that know a second key.
fn pair(there: impl FnOnce(&Recorder, &str, &Services)) -> Pair {
    let (memory, first) = store(Kept::Found);
    let first = first.unwrap();
    let here = Arc::new(Computer {
        first: Mutex::new(Some(first.clone())),
        second: Services::new(first.clone(), 1),
    });
    let vm = Recorder::new();
    vm.events("callosum.presence_watch", Vec::new());
    there(&vm, &first, &here.second);
    vm.offer(&[Op::CallosumTapKeyStatus, Op::CallosumTapKeyRegister]);
    let (mut rt, link) = connected(System::Mac, memory, here.clone());
    let over = vm.link();
    rt.update(move |s, _| {
        s.data.approval_keys.device_for_test = Some(TEST_DEVICE_KEY);
        s.data
            .links
            .stand_in(&[(VM, "Test VM")], [(VM.to_owned(), Some(over))]);
        let both = Served {
            vault: true,
            devices: true,
        };
        s.data.approval_keys.second_key_served(1, both);
    });
    Pair {
        rt,
        here,
        vm,
        first,
        _link: link,
    }
}

impl Pair {
    #[track_caller]
    fn until(&mut self, what: &str, ready: impl Fn(&Pair) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !ready(self) {
            assert!(Instant::now() < deadline, "never {what}");
            self.rt.frame(0.);
            std::thread::sleep(Duration::from_millis(5));
        }
        for _ in 0..20 {
            self.rt.frame(0.);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// The person's yes at an everyday permission.
    fn yes(&mut self) {
        self.rt.update(|s, _| {
            let keys = &s.data.approval_keys;
            let first = keys.registration.signing_key().unwrap();
            let offer = keys.second.rules.offer(first.approval_key(), TEST_CLOCK);
            let offer = offer.expect("it can be set up");
            let made = keys_services(s).answer("approver.tap_key_create", &json!({}));
            let made = serde_json::to_vec(&made.unwrap()).unwrap();
            let statement = offer.statement(Ok(&made)).unwrap();
            let store::Opener::Memory(memory, ..) = &s.data.approval_keys.opener else {
                panic!("keys in memory");
            };
            let signature = store::test_vault_signature(memory, statement.text()).0;
            let registration = offer.registration_for_tests(statement, signature);
            s.register_second_key(registration);
        });
    }

    fn there(&self, method: &str) -> (usize, usize) {
        let asked = self.vm.asked();
        let asked = asked.iter().filter(|one| one.method == method);
        let (writes, reads): (Vec<_>, Vec<_>) = asked.partition(|one| one.write);
        (writes.len(), reads.len())
    }
}

fn keys_services(s: &App) -> Arc<Services> {
    s.data.approval_keys.second.played.clone().unwrap()
}

/// It is read at once, registered here and there once after the person's yes,
/// and kept on disk; a later start brings it where it is missing, unasked.
#[test]
fn after_one_yes_it_is_registered_here_and_brought_to_the_paired_computer() {
    let mut w = pair(|vm, first, second| answers(vm, Some(first), Some(&second.fingerprint())));
    let services = w.here.second.clone();
    let dir = std::env::temp_dir().join(format!("alfonso-second-key-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let kept = dir.clone();
    w.rt.update(move |s, _| {
        s.data.approval_keys.second.played = Some(services);
        s.data.approval_keys.load_second_key(&kept);
    });
    w.until("read there", |w| w.there(STATUS_THERE).1 > 0);
    let mut read = w.here.second.asked();
    read.sort_unstable();
    assert_eq!(read, READ);
    assert_eq!(w.there(STATUS_THERE), (0, 1), "a read goes as a read");
    assert_eq!(w.there(REGISTER_THERE), (0, 0), "nobody said yes yet");

    w.yes();
    w.until("registered there", |w| w.there(REGISTER_THERE).0 > 0);
    assert_eq!(
        w.here.second.asked(),
        ["approver.tap_key_create", REGISTER],
        "registered here once"
    );
    assert_eq!(
        w.there(REGISTER_THERE),
        (1, 0),
        "a change goes as a change, once"
    );
    let sent = w.vm.asked();
    let sent = sent
        .iter()
        .find(|one| one.method == REGISTER_THERE)
        .unwrap();
    let members: Vec<_> = sent.params.as_object().unwrap().keys().cloned().collect();
    assert_eq!(members, ["statement", "signature", "tap_key_signature"]);
    w.rt.update(|s, _| {
        let keys = &s.data.approval_keys;
        let first = keys.registration.signing_key().unwrap();
        let there = s.data.computer_bindings.get(VM).unwrap().number;
        let place = alfonso_core::second_key::Place::There(VM.to_owned());
        let rules = &keys.second.rules;
        assert!(rules.ready(first.approval_key(), &place, there).is_some());
    });
    w.until("saved", |_| dir.join(FILE).exists());

    // Turned off here: it ends, on disk as well.
    *w.here.first.lock().unwrap() = None;
    w.rt.update(|s, _| check_again(s));
    w.until("forgotten", |_| !dir.join(FILE).exists());
    assert!(w.rt.state.data.approval_keys.second.rules.kept().is_none());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A computer without this desktop's approval key, or one whose services
/// don't list the registration, hears nothing of the second key.
#[test]
fn a_computer_that_cant_take_it_is_never_asked() {
    let mut without = pair(|vm, _, _| answers(vm, None, None));
    let mut older = pair(|vm, first, _| answers(vm, Some(first), None));
    older.vm.offer(&[]);
    for w in [&mut without, &mut older] {
        let services = w.here.second.clone();
        w.rt.update(move |s, _| s.data.approval_keys.second.played = Some(services));
        w.until("read here", |w| {
            let keys = &w.rt.state.data.approval_keys;
            let first = keys.registration.signing_key();
            first.is_some_and(|first| {
                let first = first.approval_key();
                keys.second.rules.offer(first, TEST_CLOCK).is_some()
            })
        });
        w.yes();
        w.here.second.asked();
        w.until("registered here", |w| {
            let keys = &w.rt.state.data.approval_keys;
            let first = keys.registration.signing_key().unwrap();
            let here = alfonso_core::second_key::Place::Here;
            let rules = &keys.second.rules;
            rules.ready(first.approval_key(), &here, 1).is_some()
        });
        assert_eq!(w.there(STATUS_THERE), (0, 0), "{}", w.first);
        assert_eq!(w.there(REGISTER_THERE), (0, 0));
    }
}

#[test]
fn a_paired_cards_tap_key_waits_for_a_second_press_before_signing() {
    use crate::{dialog::one_holder::By, panes::ask_dialog, screen_tests};
    use alfonso_core::permission_sign::samples::cards;
    use alfonso_core::wire::consent::{self, Update};
    use rune::{Key, KeyEvent, Mods, PhysicalInput, PhysicalKeyCode};

    let mut w = pair(|vm, first, second| answers(vm, Some(first), Some(&second.fingerprint())));
    let services = w.here.second.clone();
    w.rt.update(move |s, _| s.data.approval_keys.second.played = Some(services));
    w.until("second key can be set up", |w| {
        let keys = &w.rt.state.data.approval_keys;
        keys.registration.signing_key().is_some_and(|first| {
            keys.second
                .rules
                .offer(first.approval_key(), TEST_CLOCK)
                .is_some()
        })
    });
    w.yes();
    w.until("second key registered there", |w| {
        w.there(REGISTER_THERE).0 == 1
    });

    let sent = Rc::new(std::cell::RefCell::new(Vec::new()));
    let wire = sent.clone();
    let card = consent::card(&cards::served(&cards::tapped("option"))).unwrap();
    let id = card.id.clone();
    w.rt.update(move |s, tx| {
        s.test_clock.as_ref().unwrap().set(cards::NOW);
        s.model.now = cards::NOW;
        s.data
            .approval_keys
            .shared_description(Some((1, HERE.into())));
        s.panes.ask_dialog.approval_wire = Some(Box::new(move |request| {
            wire.borrow_mut()
                .push(serde_json::from_slice::<Value>(request.body()).unwrap());
            None
        }));
        s.data.approvals.apply_there(VM, Update::All(vec![card]));
        s.model.asks = crate::source::model(&s.data, s.model.now).asks;
        assert!(ask_dialog::open(s, By::Press(tx), &id));
    });
    screen_tests::read_card(&mut w.rt);
    w.until("the paired lasting answer is offered", |w| {
        w.rt.elements()
            .iter()
            .any(|e| !e.exiting && e.key.as_deref() == Some("option-2") && e.focusable)
    });
    w.here.second.asked();
    let _ = crate::gate::take_authorized();
    let press = |rt: &mut Runtime<App>| {
        for pressed in [true, false] {
            rt.physical_key_input(
                PhysicalInput::Key {
                    key: PhysicalKeyCode::Digit2,
                    mods: Mods::default(),
                    text: None,
                    consumed_mods: Mods::default(),
                    pressed,
                    repeat: false,
                },
                KeyEvent::from(Key::Text("2".into())),
                Some('2'),
            );
            rt.frame(0.);
        }
    };
    press(&mut w.rt);
    assert!(sent.borrow().is_empty());
    assert!(w.here.second.asked().is_empty());
    assert!(crate::gate::take_authorized().is_empty());
    assert!(screen_tests::rect_of(&w.rt, "option-2-tag").is_some());
    press(&mut w.rt);
    w.until("one signed answer", |_| sent.borrow().len() == 1);
    assert_eq!(w.here.second.asked(), ["approver.tap_sign"]);
    assert_eq!(sent.borrow().len(), 1);
    assert_eq!(
        sent.borrow()[0]["params"]["grantSignatures"][0]["signer"],
        w.here.second.fingerprint()
    );
}
