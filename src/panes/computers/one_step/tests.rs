//! The one-step card in a window: a phone's row through each step Callosum
//! reports, each press through the input gate, and this app's own card.

use std::{cell::RefCell, collections::VecDeque, rc::Rc};

use alfonso_core::gate::Gate;
use alfonso_core::panes::computer_check::VERIFY_MID;
use alfonso_core::panes::computers::one_step::Offered;
use alfonso_core::wire::{
    Op,
    computers::{Candidate, Candidates, Device, DeviceEvent, Inventory},
};
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use crate::holder::pane_key;
use crate::screen_tests::{click, labelled, settle, top_of, window_of};
use crate::source::computer_actions::{Calls, Subscriptions, TestSubscription};
use crate::state::App;
use crate::views::Component;

mod this_app;

const PHONE: &str = "bd75a82b9957d6d043076dea52262635";
const VM: &str = "1a2b3c4d5e6f708192a3b4c5d6e7f801";
const LINUX: &str = "5e6f7a8b9c0d1e2f3a4b5c6d7e8f9a0b";
const BATCH: &str = "42424242424242424242424242424242";
const HERE: &str = "a94e3b17c0d258f671ab9e04d3c5620f";

type Answer = Option<Result<Vec<u8>, CallError>>;

/// Each call the window made, by operation, with its params.
#[derive(Clone, Default)]
struct Seen(Rc<RefCell<Vec<(Op, Value)>>>);

impl Seen {
    fn calls(&self, mut answer: impl FnMut(Op, &Value) -> Answer + 'static) -> Calls {
        let seen = self.clone();
        Box::new(move |op, body, _| {
            let body: Value = serde_json::from_slice(&body).unwrap();
            seen.0.borrow_mut().push((op, body["params"].clone()));
            answer(op, &body["params"])
        })
    }

    /// Each watch the window opens takes the next list of notices; the last
    /// one stays open.
    fn watches(&self, mut lists: VecDeque<Vec<Vec<u8>>>) -> Subscriptions {
        let seen = self.clone();
        Box::new(move |body| {
            let body: Value = serde_json::from_slice(&body).unwrap();
            seen.0
                .borrow_mut()
                .push((Op::CallosumRemotePairingBatchWatch, body["params"].clone()));
            let notices = lists.pop_front().unwrap_or_default();
            Ok(TestSubscription {
                notices: notices.into(),
                ends: !lists.is_empty(),
            })
        })
    }

    fn ops(&self) -> Vec<Op> {
        self.0.borrow().iter().map(|(op, _)| *op).collect()
    }

    fn params(&self, at: usize) -> Value {
        self.0.borrow()[at].1.clone()
    }
}

fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

fn device() -> Value {
    json!({"class": "phone", "fingerprint": PHONE, "name": "Ada’s iPhone"})
}

const KEYS: [&str; 2] = [
    "1010101010101010101010101010101010101010101010101010101010101010",
    "2020202020202020202020202020202020202020202020202020202020202020",
];

fn opened() -> Vec<u8> {
    bytes(&json!({
        "batch_id": BATCH,
        "device": device(),
        "targets": [
            {"target_key": KEYS[0], "name": "Test VM", "short_fp": &VM[..8]},
            {"target_key": KEYS[1], "name": "office-linux", "short_fp": &LINUX[..8]},
        ],
    }))
}

/// One state of the batch, with each computer's state word and code.
fn state(state: &str, outcome: Option<&str>, targets: [(&str, Option<&str>); 2]) -> Vec<u8> {
    let targets: Vec<Value> = [VM, LINUX]
        .iter()
        .zip(KEYS)
        .zip(targets)
        .map(|((fingerprint, key), (word, code))| {
            let mut target = json!({"fingerprint": fingerprint, "name": "sent by Callosum", "target_key": key, "state": word});
            if let Some(code) = code {
                target["code"] = json!(code);
            }
            target
        })
        .collect();
    let mut value = json!({
        "batch_id": BATCH,
        "device": device(),
        "state": state,
        "targets": targets,
    });
    if let Some(outcome) = outcome {
        value["outcome"] = json!(outcome);
    }
    bytes(&value)
}

fn answer(op: Op, _: &Value) -> Answer {
    Some(Ok(match op {
        Op::CallosumRemotePairingBatchOpen => opened(),
        _ => b"{}".to_vec(),
    }))
}

fn computer(fingerprint: &str, name: &str, platform: &str, class: &str) -> Device {
    Device {
        fingerprint: fingerprint.into(),
        name: Some(name.into()),
        platform: Some(platform.into()),
        class: class.into(),
        trust: None,
        tunnel: "established".into(),
        carrier: None,
        last_seen: None,
        shares: None,
        remote_pairing: None,
        vault_held: None,
        pairing_release_build: None,
        proof: None,
        hub_conflict: None,
        ..Device::default()
    }
}

fn readings(s: &mut App) {
    crate::pane_alone(s, Component::Computers);
    let candidate = |fingerprint: &str, name: &str, platform: &str| Candidate {
        fingerprint: fingerprint.into(),
        name: name.into(),
        platform: platform.into(),
        state: "paired".into(),
        online: None,
        last_seen_ms: None,
    };
    s.data.computers.apply_read(Ok((
        Candidates {
            registry: "synced".into(),
            automatic_shares: None,
            devices: vec![
                candidate(VM, "Test VM", "macos"),
                candidate(LINUX, "office-linux", "linux"),
            ],
        },
        vec![],
    )));
    s.data.computers.inventory = Some(Inventory {
        fingerprint: Some(HERE.into()),
        name: Some("mac-garden".into()),
        devices: vec![
            computer(VM, "Test VM", "macos", "computer"),
            computer(LINUX, "office-linux", "linux", "computer"),
            computer(PHONE, "Ada’s iPhone", "ios", "phone"),
        ],
        unpaired_hub: None,
        local_network_refused: false,
        ..Inventory::default()
    });
}

fn pane_id(rt: &Runtime<App>) -> u64 {
    rt.state
        .view()
        .root
        .panes()
        .into_iter()
        .find(|(_, component)| *component == Component::Computers)
        .unwrap()
        .0
}

/// A window with the phone's row open, the card offered, and the gate
/// settled. Each watch it opens takes the next of `watches`.
fn window(
    seen: &Seen,
    answer: impl FnMut(Op, &Value) -> Answer + 'static,
    watches: Vec<Vec<Vec<u8>>>,
) -> Runtime<App> {
    let mut rt = window_of((1220., 1100.));
    rt.update(|s, _| {
        readings(s);
        s.computer_call = Some(seen.calls(answer));
        s.computer_subscription = Some(seen.watches(watches.into()));
        s.panes.computers.one_step.offered = Offered {
            this_app: false,
            devices: true,
        };
    });
    rt.window_focus(true);
    let pane = pane_id(&rt);
    rt.update(|s, tx| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        super::super::put_away(s, tx.window_key(), pane, Some(PHONE.into()));
        s.windows
            .first_mut()
            .panes
            .computers
            .pick(pane, PHONE.into());
        tx.focus(pane_key(pane), false);
    });
    settle(&mut rt, 4);
    rt
}

fn key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 3);
}

fn letter(rt: &mut Runtime<App>, letter: &str) {
    key(rt, Key::Text(letter.into()));
}

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    top_of(rt, words).is_some()
}

fn row_summary(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| {
            e.key
                .as_deref()
                .is_some_and(|k| k.ends_with(&format!("-device-{PHONE}")))
        })
        .and_then(|e| e.label)
}

#[test]
fn a_phones_row_offers_the_card_and_p_opens_one_batch() {
    let seen = Seen::default();
    let mut rt = window(
        &seen,
        answer,
        vec![vec![state("confirming", None, [("waiting", None); 2])]],
    );
    assert!(shows(&rt, "Ada’s iPhone works only with mac-garden."));
    assert!(shows(
        &rt,
        "Pair it with your 2 other computers too. mac-garden confirms them all at once, and \
         your phone shows the list for you to accept."
    ));
    assert!(labelled(&rt, "Pair with your other computers").is_some());
    crate::gate::take_attempted();
    letter(&mut rt, "p");
    let attempts = crate::gate::take_attempted();
    assert_eq!(attempts.len(), 1);
    assert_eq!(attempts[0].kind, "callosum.remote_pairing_batch_open");
    assert_eq!(attempts[0].target, PHONE);
    assert_eq!(
        seen.ops(),
        [
            Op::CallosumRemotePairingBatchOpen,
            Op::CallosumRemotePairingBatchWatch
        ]
    );
    assert_eq!(seen.params(0), json!({ "device": PHONE }));
    assert_eq!(seen.params(1), json!({ "batch_id": BATCH }));
    // This computer asks; no code to compare shows anywhere.
    assert!(shows(&rt, "Verify it\u{2019}s you on mac-garden"));
    assert!(shows(
        &rt,
        &format!(
            "mac-garden asks you to {VERIFY_MID} once, for both computers. Nothing is sent to \
             them before that."
        )
    ));
    assert!(shows(&rt, "Test VM"));
    assert!(shows(&rt, "1a2b 3c4d"));
    assert!(shows(
        &rt,
        "Each computer gives Ada’s iPhone its standard phone access. Using the vault there \
         still waits until you verify it\u{2019}s you on that computer."
    ));
    // The names are this app's, never the ones Callosum sent.
    assert!(!shows(&rt, "sent by Callosum"));
    // Nothing is sent again: the pair button is gone and its key does nothing.
    letter(&mut rt, "p");
    assert_eq!(seen.ops().len(), 2);
    assert!(crate::gate::take_attempted().is_empty());
}

#[test]
fn the_phone_accepts_and_cancel_is_sent_once_through_the_gate() {
    let seen = Seen::default();
    let mut rt = window(
        &seen,
        answer,
        vec![vec![
            state("confirming", None, [("waiting", None); 2]),
            state("offered", None, [("waiting", None); 2]),
        ]],
    );
    letter(&mut rt, "p");
    assert!(shows(&rt, "Accept on Ada’s iPhone"));
    assert!(shows(
        &rt,
        "Your phone lists both computers. Tap Accept there to go on."
    ));
    assert!(
        row_summary(&rt).is_some_and(|label| label.ends_with("Phone · iOS · Pairing…")),
        "{:?}",
        row_summary(&rt)
    );
    crate::gate::take_attempted();
    letter(&mut rt, "c");
    let attempts = crate::gate::take_attempted();
    assert_eq!(attempts.len(), 1);
    assert_eq!(attempts[0].kind, "callosum.remote_pairing_batch_cancel");
    assert_eq!(attempts[0].target, BATCH);
    assert_eq!(seen.ops()[2], Op::CallosumRemotePairingBatchCancel);
    assert_eq!(seen.params(2), json!({ "batch_id": BATCH }));
    assert_eq!(seen.ops().len(), 3);
}

#[test]
fn some_werent_paired_and_each_says_why() {
    let seen = Seen::default();
    let mut rt = window(
        &seen,
        answer,
        vec![vec![
            state("pairing", None, [("granted", None), ("waiting", None)]),
            state(
                "ended",
                Some("completed"),
                [("granted", None), ("skipped", Some("fed_not_allowed"))],
            ),
        ]],
    );
    letter(&mut rt, "p");
    assert!(shows(&rt, "Ada’s iPhone is paired with 1 of 2 computers"));
    assert!(shows(
        &rt,
        "office-linux doesn’t let mac-garden add phones for it. On office-linux, turn on “Add \
         phones” for mac-garden in Computers, then try again."
    ));
    assert!(labelled(&rt, "Pair with your other computers").is_none());
    // Done puts the card away and sends nothing.
    key(&mut rt, Key::Enter);
    assert!(!shows(&rt, "Ada’s iPhone is paired with 1 of 2 computers"));
    assert!(shows(&rt, "Ada’s iPhone works only with mac-garden."));
    assert_eq!(seen.ops().len(), 2);
}

#[test]
fn all_paired_reads_as_done() {
    let seen = Seen::default();
    let mut rt = window(
        &seen,
        answer,
        vec![vec![state(
            "ended",
            Some("completed"),
            [("granted", None), ("granted", None)],
        )]],
    );
    letter(&mut rt, "p");
    assert!(shows(
        &rt,
        "Ada’s iPhone is paired with your 2 other computers"
    ));
    assert!(shows(
        &rt,
        "Its Fonsos on those computers now show on the phone."
    ));
    let done = labelled(&rt, "Done").expect("a Done button");
    click(&mut rt, done);
    settle(&mut rt, 3);
    assert!(!shows(
        &rt,
        "Ada’s iPhone is paired with your 2 other computers"
    ));
}

#[test]
fn a_declined_prompt_pairs_nothing_and_offers_the_button_again() {
    let seen = Seen::default();
    let mut rt = window(
        &seen,
        answer,
        vec![vec![state(
            "ended",
            Some("declined"),
            [("skipped", Some("fed_pairing_declined")); 2],
        )]],
    );
    letter(&mut rt, "p");
    assert!(shows(&rt, "Nothing was paired."));
    assert!(shows(
        &rt,
        "Verifying it’s you didn’t complete, so nothing went to your computers."
    ));
    assert!(labelled(&rt, "Pair with your other computers").is_some());
}

#[test]
fn a_typed_confirmation_is_a_refusal_and_nothing_is_sent_again() {
    let seen = Seen::default();
    let mut rt = window(
        &seen,
        |_, _| {
            Some(Err(CallError::Module(
                serde_json::from_value(json!({
                    "code": "fed_operator_typed_confirmation_required",
                    "message": "type yes",
                    "retryable": false,
                    "detail": {"summary": "Pair it?", "confirm": "61616161616161616161616161616161"},
                }))
                .unwrap(),
            )))
        },
        vec![],
    );
    letter(&mut rt, "p");
    assert!(shows(&rt, "Nothing was paired."));
    assert!(shows(
        &rt,
        &format!("mac-garden can’t ask you to {VERIFY_MID}, so nothing went to your computers.")
    ));
    // The confirmation token is never redeemed: one open, and no other call.
    assert_eq!(seen.ops(), [Op::CallosumRemotePairingBatchOpen]);
    assert_eq!(seen.params(0), json!({ "device": PHONE }));
}

#[test]
fn a_window_a_script_drives_sends_nothing() {
    let seen = Seen::default();
    let mut rt = window(&seen, answer, vec![]);
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    letter(&mut rt, "p");
    assert!(
        seen.ops().is_empty(),
        "the p key sent {:?} from a window a script drives",
        seen.ops()
    );
    // The button shows, can't be pressed, and a click on it sends nothing.
    assert!(labelled(&rt, "Pair with your other computers").is_none());
    let button = rt
        .elements()
        .into_iter()
        .find(|e| e.text.as_deref() == Some("Pair with your other computers") && !e.exiting)
        .map(|e| e.rect)
        .expect("the pair button's words");
    click(&mut rt, button);
    settle(&mut rt, 3);
    assert!(
        seen.ops().is_empty(),
        "a scripted press sent {:?}",
        seen.ops()
    );
    assert!(shows(&rt, "Ada’s iPhone works only with mac-garden."));
}

#[test]
fn a_linux_computer_and_a_phone_on_every_computer_offer_no_card() {
    let seen = Seen::default();
    let mut rt = window(&seen, answer, vec![]);
    rt.update(|s, _| s.panes.computers.one_step.offered = Offered::here(true));
    settle(&mut rt, 3);
    assert!(!shows(&rt, "Ada’s iPhone works only with mac-garden."));
    rt.update(|s, _| {
        s.panes.computers.one_step.offered = Offered::here(false);
        for device in &mut s.data.computers.inventory.as_mut().unwrap().devices {
            device.remote_pairing = Some(alfonso_core::wire::computers::RemotePairing {
                confirm_classes: vec!["phone".into()],
                confirmed_devices: vec![PHONE.into()],
                one_app: false,
            });
        }
    });
    settle(&mut rt, 3);
    assert!(!shows(&rt, "Ada’s iPhone works only with mac-garden."));
    letter(&mut rt, "p");
    assert!(seen.ops().is_empty());
}

#[test]
fn a_computer_that_is_left_out_stands_greyed_and_takes_no_part() {
    let seen = Seen::default();
    let mut rt = window(&seen, answer, vec![]);
    let words = "office-linux needs a newer CortexKit first";
    assert!(!shows(&rt, words), "an older service says nothing of it");
    let leave_out = |rt: &mut Runtime<App>, ids: &[&str]| {
        rt.update(|s, _| {
            let mut inventory = s.data.computers.inventory.clone().unwrap();
            for device in &mut inventory.devices {
                let out = ids.contains(&device.fingerprint.as_str());
                device.batch_left_out = out.then(|| "older_version".into());
            }
            s.data
                .computers
                .apply_devices(DeviceEvent::Snapshot(inventory));
        });
        settle(rt, 3);
    };
    leave_out(&mut rt, &[LINUX]);
    assert!(shows(&rt, words));
    assert!(labelled(&rt, "Pair with your other computers").is_some());
    leave_out(&mut rt, &[LINUX, VM]);
    assert!(shows(&rt, words));
    assert!(shows(&rt, "Test VM needs a newer CortexKit first"));
    assert!(labelled(&rt, "Pair with your other computers").is_none());
    letter(&mut rt, "p");
    assert!(
        seen.ops().is_empty(),
        "the key presses no button that isn't there"
    );
}
