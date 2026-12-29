//! Window tests of a task's own page. The test stands in for the connection:
//! the replies are the draft samples, some with members added that the
//! samples don't hold yet, and every request is compared whole.

use alfonso_core::panes::settings::routing_page::draft::RequestId;
use alfonso_core::wire::ladder_choices;
use alfonso_core::wire::routing_page::{Failure, simulation_reply};
use rune::{ElementInfo, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

use super::super::tests::{
    click_on, draws, focused, in_window, open_b, pane, part, routing_module, says, unread, works,
};
use super::super::{go_to_task, go_to_tasks};
use super::*;
use crate::screen_tests::{click, labelled, rect_of, settle};
use crate::source::routing_page::tests::saves::settings_read;
use crate::source::routing_page::tests::{self as wire, DELEGATED, PAGE, SUMMARY, sample};
use crate::source::routing_page::{Answer, Request, take};
use crate::state::FIRST;

mod add;
mod automatic;
mod order;
mod others;
mod picker;

const B: Option<&str> = Some("routing-page-b");
const RESEARCH: &str = "prefrontal.athena";
const CHATS: &str = "head";
const CHILD: &str = "prefrontal.athena.synthesizer";
const OPUS: &str = "anthropic/claude-opus-5-6";
const SOL: &str = "openai/gpt-6.2-sol";
const TERRA: &str = "openai/gpt-6.1-terra";
const LUNA: &str = "openai/gpt-6-luna";
const NEW: &str = "example/new-model";

const SONNET_HIGH: &str = "google/antigravity-claude-sonnet-5-5:high";
const SOL_HIGH: &str = "openai/gpt-6.2-sol:high";
const RETIRED_HIGH: &str = "example/retired-model:high";

/* The replies. */

fn row<'a>(reply: &'a mut Value, list: &str, id: &str) -> &'a mut Value {
    let rows = reply[list].as_array_mut().unwrap();
    rows.iter_mut().find(|row| row["id"] == id).unwrap()
}

fn page_with(change: impl FnOnce(&mut Value)) -> Value {
    let mut page = sample(PAGE);
    change(&mut page);
    page
}

/// The page with a part of research that routing picks for, and with every
/// plan and model a rule for it.
fn with_child(page: &mut Value) {
    let mut child = row(page, "tasks", DELEGATED).clone();
    child["id"] = json!(CHILD);
    child["title"] = json!("Summary writer");
    row(page, "tasks", RESEARCH)["children"] = json!([child]);
    for list in ["plans", "models"] {
        for each in page[list].as_array_mut().unwrap() {
            each["tasks"][CHILD] = each["tasks"][RESEARCH].clone();
        }
    }
}

/// The models and levels routing offers for the order: Sol and Terra, which
/// can also run as they are, and Grok, which has named levels only.
fn offers() -> Value {
    json!([
        {"provider": "openai", "model": "gpt-6.2-sol", "billing": "subscription", "choices": [
            {"value": SOL},
            {"value": SOL_HIGH, "variant": "high"}
        ]},
        {"provider": "openai", "model": "gpt-6.1-terra", "billing": "subscription", "choices": [
            {"value": TERRA},
            {"value": "openai/gpt-6.1-terra:low", "variant": "low"}
        ]},
        {"provider": "xai", "model": "grok-4.7", "billing": "subscription", "choices": [
            {"value": "xai/grok-4.7:low", "variant": "low"},
            {"value": "xai/grok-4.7:high", "variant": "high"}
        ]}
    ])
}

/* The window. */

/// A window on the page of `task`, as `page` shows it.
fn opened(task: &str, page: &Value) -> Runtime<App> {
    let mut rt = unread();
    let pages = sent(&mut rt).pages;
    let [(id, _)] = pages[..] else {
        panic!("the page is read first, not {pages:?}");
    };
    reply(&mut rt, id, page);
    rt.update(|s, _| settings_read(s));
    go(&mut rt, task);
    assert_eq!(at(&rt), Some(task));
    rt
}

/// The page of `task` opens in the first window.
fn go(rt: &mut Runtime<App>, task: &str) {
    let task = task.to_owned();
    in_window(rt, FIRST, move |s, tx| {
        let pane = crate::panes::settings::settings_pane(s, FIRST).unwrap();
        go_to_task(s, pane, &task, tx);
    });
}

/// The task whose page the first window shows.
fn at(rt: &Runtime<App>) -> Option<&str> {
    let place = &crate::panes::settings::views(&rt.state, FIRST).routing;
    place.task.as_deref()
}

/// What was sent since the last look.
#[derive(Debug, Default)]
struct Sent {
    pages: Vec<(RequestId, Value)>,
    jobs: Vec<(WindowId, u64, Value)>,
    choices: Vec<(u64, Value)>,
}

fn sent(rt: &mut Runtime<App>) -> Sent {
    let mut sent = Sent::default();
    rt.update(|s, _| {
        for call in wire::calls(s) {
            match call {
                Request::Page(request) => {
                    let body = serde_json::to_value(&request.query).unwrap();
                    sent.pages.push((request.id, body));
                }
                Request::Simulation {
                    window,
                    number,
                    query,
                } => {
                    let body = serde_json::to_value(&query).unwrap();
                    sent.jobs.push((window, number, body));
                }
                Request::Choices { number, query } => {
                    let body = serde_json::to_value(&query).unwrap();
                    sent.choices.push((number, body));
                }
                other @ Request::Save(_) => panic!("nothing is saved here: {other:?}"),
            }
        }
    });
    sent
}

/// The changes asked for since the last look.
fn changes(rt: &mut Runtime<App>) -> Vec<Value> {
    let pages = sent(rt).pages.into_iter();
    pages
        .filter_map(|(_, body)| body.get("change").cloned())
        .collect()
}

fn reply(rt: &mut Runtime<App>, id: RequestId, page: &Value) {
    let page = page.clone();
    rt.update(move |s, _| wire::answer_page(s, id, &page));
    settle(rt, 3);
}

/// A minute passes, after which the page is read again. The number of that
/// request, which has no answer yet.
#[track_caller]
fn due(rt: &mut Runtime<App>) -> RequestId {
    rt.update(|s, _| {
        let page = crate::shown::Shown::quiet(&mut s.data.routing_page);
        *page.now.as_mut().unwrap() += std::time::Duration::from_secs(61);
        s.wake_for_poll();
    });
    settle(rt, 3);
    let pages = sent(rt).pages;
    let [(id, body)] = &pages[..] else {
        panic!("the page is read again, not {pages:?}");
    };
    assert_eq!(*body, json!({}));
    *id
}

/// The one change asked for, whole, which routing answers with `page`: a
/// draft of the change over the same settings.
#[track_caller]
fn answered(rt: &mut Runtime<App>, page: &Value) -> Value {
    let mut pages = sent(rt).pages;
    assert_eq!(pages.len(), 1, "{pages:?}");
    let (id, body) = pages.remove(0);
    let mut page = page.clone();
    page["edits"] = json!([{"module_id": "striatum", "layer": "user", "path": "/x", "set": 1}]);
    page["changes"] = sample(wire::PAGE_CHANGE)["changes"].clone();
    reply(rt, id, &page);
    body["change"].clone()
}

/// The models an order can hold come: `models`, or none where they couldn't
/// be read.
#[track_caller]
fn offer(rt: &mut Runtime<App>, models: Option<Value>) {
    let choices = sent(rt).choices;
    let [(number, body)] = &choices[..] else {
        panic!("one order's models are asked for, not {choices:?}");
    };
    assert_eq!(*body, json!({"consumer": SUMMARY}));
    let number = *number;
    let reply = match models {
        Some(models) => {
            let text = json!({"result": {"models": models}}).to_string();
            ladder_choices::Query::accept("striatum", "striatum", text.as_bytes())
        }
        None => Err(ladder_choices::Failure::Unreachable),
    };
    rt.update(move |s, _| take(&mut s.data, Answer::Choices { number, reply }));
    settle(rt, 3);
}

fn simulated(rt: &mut Runtime<App>, window: WindowId, number: u64, answer: Result<Value, Failure>) {
    let answer = answer.and_then(|answer| simulation_reply(answer.to_string().as_bytes()));
    rt.update(move |s, _| {
        let reply = Box::new(answer);
        let answer = Answer::Simulated {
            window,
            number,
            reply,
        };
        take(&mut s.data, answer);
    });
    settle(rt, 3);
}

/* What is drawn, and the person's hand. */

#[track_caller]
fn element(rt: &Runtime<App>, key: &str) -> ElementInfo {
    let drawn = rt.elements().into_iter();
    let mut found = drawn.filter(|e| !e.exiting && e.key.as_deref() == Some(key));
    found.next().unwrap_or_else(|| panic!("{key} isn't drawn"))
}

/// What a screen reader says of the page's part `name`.
#[track_caller]
fn spoken(rt: &Runtime<App>, name: &str) -> String {
    let label = element(rt, &part(rt, name)).label;
    label.map_or_else(String::new, |label| label.to_string())
}

/// Whether the page's part `name` takes a press.
#[track_caller]
fn on(rt: &Runtime<App>, name: &str) -> bool {
    let element = element(rt, &part(rt, name));
    element.focusable && !element.disabled
}

/// Scrolls the page's part `name` into sight and says where it is.
#[track_caller]
fn bring(rt: &mut Runtime<App>, name: &str) -> [f32; 4] {
    let key = part(rt, name);
    let view = crate::panes::settings::scroll(pane(rt, FIRST), "page");
    let to = key.clone();
    rt.update(move |_, tx| tx.scroll_into_view_in(view, to));
    settle(rt, 3);
    rect_of(rt, &key).unwrap_or_else(|| panic!("{key} isn't drawn"))
}

/// A click on the page's part `name`.
#[track_caller]
fn press(rt: &mut Runtime<App>, name: &str) {
    let rect = bring(rt, name);
    click(rt, rect);
    settle(rt, 3);
}

/// A click on the row at `at` of the open menu.
#[track_caller]
fn choose(rt: &mut Runtime<App>, at: usize) {
    click_on(rt, &format!("menu-item-{at}"));
}

fn menu_open(rt: &Runtime<App>, which: Option<&str>) -> bool {
    rt.state.windows.get(which).menu.is_some()
}

fn focus(rt: &mut Runtime<App>, name: &str) {
    bring(rt, name);
    let key = part(rt, name);
    rt.update(move |_, tx| crate::ui::focus(tx, key));
    settle(rt, 3);
}

fn push_with(rt: &mut Runtime<App>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    settle(rt, 3);
}

fn alt() -> Mods {
    Mods {
        alt: true,
        ..Mods::default()
    }
}

/// The body that sets the whole order.
fn order_of(values: &[&str]) -> Value {
    json!({"kind": "task_order", "task": SUMMARY, "order": values})
}

/// The page with its order as `values`.
fn ordered(values: &[&str]) -> Value {
    page_with(|page| {
        let entries = &mut row(page, "tasks", SUMMARY)["order"]["entries"];
        let served = entries.as_array().unwrap().clone();
        let entry = |value: &&str| {
            let known = served.iter().find(|entry| entry["value"] == **value);
            known.cloned().unwrap_or_else(|| {
                let (model, variant) = value.rsplit_once(':').unwrap_or((*value, ""));
                let variant = (!variant.is_empty()).then_some(variant);
                json!({"value": value, "model": model, "variant": variant,
                       "state": "ready", "reason": null})
            })
        };
        *entries = values.iter().map(entry).collect();
    })
}

/// The names in the order's rows, from the top.
fn names_in_order(rt: &Runtime<App>) -> Vec<String> {
    (0..)
        .map_while(|at| {
            let key = part(rt, &super::order::entry_part(at));
            rect_of(rt, &key)?;
            Some(spoken(rt, &super::order::entry_part(at)))
        })
        .collect()
}
