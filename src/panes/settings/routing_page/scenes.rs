//! The scenes of AI Model Routing's own page: each tab, the page of each
//! kind of task, a draft with its bar, and the same with long words wherever
//! a name goes. They are drawn from the made-up replies in
//! `fixtures/route-settings-draft-3`. Where routing's contract has a member
//! that those replies don't hold yet, the scene adds it, because a part of
//! the page stands only with it.
//!
//! A scene gives the page its replies itself ([`source::sample`]), so its
//! window asks routing for nothing.

use alfonso_core::panes::settings::navigation::{RoutingPlace, Tab};
use alfonso_core::panes::settings::routing_page::tasks::{DELEGATED, HEAD};
use alfonso_core::wire::ladder_choices::{Choices, Query};
use alfonso_core::wire::routing_page::{page_reply, simulation_reply};
use alfonso_core::wire::settings::decode_schema;
use serde_json::{Value, json};

use super::super::scenes::rework;
use super::super::{sample, views, views_mut};
use super::module;
use crate::dialog::paid_choice::scenes::{self as question, Keys};
use crate::source::routing_page as source;
use crate::state::App;

macro_rules! reply {
    ($name:literal) => {
        reply(include_str!(concat!(
            "../../../../fixtures/route-settings-draft-3/",
            $name,
            ".reply.json"
        )))
    };
}

/// A task that several reviewers do together, and one that follows the
/// person's own order.
const REVIEWS: &str = "prefrontal.athena";
const ORDERED: &str = "magic-context.summary";
const SOL: &str = "openai/gpt-6.2-sol";
const TERRA: &str = "openai/gpt-6.1-terra";
const OPUS: &str = "anthropic/claude-opus-5-6";

/// Registered in `scene_table.rs`.
pub(crate) const SCENES: &[crate::Scene] = &[
    ("settings-routing-tasks", |s| tab(s, saved(), Tab::Tasks)),
    ("settings-routing-withdrawn", |s| {
        tab(s, reply!("page-withdrawn"), Tab::Tasks);
    }),
    ("settings-routing-draft", draft),
    ("settings-routing-task", |s| automatic(s, saved())),
    ("settings-routing-order", |s| order(s, saved())),
    ("settings-routing-order-add", |s| {
        order_with_picker(s, saved())
    }),
    ("settings-routing-reviewers", |s| reviewers(s, saved())),
    ("settings-routing-reviews", |s| {
        task(s, &first_recorded("as-saved"), REVIEWS);
    }),
    ("settings-routing-tasks-no-model", |s| {
        tab(s, first_recorded("no-model-left"), Tab::Tasks);
    }),
    ("settings-routing-chats", |s| task(s, &saved(), HEAD)),
    ("settings-routing-models", |s| tab(s, saved(), Tab::Models)),
    ("settings-routing-plans", |s| tab(s, saved(), Tab::Plans)),
    ("settings-routing-plans-paid-key", |s| {
        tab(s, paid_keys_page("built-in"), Tab::Plans);
        bring_paid_keys_into_sight(s);
    }),
    ("settings-routing-plans-paid-key-draft", paid_keys_draft),
    ("settings-routing-plans-trouble", |s| {
        tab(s, account_states(), Tab::Plans);
    }),
    ("settings-routing-plans-order", |s| fixed_order(s, saved())),
    ("settings-routing-plans-order-set", |s| {
        fixed_order(s, order_set());
    }),
    ("settings-routing-simulation-reset", simulation_reset),
    ("settings-routing-simulation", |s| simulation(s, saved())),
    ("settings-routing-paid-key", |s| {
        tab(s, question::reply(Keys::One), Tab::Tasks);
    }),
    ("settings-routing-paid-keys", |s| {
        tab(s, question::reply(Keys::Two), Tab::Tasks);
    }),
    // What a new customer sees, before and after the first sign-in.
    ("settings-routing-new-computer", |s| {
        tab(s, new_computer("no-model-list-yet"), Tab::Tasks);
    }),
    ("settings-routing-new-models", |s| {
        tab(s, new_computer("no-login"), Tab::Models);
    }),
    ("settings-routing-new-plans", |s| {
        tab(s, new_computer("no-login"), Tab::Plans);
    }),
    ("settings-routing-new-paid-key", |s| {
        tab(s, new_computer("one-paid-key"), Tab::Tasks);
    }),
    // The vault keeps groups of keys from routing, beside plans that work.
    ("settings-routing-keys-withheld", |s| {
        tab(s, keys_withheld(&["llm-gateway"]), Tab::Tasks);
        crate::source::vault_access::sample(&mut s.data);
    }),
    ("settings-routing-keys-waiting", |s| {
        tab(s, keys_withheld(&["llm-gateway"]), Tab::Tasks);
        crate::source::vault_access::sample_waiting(s, "llm-gateway");
    }),
    ("settings-routing-keys-refused", |s| {
        tab(s, keys_withheld(&["llm-gateway"]), Tab::Tasks);
        crate::source::vault_access::sample_refused(s, "llm-gateway", "too_many_pending");
    }),
    ("settings-routing-keys-too-old", |s| {
        tab(s, keys_withheld(&["llm-gateway"]), Tab::Tasks);
        crate::source::vault_access::sample_refused(s, "llm-gateway", "unknown_method");
    }),
    ("settings-routing-keys-cannot-ask", |s| {
        let every = ["llm-provider", "llm-gateway", "media-provider"];
        tab(s, keys_withheld(&every), Tab::Tasks);
        crate::source::vault_access::sample(&mut s.data);
        crate::dialog::setup::scenes::service_setup_required(s);
    }),
    ("settings-routing-advanced", |s| {
        tab(s, saved(), Tab::Advanced);
    }),
    // Not a reference state: long words wherever a name goes.
    ("settings-routing-tasks-long", |s| {
        tab(s, long(), Tab::Tasks);
    }),
    ("settings-routing-task-long", |s| automatic(s, long())),
    ("settings-routing-order-long", |s| order(s, long())),
    ("settings-routing-reviewers-long", |s| reviewers(s, long())),
    ("settings-routing-models-long", |s| {
        tab(s, long(), Tab::Models);
    }),
    ("settings-routing-plans-long", |s| {
        tab(s, long(), Tab::Plans);
    }),
    ("settings-routing-plans-order-long", |s| {
        fixed_order(s, long());
    }),
    ("settings-routing-simulation-long", |s| {
        simulation(s, long());
    }),
];

fn reply(text: &str) -> Value {
    serde_json::from_str(text).expect("the sample is JSON")
}

fn saved() -> Value {
    reply!("page")
}

/// The saved page while the vault keeps `groups` from routing.
fn keys_withheld(groups: &[&str]) -> Value {
    let mut page = saved();
    page["keys_withheld"] = json!(groups);
    page
}

/// The saved page with names much longer than any real one, some of them
/// with nowhere to break.
fn long() -> Value {
    let words = "A long name that goes on and on";
    let mut page = saved();
    for (at, model) in list(&mut page["models"]).enumerate() {
        let name = if at % 2 == 0 {
            format!("{words}, preview {at}")
        } else {
            format!("Unbroken-{at}{}", "-preview".repeat(5))
        };
        model["name"] = json!(name);
    }
    for (at, task) in list(&mut page["tasks"]).enumerate() {
        task["title"] = json!(format!("Upkeep and internationalisation, number {at}"));
        task["description"] = json!(format!("{words}, and what it is for as well. ").repeat(3));
        for panel in list(&mut task["panels"]) {
            panel["class"] = json!("long-class-name-".repeat(5));
        }
    }
    for plan in list(&mut page["plans"]) {
        plan["name"] = json!(format!("{words}, the family plan"));
        for account in list(&mut plan["accounts"]) {
            account["label"] = json!("somebody.with.a.long.address@example-company.example");
        }
    }
    page
}

/// The rows of a list, or none where it isn't one.
fn list(value: &mut Value) -> impl Iterator<Item = &mut Value> {
    value.as_array_mut().into_iter().flatten()
}

fn row<'a>(page: &'a mut Value, rows: &str, id: &str) -> &'a mut Value {
    list(&mut page[rows])
        .find(|row| row["id"] == id)
        .expect("the sample has the row")
}

/// AI Model Routing's page under Everywhere at `place`, as routing would
/// have answered with `page`.
fn open(s: &mut App, page: &Value, place: RoutingPlace) {
    rework::show(s, rework::State::Routing);
    let page = page_reply(page.to_string().as_bytes()).expect("the reply is whole");
    source::sample(&mut s.data, page);
    let window = s.windows.first_id();
    views_mut(s, window).routing = place;
    debug_assert_eq!(views(s, window).page.listed_module(), Some(module()));
}

fn tab(s: &mut App, page: Value, tab: Tab) {
    open(s, &page, RoutingPlace::on(tab));
}

fn task(s: &mut App, page: &Value, id: &str) {
    open(s, page, RoutingPlace::task(id));
}

/// A task routing picks for, with its recent jobs by difficulty and who
/// would get the job that a page just opened tries.
fn automatic(s: &mut App, mut page: Value) {
    let row = row(&mut page, "tasks", DELEGATED);
    if row["description"].is_null() {
        row["description"] = json!("Coding and other jobs Fonsos hand off");
    }
    row["typical_eq"] = json!(20);
    row["demand"] = demand();
    task(s, &page, DELEGATED);
    let mut answer = reply!("simulate");
    answer["pick"] = json!({
        "model": OPUS, "variant": "xhigh", "plan": "anthropic",
        "account": {"account_id": "acct-anthropic-1", "label": "Personal"},
        "billing": "subscription", "why": "cheapest_good_enough"
    });
    answer["next"] = json!([]);
    answer["if_plan_runs_out"] = Value::Null;
    for each in list(&mut answer["candidates"]) {
        if each["model"] == SOL {
            each["iq"]["ok"] = json!(false);
        }
        each["stronger_than_needed"] = json!(false);
    }
    answered(s, &answer);
}

/// The sample's 852 jobs, split over the steps of difficulty the way the
/// models' parts of the scale split them.
fn demand() -> Value {
    let steps = [
        (30, 1, TERRA),
        (35, 1, TERRA),
        (40, 9, TERRA),
        (45, 27, TERRA),
        (45, 20, SOL),
        (50, 40, SOL),
        (55, 70, SOL),
        (60, 60, SOL),
        (65, 50, SOL),
        (70, 230, SOL),
        (75, 90, OPUS),
        (80, 70, OPUS),
        (85, 120, OPUS),
        (90, 30, OPUS),
        (95, 34, OPUS),
    ];
    let row = |(from, jobs, model): (u32, u32, &str)| {
        // The last step holds 100 too.
        let to = if from == 95 { 100 } else { from + 4 };
        json!({"from_iq": from, "to_iq": to, "jobs": jobs, "model": model})
    };
    steps.map(row).to_vec().into()
}

/// A draft of two changes, which can be saved.
fn draft(s: &mut App) {
    let mut page = reply!("page-change");
    // The sample lists the change of the scale among the rules, as routing
    // did before it had a list for the other settings.
    let rules = page["changes"]["rules"].take();
    let rules = rules.as_array().into_iter().flatten().cloned();
    let (rules, settings): (Vec<Value>, _) = rules.partition(|rule| !rule["task"].is_null());
    page["changes"]["rules"] = rules.into();
    page["changes"]["settings"] = settings.into();
    let generation = page["base"]["generation"].as_u64().expect("a generation");
    tab(s, page, Tab::Tasks);
    // The module's settings, which a draft is checked against, with the
    // scale's own setting, which the pinned schema is older than.
    let mut schema = reply(include_str!(
        "../../../../fixtures/route-settings-schema-v1.2/served.json"
    ));
    schema["properties"]["quality_at_100"] =
        json!({"type": "number", "title": "Quality at 100", "x-ck-layers": ["user"]});
    let schema = json!({"module_id": module(), "schema_digest": "served", "schema": schema});
    let schema = decode_schema(schema.to_string().as_bytes()).expect("the schema is readable");
    let own = json!({"accounts": {"strategy": "hybrid"}});
    let (schema, mut show) = sample::with_user(schema, own);
    show.base_generation = generation;
    sample::install(s, (schema, show));
}

/// The person's own order of models, with those that can join it.
fn order(s: &mut App, page: Value) {
    task(s, &page, ORDERED);
    let models = json!({"result": {"models": [
        {"provider": "openai", "model": "gpt-6.2-sol", "billing": "subscription", "choices": [
            {"value": "openai/gpt-6.2-sol"},
            {"value": "openai/gpt-6.2-sol:high", "variant": "high"}
        ]},
        {"provider": "openai", "model": "gpt-6.1-terra", "billing": "subscription", "choices": [
            {"value": "openai/gpt-6.1-terra"},
            {"value": "openai/gpt-6.1-terra:low", "variant": "low"}
        ]}
    ]}});
    let models: Choices = Query::accept(module(), module(), models.to_string().as_bytes())
        .expect("the models are readable");
    source::sample_choices(&mut s.data, ORDERED, models);
}

/// The model picker over the order, with models of three providers, one of
/// them paid by use as well.
fn order_with_picker(s: &mut App, page: Value) {
    task(s, &page, ORDERED);
    let model = |provider: &str, model: &str, billing: &str| {
        let id = format!("{provider}/{model}");
        let effort = |effort: &str| json!({"value": format!("{id}:{effort}"), "variant": effort});
        json!({"provider": provider, "model": model, "billing": billing, "choices": [
            {"value": id}, effort("low"), effort("medium"), effort("high")
        ]})
    };
    let models = json!({"result": {"models": [
        model("anthropic", "claude-opus-5-6", "subscription"),
        model("anthropic", "claude-sonnet-5-6", "subscription"),
        model("openai", "gpt-6.1-terra", "subscription"),
        model("openai", "gpt-6-luna", "subscription"),
        model("openai", "gpt-6.2-sol", "subscription"),
        model("xai", "grok-4.7", "per_token"),
    ]}});
    let models: Choices = Query::accept(module(), module(), models.to_string().as_bytes())
        .expect("the models are readable");
    source::sample_choices(&mut s.data, ORDERED, models);
    s.windows.scene_mut().gate.look_only();
    let of = crate::dialog::choose_model::Of::Order(ORDERED.to_owned());
    crate::dialog::choose_model::open(s, of, String::new(), &mut rune::Tx::default());
}

/// The reviewers' task, with a part that has settings of its own.
fn reviewers(s: &mut App, mut page: Value) {
    let mut part = row(&mut page, "tasks", DELEGATED).clone();
    let id = "prefrontal.athena.synthesizer";
    part["id"] = json!(id);
    if part["description"].is_null() {
        part["title"] = json!("Summary writer");
    }
    row(&mut page, "tasks", REVIEWS)["children"] = json!([part]);
    for rows in ["plans", "models"] {
        for each in list(&mut page[rows]) {
            each["tasks"][id] = each["tasks"][REVIEWS].clone();
        }
    }
    task(s, &page, REVIEWS);
}

/// The Simulation tab with the answer to the job it starts with.
fn simulation(s: &mut App, page: Value) {
    tab(s, page, Tab::Simulation);
    let mut answer = reply!("simulate");
    answer["if_plan_runs_out"] = json!({"model": OPUS, "variant": null, "plan": "anthropic"});
    answered(s, &answer);
}

/// The recordings of the page and the simulation that also carry `paid_keys`
/// and `resets_at_ms`.
const PAID_RULES_PAGES: &str =
    include_str!("../../../../fixtures/route-settings-page-v1.2/page.json");
const PAID_RULES_SIMULATE: &str =
    include_str!("../../../../fixtures/route-settings-page-v1.2/simulate.json");
const PAID_RULES_SCHEMA: &str =
    include_str!("../../../../fixtures/route-settings-page-v1.2/config-schema.json");

/// The recorded page of one plan with a sign-in in each state and with each
/// reason why one can't take work.
fn account_states() -> Value {
    let recorded = include_str!("../../../../fixtures/route-settings-page-v1.3/page.json");
    reply(recorded)["account-in-each-state"]["reply"].clone()
}

/// The recorded page of a computer on which nobody has saved a setting yet.
fn new_computer(case: &str) -> Value {
    let recorded = include_str!("../../../../fixtures/route-settings-page-v1.4/page.json");
    reply(recorded)[case]["reply"].clone()
}

/// One recorded page reply by its case name in that recording.
fn recorded_page(case: &str) -> Value {
    reply(PAID_RULES_PAGES)[case]["reply"].clone()
}

/// One recorded page reply with a second sign-in on OpenAI, so “When a plan
/// has several sign-ins” also stands below the paid-key card, in its place
/// between the plans and that card.
fn paid_keys_page(case: &str) -> Value {
    let mut page = recorded_page(case);
    let plan = page["result"]["plans"]
        .as_array_mut()
        .expect("the plans are a list")
        .iter_mut()
        .find(|plan| plan["id"] == "openai")
        .expect("the recording has OpenAI");
    let mut second = plan["accounts"][0].clone();
    second["account_id"] = json!("account-openai-work");
    second["label"] = json!("Work");
    second["used_percent"] = json!(45.0);
    plan["accounts"].as_array_mut().unwrap().push(second);
    page
}

/// The Sign-ins and quota tab after a click on “Whenever it’s cheaper”, with
/// the bar along the bottom listing what saving would change and the
/// module's settings read so the change can be saved on this tab.
fn paid_keys_draft(s: &mut App) {
    let page = paid_keys_page("paid-keys-by-price");
    let generation = page["result"]["base"]["generation"]
        .as_u64()
        .expect("a generation");
    tab(s, page, Tab::Plans);
    let mut schema = reply(include_str!(
        "../../../../fixtures/route-settings-schema-v1.2/served.json"
    ));
    schema["properties"]["paid_keys"] = reply(PAID_RULES_SCHEMA)["/properties/paid_keys"].clone();
    let schema = json!({"module_id": module(), "schema_digest": "served", "schema": schema});
    let schema = decode_schema(schema.to_string().as_bytes()).expect("the schema is readable");
    let own = json!({"paid_keys": "after_plans"});
    let (schema, mut show) = sample::with_user(schema, own);
    show.base_generation = generation;
    sample::install(s, (schema, show));
    bring_paid_keys_into_sight(s);
}

/// Places the paid-key card at the top of the page's scroll view on the first
/// frame, once, so a picture shows the whole card and not the cards above it.
fn bring_paid_keys_into_sight(s: &mut App) {
    let window = s.windows.first_id();
    views_mut(s, window).routing_page.reveal_part = Some(super::plans::PAID_KEYS);
}

/// The Sign-ins and quota tab with “Fixed order” chosen, at the card that
/// offers it.
fn fixed_order(s: &mut App, mut page: Value) {
    for plan in list(&mut page["plans"]) {
        plan["strategy"]["value"] = json!("ordered");
    }
    tab(s, page, Tab::Plans);
    let window = s.windows.first_id();
    views_mut(s, window).routing_page.reveal_part = Some(super::plans::WAYS);
}

/// The saved page of somebody with five sign-ins of one plan, who put two of
/// them in an order.
fn order_set() -> Value {
    let mut page = saved();
    let one = row(&mut page, "plans", "openai");
    let one = one["accounts"].as_array_mut().expect("its sign-ins");
    one.truncate(1);
    let plan = row(&mut page, "plans", "anthropic");
    let first = plan["accounts"][0].clone();
    let sign_in = |(at, name): (usize, &str)| {
        let mut sign_in = first.clone();
        sign_in["account_id"] = json!(format!("acct-claude-{at}"));
        sign_in["label"] = json!(name);
        sign_in
    };
    let names = ["Home", "Work", "Studio", "Club", "Spare"];
    plan["accounts"] = names.into_iter().enumerate().map(sign_in).collect();
    plan["account_order"] = json!({
        "source": {"from": "own"}, "locked": null,
        "account_ids": ["acct-claude-1", "acct-claude-0"]
    });
    page
}

/// A page of the first recording, whose reviews are of every kind.
fn first_recorded(case: &str) -> Value {
    let recorded = include_str!("../../../../fixtures/route-settings-page-v1.1/page.json");
    reply(recorded)[case]["reply"].clone()
}

/// The Simulation tab with the recorded answer for a job every good-enough
/// model is out of quota for, naming when the first one is back.
fn simulation_reset(s: &mut App) {
    tab(s, recorded_page("built-in"), Tab::Simulation);
    let answer = reply(PAID_RULES_SIMULATE)["out-of-quota-until-reset"]["reply"].clone();
    answered(s, &answer);
}

/// Routing's answer about the job the first window shows.
fn answered(s: &mut App, answer: &Value) {
    let window = s.windows.first_id();
    let sight = super::sight(s, window).expect("the window shows one of the four tabs");
    let answer = simulation_reply(answer.to_string().as_bytes()).expect("the answer is whole");
    source::sample_job(&mut s.data, window, sight.job.expect("a job"), answer);
}
