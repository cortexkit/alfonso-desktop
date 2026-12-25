//! Google's suspension of an Antigravity sign-in, in a window: what its row
//! says, which keys and controls reach what, and the one call its Google
//! restored access sends.

use alfonso_core::sign_ins::uses::Section;
use std::cell::RefCell;

use alfonso_core::gate::Gate;
use alfonso_core::sign_ins::state::{
    Effect, InventoryWatch, Read, ReadKind, WriteBody, WriteId, WriteKind,
};
use rune::{Key, Runtime};
use serde_json::{Value, json};

use super::{
    App, TITLE, click, focused, key, labelled, pane_key, rect_of, row_key, text, wait, window_of,
    words as drawn,
};
use crate::panes::sign_ins::{
    route::{self, Arrival},
    scenes,
};

const ID: &str = "oauth:antigravity:condition-fixture";
const SUSPENDED: &str = "Google suspended Antigravity access for this account.";
const APPEAL: &str = "Appeal to Google. Once Google restores access, choose ‘Google restored access’ so CortexKit can try this account again.";
const RESTORED: &str = "Google restored access";

#[derive(Default)]
struct Recording {
    reads: Vec<Read>,
    writes: Vec<(WriteId, WriteKind, Option<Value>)>,
    inventory: Option<InventoryWatch>,
}

thread_local! {
    static ROUTE: RefCell<Recording> = RefCell::new(Recording::default());
}

fn record(effect: Effect) {
    ROUTE.with_borrow_mut(|route| match effect {
        Effect::Read(read) => route.reads.push(read),
        Effect::WatchInventory(watch) => route.inventory = Some(watch),
        Effect::Write { id, kind, body } => {
            let body = match body {
                WriteBody::Plain((_, _, body)) => Some(serde_json::from_slice(&body).unwrap()),
                WriteBody::Secret(_) | WriteBody::Key(_) => None,
            };
            route.writes.push((id, kind, body));
        }
        Effect::WatchSession(_) | Effect::OpenPage(_) | Effect::CopyText(_) => {
            panic!("a suspended row started a sign-in or opened a page")
        }
    });
}

fn writes() -> Vec<(WriteKind, Option<Value>)> {
    ROUTE.with_borrow(|route| {
        route
            .writes
            .iter()
            .map(|(_, kind, body)| (*kind, body.clone()))
            .collect()
    })
}

/// The vault records a suspension in its reply to a report, but its sample
/// list only shows a verification request. Use that row's shape with the
/// suspension instead. Unlike a verification request it has no page to open.
fn suspension(state: &str) -> Value {
    let pins: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/login-conditions-v1/surfaces.json"
    ))
    .unwrap();
    let mut row = pins["connectors_condition"]["result"]["rows"][0].clone();
    row["condition"] = json!({"reason":"provider_suspended","since_ms":7});
    row["status"]["state"] = json!(state);
    row
}

/// The vault's recorded answer `case` to `admin.clear_condition`.
fn clear_reply(case: &str) -> Vec<u8> {
    let pins: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/login-conditions-v1/consumer-ops.json"
    ))
    .unwrap();
    serde_json::to_vec(&pins[case]).unwrap()
}

/// Another account that needs a new sign-in, listed before the suspension.
fn other() -> Value {
    scenes::connector(
        "test-account",
        "ChatGPT",
        "ai_models",
        "needs_sign_in",
        Some("openai"),
        false,
    )
}

fn window() -> Runtime<App> {
    window_with(vec![other(), suspension("needs_sign_in")])
}

/// A window on Sign-ins & keys with the vault's list `rows`, whose effects
/// are recorded, not run.
fn window_with(rows: Vec<Value>) -> Runtime<App> {
    let mut rt = window_of((1250., 920.));
    ROUTE.with_borrow_mut(|route| *route = Recording::default());
    rt.update(move |s, _| {
        s.show_view_keyed(TITLE);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.documents.outside = Some(Vec::new());
        let (vault, watch) = scenes::inventory_and_watch(rows, false, Vec::new());
        s.panes.sign_ins.vault = vault;
        record(Effect::WatchInventory(watch));
        s.panes.sign_ins.run_effect = Some(|_, effect, _| record(effect));
    });
    wait(&mut rt, "the inventory took focus", |rt| {
        focused(rt) == Some(pane_key(1))
    });
    rt.window_focus(true);
    rt.frame(0.);
    rt
}

/// The vault's list read again after a change notice, answered with `rows`.
fn refresh(rt: &mut Runtime<App>, rows: Vec<Value>) {
    let watch = ROUTE.with_borrow(|route| route.inventory.unwrap());
    rt.update(move |s, tx| {
        let body = br#"{"kind":"changed","epoch":"test","seq":1,"version":"1"}"#.to_vec();
        route::apply(s, Arrival::Inventory(watch, body), tx);
    });
    answer_read(rt, rows);
}

/// The last list read asked for, answered with `rows`.
fn answer_read(rt: &mut Runtime<App>, rows: Vec<Value>) {
    let read = ROUTE.with_borrow(|route| route.reads.last().cloned().expect("the list was read"));
    let reply = serde_json::to_vec(&json!({"result":{"rows":rows}})).unwrap();
    rt.update(move |s, tx| {
        route::apply(s, Arrival::Read(read, Ok(reply)), tx);
    });
    rt.frame(0.);
}

fn answer_write(rt: &mut Runtime<App>, reply: Vec<u8>) {
    let id = ROUTE.with_borrow(|route| route.writes.last().unwrap().0);
    rt.update(move |s, tx| {
        route::apply(s, Arrival::Write(id, WriteKind::Operator, Ok(reply)), tx);
    });
    rt.frame(0.);
}

fn control(id: &str, action: &str) -> String {
    // The pinned suspension names no category, so it is listed under Other.
    let section = if id == ID {
        Section::Other
    } else {
        Section::AiModels
    };
    format!("{}-{action}", row_key(1, section, id))
}

#[test]
fn a_suspended_antigravity_row_keeps_its_keys_to_its_own_controls_and_sends_one_clear() {
    let mut rt = window();
    wait(&mut rt, SUSPENDED, |rt| drawn(rt, SUSPENDED));
    assert!(rect_of(&rt, &control(ID, "clear-condition")).is_some());
    assert!(rect_of(&rt, &control(ID, "sign-in-again")).is_none());
    assert!(
        rect_of(&rt, &control("test-account", "sign-in-again")).is_some(),
        "the other account keeps its own control"
    );

    // From the other account, Down picks the suspended one. Its letters for
    // signing in again, turning it back on and a condition's page reach
    // nothing, closed or open: `g` passes on to the window, which then
    // waits for a pane's letter until Escape.
    key(&mut rt, Key::Down);
    assert_eq!(
        rt.state
            .panes
            .sign_ins
            .picked
            .as_ref()
            .map(|at| at.id.as_str()),
        Some(ID),
        "Down picked the suspended row"
    );
    let letters = |rt: &mut Runtime<App>| {
        for letter in ["s", "t"] {
            text(rt, letter);
        }
        text(rt, "g");
        assert!(
            *rt.state.windows.first().pane_letters,
            "the suspended row took g"
        );
        key(rt, Key::Escape);
        assert!(!*rt.state.windows.first().pane_letters);
    };
    letters(&mut rt);
    key(&mut rt, Key::Right);
    wait(&mut rt, "the suspended row opened", |rt| drawn(rt, APPEAL));
    letters(&mut rt);
    assert!(writes().is_empty(), "{:?}", writes());
    assert!(rt.state.panes.sign_ins.vault.panel().is_none());
    assert!(rt.state.documents.outside.as_ref().unwrap().is_empty());
    for (action, offered) in [
        ("clear-condition", true),
        ("sign-out", true),
        ("remove", true),
        ("sign-in-again", false),
        ("turn-back-on", false),
        ("open-page", false),
    ] {
        assert_eq!(
            rect_of(&rt, &control(ID, action)).is_some(),
            offered,
            "the open suspended row's {action}"
        );
    }
    assert!(labelled(&rt, RESTORED).is_some());
    for label in ["Try it again", "I’ve confirmed it"] {
        assert!(labelled(&rt, label).is_none(), "{label} is offered");
    }

    // Its own letter sends the one clear; another press while it is out
    // sends nothing more.
    text(&mut rt, "d");
    let clear = (
        WriteKind::Operator,
        Some(
            json!({"method":"operator.op","params":{"op":"admin.clear_condition","v":1,"credential_id":ID}}),
        ),
    );
    assert_eq!(writes(), std::slice::from_ref(&clear));
    text(&mut rt, "d");
    let button = rect_of(&rt, &control(ID, "clear-condition")).unwrap();
    click(&mut rt, button);
    assert_eq!(writes().len(), 1, "a press while the clear was out sent it");

    // A refusal is said on the row and the list is read again; nothing is
    // sent again on its own.
    answer_write(&mut rt, clear_reply("clear_not_found"));
    wait(&mut rt, "the refusal is said", |rt| {
        drawn(rt, "This is no longer in the vault.")
    });
    answer_read(&mut rt, vec![other(), suspension("needs_sign_in")]);
    for _ in 0..30 {
        rt.frame(1. / 60.);
    }
    assert_eq!(writes().len(), 1, "a refused clear was sent again");

    // A fresh press sends it once more; once the vault clears it, the next
    // read shows what remains: a sign-in to do again, offered as before.
    let button = rect_of(&rt, &control(ID, "clear-condition")).unwrap();
    click(&mut rt, button);
    assert_eq!(writes(), [clear.clone(), clear]);
    answer_write(&mut rt, clear_reply("clear_applied"));
    let mut cleared = suspension("needs_sign_in");
    cleared.as_object_mut().unwrap().remove("condition");
    refresh(&mut rt, vec![other(), cleared]);
    wait(&mut rt, "the row shows what remains", |rt| {
        !drawn(rt, SUSPENDED) && rect_of(rt, &control(ID, "sign-in-again")).is_some()
    });
    assert_eq!(writes().len(), 2);
}

#[test]
fn at_the_smallest_window_each_suspended_row_shows_its_whole_name_summary_and_control() {
    let ids = ["antigravity", "antigravity-work"];
    let rect = |rt: &Runtime<App>, id: &str, part: &str| {
        rect_of(rt, &control(id, part)).unwrap_or_else(|| panic!("{id}'s {part} is drawn"))
    };
    // Drawn wide, every word fits on one line: their natural size.
    let mut wide = super::scene("sign-ins-suspended", (1760., 1240.));
    wait(&mut wide, "the open row's note", |rt| drawn(rt, APPEAL));
    let natural = |part: &str| ids.map(|id| rect(&wide, id, part));
    let (names, summaries) = (natural("name"), natural("status"));

    let (width, _) = alfonso_core::placement::MIN_SIZE;
    let mut rt = super::scene("sign-ins-suspended", (width, 1240.));
    wait(&mut rt, "the open row's note", |rt| drawn(rt, APPEAL));
    let check = |rt: &Runtime<App>, when: &str| {
        for (at, id) in ids.into_iter().enumerate() {
            let name = rect(rt, id, "name");
            assert!(
                name[2] >= names[at][2] - 0.5,
                "{when}: {id}'s name is cut to {name:?} from {:?}",
                names[at]
            );
            let summary = rect(rt, id, "status");
            assert!(
                summary[2] >= summaries[at][2] - 0.5 || summary[3] > summaries[at][3] * 1.5,
                "{when}: {id}'s summary is cut to {summary:?} from {:?}",
                summaries[at]
            );
            assert!(summary[0] + summary[2] <= width);
        }
        // The closed row's control is whole, inside the window, beside
        // its words.
        let summary = rect(rt, "antigravity-work", "status");
        let control = rect(rt, "antigravity-work", "clear-condition");
        assert!(
            control[0] >= summary[0] + summary[2] && control[0] + control[2] <= width,
            "{when}: the control {control:?} beside the summary {summary:?}"
        );
        assert!(labelled(rt, RESTORED).is_some());
    };
    check(&rt, "one row open");
    // Left closes the open row: both suspended rows are then closed.
    key(&mut rt, Key::Left);
    wait(&mut rt, "the open row closed", |rt| !drawn(rt, APPEAL));
    check(&rt, "both rows closed");
    assert!(rect_of(&rt, &control("antigravity", "clear-condition")).is_some());
}

#[test]
fn the_suspension_scene_offers_its_controls_and_its_look_only_window_sends_nothing() {
    let mut rt = super::scene("sign-ins-suspended", (900., 1400.));
    rt.update(|s, _| {
        assert!(s.windows.first().gate.looks_only());
        s.panes.sign_ins.run_effect = Some(|_, _, _| panic!("a look-only window issued an effect"));
    });
    wait(&mut rt, "the open row's note", |rt| drawn(rt, APPEAL));
    for id in ["antigravity", "antigravity-work"] {
        assert!(
            rect_of(&rt, &control(id, "clear-condition")).is_some(),
            "{id} offers its clear"
        );
        for action in ["sign-in-again", "turn-back-on", "open-page"] {
            assert!(
                rect_of(&rt, &control(id, action)).is_none(),
                "{id} offers {action}"
            );
        }
    }
    let shown = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.text.as_deref() == Some(SUSPENDED))
        .count();
    assert_eq!(shown, 2, "each suspended row says so");

    // Every control and letter of the suspension stays in the window and
    // reaches nothing in a window a script drives.
    for id in ["antigravity", "antigravity-work"] {
        let [x, _, w, _] = rect_of(&rt, &control(id, "clear-condition")).unwrap();
        assert!(
            x >= 0. && x + w <= 900.,
            "{id}'s clear runs out of the window"
        );
    }
    text(&mut rt, "d");
    for id in ["antigravity", "antigravity-work"] {
        let button = rect_of(&rt, &control(id, "clear-condition")).unwrap();
        click(&mut rt, button);
    }
    assert!(rt.state.panes.sign_ins.vault.armed().is_none());
}

#[test]
fn a_suspended_copy_points_to_the_computer_that_keeps_it_and_offers_nothing_here() {
    const HOLDER: &str = "Appeal to Google. Once Google restores access, choose ‘Google restored access’ on the computer that keeps this account.";
    const COPY_SIGN_IN: &str = "This computer uses a copy. To sign in again, sign out or remove it, open this page on the computer that keeps it.";
    let mut copy = suspension("needs_sign_in");
    copy["home_computer"] = json!("fed-computer:sample-home");
    copy["setup"] = json!([{"step":"home","state":"done"}]);
    let mut rt = window_with(vec![other(), copy]);
    wait(&mut rt, SUSPENDED, |rt| drawn(rt, SUSPENDED));
    key(&mut rt, Key::Down);
    assert_eq!(
        rt.state.panes.sign_ins.picked,
        Some(super::Listing::new(Section::Other, ID))
    );
    key(&mut rt, Key::Right);
    wait(&mut rt, "the copy opened with its holder's note", |rt| {
        drawn(rt, HOLDER)
    });
    for words in ["Kept on", "Last checked", "Checked with that computer"] {
        assert!(drawn(&rt, words), "{words} is missing");
    }
    for words in [APPEAL, COPY_SIGN_IN] {
        assert!(!drawn(&rt, words), "the copy says {words:?}");
    }
    let actions = [
        "clear-condition",
        "sign-in-again",
        "turn-back-on",
        "sign-out",
        "remove",
        "set-plan",
        "open-page",
    ];
    for action in actions {
        assert!(
            rect_of(&rt, &control(ID, action)).is_none(),
            "the copy offers {action}"
        );
    }
    assert!(labelled(&rt, RESTORED).is_none());
    for letter in ["d", "s", "t", "o", "r", "p"] {
        text(&mut rt, letter);
    }
    assert!(writes().is_empty(), "{:?}", writes());
    assert!(rt.state.panes.sign_ins.vault.panel().is_none());
    assert!(rt.state.panes.sign_ins.remove.is_none());
}

/// The vault refuses a clear because the row changed on another computer
/// after the list was read (`conflict`): the row says so in plain words,
/// naming itself as the list does and showing no code, and the list is read
/// once so the page shows the latest. Nothing is sent again on its own.
#[test]
fn a_stale_clear_names_the_row_shows_no_code_and_reads_the_list_once() {
    const STALE: &str = "Work Antigravity changed somewhere else before your change arrived, so nothing was changed. This page now shows the latest. Try again.";
    let mut named = suspension("needs_sign_in");
    named["name"] = json!("Work Antigravity");
    let mut rt = window_with(vec![other(), named.clone()]);
    wait(&mut rt, SUSPENDED, |rt| drawn(rt, SUSPENDED));
    let reads = || {
        ROUTE.with_borrow(|route| {
            route
                .reads
                .iter()
                .filter(|read| read.kind == ReadKind::List)
                .count()
        })
    };
    let before = reads();
    let button = rect_of(&rt, &control(ID, "clear-condition")).unwrap();
    click(&mut rt, button);
    assert_eq!(writes().len(), 1, "the press sent one clear");

    let refusal = json!({"result": {"error": {"class": "permanent", "code": "conflict",
        "message": "row changed"}}});
    answer_write(&mut rt, serde_json::to_vec(&refusal).unwrap());
    wait(&mut rt, "the row says the change was refused", |rt| {
        drawn(rt, STALE)
    });
    assert_eq!(reads(), before + 1, "the list is read once");
    let shown: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.text)
        .collect();
    for code in ["conflict", "row changed", "Details"] {
        assert!(
            !shown.iter().any(|text| text.contains(code)),
            "the page shows {code:?}: {shown:?}"
        );
    }

    answer_read(&mut rt, vec![other(), named]);
    for _ in 0..30 {
        rt.frame(1. / 60.);
    }
    assert_eq!(writes().len(), 1, "a refused clear was sent again");
    assert_eq!(reads(), before + 1, "the list was read more than once");
}
