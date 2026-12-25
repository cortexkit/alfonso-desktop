//! Pictures of Budgets in Analytics with no connection: the Spending
//! Tracker's pinned replies (`fixtures/budget-owner-v1.2`) laid over the
//! sample fleet, Projects' and the vault's pinned lists, and a plan made
//! over to the change the picture holds, from the daemon's pinned samples,
//! for its review. The schema is the settings' shape as Budgets writes it,
//! since no sample of the Spending Tracker's own schema is pinned.

use std::collections::BTreeMap;

use alfonso_core::panes::settings::{Page, review};
use alfonso_core::panes::spending::{self as rules, settings as limits};
use alfonso_core::wire::settings::{
    Edit, EditAction, PlanView, Schema, Show, ShowPair, decode_schema,
};
use alfonso_core::wire::spend_limits::{self as wire, Event, Status};
use serde_json::{Value, json};

use super::super::sample;
use crate::dialog::Dialog;
use crate::dialog::budget::Opened;
use crate::panes::analytics::budget_edit::{self, Buffer};
use crate::panes::analytics::budgets;
use crate::panes::analytics::budgets_scenes::{self, State as BudgetsState};
use crate::shown::Shown;
use crate::source::settings_reads::Driver;
use crate::state::App;

/// Which picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Picture {
    /// Every section, with limits set and paid work refused at a limit.
    Set,
    /// The person chose to be asked first.
    Card,
    /// Paid calls not priced yet.
    Unpriced,
    /// An Alfonso's row open, its limits raised.
    Edit,
    /// An Alfonso's row open with its day left to the default, which its
    /// empty field shows as a placeholder, and its own month raised.
    Inherited,
    /// No limit set yet, and the first one being typed.
    First,
    /// No limit set yet.
    None,
    /// The review while the default for every Alfonso only gets lower.
    Tighten,
    /// The review while this computer's check shows.
    Waiting,
    /// The review after the person didn't confirm.
    Declined,
    /// The Spending Tracker can't be reached.
    NotRunning,
    /// The Spending Tracker has no spend limits.
    TooOld,
    /// One of the reference states of Budgets.
    Budgets(BudgetsState),
}

macro_rules! budget {
    ($name:literal) => {
        include_bytes!(concat!("../../../../fixtures/budget-owner-v1.2/", $name))
    };
}

/// The settings' shape: one object for each limit, a map of them for the
/// Alfonsos, projects and sign-ins, and what happens at a limit.
pub(in crate::panes::settings) fn schema() -> Value {
    let amount = json!({
        "type": "number", "minimum": 0, "maximum": 1_000_000,
        "x-ck-apply": "live", "x-ck-layers": ["user"]
    });
    let limit = json!({
        "type": "object", "unevaluatedProperties": false,
        "x-ck-apply": "live", "x-ck-layers": ["user"],
        "properties": {"day_usd": amount, "month_usd": amount}
    });
    let map = |title: &str| {
        json!({
            "type": "object", "title": title, "additionalProperties": limit,
            "x-ck-apply": "live", "x-ck-layers": ["user"]
        })
    };
    json!({
        "module_id": limits::MODULE,
        "op": "config.schema",
        "schema_digest": "sha256:spending-scene",
        "schema": {
            "type": "object", "title": "Spending Tracker", "unevaluatedProperties": false,
            "x-ck-apply": "live", "x-ck-layers": ["user"],
            "properties": {
                "spend_limits": {
                    "type": "object", "title": "Spend limits", "unevaluatedProperties": false,
                    "x-ck-apply": "live", "x-ck-layers": ["user"],
                    "properties": {
                        "at_limit": {
                            "type": "string", "enum": ["refuse", "card"], "default": "refuse",
                            "x-ck-apply": "live", "x-ck-layers": ["user"]
                        },
                        "overall": limit,
                        "alfonso_default": limit,
                        "alfonso": map("Fonsos"),
                        "project": map("Projects"),
                        "sign_in": map("Sign-ins")
                    }
                }
            }
        }
    })
}

/// The ids the samples name, as the sample fleet, Projects and the vault
/// name them here.
struct Ids {
    alfonso: String,
    project: String,
    sign_in: String,
}

fn status(name: &[u8], ids: &Ids) -> Status {
    let mut reply: Value = serde_json::from_slice(name).expect("a pinned status");
    let result = &mut reply["result"];
    for (map, from, to) in [
        ("alfonso", "example-alfonso", &ids.alfonso),
        ("project", "example-project", &ids.project),
        ("sign_in", "example-sign-in", &ids.sign_in),
    ] {
        if let Some(row) = result[map]
            .as_object_mut()
            .and_then(|rows| rows.remove(from))
        {
            result[map][to.as_str()] = row;
        }
    }
    wire::status_reply(&serde_json::to_vec(&reply).expect("a status"))
        .expect("the status reads")
        .0
}

fn events(ids: &Ids) -> Vec<Event> {
    let (mut events, _, _) =
        wire::events_reply(budget!("events.reply.json")).expect("the events read");
    for event in &mut events {
        if event.agent_id.is_some() {
            event.agent_id = Some(ids.alfonso.clone());
        }
        if event.project_id.is_some() {
            event.project_id = Some(ids.project.clone());
        }
    }
    events
}

/// No limit anywhere, as before the person sets one.
fn without_limits(status: &mut Status) {
    let rows = [
        &mut status.alfonso,
        &mut status.project,
        &mut status.sign_in,
    ]
    .into_iter()
    .flatten()
    .flat_map(|map| map.values_mut());
    for period in [&mut status.overall.day, &mut status.overall.month]
        .into_iter()
        .flatten()
        .chain(rows.flat_map(|row| [&mut row.day, &mut row.month]))
    {
        period.limit_nanos = None;
        period.reached = false;
        period.source = None;
    }
    status.alfonso_default = wire::Defaults::default();
}

/// One row of a plan of the limits, each side a value and its source.
fn budget_row(path: &str, old: (Value, String), new: (Value, String)) -> Value {
    sample::row(limits::MODULE, path, (old.0, &old.1), (new.0, &new.1))
}

/// The daemon's plan of the budget draft's `held` edits against the limits'
/// settings as `pair` reads them, for the scenes and tests, made over from
/// its pinned Everywhere sample (`plan-edit.json`): its one write is the
/// Spending Tracker's own settings file. It has a row for each value the
/// edits change, at the value's own path, each side with its value and
/// source as the read gives them, and a row for an object that is empty
/// on one side, as the daemon gives one. Whether every change only lowers
/// a limit, and whether this computer's settings are protected yet, are
/// the daemon's to say; the picture or test says them here.
pub(crate) fn plan(pair: &ShowPair, held: &[Edit], tightening_only: bool) -> PlanView {
    let read = &pair.shown;
    let source = |path: &str| read.source_of(path).unwrap_or("default").to_owned();
    let side = |value: Option<&Value>, source: String| match value {
        Some(value) => (value.clone(), source),
        None => (Value::Null, "default".to_owned()),
    };
    let mut rows = Vec::new();
    for edit in held {
        let path = edit.path.as_str();
        let before = read.value_at(path);
        // What the path holds afterwards: the edit's value over what the
        // levels above hold there, or what they hold once it is taken out.
        let above = pair.above.value_at(path);
        let after = match &edit.action {
            EditAction::Set(Value::Object(members)) => {
                let mut merged = above
                    .and_then(Value::as_object)
                    .cloned()
                    .unwrap_or_default();
                merged.extend(members.clone());
                Some(Value::Object(merged))
            }
            EditAction::Set(value) => Some(value.clone()),
            EditAction::Remove => above.cloned(),
        };
        let empty = |value: Option<&Value>| value.is_some_and(|value| *value == json!({}));
        if (empty(before) || empty(after.as_ref())) && before != after.as_ref() {
            let source = source(path);
            rows.push(budget_row(
                path,
                side(before, source.clone()),
                side(after.as_ref(), source),
            ));
        }
        if path == limits::AT_LIMIT || path == limits::WHEN_UNREACHABLE {
            rows.push(budget_row(
                path,
                side(before, source(path)),
                side(after.as_ref(), "user".into()),
            ));
            continue;
        }
        for period in [limits::DAY, limits::MONTH] {
            let leaf = format!("{path}/{period}");
            let old = before.and_then(|value| value.get(period));
            let new = after.as_ref().and_then(|value| value.get(period));
            if old != new {
                rows.push(budget_row(
                    &leaf,
                    side(old, source(&leaf)),
                    side(new, "user".into()),
                ));
            }
        }
    }
    let mut plan = sample::everywhere_plan(limits::MODULE, Value::Array(rows));
    plan.tightening_only = tightening_only;
    // `plan-edit.json` comes from a computer whose settings aren't
    // protected yet (`unstamped`), where saving applies at once with no
    // check. The scenes draw a protected computer, where a change that
    // doesn't only lower a limit asks for the check.
    plan.unstamped = false;
    plan
}

/// The limits' settings as this computer's own settings hold `user`, with
/// a source for each value the daemon would report one for: the user
/// layer's for every value it holds, the defaults' for the rest. A plan's
/// rows are checked against these.
pub(crate) fn limits_read(schema: Schema, user: &Value) -> (Schema, Show) {
    let (schema, mut show) = sample::with_user(schema, user.clone());
    let mut sources = BTreeMap::new();
    leaf_sources(&show.effective, user, "", &mut sources);
    show.sources = sources;
    (schema, show)
}

fn leaf_sources(value: &Value, user: &Value, path: &str, out: &mut BTreeMap<String, String>) {
    match value {
        Value::Object(members) if !members.is_empty() => {
            for (name, member) in members {
                let at = alfonso_core::panes::settings::editing::join(path, name);
                leaf_sources(member, user, &at, out);
            }
        }
        _ if path.is_empty() => {}
        _ => {
            let layer = if user.pointer(path).is_some() {
                "user"
            } else {
                "default"
            };
            out.insert(path.to_owned(), layer.to_owned());
        }
    }
}

/// Reconstruct saved settings from sample status. An inherited limit belongs
/// to the default, not to the Alfonso's entry in the settings file.
fn saved_settings(status: &Status) -> Value {
    let cents = |nanos: Option<u64>| nanos.map(alfonso_core::panes::spending::money::cents);
    let limits_of = |row: &wire::Row, alfonso: bool| {
        let own = |period: &wire::Period| {
            cents(period.limit_nanos)
                .filter(|_| !alfonso || period.source.as_deref() == Some("override"))
        };
        limits::object_value(own(&row.day), own(&row.month))
    };
    let set = |value: &Value| value.as_object().is_some_and(|members| !members.is_empty());
    let map = |rows: &std::collections::BTreeMap<String, wire::Row>, alfonso: bool| {
        Value::Object(
            rows.iter()
                .map(|(id, row)| (id.clone(), limits_of(row, alfonso)))
                .filter(|(_, value)| set(value))
                .collect(),
        )
    };
    let mut members = serde_json::Map::new();
    members.insert(
        "overall".into(),
        limits::object_value(
            cents(status.overall.day.as_ref().expect("sample day").limit_nanos),
            cents(
                status
                    .overall
                    .month
                    .as_ref()
                    .expect("sample month")
                    .limit_nanos,
            ),
        ),
    );
    members.insert(
        "alfonso_default".into(),
        limits::object_value(
            cents(status.alfonso_default.day_nanos),
            cents(status.alfonso_default.month_nanos),
        ),
    );
    for (name, rows) in [
        ("alfonso", &status.alfonso),
        ("project", &status.project),
        ("sign_in", &status.sign_in),
    ] {
        members.insert(
            name.into(),
            map(rows.as_ref().expect("sample map"), name == "alfonso"),
        );
    }
    members.retain(|_, value| set(value));
    members.insert(
        "at_limit".into(),
        json!(if status.at_limit == wire::AtLimit::Card {
            "card"
        } else {
            "refuse"
        }),
    );
    json!({ "spend_limits": members })
}

/// Saves the limits the Spending Tracker's status says are in force as
/// this computer's settings, for the Spending Tracker's own page and for
/// Budgets, so a picture's editors and its review start from the limits
/// its rows show. With `both_rules` the settings' shape also has the rule
/// for when this computer can't reach the others, saved as the status
/// says: a synthetic extension of [`schema`], for a picture of the rules
/// dialog with both its rules.
pub(crate) fn save_as_shown(s: &mut App, both_rules: bool) {
    let Some(Ok(read)) = s.data.spending.read.as_ref() else {
        return;
    };
    let mut saved = saved_settings(&read.status);
    let mut body = schema();
    if both_rules {
        body["schema"]["properties"]["spend_limits"]["properties"]["when_unreachable"] = json!({
            "type": "string", "enum": ["keep_going", "stop"], "default": "keep_going",
            "x-ck-apply": "live", "x-ck-layers": ["user"]
        });
        let stop =
            read.status.fleet.when_unreachable == wire::Sent::Read(wire::WhenUnreachable::Stop);
        saved["spend_limits"]["when_unreachable"] = json!(if stop { "stop" } else { "keep_going" });
    }
    let schema =
        decode_schema(&serde_json::to_vec(&body).expect("a schema")).expect("the schema reads");
    sample::install(s, sample::with_user(schema.clone(), saved.clone()));
    sample::install_at(s, &limits::key(), limits_read(schema, &saved));
}

/// Install the sample replies without a connection to the Spending Tracker.
pub(crate) fn scene(s: &mut App, picture: Picture) {
    if let Picture::Budgets(state) = picture {
        approved(s, state);
        return;
    }
    sample::setup(s, Page::Appearance);
    let mut roster = s
        .data
        .settings
        .modules
        .take()
        .and_then(Result::ok)
        .unwrap_or_else(sample::roster);
    let more = alfonso_core::wire::settings::decode_modules(
        &serde_json::to_vec(&json!({
            "stamped": true,
            "modules": [{"module_id": limits::MODULE, "display_name": "Spending Tracker", "status": "adopted", "gated": true, "approved_generation": 1}]
        }))
        .expect("a roster"),
    )
    .expect("the roster reads");
    roster.modules.extend(more.modules);
    s.data.settings.modules = Some(Ok(roster));
    let schema =
        decode_schema(&serde_json::to_vec(&schema()).expect("a schema")).expect("the schema reads");
    // The Spending Tracker's own page and Budgets each read the module's
    // settings for their own draft.
    sample::install(s, sample::with_defaults(schema.clone()));
    sample::install_at(s, &limits::key(), sample::with_defaults(schema.clone()));
    if matches!(picture, Picture::NotRunning | Picture::TooOld) {
        let why = if picture == Picture::NotRunning {
            wire::Unread::NotRunning
        } else {
            wire::Unread::TooOld
        };
        Shown::quiet(&mut s.data.spending).take(Err(why));
        show_budgets(s);
        return;
    }
    // Projects and the vault's sign-ins, as their pinned lists say.
    let registry: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/projects-place-v1/list.json"
    ))
    .expect("pinned projects");
    let list = registry
        .as_array()
        .and_then(|cases| cases.iter().find(|case| case["case"] == "list"))
        .expect("the list case");
    s.data.projects.registry = Some(
        alfonso_core::wire::projects::listing(&serde_json::to_vec(&list["reply"]).expect("a list"))
            .expect("the list reads"),
    );
    let connectors = alfonso_core::wire::connectors::decode_list(include_bytes!(
        "../../../../fixtures/connectors-v1/inventory.json"
    ))
    .expect("the inventory reads");
    let sign_in = rules::sign_ins(&connectors)
        .0
        .first()
        .map(|row| row.id.clone())
        .unwrap_or_default();
    s.data
        .settings
        .credential_keys
        .receive::<()>(Ok(connectors));
    let fleet = crate::rail::order(&s.model, None);
    let ids = Ids {
        // The second Alfonso is the one at its limit, so the first shows
        // one the Spending Tracker doesn't list.
        alfonso: fleet
            .get(1)
            .or(fleet.first())
            .map(|agent| agent.id.clone())
            .unwrap_or_default(),
        project: rules::projects(s.data.projects.registry.as_ref().expect("installed"))
            .first()
            .map(|row| row.id.clone())
            .unwrap_or_default(),
        sign_in,
    };
    let (mut status, events) = match picture {
        Picture::Card => (
            status(budget!("status-crossed.reply.json"), &ids),
            events(&ids),
        ),
        Picture::None | Picture::First => {
            let mut status = status(budget!("status-day-one.reply.json"), &ids);
            without_limits(&mut status);
            (status, Vec::new())
        }
        _ => {
            let mut status = status(budget!("status-crossed.reply.json"), &ids);
            status.at_limit = wire::AtLimit::Refuse;
            (status, events(&ids))
        }
    };
    if picture == Picture::Unpriced {
        status.unpriced_calls = 3;
    }
    // The settings Budgets reads hold the limits the status says are
    // saved, so a change is measured against them. The Spending Tracker's
    // own page reads them too, for its own draft.
    let saved = saved_settings(&status);
    sample::install(s, sample::with_user(schema.clone(), saved.clone()));
    sample::install_at(s, &limits::key(), limits_read(schema, &saved));
    let cursor = events.last().map(|event| event.cursor.clone());
    Shown::quiet(&mut s.data.spending).take(Ok(wire::Read {
        status,
        events,
        cursor,
        unreadable: Vec::new(),
    }));
    show_budgets(s);
    let review = |tightening_only, outcome| Step::Review {
        tightening_only,
        outcome,
    };
    let (scope, typed, step) = match picture {
        Picture::Edit => (
            rules::Scope::Alfonso(ids.alfonso.clone()),
            [Some("10.00"), Some("250.00")],
            Step::Open,
        ),
        Picture::Waiting | Picture::Declined => (
            rules::Scope::Alfonso(ids.alfonso.clone()),
            [Some("10.00"), Some("250.00")],
            review(
                false,
                Some(if picture == Picture::Waiting {
                    Outcome::Applied
                } else {
                    Outcome::Declined
                }),
            ),
        ),
        Picture::Inherited => (
            rules::Scope::Alfonso(ids.alfonso.clone()),
            [Some(""), Some("30.00")],
            Step::Open,
        ),
        Picture::Tighten => (
            rules::Scope::EveryAlfonso,
            [Some("4.00"), Some("")],
            review(true, None),
        ),
        Picture::First => (rules::Scope::Overall, [Some("25.00"), Some("")], Step::Open),
        _ => return,
    };
    change(s, scope, typed, step);
}

/// How a picture's save came out, as the daemon answers its Apply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    Applied,
    /// The person didn't confirm on this computer.
    Declined,
}

/// How far a picture takes the change it types into a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    /// The row stays open in the first window, with what was typed.
    Open,
    /// The row's Done was pressed: the change is held in the draft, and
    /// the bar under the list counts it.
    Held,
    /// The review of the held change is open in the first window. Whether
    /// every change only lowers a limit is the daemon's plan's to say, and
    /// `outcome` is how the save came out, when it was sent.
    Review {
        tightening_only: bool,
        outcome: Option<Outcome>,
    },
}

/// Types `typed` into the fields of `scope`'s row in the first window, as
/// its Edit budget opens them, and takes the change as far as `step` says.
pub(crate) fn change(s: &mut App, scope: rules::Scope, typed: [Option<&str>; 2], step: Step) {
    let key = limits::key();
    let window = s.windows.first_id();
    let owner = Driver::owner(s, window);
    let Ok(ticket) = s
        .panes
        .settings
        .budgets
        .open(owner, &scope, &s.data.settings)
    else {
        return;
    };
    let editors = &mut s.panes.settings.budgets;
    let typed_in = editors.type_row(owner, ticket, &mut s.data.settings, typed);
    debug_assert!(typed_in.is_ok(), "the picture's limits are held");
    let (tightening_only, outcome) = match step {
        Step::Open => {
            // The row stays open in the window, with what was typed.
            s.windows.get_mut(window).panes.budgets.buffers.insert(
                scope,
                Buffer {
                    ticket,
                    typed: typed.map(|text| text.map(str::to_owned)),
                },
            );
            return;
        }
        Step::Held => {
            let _ = s.panes.settings.budgets.done(owner, ticket);
            return;
        }
        Step::Review {
            tightening_only,
            outcome,
        } => (tightening_only, outcome),
    };
    let _ = s.panes.settings.budgets.done(owner, ticket);
    let held = s
        .data
        .settings
        .drafts
        .get(&key)
        .map(|draft| draft.held().to_vec())
        .unwrap_or_default();
    let outcome = outcome.map(|outcome| match outcome {
        Outcome::Applied => review::ApplyAnswer::Applied,
        Outcome::Declined => review::ApplyAnswer::Declined("The approval was declined.".into()),
    });
    let pair = s.data.settings.show_pairs.get(&key).cloned();
    let Some(pair) = pair else { return };
    Driver::sample_review(
        &mut s.data,
        owner,
        &key,
        plan(&pair, &held, tightening_only),
        outcome,
    );
    let shown = Driver::level_review(&s.data)
        .card(&s.data.settings, Driver::level_reads(&s.data), &key, owner)
        .map(|card| card.id);
    if let (Some(plan), Some(pane)) = (shown, budget_edit::pane_of(s, window)) {
        // A picture set up again shows its new review in the one dialog.
        if matches!(&*s.windows.get(window).dialog, Some(Dialog::Budget(_))) {
            s.close_dialog(window);
        }
        s.open_dialog(
            window,
            Dialog::Budget(Box::new(Opened::review(plan.clone(), pane))),
        );
        s.panes.settings.budget_review = Some(plan);
    }
}

/// Shows Budgets in Analytics in the scene's window.
fn show_budgets(s: &mut App) {
    s.data.analytics.tab = alfonso_core::analytics::Tab::Budgets;
    s.show_view_keyed("Analytics");
}

/// Budgets in the first window in state `state`: the tagged replies
/// `budgets_scenes::stage` lays over this file's sample, with the limits
/// they show saved as this computer's settings, so what an editor starts
/// from and what Review calls Current are the limits the rows show.
fn approved(s: &mut App, state: BudgetsState) {
    budgets_scenes::stage(s, state.sample());
    save_as_shown(s, state == BudgetsState::Rules);
    let window = s.windows.first_id();
    let Some(pane) = budget_edit::pane_of(s, window) else {
        return;
    };
    // The overall day goes from the status's $12.00 to $20.00.
    let raise = [Some("20.00"), None];
    match state {
        BudgetsState::Details => s
            .windows
            .get_mut(window)
            .panes
            .budgets
            .open_details(pane, budgets_scenes::WORKSHOP_DESK),
        BudgetsState::Edit => {
            change(s, rules::Scope::Overall, raise, Step::Open);
            s.windows.get_mut(window).panes.budgets.landing = budgets::Landing {
                section: None,
                field: Some(budget_edit::field_key(
                    pane,
                    &rules::Scope::Overall,
                    budget_edit::DAY,
                )),
            };
        }
        BudgetsState::Agent => {
            // The sample fleet's second Alfonso, whose month is its own.
            let Some(agent) = crate::rail::order(&s.model, None)
                .get(1)
                .map(|a| a.id.clone())
            else {
                return;
            };
            let scope = rules::Scope::Alfonso(agent);
            change(s, scope.clone(), [None, Some("40.00")], Step::Open);
            s.windows.get_mut(window).panes.budgets.landing = budgets::Landing {
                section: Some("alfonsos"),
                field: Some(budget_edit::field_key(pane, &scope, budget_edit::MONTH)),
            };
        }
        BudgetsState::Lower => {
            s.windows.get_mut(window).panes.budgets.landing = budgets::Landing {
                section: Some("alfonsos"),
                field: None,
            };
        }
        BudgetsState::Draft => change(s, rules::Scope::Overall, raise, Step::Held),
        BudgetsState::Review => change(
            s,
            rules::Scope::Overall,
            raise,
            Step::Review {
                tightening_only: false,
                outcome: None,
            },
        ),
        BudgetsState::Rules => {
            let owner = Driver::owner(s, window);
            let second = budgets::second_computer(s);
            let opened = s
                .panes
                .settings
                .budgets
                .open_rules(owner, &s.data.settings, second);
            if let Ok(ticket) = opened {
                s.open_dialog(
                    window,
                    Dialog::Budget(Box::new(Opened::rules(ticket, pane))),
                );
            }
        }
        BudgetsState::Settings => {
            s.show_view_keyed(crate::views::SETTINGS_PLACE);
            s.windows.scene_mut().panes.settings.page = Page::Appearance;
        }
        BudgetsState::Home
        | BudgetsState::One
        | BudgetsState::Rollover
        | BudgetsState::Waiting
        | BudgetsState::Stop => {}
    }
}
