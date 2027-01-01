//! The form's list of computers, and what makes a paired one ready: its own
//! catalog, over its own link. The paired computers here are links that hold
//! a catalog, as the app's real ones do, and record every request. A session
//! opens over the link of the computer picked and over no other.

use super::*;
use crate::rail::quick_form::{
    CHECKING, NEEDS_UPDATE, NOT_CONNECTED, too_old_words, unanswered_words,
};
use crate::screen_tests::sessions_rail::comparison::{bytes, ledger_computer, pair_ledgers};
use crate::source::quick_sessions::readiness::{NEEDS, ready_for};
use crate::source::quick_sessions::tests::C;
use crate::source::reach::fake::Recorder as Ledger;
use alfonso_core::wire::Op;

const D: &str = "dddddddddddddddddddddddddddddddd";

/// Every operation a quick session needs but `op`.
fn without(op: Op) -> Vec<Op> {
    NEEDS.into_iter().filter(|need| *need != op).collect()
}

/// A paired computer with no sessions that answers what a form reads and
/// whose catalog offers `ops`.
pub(super) fn offering(ops: &[Op]) -> Arc<Ledger> {
    let link = ledger_computer(&[]);
    let models = models_reply(&[("example", "example-model", false)]);
    link.reply(PROJECTS, bytes(&projects()))
        .reply(MODELS, bytes(&models));
    link.offer(ops);
    link
}

/// A window whose computers become ready by their catalogs. This computer
/// hasn't read its own, so it is still being asked.
pub(super) fn window() -> Rig {
    let mut rig = connected((1280., 800.));
    rig.rt.update(|s, _| name_computers(s));
    rig
}

pub(super) fn ready(rig: &Rig, id: &str) -> bool {
    ready_for(&rig.rt.state, &key(id)).is_some()
}

/// The rows of the open menu, as a screen reader reads them, with where each
/// stands.
fn menu(rt: &Runtime<App>) -> Vec<(String, f32)> {
    let mut rows: Vec<(String, f32)> = rt
        .elements()
        .into_iter()
        .filter(|e| {
            !e.exiting
                && e.key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("menu-item-"))
        })
        .filter_map(|e| Some((e.label?, e.rect[1])))
        .collect();
    rows.sort_by(|a, b| a.1.total_cmp(&b.1));
    rows
}

fn spoken(rt: &Runtime<App>) -> Vec<String> {
    menu(rt).into_iter().map(|(words, _)| words).collect()
}

/// How often `link` was asked to open a session.
fn opened(link: &Ledger) -> usize {
    link.asked()
        .into_iter()
        .filter(|asked| asked.method == "session.open")
        .count()
}

#[test]
fn a_paired_computer_is_ready_only_while_its_own_link_offers_every_operation() {
    let mut rig = window();
    let a = offering(&NEEDS);
    pair_ledgers(&mut rig, &[("fa", Some(A), Some(&a))]);
    rig.until("Studio ready", |rig| ready(rig, A));
    assert!(!ready(&rig, HERE), "ready by another computer's catalog");

    for op in NEEDS {
        a.offer(&without(op));
        rig.until("Studio let go", |rig| !ready(rig, A));
        rig.settle();
        assert!(!ready(&rig, A), "ready without {}", op.name());
        a.offer(&NEEDS);
        rig.until("Studio ready again", |rig| ready(rig, A));
    }

    // The link is replaced by one that hasn't said what it offers. What the
    // old one offered says nothing of it.
    let next = ledger_computer(&[]);
    pair_ledgers(&mut rig, &[("fa", Some(A), Some(&next))]);
    rig.until("Studio let go", |rig| !ready(rig, A));
    a.offer(&NEEDS);
    rig.settle();
    assert!(!ready(&rig, A), "ready by the link before");
    let last = offering(&NEEDS);
    pair_ledgers(&mut rig, &[("fa", Some(A), Some(&last))]);
    rig.until("Studio ready over its new link", |rig| ready(rig, A));

    // The pairing ends.
    pair_ledgers(&mut rig, &[]);
    rig.until("Studio gone", |rig| !ready(rig, A));
}

#[test]
fn the_computers_programs_follow_the_selection_even_while_a_menu_is_open() {
    let mut rig = window();
    let mut ops = NEEDS.to_vec();
    ops.push(Op::CoreChatHosts);
    let (a, b) = (offering(&ops), offering(&ops));
    let hosts = Op::CoreChatHosts.name();
    let ready: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/chat-hosts-v1/all-ready.json"
    ))
    .unwrap();
    let limited: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/chat-hosts-v1/runner-not-answering.json"
    ))
    .unwrap();
    a.reply(hosts, bytes(&json!({"result":ready})));
    b.reply(hosts, bytes(&json!({"result":limited})));
    pair_ledgers(
        &mut rig,
        &[("fa", Some(A), Some(&a)), ("fb", Some(B), Some(&b))],
    );
    rig.until("both computers", |rig| {
        ready_for(&rig.rt.state, &key(A)).is_some()
            && ready_for(&rig.rt.state, &key(B)).is_some()
            && rig.rail(1).is_some_and(|rail| rail.ready)
    });
    let id = open(&mut rig);
    let mut desk = Desk {
        rig,
        a: Recorder::new(),
        id,
    }
    .on_studio();
    desk.choose(PROJECT, ONE_ROOT);
    desk.types("Hello");
    desk.until_sends();
    desk.clicks(RUNNER);
    assert!(spoken(&desk.rig.rt).contains(&"Pi".to_owned()));
    let index = spoken(&desk.rig.rt)
        .iter()
        .position(|name| name == "Pi")
        .unwrap();
    desk.rig.rt.update(|s, tx| {
        forms::pick_computer(s, id, &key(B));
        crate::menu::pick(s, tx, index);
    });
    desk.until_read();
    assert_eq!(desk.form().picks().harness, Some("broca"));
    desk.rig.until("second program list", |rig| {
        let s = &rig.rt.state;
        let picks = forms::form(s, id).unwrap().picks();
        let at = forms::program_place(s, picks).unwrap();
        matches!(
            crate::source::programs::list(s, &at),
            crate::source::programs::List::Read(_)
        )
    });
    assert!(!desk.sends());
    desk.clicks(RUNNER);
    let labels = spoken(&desk.rig.rt);
    assert!(
        labels.contains(&"Pi, Not installed".to_owned()),
        "{labels:?}"
    );
    assert!(labels.contains(&"Model Runner, Not responding".to_owned()));
    press(&mut desk.rig.rt, Key::Escape);
    desk.choose(RUNNER, "Claude Code");
    desk.until_sends();
    assert_eq!(desk.form().picks().harness, Some("claude-code"));
    assert_eq!((opened(&a), opened(&b)), (0, 0));

    // The very same Pi choice is valid after returning to Studio. Check
    // the actual open, not just the value printed on the form.
    let _hold = a.pause_reply("session.open");
    desk.choose(COMPUTER, STUDIO);
    desk.until_read();
    desk.until_sends();
    desk.choose(RUNNER, "Pi");
    desk.until_sends();
    desk.send();
    desk.rig
        .until("the open on Studio", |_| opened(&a) + opened(&b) > 0);
    desk.rig.settle();
    assert_eq!((opened(&a), opened(&b)), (1, 0));
    let sent = a
        .asked()
        .into_iter()
        .find(|call| call.method == "session.open")
        .unwrap();
    assert_eq!(
        sent.params["host"],
        json!({"runner":"thalamus-harness", "harness":"pi"})
    );
    assert_eq!(sent.params["message"]["text"], "Hello");
}

/// The person installs a program in a terminal while the form is open. The
/// list learns of it when the window comes back, and when the list is opened,
/// and keeps its rows until then, also when the read fails.
#[test]
fn an_open_form_learns_of_a_program_installed_meanwhile() {
    let mut rig = window();
    let mut ops = NEEDS.to_vec();
    ops.push(Op::CoreChatHosts);
    let a = offering(&ops);
    let hosts = Op::CoreChatHosts.name();
    let recorded = |bytes_of: &str| {
        bytes(&json!({"result": serde_json::from_str::<Value>(bytes_of).unwrap()}))
    };
    let (ready, missing) = (
        recorded(include_str!(
            "../../../../fixtures/chat-hosts-v1/all-ready.json"
        )),
        recorded(include_str!(
            "../../../../fixtures/chat-hosts-v1/runner-not-answering.json"
        )),
    );
    a.reply(hosts, missing.clone());
    pair_ledgers(&mut rig, &[("fa", Some(A), Some(&a))]);
    rig.until("Studio ready", |rig| {
        ready_for(&rig.rt.state, &key(A)).is_some() && rig.rail(1).is_some_and(|rail| rail.ready)
    });
    let id = open(&mut rig);
    let mut desk = Desk {
        rig,
        a: Recorder::new(),
        id,
    }
    .on_studio();
    desk.choose(PROJECT, ONE_ROOT);
    let listed = |rig: &Rig| {
        let s = &rig.rt.state;
        let at = forms::program_place(s, forms::form(s, id).unwrap().picks()).unwrap();
        crate::source::programs::list(s, &at)
    };
    desk.rig.until("the list", |rig| {
        matches!(listed(rig), crate::source::programs::List::Read(_))
    });
    desk.rig.settle();
    let asked = |a: &Ledger| a.asked().into_iter().filter(|q| q.method == hosts).count();
    let before = asked(&a);
    let rows = |desk: &mut Desk| {
        desk.clicks(RUNNER);
        let rows = spoken(&desk.rig.rt);
        press(&mut desk.rig.rt, Key::Escape);
        desk.rig.settle();
        rows
    };

    // The window comes back: one read, and the rows stay until its answer.
    a.replace_reply_when(hosts, json!({}), &ready);
    a.hold_replies(hosts);
    desk.rig.rt.window_focus(false);
    desk.rig.settle();
    assert_eq!(asked(&a), before, "a window that goes back asks nothing");
    desk.rig.rt.window_focus(true);
    desk.rig.until("the second look", |_| asked(&a) > before);
    let missing_row = "Pi, Not installed".to_owned();
    assert!(rows(&mut desk).contains(&missing_row));
    a.release_replies(hosts);
    desk.rig.until("Pi is there", |rig| {
        matches!(listed(rig), crate::source::programs::List::Read(rows)
            if rows.iter().any(|row| row.harness == "pi" && row.can_open()))
    });
    assert!(rows(&mut desk).contains(&"Pi".to_owned()));

    // Opening the list looks again as well, and a pick from it still counts.
    a.replace_reply_when(hosts, json!({}), &missing);
    desk.rig.settle();
    assert!(rows(&mut desk).contains(&"Pi".to_owned()));
    desk.rig.until("Pi is gone", |rig| {
        matches!(listed(rig), crate::source::programs::List::Read(rows)
            if rows.iter().all(|row| row.harness != "pi" || !row.can_open()))
    });
    desk.choose(RUNNER, "Claude Code");
    assert_eq!(desk.form().picks().harness, Some("claude-code"));
    a.replace_reply_when(hosts, json!({}), b"{}");
    assert!(rows(&mut desk).contains(&missing_row));
    desk.rig.settle();
    assert!(
        rows(&mut desk).contains(&missing_row),
        "a failed look takes nothing away"
    );
}

#[test]
fn a_session_opens_over_its_own_computers_link_and_no_other() {
    let mut rig = window();
    let (a, b) = (offering(&NEEDS), offering(&NEEDS));
    // Neither answers an open for as long as these are held.
    let _held = [&a, &b].map(|link| link.pause_reply("session.open"));
    pair_ledgers(
        &mut rig,
        &[("fa", Some(A), Some(&a)), ("fb", Some(B), Some(&b))],
    );
    rig.until("both ready", |rig| {
        ready(rig, A) && ready(rig, B) && rig.rail(1).is_some_and(|rail| rail.ready)
    });
    let id = open(&mut rig);
    let mut desk = Desk {
        rig,
        a: Recorder::new(),
        id,
    };
    desk.choose(COMPUTER, WORKSHOP);
    desk.until_read();
    desk.choose(PROJECT, ONE_ROOT);
    desk.types("Hello");
    desk.send();
    desk.rig.until("the open", |_| opened(&b) + opened(&a) == 1);
    desk.rig.settle();
    assert_eq!((opened(&a), opened(&b)), (0, 1));

    // The answer is lost with the link. The new one carries no second open.
    let again = offering(&NEEDS);
    pair_ledgers(
        &mut desk.rig,
        &[("fa", Some(A), Some(&a)), ("fb", Some(B), Some(&again))],
    );
    desk.until_says(&unanswered_words(WORKSHOP));
    desk.rig.settle();
    assert_eq!((opened(&a), opened(&b), opened(&again)), (0, 1, 0));
}

/// The desk of the tests below: Studio ready, Workshop without a link, C's
/// computer lacking the open and D's not yet heard from.
fn four() -> (Desk, Arc<Ledger>) {
    let mut rig = window();
    rig.rt.update(|s, _| {
        let inventory = s.data.computers.inventory.as_mut().unwrap();
        for (fingerprint, name) in [("fc", "Attic"), ("fd", "Yard")] {
            let mut device = inventory.devices[0].clone();
            device.fingerprint = fingerprint.into();
            device.name = Some(name.into());
            inventory.devices.push(device);
        }
    });
    let asked = ledger_computer(&[]);
    let (a, c) = (offering(&NEEDS), offering(&without(Op::CoreSessionOpen)));
    pair_ledgers(
        &mut rig,
        &[
            ("fa", Some(A), Some(&a)),
            ("fb", Some(B), None),
            ("fc", Some(C), Some(&c)),
            ("fd", Some(D), Some(&asked)),
        ],
    );
    rig.until("Studio ready", |rig| {
        ready(rig, A) && rig.rail(1).is_some_and(|rail| rail.ready)
    });
    rig.settle();
    let id = open(&mut rig);
    let desk = Desk {
        rig,
        a: Recorder::new(),
        id,
    };
    (desk, asked)
}

fn rows() -> [String; 5] {
    [
        format!("Desk \u{b7} This computer, {CHECKING}"),
        format!("Attic, {NEEDS_UPDATE}"),
        STUDIO.to_owned(),
        format!("{WORKSHOP}, {NOT_CONNECTED}"),
        format!("Yard, {CHECKING}"),
    ]
}

#[test]
fn the_list_names_every_paired_computer_and_a_press_picks_only_a_ready_one() {
    let (mut desk, _) = four();
    desk.clicks(COMPUTER);
    settle(&mut desk.rig.rt, 2);
    assert_eq!(spoken(&desk.rig.rt), rows());
    for at in [0, 1, 3, 4] {
        desk.clicks(&format!("menu-item-{at}"));
        settle(&mut desk.rig.rt, 2);
        assert_eq!(spoken(&desk.rig.rt), rows(), "row {at} closed the list");
        assert_eq!(desk.form().picks().owner, None, "row {at} was picked");
    }
    desk.clicks("menu-item-2");
    settle(&mut desk.rig.rt, 2);
    assert!(spoken(&desk.rig.rt).is_empty());
    assert_eq!(desk.form().picks().owner, Some(key(A)));
}

#[test]
fn the_arrows_reach_every_computer_and_return_picks_only_a_ready_one() {
    let (mut desk, _) = four();
    focus(&mut desk.rig.rt, COMPUTER);
    let rt = &mut desk.rig.rt;
    press(rt, Key::Enter);
    // The keyboard starts where Return does something.
    assert_eq!(focused(rt).as_deref(), Some("menu-item-2"));
    press(rt, Key::Up);
    press(rt, Key::Up);
    for at in 0..5 {
        assert_eq!(focused(rt), Some(format!("menu-item-{at}")));
        if at != 2 {
            press(rt, Key::Enter);
            assert_eq!(spoken(rt), rows(), "row {at} closed the list");
        }
        press(rt, Key::Down);
    }
    assert_eq!(desk.form().picks().owner, None);
    for _ in 0..2 {
        press(&mut desk.rig.rt, Key::Down);
    }
    press(&mut desk.rig.rt, Key::Enter);
    assert_eq!(desk.form().picks().owner, Some(key(A)));
}

/// The answer changes a row of the open list in its place, and the keyboard
/// stays on it.
#[test]
fn a_computer_that_answers_becomes_ready_where_it_stands() {
    let (mut desk, asked) = four();
    focus(&mut desk.rig.rt, COMPUTER);
    press(&mut desk.rig.rt, Key::Enter);
    press(&mut desk.rig.rt, Key::Down);
    press(&mut desk.rig.rt, Key::Down);
    assert_eq!(focused(&desk.rig.rt).as_deref(), Some("menu-item-4"));
    let before = menu(&desk.rig.rt);
    // This stand-in link can't begin to say what it offers once it is in use.
    // The last computer is given a new link that says so from the start.
    drop(asked);
    let now = offering(&NEEDS);
    desk.rig.rt.update({
        let link = now.link();
        move |s, _| {
            let mut links: Vec<(
                String,
                Option<Arc<dyn alfonso_core::wire::conn::PairedLink>>,
            )> = Vec::new();
            for fingerprint in ["fa", "fb", "fc"] {
                let held = match s.data.links.link_for(fingerprint) {
                    alfonso_core::wire::bindings::LinkAnswer::Ready(link) => Some(link),
                    _ => None,
                };
                links.push((fingerprint.to_owned(), held));
            }
            links.push(("fd".to_owned(), Some(link)));
            s.data.links.stand_in_entries(
                &[
                    ("fa", Some(A)),
                    ("fb", Some(B)),
                    ("fc", Some(C)),
                    ("fd", Some(D)),
                ],
                links,
            );
        }
    });
    desk.rig.until("Yard ready", |rig| {
        spoken(&rig.rt).last().map(String::as_str) == Some("Yard")
    });
    settle(&mut desk.rig.rt, 2);
    let places =
        |rows: Vec<(String, f32)>| -> Vec<f32> { rows.into_iter().map(|(_, at)| at).collect() };
    assert_eq!(places(menu(&desk.rig.rt)), places(before));
    assert_eq!(focused(&desk.rig.rt).as_deref(), Some("menu-item-4"));
    press(&mut desk.rig.rt, Key::Enter);
    assert_eq!(desk.form().picks().owner, Some(key(D)));
}

/// A form whose computer stops offering the open says that it needs an
/// update, not that it is away, and keeps what is written.
#[test]
fn a_picked_computer_that_loses_an_operation_says_that_it_needs_an_update() {
    let mut rig = window();
    let a = offering(&NEEDS);
    pair_ledgers(&mut rig, &[("fa", Some(A), Some(&a))]);
    rig.until("Studio ready", |rig| {
        ready(rig, A) && rig.rail(1).is_some_and(|rail| rail.ready)
    });
    let id = open(&mut rig);
    let mut desk = Desk {
        rig,
        a: Recorder::new(),
        id,
    };
    desk.choose(COMPUTER, STUDIO);
    desk.until_read();
    desk.types("Hello");
    a.offer(&without(Op::CoreSessionOpen));
    desk.until_says(&too_old_words(STUDIO));
    assert!(!desk.sends());
    assert_eq!(desk.box_words(), "Hello");
}
