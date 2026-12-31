//! Pairing this computer with another computer of the account, in that
//! computer's row, from Callosum's recorded replies: the open call and the
//! answers are played back through the window's call seam, and the watch's
//! notices are handed to the window as the live watch hands them.

use std::{cell::RefCell, rc::Rc, time::Duration};

use alfonso_core::gate::{Gate, Operation};
use alfonso_core::wire::{
    Op,
    computers::{self, Device, DeviceEvent, Share},
    pairing as wire,
};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::*;
use crate::source::computer_pairing;

mod replacement;

/// Build box's pairing id, as Callosum's recorded list of computers has it.
const BOX: &str = "02d449a31fbb267c8f352e9968a79e3e";
/// The pairing window Callosum's recorded open reply names.
const WINDOW: u64 = 4294967297;

type Answer = Option<Result<Vec<u8>, CallError>>;
type Seen = Rc<RefCell<Vec<(Op, Value, Option<Duration>)>>>;

fn case(id: &str) -> Value {
    let cases: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/computer-pairing-ops-v12/cases.json"
    ))
    .unwrap();
    cases["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["id"] == id)
        .unwrap_or_else(|| panic!("missing pairing case {id}"))
        .clone()
}

fn events(id: &str) -> Vec<Value> {
    case(id)["events"].as_array().unwrap().clone()
}

/// Callosum's recorded reply to each call, except "They match", whose
/// answer waits while the system's prompt asks the person.
fn recorded(op: Op) -> Answer {
    match op {
        Op::CallosumPairOpen => Some(Ok(serde_json::to_vec(
            &case("computer_open_success")["reply"],
        )
        .unwrap())),
        Op::CallosumPairCancel => Some(Ok(b"{}".to_vec())),
        _ => None,
    }
}

/// The Computers place from Callosum's recorded replies, in a window that
/// has settled, with Build box's row open. Every call is kept in `seen`
/// and answered by `answer`.
fn window(seen: &Seen, mut answer: impl FnMut(Op) -> Answer + 'static) -> Runtime<App> {
    let mut rt = window_of((1200., 1100.));
    let calls = Rc::clone(seen);
    rt.update(|s, _| {
        crate::live_computers_scene(s);
        // Eight seconds after the recorded window opened: its five minutes
        // have 4:52 left, and its code's two have 1:52.
        s.model.now = 4_000_000_008_000;
        s.computer_call = Some(Box::new(move |op, body, deadline| {
            let body = serde_json::from_slice(&body).unwrap();
            calls.borrow_mut().push((op, body, deadline));
            answer(op)
        }));
    });
    rt.window_focus(true);
    let pane = pane_id(&rt);
    rt.update(|s, tx| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        tx.focus(pane_key(pane), false);
    });
    settle(&mut rt, 3);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    assert_eq!(pick_label(&rt).as_deref(), Some("Build box"));
    rt
}

fn ops(seen: &Seen) -> Vec<Op> {
    seen.borrow().iter().map(|(op, ..)| *op).collect()
}

fn key(rt: &mut Runtime<App>, letter: &str) {
    press(rt, Key::Text(letter.into()));
    settle(rt, 2);
}

fn hit(rt: &mut Runtime<App>, label: &str) {
    let at = labelled(rt, label).unwrap_or_else(|| panic!("missing button {label}"));
    click(rt, at);
    settle(rt, 2);
}

/// Waits a few frames for `words` to show, as a whole line of text.
fn shown(rt: &mut Runtime<App>, words: &str) {
    for _ in 0..10 {
        if top_of(rt, words).is_some() {
            return;
        }
        settle(rt, 1);
    }
    panic!("missing {words}");
}

/// Hands the window one notice of the pairing's watch, as Callosum
/// recorded it, the way the live watch does.
fn notice(rt: &mut Runtime<App>, event: &Value) {
    rt.update(|s, _| receive_notice(s, event));
    settle(rt, 2);
}

fn receive_notice(s: &mut App, event: &Value) {
    let generation = s.data.computer_pairing.generation();
    let notice = wire::notice(&serde_json::to_vec(event).unwrap())
        .unwrap()
        .expect("a notice this app knows");
    computer_pairing::arrive_notice(&mut s.data, generation, Ok(notice));
}

fn operation(kind: &'static str, target: &str, choice: &str) -> Operation {
    Operation {
        kind,
        target: target.into(),
        choice: choice.into(),
    }
}

fn here(rt: &Runtime<App>) -> String {
    let inventory = rt.state.data.computers.inventory.as_ref().unwrap();
    inventory.fingerprint.clone().unwrap()
}

#[test]
fn pairing_shows_peer_still_paired_until_the_watch_clears_it() {
    const WORDS: &str = "Build box still has this computer as paired. \
                         Unpair this computer there, then pair again there.";
    let case = wire::fixtures::v17_case("watch_peer_still_paired");
    let events = case["events"].as_array().unwrap();

    let live_lines = |rt: &Runtime<App>| {
        rt.accessibility_tree()
            .nodes
            .into_iter()
            .filter_map(|(id, node)| {
                (node.label() == Some(WORDS) && node.live().is_some()).then_some((id, node.live()))
            })
            .collect::<Vec<_>>()
    };
    let seen = Seen::default();
    let mut rt = window(&seen, recorded);
    key(&mut rt, "p");
    notice(&mut rt, &events[0]);
    shown(&mut rt, "Waiting for Build box");
    assert!(top_of(&rt, WORDS).is_none());
    assert!(live_lines(&rt).is_empty());

    notice(&mut rt, &events[1]);
    shown(&mut rt, WORDS);
    assert!(top_of(&rt, "Waiting for Build box").unwrap() < top_of(&rt, WORDS).unwrap());
    let first = live_lines(&rt);
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].1, Some(rune::accesskit::Live::Polite));

    notice(&mut rt, &events[2]);
    shown(&mut rt, "Connecting to Build box\u{2026}");
    shown(&mut rt, WORDS);
    assert_eq!(live_lines(&rt), first, "the same live line stays in place");

    notice(&mut rt, &events[3]);
    shown(&mut rt, "Connecting to Build box\u{2026}");
    assert!(top_of(&rt, WORDS).is_none());
    assert!(live_lines(&rt).is_empty());

    notice(&mut rt, &events[4]);
    shown(&mut rt, "The time to pair ran out.");
    assert!(top_of(&rt, WORDS).is_none());
    assert!(live_lines(&rt).is_empty());
    assert_eq!(ops(&seen), [Op::CallosumPairOpen]);
}

/// Before a pairing, the row says what pairing turns on by itself in the
/// words of Callosum's list, and p opens one window, once, through the
/// gate; the row's summary then says it is pairing.
#[test]
fn an_unpaired_computer_says_what_pairing_turns_on_and_p_opens_one_window() {
    let seen = Seen::default();
    let mut rt = window(&seen, recorded);
    shown(&mut rt, "Build box isn\u{2019}t paired with This Mac.");
    shown(
        &mut rt,
        "Once paired, each of the two computers can do this on the other:",
    );
    for one in [
        "Read spending figures",
        "Join this message hub",
        "Read its status",
        "Use sign-ins and secrets saved here",
        "Join this computer's backup",
        "Check this computer during a hub move",
        "You can turn any of them off afterwards. Everything else stays off until you turn it on.",
    ] {
        shown(&mut rt, one);
    }
    shown(&mut rt, alfonso_core::panes::computers::pairing::HOW);
    assert!(labelled(&rt, "Pair with Build box").is_some());
    let pane = pane_id(&rt);
    assert!(
        super::super::hints(
            &crate::state::InWindow::new(&rt.state, crate::state::FIRST),
            pane
        )
        .contains(&("p", "Pair"))
    );
    crate::gate::take_authorized();
    key(&mut rt, "p");
    assert_eq!(ops(&seen), [Op::CallosumPairOpen]);
    assert_eq!(seen.borrow()[0].1, case("computer_open_success")["request"]);
    assert_eq!(
        crate::gate::take_authorized(),
        [operation("callosum.pairing_computer_open", BOX, "pair")]
    );
    let session = rt.state.data.computer_pairing.session.clone().unwrap();
    assert_eq!(
        (session.window, session.expires_at),
        (Some(WINDOW), Some(4000000300000))
    );
    shown(&mut rt, "Waiting for Build box");
    shown(&mut rt, "Linux \u{b7} Pairing\u{2026}");
    assert!(labelled(&rt, "Pair with Build box").is_none());
    key(&mut rt, "p");
    assert_eq!(ops(&seen).len(), 1, "a pairing under way opens no other");
}

/// The row follows the watch from waiting to the code; one press on "They
/// match" sends the answer once, and the row then waits on the system's
/// prompt, with no second press asked for and nothing more to press.
#[test]
fn they_match_takes_one_press_and_the_row_then_waits_for_the_prompt() {
    let seen = Seen::default();
    let mut rt = window(&seen, recorded);
    key(&mut rt, "p");
    let here = here(&rt);
    let events = events("watch_live_to_paired");
    notice(&mut rt, &events[0]);
    shown(&mut rt, "Waiting for Build box");
    shown(
        &mut rt,
        "On Build box, open Computers in Alfonso and press \u{201c}Pair with This Mac\u{201d}. \
         With no app there, run this in a terminal on Build box:",
    );
    shown(&mut rt, &format!("ck callosum pair --computer {here}"));
    shown(&mut rt, "This closes by itself in 4:52.");
    assert!(labelled(&rt, "Cancel").is_some());
    notice(&mut rt, &events[1]);
    shown(&mut rt, "Connecting to Build box\u{2026}");
    notice(&mut rt, &events[2]);
    shown(&mut rt, "Do both computers show this code?");
    shown(&mut rt, "082 917");
    shown(&mut rt, "Compare it with the code on Build box.");
    shown(&mut rt, "Answer within 1:52.");
    let buttons = |rt: &Runtime<App>| {
        ["They match", "They don’t match", "Cancel"].map(|label| labelled(rt, label))
    };
    let before = buttons(&rt);
    assert!(before.iter().all(Option::is_some));
    notice(&mut rt, &events[3]);
    shown(&mut rt, "Build box says they match.");
    shown(&mut rt, "Answer within 1:52.");
    assert_eq!(
        buttons(&rt),
        before,
        "the answer there moves no button here"
    );
    crate::gate::take_authorized();
    key(&mut rt, "m");
    assert_eq!(ops(&seen), [Op::CallosumPairOpen, Op::CallosumPairConfirm]);
    let (_, body, deadline) = seen.borrow()[1].clone();
    assert_eq!(body, case("computer_confirm_success")["request"]);
    assert_eq!(deadline, Some(Duration::from_secs(300)));
    assert_eq!(
        crate::gate::take_authorized(),
        [operation(
            "callosum.pairing_computer_confirm",
            &WINDOW.to_string(),
            "match"
        )]
    );
    shown(&mut rt, "Verify it\u{2019}s you on This Mac");
    shown(
        &mut rt,
        "This Mac is asking. Answer its prompt to finish pairing.",
    );
    shown(&mut rt, "082 917");
    for label in [
        "They match",
        "Press again to pair",
        "They don\u{2019}t match",
        "Cancel",
    ] {
        assert!(labelled(&rt, label).is_none(), "{label} while confirming");
    }
    for letter in ["m", "n", "c"] {
        key(&mut rt, letter);
    }
    assert_eq!(
        ops(&seen).len(),
        2,
        "nothing more is sent while the prompt is up"
    );
}

/// Once paired, the row names what the computer can now do here from its
/// own switches; "Not now" puts that away, and the row shows the switches.
#[test]
fn paired_names_what_the_computer_can_now_do_and_not_now_shows_its_switches() {
    let seen = Seen::default();
    let mut rt = window(&seen, recorded);
    key(&mut rt, "p");
    let events = events("watch_live_to_paired");
    notice(&mut rt, &events[2]);
    key(&mut rt, "m");
    rt.update(|s, _| {
        if let Some(Ok(list)) = &mut s.data.computers.read {
            for computer in list.devices.iter_mut().filter(|c| c.fingerprint == BOX) {
                computer.state = "paired".into();
            }
        }
        let share = |module: &str, share: &str, label: &str, enabled| Share {
            module: module.into(),
            share: share.into(),
            label: label.into(),
            enabled,
            needs_review: false,
        };
        let mut inventory = s.data.computers.inventory.clone().unwrap();
        inventory.devices.push(Device {
            fingerprint: BOX.into(),
            name: Some("Build box".into()),
            platform: Some("linux".into()),
            class: "computer".into(),
            trust: None,
            tunnel: "established".into(),
            carrier: None,
            last_seen: None,
            shares: Some(vec![
                share(
                    "claustrum",
                    "vault",
                    "Use sign-ins and secrets saved here",
                    true,
                ),
                share("ckbus", "hub", "Join this message hub", true),
                share(
                    "entorhinal",
                    "hub-move",
                    "Check this computer during a hub move",
                    false,
                ),
            ]),
            remote_pairing: None,
            vault_held: None,
            pairing_release_build: None,
            proof: None,
            hub_conflict: None,
            ..Device::default()
        });
        s.data
            .computers
            .apply_devices(DeviceEvent::Snapshot(inventory));
    });
    notice(&mut rt, &events[4]);
    shown(&mut rt, "Build box and This Mac are paired.");
    shown(
        &mut rt,
        "Build box can now do this on This Mac: \u{201c}Use sign-ins and secrets saved \
         here\u{201d} and \u{201c}Join this message hub\u{201d}. Turn either off, or anything \
         else on, in this row.",
    );
    shown(&mut rt, "Linux \u{b7} Connected");
    assert!(
        top_of(&rt, "Join this message hub").is_none(),
        "the switches wait for Not now"
    );
    rt.frame(0.6);
    hit(&mut rt, "Not now");
    assert!(rt.state.data.computer_pairing.session.is_none());
    shown(&mut rt, "Join this message hub");
    shown(&mut rt, "Check this computer during a hub move");
    assert!(top_of(&rt, "Build box and This Mac are paired.").is_none());
    assert_eq!(ops(&seen), [Op::CallosumPairOpen, Op::CallosumPairConfirm]);
}

/// An end without pairing says why; the row offers a new start and Close.
/// A cancel goes through the gate once and its end reads as cancelled.
#[test]
fn an_end_without_pairing_says_why_and_offers_a_new_start() {
    let seen = Seen::default();
    let mut rt = window(&seen, recorded);
    key(&mut rt, "p");
    notice(&mut rt, &events("watch_live_to_paired")[2]);
    notice(&mut rt, &events("watch_declined_peer")[0]);
    shown(&mut rt, "Nothing was paired.");
    shown(
        &mut rt,
        "Build box said the codes don\u{2019}t match. If you didn\u{2019}t expect that, \
         don\u{2019}t pair: something may sit between the two computers.",
    );
    shown(&mut rt, "Linux \u{b7} Not paired");
    assert!(labelled(&rt, "Pair with Build box").is_some());
    hit(&mut rt, "Close");
    assert!(rt.state.data.computer_pairing.session.is_none());
    shown(&mut rt, "Build box isn\u{2019}t paired with This Mac.");

    hit(&mut rt, "Pair with Build box");
    notice(&mut rt, &events("watch_live_to_paired")[0]);
    crate::gate::take_authorized();
    key(&mut rt, "c");
    assert_eq!(
        ops(&seen),
        [
            Op::CallosumPairOpen,
            Op::CallosumPairOpen,
            Op::CallosumPairCancel
        ]
    );
    assert_eq!(
        seen.borrow()[2].1,
        json!({"method": "callosum.pairing_cancel", "params": {"window_id": WINDOW}})
    );
    assert_eq!(
        crate::gate::take_authorized(),
        [operation(
            "callosum.pairing_cancel",
            &WINDOW.to_string(),
            "cancel"
        )]
    );
    notice(&mut rt, &events("watch_expired_here")[0]);
    shown(&mut rt, "Pairing was cancelled.");
    // Closing the row puts the end away.
    press(&mut rt, Key::Left);
    assert!(rt.state.data.computer_pairing.session.is_none());
}

/// An empty list from Callosum says pairing turns nothing on; a list this
/// app has no copy of leaves the sentence out.
#[test]
fn an_empty_list_says_pairing_turns_nothing_on() {
    let seen = Seen::default();
    let mut rt = window(&seen, recorded);
    let list =
        |id: &str| computers::list_reply(&serde_json::to_vec(&case(id)["reply"]).unwrap()).unwrap();
    rt.update(|s, _| {
        s.data
            .computers
            .apply_read(Ok(list("candidates_no_automatic_shares")));
    });
    shown(
        &mut rt,
        "Pairing turns nothing on by itself: everything stays off until you turn it on.",
    );
    let (mut without, _) = list("candidates_synced");
    without.automatic_shares = None;
    rt.update(|s, _| {
        s.data.computers.apply_read(Ok((without, Vec::new())));
    });
    settle(&mut rt, 3);
    assert!(
        top_of(
            &rt,
            "Pairing turns nothing on by itself: everything stays off until you turn it on."
        )
        .is_none()
    );
    shown(&mut rt, "Build box isn\u{2019}t paired with This Mac.");
    shown(&mut rt, alfonso_core::panes::computers::pairing::HOW);
    assert!(labelled(&rt, "Pair with Build box").is_some());
}

/// A window that a script drives sends nothing: not Pair, and not an
/// answer or a cancel to a pairing already under way.
#[test]
fn a_window_a_script_drives_sends_no_pairing_write() {
    let seen = Seen::default();
    let mut rt = window(&seen, recorded);
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    key(&mut rt, "p");
    assert!(ops(&seen).is_empty(), "p sent {:?}", ops(&seen));
    hit(&mut rt, "Pair with Build box");
    assert!(ops(&seen).is_empty(), "Pair sent {:?}", ops(&seen));
    assert!(rt.state.data.computer_pairing.session.is_none());
    rt.update(|s, _| {
        let generation = s.data.computer_pairing.begin(BOX, "Build box");
        s.data
            .computer_pairing
            .change(generation, |session| session.window = Some(WINDOW));
    });
    notice(&mut rt, &events("watch_live_to_paired")[2]);
    shown(&mut rt, "Do both computers show this code?");
    for letter in ["m", "n", "c"] {
        key(&mut rt, letter);
    }
    hit(&mut rt, "They match");
    assert!(ops(&seen).is_empty(), "an answer sent {:?}", ops(&seen));
    shown(&mut rt, "Do both computers show this code?");
}

/// A computer that has the ID of one paired here: the strip leads to that
/// one's row, where Unpair is, and has no way there while the list has no
/// such row. Going there unpairs nothing.
#[test]
fn a_computer_with_the_id_of_a_paired_one_leads_to_its_row() {
    let seen = Seen::default();
    let mut rt = window(&seen, recorded);
    key(&mut rt, "p");
    notice(&mut rt, &events("watch_failed_machine_already_paired")[0]);
    shown(
        &mut rt,
        "Build box has the same computer ID as Office Mac, which is paired here. If you set Build \
         box up again, unpair the old entry first. If it\u{2019}s a copy of that computer, \
         CortexKit can\u{2019}t use the copy as a computer of its own: install it on a system \
         that never had CortexKit.",
    );
    let pane = pane_id(&rt);
    let old = "9f72ea0cf49536e3c66c787f705186df";
    let is_listed = |rt: &Runtime<App>| {
        let list = rt.state.data.computers.read.as_ref().unwrap();
        let devices = &list.as_ref().unwrap().devices;
        devices.iter().any(|row| row.fingerprint == old)
    };
    assert!(is_listed(&rt));
    let taken = rt.state.data.computers.read.clone();
    rt.update(|s, _| {
        if let Some(Ok(list)) = &mut s.data.computers.read {
            list.devices.retain(|row| row.fingerprint != old);
        }
    });
    settle(&mut rt, 2);
    assert!(labelled(&rt, "Show the old one").is_none());
    rt.update(|s, _| s.data.computers.read = taken);
    settle(&mut rt, 2);
    let sent = ops(&seen);
    hit(&mut rt, "Show the old one");
    let own = &rt.state.windows.first().panes.computers;
    assert_eq!(own.open(pane), Some(old));
    let label = pick_label(&rt).unwrap();
    assert!(labelled(&rt, &format!("Unpair {label}")).is_some());
    assert_eq!(ops(&seen), sent, "showing a row sent something");
}

/// A screen reader's Pair has the computer ask the person before a pairing
/// window opens.
#[test]
fn a_screen_readers_pair_is_confirmed_first() {
    use crate::source::screen_reader::played::{Control, asks_first, key_of};
    let seen = Seen::default();
    asks_first(
        &mut || {
            seen.borrow_mut().clear();
            window(&seen, recorded)
        },
        &Control {
            key: &|rt| key_of(rt, "Pair with Build box"),
            readies: false,
            question: "Pair with Build box",
            sent: &|_| {
                let opens = |op: &&Op| **op == Op::CallosumPairOpen;
                ops(&seen).iter().filter(opens).count()
            },
        },
    );
}
