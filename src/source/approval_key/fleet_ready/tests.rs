//! A paired computer's fleet card shown waiting on nothing but this
//! desktop's readiness there. Test VM serves the recorded cards over its
//! own link, as its approvals watch delivers them, and answers each status
//! read (`callosum.consent_key_status`) with a synthetic reply in the shape
//! Connected Devices records (`desktop-approver-v2.3`,
//! `revouch.status_before`), naming this test's pairing, device and
//! approval key. Each test here shows which status reads the card asks for,
//! and what the answer that counts for it shows on the card; nothing here
//! is signed, and the only answer sent is a Decline a test presses.
//! [`setup`] goes on from a card Test VM holds no key for, through the
//! set-up its step starts, to what the card may do after; [`changes`] shows
//! what stops a pressed Allow before it is sent, and what Test VM's Approvals
//! may still say of one it can't know was withdrawn; [`naming`] has the app
//! learn Test VM's name while the card is open; [`smallest`] draws the
//! card's readiness in the smallest window. Every test sets for itself
//! whether the app answers fleet cards: on, but for the one that shows what
//! it is like off (`switched_for_tests`).

mod changes;
mod naming;
mod setup;
mod smallest;

use std::cell::Cell;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use alfonso_approval_key::{CheckOutcome, GuardKind, KeyForm, memory::MemoryStore};
use alfonso_core::approval_registration::{KeyFailure, Keys, Slot};
use alfonso_core::fleet_secret_card::{allow_for_tests, switched_for_tests};
use alfonso_core::gate::{Gate, Operation};
use alfonso_core::panes::approval_key::{self as words, System};
use alfonso_core::wire::computers::{Candidate, Candidates, Inventory};
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedSender;

use super::super::{TEST_DEVICE_FINGERPRINT, TEST_DEVICE_KEY, store};
use crate::dialog::one_holder::By;
use crate::panes::ask_dialog;
use crate::screen_tests::{click, rect_of, window_of};
use crate::shown::Shown;
use crate::source::Live;
use crate::source::desktop_account::AccountKey;
use crate::source::reach::fake::Recorder;
use crate::state::{App, WindowId};

/// The fingerprint that serves Test VM's list: the vault member the served
/// cards name.
const F: &str = "11111111111111111111111111111111";
/// Test VM's box id: the machine the served cards name.
const M: &str = "22222222222222222222222222222222";
const PAIRING: &str = "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0:7";
const STATUS: &str = "callosum.consent_key_status";
const WATCH: &str = "consent.watch_pending";
const LIST: &str = "consent.list_pending";
const ANSWER: &str = "consent.answer";
const CARD: &str = "el_1";
const TEST_VM: &str = "Test VM";
/// This computer's name, as the Computers list gives it.
const HERE: &str = "Workbench";
/// When the recorded cards were filed, and the clock a minute later.
const FILED: i64 = 1_700_000_000_000;
const AT: i64 = FILED + 60_000;

/// Test VM's static key, as its Connected Devices names it.
fn static_key() -> String {
    "ab".repeat(32)
}

fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

/// The recorded card in `raw`, under id `id`, `edit`ed.
fn served(raw: &str, id: &str, edit: impl FnOnce(&mut Value)) -> Value {
    let frame: Value = serde_json::from_str(raw).unwrap();
    let mut record = frame["reply"]["result"].clone();
    record["elicitationId"] = json!(id);
    edit(&mut record);
    record
}

/// The recorded v4 card, filed for the Alfonso agent called Cedar, under id
/// `id`.
fn v4(id: &str) -> Value {
    served(
        include_str!("../../../../fixtures/secret-use-fleet-statements-v1.9/v4-get.json"),
        id,
        |_| {},
    )
}

/// What Connected Devices on Test VM answers when it holds `key` for this
/// desktop's pairing, counting for fleet records since the cards were
/// filed, `edit`ed.
fn registered(key: &str, edit: impl FnOnce(&mut Value)) -> Vec<u8> {
    let mut reply = json!({
        "state": "registered",
        "computer": static_key(),
        "device_fingerprint": TEST_DEVICE_FINGERPRINT,
        "pairing_id": PAIRING,
        "fingerprint": key,
        "fleet_records": true,
        "fleet_since_ms": FILED,
    });
    edit(&mut reply);
    bytes(&reply)
}

/// The same, after the computer that vouched for the key lost the right to
/// confirm desktops.
fn lost(key: &str) -> Vec<u8> {
    registered(key, |reply| {
        reply["fleet_records"] = json!(false);
        reply["fleet_since_ms"] = Value::Null;
    })
}

/// What Connected Devices on Test VM answers when it holds no key for the
/// device `device` on this desktop's pairing.
fn none_for(device: &str) -> Vec<u8> {
    bytes(&json!({
        "state": "none",
        "computer": static_key(),
        "device_fingerprint": device,
        "pairing_id": PAIRING,
    }))
}

/// The window a test starts: its size, and the names the Computers list
/// gives Test VM (empty while it gives none) and this computer, and what
/// the Fonso the cards name is called, while the fleet lists it.
struct Named {
    size: (f32, f32),
    there: &'static str,
    here: &'static str,
    fonso: Option<&'static str>,
}

impl Default for Named {
    fn default() -> Self {
        Self {
            size: (1400., 1000.),
            there: TEST_VM,
            here: HERE,
            fonso: None,
        }
    }
}

/// This computer's check of the person, held open until the test answers
/// it.
struct Check {
    asked: Arc<Mutex<usize>>,
    answer: std::sync::mpsc::Sender<CheckOutcome>,
}

impl Check {
    fn asked(&self) -> usize {
        *self.asked.lock().unwrap()
    }

    fn answer(&self, outcome: CheckOutcome) {
        self.answer.send(outcome).unwrap();
    }
}

/// Test VM, serving its list over its link, and a window paired with it a
/// minute after the cards were filed, its approval key in a store in
/// memory.
struct Filed {
    rt: Runtime<App>,
    vm: Arc<Recorder>,
    /// Test VM's approvals watch, open until a test drops it.
    watch: Option<UnboundedSender<Vec<u8>>>,
    /// This desktop's approval key's fingerprint.
    key: String,
    /// How often a control was clicked, so no two clicks make a double one.
    clicks: usize,
    /// How many changes were handed to the window, taken yet or not.
    arrivals: Arc<AtomicUsize>,
}

impl Filed {
    /// Test VM listing `records`, its status replies set by `prepare`, which
    /// is given this desktop's approval key's fingerprint and may hold a
    /// reply back before the window starts.
    fn start<T>(records: Vec<Value>, prepare: impl FnOnce(&str, &Recorder) -> T) -> (Self, T) {
        Self::start_as(Named::default(), records, prepare)
    }

    /// The same, in the window `named`.
    fn start_as<T>(
        named: Named,
        records: Vec<Value>,
        prepare: impl FnOnce(&str, &Recorder) -> T,
    ) -> (Self, T) {
        let memory = MemoryStore::default();
        let opened = memory.open(KeyForm::P256, GuardKind::BiometryOrPassword);
        opened.make_approval_if_absent(&store::slot()).unwrap();
        opened.make_deposit_if_absent(&store::slot()).unwrap();
        let opener = store::Opener::Memory(memory, KeyForm::P256, GuardKind::BiometryOrPassword);
        let (found, _) = store::look(&store::Store::default(), &opener);
        let Slot::Found(approval) = found.approval else {
            panic!("the approval key in memory");
        };
        let key = hex::encode(approval.fingerprint());
        let vm = Recorder::new();
        let events = vm.live_events(WATCH);
        events.send(bytes(&json!({"type": "reread"}))).unwrap();
        vm.reply(LIST, bytes(&json!({"result": {"records": records}})))
            .reply(ANSWER, bytes(&json!({"result": {"ok": true}})));
        let prepared = prepare(&key, &vm);
        let link = vm.link();
        let mut rt = window_of(named.size);
        let arrivals = Arc::new(AtomicUsize::new(0));
        let arrived = arrivals.clone();
        rt.update(move |s, _| {
            *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
            s.test_clock = Some(Rc::new(Cell::new(AT)));
            s.model.now = AT;
            s.panes.computers.account.key_for_test =
                Some(AccountKey::Known(hex::encode(TEST_DEVICE_KEY)));
            let keys = &mut s.data.approval_keys;
            keys.system = System::Mac;
            keys.opener = opener;
            keys.test_look();
            s.data
                .links
                .stand_in_entries(&[(F, Some(M))], [(F.to_owned(), Some(link))]);
            if let Some(name) = named.fonso {
                let fonso = json!({
                    "agentId": "agent-A", "displayName": name, "tag": "CDR", "labels": [],
                    "role": "head",
                    "workspace": {"id": "wk-orchard", "name": "Orchard"},
                    "project": {"id": "pj-release", "name": "release-notes",
                                "canonicalRoot": "/Users/ada/release-notes"},
                });
                let fonso = serde_json::from_value(fonso).expect("the Fonso's identity");
                s.data.fleet.agents.insert("agent-A".into(), fonso);
            }
            s.data.computers.read = Some(Ok(listed_as(named.there)));
            s.data.computers.inventory = Some(Inventory {
                fingerprint: None,
                name: Some(named.here.into()),
                devices: Vec::new(),
                unpaired_hub: None,
                local_network_refused: false,
                ..Inventory::default()
            });
            // Without a link the page for no connection takes the whole
            // window after two seconds of its clock.
            *s.data.link = alfonso_core::wire::Link::Connected {
                modules: 2,
                ready: 2,
            };
            *s.live = Some(Live::for_avatar_benchmark(Arc::new(move || {
                arrived.fetch_add(1, Ordering::SeqCst);
            })));
        });
        let filed = Self {
            rt,
            vm,
            watch: Some(events),
            key,
            clicks: 0,
            arrivals,
        };
        (filed, prepared)
    }

    /// Test VM listing the recorded v4 card alone, answering every status
    /// read with what `reply` makes of this desktop's approval key.
    fn v4(reply: impl FnOnce(&str) -> Vec<u8>) -> Self {
        Self::start(vec![v4(CARD)], |key, vm| {
            vm.reply(STATUS, reply(key));
        })
        .0
    }

    fn state(&self) -> &App {
        &self.rt.state
    }

    /// Draws frames until `ready` holds, for at most ten seconds.
    #[track_caller]
    fn until(&mut self, what: &str, ready: impl Fn(&Runtime<App>) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            self.rt.frame(0.);
            if ready(&self.rt) {
                return;
            }
            assert!(Instant::now() < deadline, "never saw {what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Draws frames for a while, so anything that would go out has gone.
    fn idle(&mut self) {
        for _ in 0..30 {
            self.rt.frame(0.);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Waits for card `id` to be served and listed.
    fn served(&mut self, id: &str) {
        self.until("the card served by Test VM's watch", |rt| {
            rt.state.model.asks.iter().any(|ask| ask.id == id)
                && rt.state.data.approvals.fleet_paired_served(id).is_some()
        });
    }

    /// Opens card `id` in the first window, once it is served.
    fn open(&mut self, id: &str) {
        self.served(id);
        self.rt
            .update(|s, tx| assert!(ask_dialog::open(s, By::Press(tx), id)));
    }

    /// Opens card `id` in a second window called `name`, on screen but
    /// never drawn, once it is served.
    fn open_in(&mut self, name: &'static str, id: &str) -> WindowId {
        self.served(id);
        let mut opened = None;
        self.rt.update(|s, _| {
            s.open_test_window(name);
            let which = s.windows.id_of(Some(name));
            let now = crate::gate::now(s);
            let window = s.windows.get_mut(which);
            window.on_screen = true;
            *window.gate = Gate::settled(now);
            assert!(ask_dialog::open(s, By::Itself(which), id));
            opened = Some(which);
        });
        opened.unwrap()
    }

    fn first(&self) -> WindowId {
        self.state().windows.first_id()
    }

    /// Holds this computer's check of the person open until the test
    /// answers it.
    fn check(&mut self) -> Check {
        let asked = Arc::new(Mutex::new(0));
        let (answer, answers) = std::sync::mpsc::channel();
        let answers = Mutex::new(answers);
        let seen = asked.clone();
        self.rt.update(move |s, _| {
            s.data.approval_keys.store.check_in_memory = Some(Arc::new(move |_| {
                *seen.lock().unwrap() += 1;
                // A test that ends without answering declines.
                answers
                    .lock()
                    .unwrap()
                    .recv()
                    .unwrap_or(CheckOutcome::CancelledOrDeclined)
            }));
        });
        Check { asked, answer }
    }

    /// Test VM answers every status read from now on with `reply`.
    fn status_is(&self, reply: &[u8]) {
        self.vm.replace_reply_when(STATUS, json!({}), reply);
    }

    /// Asks Test VM again what it holds, as its row opening in the
    /// Computers page does, and waits for the answer.
    fn read_again(&mut self) {
        let answered = self.vm.answered(STATUS);
        self.want_a_read();
        let vm = self.vm.clone();
        self.until("the status read again", |_| vm.answered(STATUS) > answered);
        self.idle();
    }

    /// Wants one more status read of Test VM, as its row opening does.
    fn want_a_read(&mut self) {
        self.rt.update(|s, _| {
            let keys = &mut s.data.approval_keys;
            keys.computers.get_mut(F).expect("Test VM known").wanted = true;
        });
    }

    /// Waits for Allow drawn in the first window, and forgets what the gate
    /// passed before.
    fn allow_drawn(&mut self, what: &str) {
        self.until(what, |rt| {
            ask_dialog::test_paired_allow_drawn(&rt.state, rt.state.windows.first_id()).is_some()
        });
        self.idle();
        let _ = crate::gate::take_authorized();
    }

    /// Clicks the drawn Allow once, as its one press counts, and waits for
    /// this computer's check of the person.
    fn press_allow(&mut self, check: &Check) {
        let asked = check.asked();
        self.click("option-1");
        self.until("the check of the person", |_| check.asked() == asked + 1);
    }

    /// Presses the drawn Allow once and approves the check: one signed
    /// Allow goes to Test VM, and nothing beside it.
    fn allows_once(&mut self, check: &Check, what: &str) {
        let before = answers(&self.vm).len();
        let _ = crate::gate::take_authorized();
        self.press_allow(check);
        check.answer(CheckOutcome::Approved);
        let vm = self.vm.clone();
        self.until(what, |_| answers(&vm).len() > before);
        self.idle();
        let sent = answers(&self.vm);
        assert_eq!(sent.len(), before + 1, "{what}: {sent:?}");
        assert_eq!(sent[before]["choiceId"], "allow", "{what}");
        assert_eq!(sent[before]["elicitationId"], CARD, "{what}");
        for member in ["envelope_b64url", "signature_b64url"] {
            assert!(
                sent[before][member].as_str().is_some_and(|m| !m.is_empty()),
                "{what}: no {member}"
            );
        }
        let spent = crate::gate::take_authorized();
        assert!(
            spent.len() == 1
                && spent[0].kind == "fleet_secret_card.allow"
                && spent[0].choice.starts_with("64:"),
            "{what}: {spent:?}"
        );
    }

    /// Holds the pointer down on the control drawn as `key`, away from
    /// where the last click was.
    fn hold(&mut self, key: &str) {
        let [x, y, width, height] =
            rect_of(&self.rt, key).unwrap_or_else(|| panic!("{key} not drawn"));
        let (x, y) = (x + width / 2. + 28., y + height / 2.);
        self.rt.pointer_move(x, y);
        self.rt.pointer_down(x, y);
        self.rt.frame(0.);
    }

    /// Lets the held pointer go over the control drawn as `key` now.
    fn let_go_over(&mut self, key: &str) {
        let [x, y, width, height] =
            rect_of(&self.rt, key).unwrap_or_else(|| panic!("{key} not drawn"));
        let (x, y) = (x + width / 2. + 28., y + height / 2.);
        self.rt.pointer_move(x, y);
        self.rt.pointer_up(x, y);
        self.idle();
    }

    /// The Computers list, read again, calls Test VM `name`, and the open
    /// card says so.
    fn called(&mut self, name: &'static str) {
        self.rt.update(move |s, _| {
            let live = Shown::peek(&s.live).as_ref().expect("a live window");
            live.out
                .change(move |data| data.computers.read = Some(Ok(listed_as(name))));
        });
        self.until("the new name on the card", |rt| drawn(rt, name));
        self.idle();
    }

    /// Waits, drawing no frame, until something more was handed to the
    /// window than the `before` changes it had.
    fn queued_after(&self, before: usize, what: &str) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while self.arrivals.load(Ordering::SeqCst) == before {
            assert!(Instant::now() < deadline, "never saw {what}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// How often Test VM was asked about this desktop's approval key.
    fn status_reads(&self) -> usize {
        status_reads(&self.vm)
    }

    /// Clicks the control drawn as `key`, a few points from where the last
    /// click was.
    fn click(&mut self, key: &str) {
        let [x, y, width, height] =
            rect_of(&self.rt, key).unwrap_or_else(|| panic!("{key} not drawn"));
        let dx = if self.clicks.is_multiple_of(2) {
            0.
        } else {
            14.
        };
        self.clicks += 1;
        click(&mut self.rt, [x + dx, y, width, height]);
        self.idle();
    }

    /// Presses option `index` of the open card twice by pointer: the first
    /// press readies it, the second acts.
    fn press(&mut self, index: usize) {
        let key = format!("option-{}", index + 1);
        self.click(&key);
        self.click(&key);
    }

    /// Presses the number key `digit` twice.
    fn number_key(&mut self, digit: &str) {
        for _ in 0..2 {
            self.rt.key(KeyEvent {
                key: Key::Text(digit.into()),
                mods: Mods::default(),
            });
            self.idle();
        }
    }

    /// Whether a window offers the card's signed Allow: the first as it was
    /// drawn, any other as a draw would offer it now.
    fn allow_offered(&self, which: WindowId) -> bool {
        let s = self.state();
        if which == self.first() {
            ask_dialog::test_paired_allow_drawn(s, which).is_some()
        } else {
            ask_dialog::test_paired_allow_review(s, which).is_some()
        }
    }

    /// Whether `words` are drawn anywhere in the first window.
    fn drawn(&self, words: &str) -> bool {
        drawn(&self.rt, words)
    }

    /// Whether the card shows any word about this desktop's readiness on
    /// Test VM, or the step that sets it up.
    fn readiness_shown(&self) -> bool {
        [
            words::SET_UP_APPROVALS,
            &words::filed_before_ready(TEST_VM),
            "add approval keys",
            "set up to approve on",
        ]
        .into_iter()
        .any(|line| self.drawn(line))
    }

    /// The card's one Decline, pressed fresh, goes to Test VM alone,
    /// unsigned, with both fleet features.
    fn declines_unsigned(&mut self) {
        let _ = crate::gate::take_authorized();
        self.press(1);
        let vm = self.vm.clone();
        self.until("the decline sent to Test VM", |_| !answers(&vm).is_empty());
        assert_eq!(
            answers(&self.vm),
            [json!({
                "choiceId": "decline",
                "clientFeatures": ["secret-use-approval", "secret-use-envelope"],
                "elicitationId": CARD,
            })],
            "one unsigned Decline with both fleet features"
        );
        let spent = crate::gate::take_authorized();
        assert!(
            spent
                .iter()
                .all(|operation| operation.kind == "ask.answer" && operation.choice == "Decline"),
            "{spent:?}"
        );
    }
}

/// The Computers list with Test VM on it, called `name`.
fn listed_as(name: &str) -> Candidates {
    Candidates {
        registry: "synced".into(),
        devices: vec![Candidate {
            fingerprint: F.into(),
            name: name.into(),
            platform: "macos".into(),
            state: "paired".into(),
            online: None,
            last_seen_ms: None,
        }],
        automatic_shares: None,
    }
}

/// A press that found its review out of date spent one Allow operation of
/// its own, naming no envelope's digest.
fn spent_without_digest(spent: &[Operation], what: &str) {
    assert!(
        spent.len() == 1
            && spent[0].kind == "fleet_secret_card.allow"
            && spent[0].choice.starts_with("1:05:allow"),
        "{what}: {spent:?}"
    );
}

/// How often `vm` was asked about this desktop's approval key.
fn status_reads(vm: &Recorder) -> usize {
    vm.asked()
        .iter()
        .filter(|asked| asked.method == STATUS)
        .count()
}

/// The answers `vm` was sent, each as its parameters.
fn answers(vm: &Recorder) -> Vec<Value> {
    vm.asked()
        .into_iter()
        .filter(|asked| asked.write && asked.method == ANSWER)
        .map(|asked| asked.params)
        .collect()
}

/// Whether `words` are drawn anywhere in the window.
fn drawn(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements().iter().any(|node| {
        !node.exiting
            && node
                .text
                .as_deref()
                .is_some_and(|text| text.contains(words))
    })
}

/// The card shown, and the read it asks for answered: it asked Test VM
/// once more than its link does, and shows the outcome.
fn shown_and_answered(f: &mut Filed) {
    f.open(CARD);
    let vm = f.vm.clone();
    f.until("the card's own status read answered", |_| {
        vm.answered(STATUS) >= 2
    });
    f.idle();
    assert_eq!(f.status_reads(), 2, "the link's read and the card's");
}

/// The card shown, and Test VM's answer to the read it asked for counts for
/// nothing this desktop can act on or name: no Allow, no new words and no
/// setup step on the card, and a fresh Decline goes unsigned.
fn nothing_new(f: &mut Filed, what: &str) {
    shown_and_answered(f);
    assert_no_allow(f, what);
    f.declines_unsigned();
}

fn assert_no_allow(f: &mut Filed, what: &str) {
    assert!(!f.allow_offered(f.first()), "{what}: Allow offered");
    assert!(!f.readiness_shown(), "{what}: readiness shown");
    let _ = crate::gate::take_authorized();
    f.number_key("1");
    assert!(
        crate::gate::take_authorized().is_empty(),
        "{what}: a forced press spent an operation"
    );
    assert!(answers(&f.vm).is_empty(), "{what}: a forced press sent");
}

/// With the app's answers to fleet cards switched off, a served card asks
/// Test VM nothing beyond the read its link makes anyway, offers no Allow
/// and shows nothing of readiness, and a forced press sends nothing.
/// On, the same card asks once more, over the link that served it, and Test
/// VM's answer offers Allow. Either way nothing is written to Test VM, and
/// nothing but its watches, its list and its status is read there.
#[test]
fn the_switch_off_asks_nothing_for_a_card_and_on_asks_once_over_its_link() {
    for on in [false, true] {
        let _set = switched_for_tests(on);
        let mut f = Filed::v4(|key| registered(key, |_| {}));
        f.open(CARD);
        let vm = f.vm.clone();
        f.until("the link's own status read answered", |_| {
            vm.answered(STATUS) >= 1
        });
        if on {
            f.until("Allow offered", |rt| {
                ask_dialog::test_paired_allow_drawn(&rt.state, rt.state.windows.first_id())
                    .is_some()
            });
        }
        f.idle();
        assert_eq!(f.status_reads(), if on { 2 } else { 1 }, "on: {on}");
        assert_eq!(f.allow_offered(f.first()), on);
        assert!(!f.readiness_shown(), "on: {on}");
        if !on {
            f.number_key("1");
            assert!(answers(&f.vm).is_empty(), "a forced Allow was sent");
        }
        for asked in f.vm.asked() {
            assert!(!asked.write, "on: {on}: wrote {}", asked.method);
            assert!(
                asked.watch || [LIST, STATUS].contains(&asked.method.as_str()),
                "on: {on}: asked {}",
                asked.method
            );
        }
    }
}

/// The link's own status read is held back until the card is listed and
/// shown in two windows; Test VM then answers it that the key counts. That
/// answer says nothing about the card: the one read it asks for goes after
/// it, once, for both windows, and says the computer that vouched for the
/// key lost its right. Allow is never offered, in either window, at any
/// frame.
#[test]
fn a_read_sent_before_the_listing_never_offers_allow_and_one_follow_up_goes_for_two_windows() {
    let _on = allow_for_tests();
    let (mut f, release) = Filed::start(vec![v4(CARD)], |key, vm| {
        vm.reply(STATUS, registered(key, |_| {}));
        vm.pause_reply(STATUS)
    });
    let vm = f.vm.clone();
    f.until("the link's own status read sent", |_| {
        status_reads(&vm) == 1
    });
    f.open(CARD);
    let other = f.open_in("second-fleet-window", CARD);
    f.idle();
    assert_eq!(f.status_reads(), 1, "a second read while the first is out");
    let later = lost(&f.key);
    f.vm.replace_reply_when(STATUS, json!({}), &later);
    let first = f.first();
    release.send(()).unwrap();
    let not_allowed = not_allowed_drawn();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !f.drawn(&not_allowed) {
        f.rt.frame(0.);
        assert!(
            !f.allow_offered(first) && !f.allow_offered(other),
            "Allow offered on a read sent before the listing"
        );
        assert!(
            Instant::now() < deadline,
            "never saw the follow-up's answer"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    f.idle();
    assert!(!f.allow_offered(first) && !f.allow_offered(other));
    assert_eq!(f.status_reads(), 2, "exactly one follow-up");
    assert_eq!(f.vm.answered(STATUS), 2);
}

/// A read the first card shown asks for is still out when two more cards
/// are shown in two more windows: it answers for the first card alone, and
/// one fresh read after it answers for both others.
#[test]
fn cards_shown_while_a_read_is_out_share_one_fresh_read_after_it() {
    let _on = allow_for_tests();
    let (mut f, ()) = Filed::start(vec![v4("el_1"), v4("el_2"), v4("el_3")], |key, vm| {
        vm.reply(STATUS, registered(key, |_| {}));
    });
    let vm = f.vm.clone();
    f.served("el_3");
    f.until("the link's own status read answered", |_| {
        vm.answered(STATUS) == 1
    });
    f.idle();
    assert_eq!(f.status_reads(), 1);
    let release = f.vm.pause_reply(STATUS);
    f.open("el_1");
    f.until("the first card's read sent", |_| status_reads(&vm) == 2);
    let second = f.open_in("second-fleet-window", "el_2");
    let third = f.open_in("third-fleet-window", "el_3");
    f.idle();
    assert_eq!(f.status_reads(), 2, "a read while one is out");
    assert!(!f.allow_offered(second) && !f.allow_offered(third));
    release.send(()).unwrap();
    f.until("Allow on the first card", |rt| {
        ask_dialog::test_paired_allow_drawn(&rt.state, rt.state.windows.first_id()).is_some()
    });
    f.until("one fresh read for the cards shown since", |_| {
        vm.answered(STATUS) == 3
    });
    f.idle();
    assert!(f.allow_offered(second) && f.allow_offered(third));
    assert_eq!(f.status_reads(), 3, "one fresh read for both");
}

/// Whatever Test VM says, here that it holds no key for this desktop, a
/// card naming no Fonso and a card with a second Decline wait on more than
/// readiness: neither asks for a status read, shows readiness words or a
/// setup step, or takes a forced press. The first still declines.
#[test]
fn a_card_naming_no_fonso_or_with_two_declines_shows_no_readiness_whatever_the_status() {
    let _on = allow_for_tests();
    let null_agent = served(
        include_str!(
            "../../../../fixtures/secret-use-fleet-statements-v1.9/null-agent-v4-get.json"
        ),
        CARD,
        |_| {},
    );
    let two_declines = served(
        include_str!("../../../../fixtures/secret-use-fleet-statements-v1.9/v4-get.json"),
        CARD,
        |record| {
            record["options"]
                .as_array_mut()
                .unwrap()
                .push(json!({"effect": "decline", "id": "decline", "label": "Decline"}))
        },
    );
    for (what, record, declines) in [
        ("naming no Fonso", null_agent, true),
        ("two declines", two_declines, false),
    ] {
        let (mut f, ()) = Filed::start(vec![record], |_, vm| {
            vm.reply(STATUS, none_for(TEST_DEVICE_FINGERPRINT));
        });
        f.open(CARD);
        let vm = f.vm.clone();
        f.until("the link's own status read answered", |_| {
            vm.answered(STATUS) >= 1
        });
        f.idle();
        assert_eq!(f.status_reads(), 1, "{what}: the card asked for a status");
        assert!(!f.readiness_shown(), "{what}: readiness shown");
        assert!(!f.allow_offered(f.first()), "{what}: Allow offered");
        let _ = crate::gate::take_authorized();
        f.number_key("1");
        assert!(
            crate::gate::take_authorized().is_empty(),
            "{what}: a forced press spent an operation"
        );
        if declines {
            f.declines_unsigned();
        } else {
            f.number_key("2");
            f.number_key("3");
            assert!(answers(&f.vm).is_empty(), "{what}: an answer went");
        }
    }
}

/// Test VM holds no approval key for this desktop's pairing there: the
/// card shows the Set up approvals step in Allow's place, with the words
/// approval cards say before setup. Pressed, the step spends only setup's
/// own operation and answers nothing; Allow is never offered, and a fresh
/// Decline still goes unsigned.
#[test]
fn no_key_there_for_this_pairing_offers_the_setup_step_which_answers_nothing() {
    let _on = allow_for_tests();
    let mut f = Filed::v4(|_| none_for(TEST_DEVICE_FINGERPRINT));
    f.open(CARD);
    f.until("the setup step", |rt| drawn(rt, words::SET_UP_APPROVALS));
    assert!(f.drawn(&format!(
        "This computer isn\u{2019}t set up to approve on {TEST_VM}."
    )));
    assert!(!f.allow_offered(f.first()));
    assert_eq!(f.status_reads(), 2, "the link's read and the card's");
    let _ = crate::gate::take_authorized();
    f.press(0);
    let spent = crate::gate::take_authorized();
    assert_eq!(
        spent
            .iter()
            .map(|operation| operation.kind)
            .collect::<Vec<_>>(),
        ["approval_key.setup"],
        "{spent:?}"
    );
    assert!(
        answers(&f.vm).is_empty(),
        "the setup step answered the card"
    );
    assert!(!f.allow_offered(f.first()));
    f.declines_unsigned();
}

/// Test VM says it holds no key for another device on the pairing: that
/// isn't this desktop's answer, so the card shows no setup step, says
/// nothing new, and a forced press where the step would stand starts no
/// setup.
#[test]
fn no_key_there_for_another_device_offers_no_setup_step() {
    let _on = allow_for_tests();
    let mut f = Filed::v4(|_| none_for("0123456789abcdef0123456789abcdef"));
    nothing_new(&mut f, "another device");
}

/// Test VM holds another key for this desktop, counting or lost: the card
/// offers no Allow and says nothing new, and the Computers row keeps saying
/// what it says of a key registered elsewhere.
#[test]
fn a_registration_naming_another_key_offers_nothing_whatever_it_says_of_fleet_records() {
    let _on = allow_for_tests();
    let other = "cd".repeat(32);
    for (what, reply) in [
        ("counting", registered(&other, |_| {})),
        ("lost", lost(&other)),
    ] {
        let mut f = Filed::v4(|_| reply);
        nothing_new(&mut f, what);
        assert_eq!(
            f.state().data.approval_keys.registration.permission(F),
            Some(alfonso_core::approval_registration::Permission::RegisteredElsewhere),
            "{what}"
        );
    }
}

/// Test VM holds this desktop's key, but for another device on the
/// pairing: not this desktop's registration.
#[test]
fn a_registration_for_another_device_offers_nothing() {
    let _on = allow_for_tests();
    let mut f = Filed::v4(|key| {
        registered(key, |reply| {
            reply["device_fingerprint"] = json!("0123456789abcdef0123456789abcdef")
        })
    });
    nothing_new(&mut f, "another device");
}

/// Test VM holds this desktop's key, but what it says of fleet records
/// proves nothing either way.
#[test]
fn this_desktops_registration_that_proves_nothing_offers_nothing() {
    let _on = allow_for_tests();
    let mut f = Filed::v4(|key| registered(key, |reply| reply["fleet_since_ms"] = Value::Null));
    nothing_new(&mut f, "unverified");
}

/// Test VM refuses the status read.
#[test]
fn a_refused_status_read_offers_nothing() {
    let _on = allow_for_tests();
    let (mut f, ()) = Filed::start(vec![v4(CARD)], |_, vm| {
        vm.refuse_when(
            STATUS,
            json!({}),
            br#"{"code":"consent_key_unavailable","message":"unavailable"}"#,
        );
    });
    nothing_new(&mut f, "refused");
}

/// Test VM's reply to the status read can't be read.
#[test]
fn a_malformed_status_reply_offers_nothing() {
    let _on = allow_for_tests();
    let mut f = Filed::v4(|_| bytes(&json!({"state": "registered", "computer": static_key()})));
    nothing_new(&mut f, "malformed");
}

/// Test VM holds this desktop's key, counting since the card was filed,
/// while the key store here shows `slot` where that key was: it can't be
/// matched with what Test VM holds.
fn key_here(slot: Slot<alfonso_core::approval_registration::ApprovalKey>, what: &str) {
    let _on = allow_for_tests();
    let mut f = Filed::v4(|key| registered(key, |_| {}));
    f.rt.update(move |s, _| {
        s.data.approval_keys.looked_at(
            Keys {
                approval: slot,
                deposit: Slot::Missing,
            },
            None,
        )
    });
    nothing_new(&mut f, what);
}

#[test]
fn no_approval_key_here_offers_nothing() {
    key_here(Slot::Missing, "missing key");
}

#[test]
fn a_key_store_this_computer_cant_open_offers_nothing() {
    use alfonso_approval_key::{KeyKind, memory::Failure};

    let _on = allow_for_tests();
    let mut f = Filed::v4(|key| registered(key, |_| {}));
    let store::Opener::Memory(memory, ..) = f.state().data.approval_keys.opener.clone() else {
        panic!("a memory key store")
    };
    let cannot_read = || {
        memory
            .fail_next(&store::slot(), KeyKind::Approval, Failure::FindUnavailable)
            .unwrap();
    };
    cannot_read();
    f.rt.update(|s, _| s.data.approval_keys.test_look());
    let before = f.state().data.approval_keys.looks_started;
    // Opening the card legitimately retries the lookup. The store is still
    // unavailable, so that retry also has to return a failed read.
    cannot_read();
    shown_and_answered(&mut f);
    f.until("the failed retry at opening", |rt| {
        let keys = &rt.state.data.approval_keys;
        keys.looks_started > before && !keys.key_lookup_pending()
    });
    assert_eq!(f.state().data.approval_keys.looks_started, before + 1);
    assert!(
        rect_of(&f.rt, "option-1").is_none(),
        "Allow drawn after the failed retry"
    );
    assert_no_allow(&mut f, "key store unavailable");

    f.rt.update(|s, tx| crate::windows::focus(s, false, tx));
    f.rt.update(|s, tx| crate::windows::focus(s, true, tx));
    f.until("Allow after the retry that can read the key", |rt| {
        ask_dialog::test_paired_allow_drawn(&rt.state, rt.state.windows.first_id()).is_some()
    });
    assert_eq!(f.state().data.approval_keys.looks_started, before + 2);
    assert!(
        answers(&f.vm).is_empty(),
        "looking at the store sends no answer"
    );
    f.declines_unsigned();
}

/// Why Test VM's cards can't be allowed here, as it is drawn: the command in
/// it is written as code, without the marks around it.
fn not_allowed_drawn() -> String {
    words::not_allowed(TEST_VM, HERE).replace('`', "")
}

/// Test VM holds this desktop's key for the pairing, but the computer that
/// vouched for it lost its right to confirm desktops: the card says so in
/// Connected Devices' own words, naming this computer as the Computers list
/// does, and offers only Decline. The card is the local-v2 sudo request: its
/// Computer and Issued by facts, and its question, name Test VM's route,
/// never this computer.
#[test]
fn a_lost_registration_shows_the_not_allowed_words_naming_this_computer() {
    let _on = allow_for_tests();
    let sudo = served(
        include_str!("../../../../fixtures/secret-use-fleet-statements-v1.9/local-v2-get.json"),
        CARD,
        |_| {},
    );
    let (mut f, ()) = Filed::start(vec![sudo], |key, vm| {
        vm.reply(STATUS, lost(key));
    });
    f.open(CARD);
    let not_allowed = not_allowed_drawn();
    f.until("the not-allowed words", |rt| drawn(rt, &not_allowed));
    assert!(!f.allow_offered(f.first()));
    assert!(!f.drawn(words::SET_UP_APPROVALS));
    assert!(f.drawn("Computer") && f.drawn("Issued by") && f.drawn("Study computer"));
    assert!(f.drawn(&format!("Use the sudo password on {TEST_VM}?")));
    assert!(!f.drawn("Use the sudo password on this computer?"));
    assert!(!f.drawn(&format!("Use the sudo password on {HERE}?")));
    f.declines_unsigned();
}

/// Test VM holds this desktop's key for the pairing, counting since a
/// millisecond after the card was filed: only Decline, with the line saying
/// why, and no other control.
#[test]
fn a_card_filed_before_the_key_counted_offers_only_decline_with_its_reason() {
    let _on = allow_for_tests();
    let mut f =
        Filed::v4(|key| registered(key, |reply| reply["fleet_since_ms"] = json!(FILED + 1)));
    f.open(CARD);
    let early = words::filed_before_ready(TEST_VM);
    f.until("the reason line", |rt| drawn(rt, &early));
    assert!(!f.allow_offered(f.first()));
    assert!(!f.drawn(words::SET_UP_APPROVALS));
    assert!(
        rect_of(&f.rt, "option-1").is_none(),
        "a control in Allow's place"
    );
    assert_eq!(f.status_reads(), 2);
    f.declines_unsigned();
}

/// Counting since the very millisecond the card was filed: Allow is
/// offered, with no readiness words.
#[test]
fn a_card_filed_the_millisecond_the_key_counted_offers_allow() {
    let _on = allow_for_tests();
    let mut f = Filed::v4(|key| registered(key, |_| {}));
    f.open(CARD);
    f.until("Allow offered", |rt| {
        ask_dialog::test_paired_allow_drawn(&rt.state, rt.state.windows.first_id()).is_some()
    });
    f.idle();
    assert!(!f.readiness_shown());
    assert!(answers(&f.vm).is_empty());
    assert_eq!(f.status_reads(), 2);
}
