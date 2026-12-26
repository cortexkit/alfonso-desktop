//! Served by from the keyboard, in a window over Agent Coordination's
//! v1.12 `fresh` read, whose capabilities list each candidate
//! module's own tools. Code reading (`code.read/v1`) is served by
//! `fixture-read` (`read`, `outline`) and could be by `fixture-conflict`,
//! whose one tool is `web`. Picking `fixture-conflict` lists `web`, on;
//! unchecking it, going back to `fixture-read` and forward again keeps each
//! module's checks; Save sends the write Agent Coordination recorded
//! (`configure_served_by_change`), which names the new module and only its
//! own unchecked tool.

use alfonso_core::wire::Op;
use rune::{Key, KeyEvent, Runtime};
use serde_json::{Value, json};

use super::*;
use crate::dialog::details::tests::{default_reply, press, sent, show};
use crate::screen_tests::{rect_of, settle};

const SAMPLES: &str = include_str!("../../../../fixtures/agent-configuration-v1.12/samples.json");

fn case(name: &str) -> Value {
    let samples: Value = serde_json::from_str(SAMPLES).expect("the pinned samples read");
    samples[name].clone()
}

/// The recorded write was made at revision 3, at which no read is
/// recorded: the `fresh` read is answered at that revision.
fn read_at_3() -> Value {
    let mut reply = case("fresh")["reply"].clone();
    reply["result"]["revision"] = json!(3);
    reply
}

fn code_read() -> Item {
    Item::capability("code.read/v1")
}

fn focused(rt: &Runtime<App>) -> Option<String> {
    element(rt, |e| e.focused).and_then(|e| e.key)
}

fn tap(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent::from(key));
    settle(rt, 3);
}

/// Code reading's module and tools as the page's draft holds them: each
/// tool's name and whether it is on.
fn held(rt: &Runtime<App>) -> (Option<String>, Vec<(String, bool)>) {
    let page = opened(&rt.state, crate::state::FIRST).expect("the page is open");
    let draft = page.draft.as_ref().expect("the page holds a read");
    let capability = draft
        .edited()
        .capabilities()
        .find(|found| found.tag == code_read().id)
        .expect("Code reading");
    let tools = capability
        .tools
        .iter()
        .map(|tool| (tool.name.clone(), !tool.unticked))
        .collect();
    (capability.served_by.clone(), tools)
}

fn tools(names: &[(&str, bool)]) -> Vec<(String, bool)> {
    names
        .iter()
        .map(|(name, on)| ((*name).to_owned(), *on))
        .collect()
}

/// Whether the opened list draws a check for `tool`.
fn listed(rt: &Runtime<App>, tool: &str) -> bool {
    rect_of(rt, &tool_key(&code_read(), tool)).is_some()
}

/// Opens the Served by menu from the keyboard, moves to the other module
/// with `arrow` and picks it with Return.
fn pick_by_keys(rt: &mut Runtime<App>, from: &str, arrow: Key, to: &str) {
    let picker = control_key(&code_read(), "served");
    reveal(rt, &picker);
    rt.update(|_, tx| crate::ui::focus(tx, picker.clone()));
    settle(rt, 3);
    tap(rt, Key::Enter);
    wait_for(rt, "the menu on the module picked", |rt| {
        rt.state.windows.first().menu.is_some() && focused(rt).as_deref() == Some(from)
    });
    tap(rt, arrow);
    wait_for(rt, "the other module highlighted", |rt| {
        focused(rt).as_deref() == Some(to)
    });
    tap(rt, Key::Enter);
    wait_for(rt, "the menu closed", |rt| {
        rt.state.windows.first().menu.is_none()
    });
}

/// From the keyboard: the other module's own tools show, all on; one
/// unchecked stays unchecked over a switch back and forward again, while
/// the first module's come back as they were; Save sends the recorded
/// write once, naming no tool of the module picked over.
#[test]
fn a_module_picked_by_keys_shows_and_saves_its_own_tools() {
    let (mut rt, id, calls) = crate::dialog::details::tests::window();
    let seen = calls.clone();
    rt.update(move |s, _| {
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            let reply = match op {
                Op::CoreAgentConfiguration => read_at_3(),
                Op::CoreAgentConfigure => case("configure_served_by_change")["reply"].clone(),
                _ => return default_reply(&seen, op, params),
            };
            seen.borrow_mut().push((op, params));
            Ok(reply.to_string().into_bytes())
        }));
    });
    show(&mut rt, &id);
    wait_for(&mut rt, "what it is made of", |rt| {
        crate::dialog::details::tests::made_of_shown(rt)
    });
    crate::dialog::details::tests::turn_to(
        &mut rt,
        alfonso_core::panes::details_dialog::window::Part::Tools,
    );
    wait_for(&mut rt, "the page's rows", |rt| {
        page_open(rt) && text(rt, "Code reading")
    });
    press_row(&mut rt, &control_key(&code_read(), "open"));
    wait_for(&mut rt, "the serving module's tools", |rt| {
        listed(rt, "outline")
    });

    // The menu lists fixture-conflict, then fixture-read, which is picked.
    pick_by_keys(&mut rt, "menu-item-1", Key::Up, "menu-item-0");
    wait_for(&mut rt, "the new module's tool", |rt| {
        listed(rt, "web") && !listed(rt, "outline") && !listed(rt, "read")
    });
    assert_eq!(
        held(&rt),
        (Some("fixture-conflict".into()), tools(&[("web", true)]))
    );
    press_row(&mut rt, &tool_key(&code_read(), "web"));
    wait_for(&mut rt, "the tool unchecked", |rt| {
        held(rt).1 == tools(&[("web", false)]) && note(rt).as_deref() == Some("1 change")
    });

    pick_by_keys(&mut rt, "menu-item-0", Key::Down, "menu-item-1");
    wait_for(&mut rt, "the first module's tools again", |rt| {
        listed(rt, "read") && listed(rt, "outline") && !listed(rt, "web")
    });
    assert_eq!(
        held(&rt),
        (
            Some("fixture-read".into()),
            tools(&[("read", true), ("outline", true)])
        )
    );
    assert_eq!(note(&rt), None, "back as read");

    pick_by_keys(&mut rt, "menu-item-1", Key::Up, "menu-item-0");
    wait_for(&mut rt, "the new module's tool as left", |rt| {
        listed(rt, "web") && held(rt).1 == tools(&[("web", false)])
    });

    let _ = crate::gate::take_authorized();
    press(&mut rt, SAVE);
    wait_for(&mut rt, "the batch", |_| {
        sent(&calls, Op::CoreAgentConfigure).len() == 1
    });
    let recorded = case("configure_served_by_change")["request"]["params"].clone();
    let batch = &sent(&calls, Op::CoreAgentConfigure)[0];
    assert_eq!(batch["agentId"], json!(id));
    assert_eq!(batch["changes"], recorded["changes"]);
    assert_eq!(batch["expectedRevision"], recorded["expectedRevision"]);
    wait_for(&mut rt, "the details again", super::page_done);
    settle(&mut rt, 10);
    assert_eq!(
        sent(&calls, Op::CoreAgentConfigure).len(),
        1,
        "sent once, never again by the app"
    );
}
