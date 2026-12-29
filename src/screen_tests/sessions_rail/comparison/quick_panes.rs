//! A quick session in all the panes it can have, as its window draws them.
//! Pictures are written by hand, on a computer with a graphics device:
//!
//! `SESSIONS_CAPTURE=<folder> cargo test -p alfonso-desktop --lib -- \
//!  --ignored capture_quick_panes`
//!
//! writes `<folder>/<state>-<width>.png` at 980, 1280 and 1728 points wide
//! for the states `panes` (the app's default page: the Chat with the context
//! map behind its tab, the Context strip and the Breakdown), `map` (the map
//! shown in the Chat's pane, which still names the session), `breakdown`,
//! `context` and `steps` (each zoomed to, naming the session in the Chat's
//! place), `step` and `part` (the dialogs they open), `unreached` (Magic
//! Context can't be reached) and `unavailable` (a session nothing was ever
//! read of).
//!
//! The chat is the sample built in [`super::quick_chat`], and the figures beside it
//! are Magic Context's recorded answers for another one.
//!
//! `capture_quick_cache` writes the Cache of a session hosted in OpenCode the
//! same way, over made-up model steps: `cache` (the app's default page, with
//! the strip over the Chat), `cache-zoomed` (zoomed to, naming the session,
//! with a step picked), `cache-tabs` (a strip under tabs, as low as such a
//! pane gets, beside a card and the chart) and `cache-unavailable` (another
//! session could have the same steps).
//!
//! `capture_panes_mode` writes the mode in which keys move between the panes,
//! as `mode-<state>-<width>.png`: `before` (the Chat's pane itself has the
//! keyboard, and the status bar names the key that starts it), `chat` and
//! `strip` (moving, from the Chat and from the Context strip), `resized`,
//! `zoomed`, and `menu` (the pane's own menu, which ends it). It also writes
//! them for a window too narrow for all of the mode's keys.

use alfonso_core::views::{Component, Extent, Node, column, row};
use rune::{Key, KeyEvent, Mods};
use serde_json::{Value, json};

use super::quick_chat::{Album, chat_page, contested, list_open_code, show_open_code};
use super::quick_personas::SIZES;
use super::*;
use crate::holder::pane_key;
use crate::screen_tests::menus;
use crate::screen_tests::sessions_rail::chat::readers::{
    arrange, every_reader, pane_of, serve, tabbed,
};
use crate::screen_tests::sessions_rail::chat::until_drawn;
use crate::source::quick_sessions::area;
use crate::state::FIRST;

/// Zooms the session to its pane with `component`, or back out of it.
fn zoom(rig: &mut Rig, component: Component) {
    let pane = pane_of(&rig.rt, component);
    rig.rt.update(move |s, _| {
        let at = area::visit(s, FIRST).unwrap().at();
        assert!(area::toggle_zoom(s, FIRST, at, pane));
    });
    rig.frames(3);
}

/// Has the session's panes read again, now that they are answered: a pane
/// that comes into sight asks afresh.
fn read_again(rig: &mut Rig) {
    zoom(rig, Component::Chat);
    zoom(rig, Component::Chat);
    until_drawn(rig, "/ 99k");
}

#[test]
#[ignore = "writes PNGs and needs an off-screen GPU"]
fn capture_quick_panes() {
    for size in SIZES {
        let named = |state: &str| format!("{state}-{}", size.0);
        chat_page(size, false, false, |rig, _, recorder| {
            let mut album = Album::new(size);
            rig.settle();
            album.add(&mut rig.rt, &named("unreached"));
            serve(recorder);
            read_again(rig);
            album.add(&mut rig.rt, &named("panes"));
            let chat = pane_of(&rig.rt, Component::Chat);
            click_key(&mut rig.rt, &format!("tab-{chat}-context map"));
            rig.until("the map drawn", |rig| {
                element(&rig.rt, &format!("context-map-{chat}")).is_some()
            });
            album.add(&mut rig.rt, &named("map"));
            for (component, state) in [
                (Component::Breakdown, "breakdown"),
                (Component::Context, "context"),
            ] {
                zoom(rig, component);
                rig.settle();
                album.add(&mut rig.rt, &named(state));
                zoom(rig, component);
            }
            until_drawn(rig, "Reasoning");
            let breakdown = pane_of(&rig.rt, Component::Breakdown);
            click_key(
                &mut rig.rt,
                &format!("breakdown-part-{breakdown}-history_summaries"),
            );
            rig.settle();
            album.add(&mut rig.rt, &named("part"));
        });
        chat_page(size, false, false, |rig, _, recorder| {
            let mut album = Album::new(size);
            serve(recorder);
            arrange(rig, every_reader());
            read_again(rig);
            zoom(rig, Component::StepLog);
            album.add(&mut rig.rt, &named("steps"));
            let log = pane_of(&rig.rt, Component::StepLog);
            click_key(&mut rig.rt, &format!("step-log-head-{log}-design.2"));
            rig.settle();
            album.add(&mut rig.rt, &named("step"));
        });
        chat_page(size, false, false, |rig, _, recorder| {
            contested(rig, recorder, (A, "Studio"));
            click_row(&mut rig.rt, A, "rival");
            Album::new(size).add(&mut rig.rt, &named("unavailable"));
        });
    }
}

/// Presses `key` in the session's window, with Shift for `shift`.
fn key(rig: &mut Rig, key: Key, shift: bool) {
    let mods = Mods {
        shift,
        ..Mods::default()
    };
    rig.rt.key(KeyEvent { key, mods });
    rig.frames(3);
}

#[test]
#[ignore = "writes PNGs and needs an off-screen GPU"]
fn capture_panes_mode() {
    // The last is narrower than the bar needs for all of the mode's keys.
    for size in SIZES.into_iter().chain([(560, 640)]) {
        let named = |state: &str| format!("mode-{state}-{}", size.0);
        chat_page(size, false, false, |rig, _, recorder| {
            let mut album = Album::new(size);
            serve(recorder);
            arrange(rig, every_reader());
            read_again(rig);
            until_drawn(rig, "Reasoning");
            let [chat, context, breakdown] =
                [Component::Chat, Component::Context, Component::Breakdown]
                    .map(|component| pane_of(&rig.rt, component));
            focus(&mut rig.rt, &pane_key(chat));
            album.add(&mut rig.rt, &named("before"));
            key(rig, Key::Text("w".into()), false);
            album.add(&mut rig.rt, &named("chat"));
            key(rig, Key::Tab, false);
            assert_eq!(rig.rt.state.navigated_pane(FIRST), Some(context));
            album.add(&mut rig.rt, &named("strip"));
            key(rig, Key::Down, false);
            assert_eq!(rig.rt.state.navigated_pane(FIRST), Some(breakdown));
            for _ in 0..4 {
                key(rig, Key::Left, true);
                key(rig, Key::Down, true);
            }
            album.add(&mut rig.rt, &named("resized"));
            key(rig, Key::Text("z".into()), false);
            album.add(&mut rig.rt, &named("zoomed"));
            key(rig, Key::Escape, false);
            let [x, y, ..] = rect_of(&rig.rt, &pane_key(breakdown)).unwrap();
            menus::secondary(&mut rig.rt, [x + 8., y + 12., 0., 0.]);
            album.add(&mut rig.rt, &named("menu"));
        });
    }
}

/// Ninety made-up steps of a coding session that ended at `now`, on the shape
/// of Spending Tracker's recorded rows: its prompt grows, falls twice as the
/// context is reduced, and loses its cached prefix now and then.
fn made_steps(params: &Value, now: i64) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures/usage-cache-steps-v1/reply-streaming.json");
    let mut reply: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let one = reply["result"]["steps"][1].clone();
    let mut prompt = 18_000;
    let rows = (0..90_i64).map(|at| {
        prompt += 900 + (at * 37) % 1_700;
        if at % 38 == 37 {
            prompt -= 34_000;
        }
        let (verdict, cached) = match at {
            0 => ("cold_start", 0),
            _ if at % 38 == 37 => ("bust", prompt / 5),
            _ if at % 29 == 11 => ("full_bust", 0),
            _ if at % 11 == 6 => ("stable", prompt * 7 / 10),
            _ => ("stable", prompt * 96 / 100),
        };
        let mut row = one.clone();
        row["cursor"] = json!(at + 1);
        row["step_ref"] = json!(format!("made-{at}"));
        row["run_id"] = json!(format!("run-{}", at / 5));
        row["occurred_at_ms"] = json!(now - (90 - at) * 150_000);
        row["prompt"] = json!(prompt);
        row["cache_read"] = json!(cached);
        row["cache_write"] = json!(0);
        row["input"] = json!(prompt - cached);
        row["verdict"] = json!(verdict);
        row
    });
    let rows: Vec<Value> = rows.collect();
    let result = &mut reply["result"];
    result["steps"] = json!(rows);
    result["harness"] = params["harness"].clone();
    result["session"] = params["session"].clone();
    reply
}

#[test]
#[ignore = "writes PNGs and needs an off-screen GPU"]
fn capture_quick_cache() {
    const STEPS: &str = "usage.cache.steps";
    let drawn = |rig: &mut Rig, part: &'static str| {
        rig.until("the steps drawn", |rig| {
            let pane = pane_of(&rig.rt, Component::Cache);
            element(&rig.rt, &format!("cache-{pane}-{part}")).is_some()
        });
    };
    for size in SIZES {
        let named = |state: &str| format!("{state}-{}", size.0);
        chat_page(size, false, false, |rig, _, recorder| {
            let mut album = Album::new(size);
            let now = rig.rt.state.model.now;
            serve(recorder);
            recorder
                .script
                .serve(STEPS, move |params| made_steps(params, now));
            show_open_code(rig, recorder);
            until_drawn(rig, "Reasoning");
            drawn(rig, "strip");
            album.add(&mut rig.rt, &named("cache"));
            zoom(rig, Component::Cache);
            drawn(rig, "full");
            let pane = pane_of(&rig.rt, Component::Cache);
            let number = crate::panes::cache::number_at(&rig.rt.state, pane, 75);
            click_key(&mut rig.rt, &format!("cache-{pane}-plot-step-{number}"));
            album.add(&mut rig.rt, &named("cache-zoomed"));
            zoom(rig, Component::Cache);

            list_open_code(rig, recorder, (2, "twin"), "opencode");
            until_drawn(rig, alfonso_core::panes::cache::UNAVAILABLE);
            album.add(&mut rig.rt, &named("cache-unavailable"));
        });
        chat_page(size, false, false, |rig, _, recorder| {
            let now = rig.rt.state.model.now;
            serve(recorder);
            recorder
                .script
                .serve(STEPS, move |params| made_steps(params, now));
            arrange(
                rig,
                row(vec![
                    (Node::pane(40, Component::Chat), Extent::Fr(1.)),
                    (
                        column(vec![
                            (
                                tabbed(46, &[Component::Cache, Component::Context]),
                                Extent::Px(80.),
                            ),
                            (Node::pane(47, Component::Cache), Extent::Px(120.)),
                            (Node::pane(48, Component::Cache), Extent::Fr(1.)),
                        ]),
                        Extent::Fr(1.),
                    ),
                ]),
            );
            show_open_code(rig, recorder);
            drawn(rig, "strip");
            rig.settle();
            Album::new(size).add(&mut rig.rt, &named("cache-tabs"));
        });
    }
}
