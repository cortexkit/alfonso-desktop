//! Window tests of the Simulation tab over the draft samples: what it asks
//! routing, what it shows of the answers, and what each control does. The
//! test stands in for the connection, so nothing is sent.

use alfonso_core::panes::settings::navigation::Tab;
use alfonso_core::panes::settings::routing_page::simulation::MapView;
use alfonso_core::wire::routing_page::{Failure, simulation_reply};
use rune::{Key, Runtime};
use serde_json::{Value, json};

use super::super::tests::{
    answer, click_on, drafted, draws, focused, in_window, pane, part, push, read, says, unread,
    works,
};
use super::super::{tabs, words};
use super::inputs::{Scale, TASK, example_part, plan_part};
use super::map::MAP;
use super::*;
use crate::screen_tests::{rect_of, settle};
use crate::source::routing_page as source;
use crate::source::routing_page::tests::{
    self as wire, DELEGATED as MASON, PAGE, PAGE_CHANGE, SUMMARY, sample, with,
};
use crate::state::FIRST;

mod asking;
mod controls;
mod shows;

const SIMULATE: &str =
    include_str!("../../../../../fixtures/route-settings-draft-3/simulate.reply.json");
const OUT: &str =
    include_str!("../../../../../fixtures/route-settings-draft-3/simulate-out-of-quota.reply.json");
const REQUEST: &str =
    include_str!("../../../../../fixtures/route-settings-draft-3/simulate.request.json");
const REQUEST_OUT: &str = include_str!(
    "../../../../../fixtures/route-settings-draft-3/simulate-out-of-quota.request.json"
);
const WITHDRAWN: &str =
    include_str!("../../../../../fixtures/route-settings-draft-3/page-withdrawn.reply.json");

const ATHENA: &str = "prefrontal.athena";
const SOL: &str = "GPT-6.2 Sol (OpenAI)";

/// A job asked for: by which window, the request's number and its body.
type Asked = (WindowId, u64, Value);

/// The jobs asked for since the last look. Nothing else is, but for the
/// models an order can hold.
fn jobs(rt: &mut Runtime<App>) -> Vec<Asked> {
    let mut jobs = Vec::new();
    rt.update(|s, _| {
        for call in wire::calls(s) {
            match call {
                source::Request::Simulation {
                    window,
                    number,
                    query,
                } => jobs.push((window, number, serde_json::to_value(&query).unwrap())),
                source::Request::Choices { .. } => {}
                other => panic!("only jobs are asked about here, not {other:?}"),
            }
        }
    });
    jobs
}

#[track_caller]
fn one_job(rt: &mut Runtime<App>) -> Asked {
    let mut jobs = jobs(rt);
    assert_eq!(jobs.len(), 1, "{jobs:?}");
    jobs.remove(0)
}

/// Routing answers the job with this number.
fn job_answered(rt: &mut Runtime<App>, (window, number): (WindowId, u64), reply: &Value) {
    let reply = simulation_reply(reply.to_string().as_bytes());
    job_settled(rt, (window, number), reply);
}

fn job_settled(
    rt: &mut Runtime<App>,
    (window, number): (WindowId, u64),
    reply: Result<Simulation, Failure>,
) {
    rt.update(move |s, _| {
        source::take(
            &mut s.data,
            source::Answer::Simulated {
                window,
                number,
                reply: Box::new(reply),
            },
        );
    });
    settle(rt, 3);
}

/// Answers the one job asked for, and returns what was asked.
#[track_caller]
fn answered(rt: &mut Runtime<App>, reply: &Value) -> Value {
    let (window, number, asked) = one_job(rt);
    job_answered(rt, (window, number), reply);
    asked
}

/// The tab in the first window, high enough to show all of it. The page is
/// read, and its first job waits for the answer.
fn on_tab(mut rt: Runtime<App>) -> Runtime<App> {
    rt.set_viewport((1280., 1500.), 1.);
    settle(&mut rt, 3);
    let tab = tabs::tab_key(pane(&rt, FIRST), Tab::Simulation);
    click_on(&mut rt, &tab);
    rt
}

/// The same with the sample's answer.
fn shown_tab() -> Runtime<App> {
    let mut rt = on_tab(read());
    answered(&mut rt, &sample(SIMULATE));
    rt
}

/// Picks a task in the list of tasks, by its name.
#[track_caller]
fn pick_task(rt: &mut Runtime<App>, name: &str) {
    let picker = part(rt, TASK);
    click_on(rt, &picker);
    let item = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.role == "menuitemradio" && e.label.as_deref() == Some(name))
        .unwrap_or_else(|| panic!("{name} isn't in the list"));
    crate::screen_tests::click(rt, item.rect);
    settle(rt, 5);
}

fn focus(rt: &mut Runtime<App>, key: &str) {
    let key = key.to_owned();
    rt.update(move |_, tx| tx.focus(key, true));
    settle(rt, 2);
}

/// What a screen reader says of the element with this key: its name and its
/// value.
#[track_caller]
fn spoken(rt: &Runtime<App>, key: &str) -> (String, Option<String>) {
    let tree = rt.accessibility_tree();
    let (_, node) = tree
        .nodes
        .iter()
        .find(|(_, node)| node.author_id() == Some(key))
        .unwrap_or_else(|| panic!("{key} isn't spoken"));
    let label = node.label().unwrap_or_default().to_owned();
    (label, node.value().map(str::to_owned))
}

/// Every name a screen reader gives something in the window.
fn labels(rt: &Runtime<App>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| Some(e.label?.to_string()))
        .collect()
}

#[track_caller]
fn hears(rt: &Runtime<App>, words: &str) {
    let labels = labels(rt);
    assert!(
        labels.iter().any(|label| label == words),
        "{words:?} isn't among {labels:#?}"
    );
}

fn at(rt: &Runtime<App>) -> (Number, Number) {
    let view = &views(&rt.state, FIRST).routing_page.simulation;
    (view.iq, view.eq)
}

fn point(iq: u32, eq: u32) -> (Number, Number) {
    (iq.into(), eq.into())
}

/// The middle of the map's cell at `across` and `up`, from the easiest
/// corner. The samples' maps have 21 cells each way.
fn on_map(rt: &Runtime<App>, across: usize, up: usize) -> (f32, f32) {
    let [x, y, w, h] = rect_of(rt, &part(rt, MAP)).expect("the map is drawn");
    let share = |cell: usize| (cell as f32 + 0.5) / 21.;
    (x + share(across) * w, y + (1. - share(up)) * h)
}
