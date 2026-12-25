//! Sign-ins & keys in a window while Model Catalog has withdrawn its list of
//! AI models and prices, over a recorded route: what the page still offers,
//! and that nothing is sent from what it no longer does.

use std::cell::RefCell;
use std::path::PathBuf;

use alfonso_core::gate::Gate;
use alfonso_core::sign_ins::plans::{LET_VAULT_FIND_PLAN, WITHDRAWN};
use alfonso_core::sign_ins::state::{Effect, Read, ReadKind, WriteBody};
use alfonso_core::sign_ins::uses::Section;
use rune::render::write_png;
use rune::{Key, Runtime};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::version_pictures::drawn;
use super::{
    App, click, focused, key, labelled, pane_key, rect_of, row_key, text, wait, window_of, words,
};
use crate::panes::sign_ins::TITLE;
use crate::panes::sign_ins::route::{self, Arrival};
use crate::panes::sign_ins::scenes::{self, Preview, withdrawn::refusal};

/// The two reference window sizes.
const SIZES: [(f32, f32); 2] = [(980., 640.), (1280., 800.)];
const SET: &str = "sign-ins-set-this-plan";
const PRO: &str = "sign-ins-plan-pro";

#[derive(Default)]
struct Recorded {
    reads: Vec<Read>,
    writes: Vec<Value>,
}

thread_local! {
    static RECORDED: RefCell<Recorded> = RefCell::new(Recorded::default());
}

fn record(effect: Effect) {
    RECORDED.with_borrow_mut(|recorded| match effect {
        Effect::Read(read) => recorded.reads.push(read),
        Effect::Write {
            body: WriteBody::Plain((_, _, body)),
            ..
        } => recorded.writes.push(serde_json::from_slice(&body).unwrap()),
        Effect::WatchInventory(_) => {}
        _ => panic!("only reads and plain writes are expected here"),
    });
}

fn writes() -> Vec<Value> {
    RECORDED.with_borrow(|recorded| recorded.writes.clone())
}

/// The sign-ins the page's picture scenes show, with Claude's plan set by the person, so that
/// its panel also offers to let the vault find it.
fn rows() -> Vec<Value> {
    let mut rows = scenes::rows(Preview::Plan, 0);
    rows[0]["plan"]["source"] = json!("operator");
    rows
}

fn window(size: (f32, f32)) -> Runtime<App> {
    RECORDED.with_borrow_mut(|recorded| *recorded = Recorded::default());
    let mut rt = window_of(size);
    rt.update(|s, _| {
        s.show_view_keyed(TITLE);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.panes.sign_ins.vault = scenes::inventory(rows(), false);
        s.panes.sign_ins.run_effect = Some(|_, effect, _| record(effect));
    });
    wait(&mut rt, "the inventory took focus", |rt| {
        focused(rt) == Some(pane_key(1))
    });
    rt.window_focus(true);
    rt.frame(0.);
    rt
}

fn answer(rt: &mut Runtime<App>, kind: ReadKind, reply: Result<Value, CallError>) {
    let read = RECORDED.with_borrow(|recorded| {
        let asked = recorded.reads.iter().rev().find(|read| read.kind == kind);
        asked.expect("the read was asked for").clone()
    });
    let reply = reply.map(|body| serde_json::to_vec(&body).unwrap());
    rt.update(move |s, tx| {
        route::apply(s, Arrival::Read(read, reply), tx);
    });
    rt.frame(0.);
}

/// The connection comes back and the vault lists the same sign-ins, so each
/// provider's prices are asked for again.
fn reconnect(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        for effect in s.panes.sign_ins.vault.reconnect() {
            record(effect);
        }
    });
    answer(rt, ReadKind::List, Ok(json!({"result":{"rows":rows()}})));
}

fn prices() -> ReadKind {
    ReadKind::Prices("anthropic".into())
}

fn press(rt: &mut Runtime<App>, control: &str) {
    wait(rt, control, |rt| rect_of(rt, control).is_some());
    let rect = rect_of(rt, control).unwrap();
    click(rt, rect);
}

/// Opens Claude's row, unless it is open.
fn open_claude(rt: &mut Runtime<App>) {
    if rt.state.panes.sign_ins.vault.opened_row() != Some("claude") {
        press(
            rt,
            &format!("{}-disclose", row_key(1, Section::AiModels, "claude")),
        );
    }
}

fn set_a_plan() -> String {
    format!("{}-set-plan", row_key(1, Section::AiModels, "claude"))
}

fn panel_open(rt: &Runtime<App>) -> bool {
    rt.state.panes.sign_ins.vault.plan_picker_row() == Some("claude")
}

/// Opens Claude's plan panel and picks Pro in it, and gives where the button
/// that sets it was drawn.
fn pick_pro(rt: &mut Runtime<App>) -> [f32; 4] {
    press(rt, &set_a_plan());
    press(rt, PRO);
    wait(rt, "Pro was picked", |rt| {
        rt.state.panes.sign_ins.tier.as_deref() == Some("pro")
    });
    rect_of(rt, SET).unwrap()
}

#[test]
fn the_plan_panel_of_a_withdrawn_list_offers_only_close_and_sends_nothing() {
    for size in SIZES {
        let mut rt = window(size);
        open_claude(&mut rt);
        reconnect(&mut rt);
        let set = pick_pro(&mut rt);
        assert!(labelled(&rt, LET_VAULT_FIND_PLAN).is_some());
        assert!(words(&rt, "Max 20x, set by you"));

        // Another provider's read brings the refusal. The panel closes under
        // the pointer, and the press that was on its way sends nothing.
        answer(&mut rt, ReadKind::Prices("openai".into()), Err(refusal()));
        assert!(!panel_open(&rt), "{size:?}");
        wait(&mut rt, "the panel left", |rt| rect_of(rt, SET).is_none());
        click(&mut rt, set);
        assert_eq!(writes(), [] as [Value; 0], "{size:?}");

        // The press fell on what stands there now, which may be another row.
        open_claude(&mut rt);
        press(&mut rt, &set_a_plan());
        wait(&mut rt, "the panel says why", |rt| words(rt, WITHDRAWN));
        assert!(words(&rt, "Claude’s plan"));
        assert!(!words(&rt, "Max 20x, set by you"), "{size:?}");
        for key in [SET, PRO] {
            assert_eq!(rect_of(&rt, key), None, "{size:?}: {key}");
        }
        assert_eq!(labelled(&rt, LET_VAULT_FIND_PLAN), None, "{size:?}");

        // The keyboard is on the page: the keys that choose and set a plan do
        // nothing, Escape and Close close, and `p` opens the panel again.
        assert_eq!(focused(&rt), Some(pane_key(1)));
        key(&mut rt, Key::Down);
        key(&mut rt, Key::Enter);
        assert!(panel_open(&rt), "{size:?}");
        key(&mut rt, Key::Escape);
        assert!(!panel_open(&rt));
        text(&mut rt, "p");
        wait(&mut rt, "`p` opened it again", |rt| words(rt, WITHDRAWN));
        let close = labelled(&rt, "Close").expect("the panel has Close");
        click(&mut rt, close);
        assert!(!panel_open(&rt));
        text(&mut rt, "p");
        wait(&mut rt, "`p` opened it once more", |rt| {
            words(rt, WITHDRAWN)
        });
        click(&mut rt, set);
        assert_eq!(writes(), [] as [Value; 0], "{size:?}");
    }
}

#[test]
fn an_outage_leaves_the_plans_in_sight_but_none_can_be_set_until_a_read_answers() {
    let mut rt = window(SIZES[1]);
    open_claude(&mut rt);
    reconnect(&mut rt);
    pick_pro(&mut rt);
    let refused = CallError::Module(
        serde_json::from_str(include_str!(
            "../../../../fixtures/fusiform-plan-prices-trust-v1/unavailable.json"
        ))
        .unwrap(),
    );
    answer(&mut rt, prices(), Err(refused));
    wait(&mut rt, "the panel says the prices can't be read", |rt| {
        words(rt, "Model Catalog can’t be reached right now.")
    });
    assert!(!words(&rt, WITHDRAWN), "an outage is not a withdrawal");
    press(&mut rt, SET);
    rt.update(|_, tx| tx.focus(pane_key(1), true));
    key(&mut rt, Key::Enter);
    assert_eq!(
        writes(),
        [] as [Value; 0],
        "set from prices no read confirmed"
    );
    assert!(panel_open(&rt), "a plan that can't be set stays picked");

    reconnect(&mut rt);
    let listed = json!({"prices":[
        {"provider_id":"anthropic","tier":"pro","name":"Pro","price":{"minor_units":2000}}
    ]});
    answer(&mut rt, prices(), Ok(listed));
    let set = pick_pro(&mut rt);
    click(&mut rt, set);
    assert_eq!(
        writes(),
        [json!({"method":"operator.op","params":
            {"op":"admin.set_plan","v":2,"credential_id":"claude","plan_tier":"pro"}})]
    );
}

/// The states compared with reference pictures, by the reference
/// picture's name.
const DRAWINGS: [(&str, &str); 3] = [
    ("plan", "sign-ins-plan-withdrawn"),
    ("manual", "key-cost-withdrawn"),
    ("remove", "key-cost-withdrawn-remove"),
];

/// Draws each state at each size into the folder
/// `ALFONSO_WITHDRAWN_PICTURES` names.
#[test]
#[ignore = "draws pictures into the folder ALFONSO_WITHDRAWN_PICTURES names"]
fn withdrawn_list_pictures() {
    let folder = PathBuf::from(
        std::env::var_os("ALFONSO_WITHDRAWN_PICTURES")
            .expect("ALFONSO_WITHDRAWN_PICTURES names the folder for the pictures"),
    );
    std::fs::create_dir_all(&folder).unwrap();
    for (picture, scene) in DRAWINGS {
        for size in SIZES {
            let (_, pixels) = drawn(scene, size);
            let place = folder.join(format!("{picture}-{}.png", size.0));
            write_png(&place, size.0 as u32 * 2, size.1 as u32 * 2, &pixels).unwrap();
        }
    }
}
