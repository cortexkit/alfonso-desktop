//! Check a task pictured over the fleet's Settings, with AI Model Routing as
//! the running routing provider: the link beside its Accounts heading, and
//! the page showing each recorded preview from `route-settings-v1.3`, a
//! list that couldn't be read, a choice changed after a result, and a long
//! list with long names. Nothing is sent: each picture's visit is laid in
//! place, its answers decoded by the app's own decoders.

use alfonso_core::panes::settings::Page;
use alfonso_core::panes::settings::preview::Selection;
use alfonso_core::wire::catalog::ModelEntry;
use alfonso_core::wire::route_preview::{self, Decision, Task};
use serde_json::{Value, json};

use super::super::check;
use super::fleet::{self, ROUTING};
use crate::source::settings_reads::Driver;
use crate::state::App;

macro_rules! recording {
    ($name:literal) => {
        include_bytes!(concat!("../../../../fixtures/route-settings-v1.3/", $name))
    };
}

/// A pair of `route-consumer-titles-v1`, Routing's samples of the titles a
/// module may give the tasks it declares.
macro_rules! titled {
    ($name:literal) => {
        include_bytes!(concat!(
            "../../../../fixtures/route-consumer-titles-v1/",
            $name
        ))
    };
}

/// The recorded reply of the pair in `bytes`, as the provider sent it.
fn reply(bytes: &[u8]) -> Vec<u8> {
    let pair: Value = serde_json::from_slice(bytes).expect("a recorded pair");
    serde_json::to_vec(&pair["reply"]).expect("a reply")
}

/// A task as Routing lists it, with no title of its own.
fn untitled(id: &str) -> Task {
    Task {
        id: id.into(),
        title: None,
    }
}

/// Routing's recorded list of tasks, with the two tasks that have names.
fn tasks() -> Vec<Task> {
    let mut tasks = route_preview::decode_tasks(&reply(recording!("role-describe-consumers.json")))
        .expect("the recorded list");
    tasks.extend([
        untitled("prefrontal.mason"),
        untitled("prefrontal.sidekick"),
    ]);
    tasks.sort_by(|a, b| a.id.cmp(&b.id));
    tasks
}

/// The models the recordings name, as the model catalog names them.
fn models(s: &mut App) {
    let model = |id: &str, name: &str| ModelEntry {
        id: id.into(),
        name: Some(name.into()),
        provider: "Example provider".into(),
        retired: false,
    };
    Driver::sample_models(
        &mut s.data,
        vec![
            model("fixture-metered/strong", "Strong metered model"),
            model(
                "fixture-subscription/standard",
                "Standard subscription model",
            ),
        ],
    );
}

fn selection(task: &str, reasoning: u8, judgment: u8) -> Selection {
    Selection {
        task: task.into(),
        reasoning,
        judgment,
    }
}

/// Check a task for `selection` over `tasks`, answered by the recorded
/// `pair` when there is one.
fn page(s: &mut App, selection: Selection, tasks: Vec<Task>, pair: Option<&[u8]>) {
    fleet::routing(s, Page::Check(ROUTING.into()));
    models(s);
    let answer = pair.map(|pair| {
        let query = selection.query(&tasks).expect("a listed task");
        Ok(query.reply(&reply(pair)).expect("the recorded decision"))
    });
    check::sample(s, ROUTING, selection, Ok(tasks), answer, None);
}

/// The Routing page, with Check a task beside its Accounts heading.
pub(super) fn routing(s: &mut App) {
    fleet::routing(s, Page::Module(ROUTING.into()));
}

/// Delegated work at reasoning 70: a metered model with an estimate.
pub(super) fn task(s: &mut App) {
    page(
        s,
        Selection::default(),
        tasks(),
        Some(recording!("what-if-mason-70.json")),
    );
}

/// Research at reasoning 30 and judgment 40: a subscription model, and a
/// metered one a saved provider rule excludes, with View rule.
pub(super) fn rule(s: &mut App) {
    page(
        s,
        selection("prefrontal.sidekick", 30, 40),
        tasks(),
        Some(recording!("what-if-operator-exclusion.json")),
    );
}

/// Delegated work at reasoning 100, which no model meets.
pub(super) fn no_pick(s: &mut App) {
    page(
        s,
        selection("prefrontal.mason", 100, 0),
        tasks(),
        Some(recording!("what-if-no-pick.json")),
    );
}

/// The list of tasks couldn't be read.
pub(super) fn failed(s: &mut App) {
    fleet::routing(s, Page::Check(ROUTING.into()));
    check::sample(s, ROUTING, Selection::default(), Err(()), None, None);
}

/// Judgment moved to 40 after the result for 0 came in.
pub(super) fn changed(s: &mut App) {
    fleet::routing(s, Page::Check(ROUTING.into()));
    models(s);
    let tasks = tasks();
    let query = Selection::default().query(&tasks).expect("a listed task");
    let answer = query
        .reply(&reply(recording!("what-if-mason-70.json")))
        .expect("the recorded decision");
    check::sample(
        s,
        ROUTING,
        Selection::default(),
        Ok(tasks),
        Some(Ok(answer)),
        Some(selection("prefrontal.mason", 70, 40)),
    );
}

/// A long task name, long model names and hundreds of other models.
pub(super) fn long(s: &mut App) {
    fleet::routing(s, Page::Check(ROUTING.into()));
    let task = "example-module-with-a-long-name.nightly-research-and-summary-of-everything";
    let route = |i: usize| format!("example-provider/an-unusually-long-model-name-variant-{i}");
    let decision: Decision = serde_json::from_value(json!({
        "iq": 80,
        "pick": {"route": route(0), "billing": "subscription", "cost_usd": null, "variant": "high"},
        "adequate": (0..12).map(|i| json!({
            "route": route(i), "billing": if i % 2 == 0 { "subscription" } else { "pay_per_token" },
            "cost_usd": 0.0004 * i as f64, "task_pricing": {"priceUnit": "task"}
        })).collect::<Vec<_>>(),
        "excluded": (12..400).map(|i| json!({
            "route": route(i), "reason": if i % 3 == 0 { "below_floor" } else { "decommissioned" }
        })).collect::<Vec<_>>()
    }))
    .expect("a decision");
    let mut tasks = tasks();
    tasks.push(untitled(task));
    tasks.sort_by(|a, b| a.id.cmp(&b.id));
    check::sample(
        s,
        ROUTING,
        selection(task, 80, 10),
        Ok(tasks),
        Some(Ok(decision)),
        None,
    );
}

/// Routing's recorded list of titled tasks, with the longest title Routing
/// accepts on the task checked, answered by its recorded preview.
pub(super) fn titled(s: &mut App) {
    let mut tasks = route_preview::decode_tasks(&reply(titled!("role-describe.json")))
        .expect("the recorded list");
    let checked = tasks
        .iter_mut()
        .find(|task| task.id == "fixture-alpha.review")
        .expect("the recorded parent task");
    checked.title = Some("Nightly research summary of every project and every team now".into());
    page(
        s,
        selection("fixture-alpha.review", 50, 0),
        tasks,
        Some(titled!("what-if-titled-parent.json")),
    );
}
