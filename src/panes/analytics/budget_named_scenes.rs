//! Seven offline examples of the project budget list. The fictional Studio
//! workspace has three projects so an edit to Billing can show what happens
//! to Website and Design, including when a shared amount changes mid-review.
//! The rest of the page comes from Spending Tracker's recorded status and
//! its published declaration, with the three lists marked as shared.
//!
//! Each dialog opens as it would from its control. A recorded daemon plan
//! supplies the reply format; the draft supplies the list to review.
//! Nothing is sent or saved.

use alfonso_core::panes::settings::review::PlanId;
use alfonso_core::panes::spending::named_maps::{self, Category};
use alfonso_core::panes::spending::review::named::Comparison;
use alfonso_core::panes::spending::{Scope, settings as limits};
use alfonso_core::wire::settings::{EditAction, Show, decode_schema};
use alfonso_core::wire::spend_limits::{self as wire, Period};
use serde_json::{Map, Value, json};

use super::budget_edit::{self, Buffer, DAY};
use super::budget_media_scenes::plan_of;
use super::budgets::Landing;
use super::budgets_scenes::{self, LONG, Sample};
use crate::Scene;
use crate::dialog::Dialog;
use crate::dialog::budget::Opened;
use crate::dialog::budget::named::{self as dialog, Form};
use crate::shown::Shown;
use crate::source::settings_reads::Driver;
use crate::state::App;

#[cfg(test)]
tests_in! { analytics:
    #[path = "budget_named_scenes_tests.rs"]
    mod tests;
}

/// One picture per state and one with long names.
pub(crate) const SCENES: &[Scene] = &[
    ("budget-lists-edit-local", |s| lists(s, State::EditLocal)),
    ("budget-lists-review-local", |s| {
        lists(s, State::ReviewLocal)
    }),
    ("budget-lists-stale", |s| lists(s, State::Stale)),
    ("budget-lists-fresh-review", |s| {
        lists(s, State::FreshReview)
    }),
    ("budget-lists-restore", |s| lists(s, State::Restore)),
    ("budget-lists-local", |s| lists(s, State::Local)),
    ("budget-lists-following", |s| lists(s, State::Following)),
    // The switch back with a long name in every place a name goes.
    ("budget-lists-long-names", long_names),
];

/// States on the page for this computer, not the editor for all computers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum State {
    /// Billing's row open with its day raised to $15, which makes a copy.
    EditLocal,
    /// The review of that copy.
    ReviewLocal,
    /// That review after Website's shared day went from $5 to $6.
    Stale,
    /// The review Review again opens over the new shared list.
    FreshReview,
    /// The review of the switch back from this computer's own copy.
    Restore,
    /// This computer keeps its own copy.
    Local,
    /// This computer follows the shared list.
    Following,
}

impl State {
    /// Each state and the base name of its reference picture.
    #[cfg(test)]
    pub(crate) const ALL: [(Self, &'static str); 7] = [
        (Self::EditLocal, "edit-local"),
        (Self::ReviewLocal, "review-local"),
        (Self::FreshReview, "fresh-review"),
        (Self::Stale, "stale"),
        (Self::Restore, "restore"),
        (Self::Local, "local"),
        (Self::Following, "following"),
    ];

    /// The scene that draws the state.
    #[cfg(test)]
    pub(crate) fn scene(self) -> &'static str {
        match self {
            Self::EditLocal => "budget-lists-edit-local",
            Self::ReviewLocal => "budget-lists-review-local",
            Self::Stale => "budget-lists-stale",
            Self::FreshReview => "budget-lists-fresh-review",
            Self::Restore => "budget-lists-restore",
            Self::Local => "budget-lists-local",
            Self::Following => "budget-lists-following",
        }
    }
}

/// The sample workspace and its three projects.
pub(crate) const STUDIO: &str = "studio";
pub(crate) const BILLING: &str = "billing";
pub(crate) const WEBSITE: &str = "website";
pub(crate) const DESIGN: &str = "design";

/// The shared project list, with Website's daily limit at `website`.
pub(crate) fn shared(website: u64) -> Value {
    json!({
        BILLING: {"day_usd": 10, "month_usd": 20},
        WEBSITE: {"day_usd": website, "month_usd": 12},
        DESIGN: {"day_usd": 7, "month_usd": 18}
    })
}

/// This computer's own copy, with Billing's day raised to $15 and Website's
/// from before the shared list changed.
pub(crate) fn local() -> Value {
    json!({
        BILLING: {"day_usd": 15, "month_usd": 20},
        WEBSITE: {"day_usd": 5, "month_usd": 12},
        DESIGN: {"day_usd": 7, "month_usd": 18}
    })
}

/// Every leaf of `value` under `path`, as the layer `source` holds it.
fn sources(value: &Value, path: &str, source: &str, out: &mut Map<String, Value>) {
    match value {
        Value::Object(members) if !members.is_empty() => {
            for (name, member) in members {
                sources(member, &format!("{path}/{name}"), source, out);
            }
        }
        _ if path.is_empty() => {}
        _ => {
            out.insert(path.to_owned(), json!(source));
        }
    }
}

/// The published declaration with the three lists marked as shared by
/// every computer, as the shared settings' declaration marks them.
fn schema() -> alfonso_core::wire::settings::Schema {
    let mut schema: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/settings-declaration-v2/schema.json"
    ))
    .expect("the published declaration");
    let lists = &mut schema["properties"]["spend_limits"]["properties"];
    for name in ["project", "alfonso", "sign_in"] {
        lists[name]["x-ck-fleet"] = json!(true);
    }
    decode_schema(
        &serde_json::to_vec(&json!({
            "module_id": limits::MODULE,
            "schema_digest": "sha256:budget-lists-sample",
            "schema": schema
        }))
        .expect("a declaration"),
    )
    .expect("the marked declaration reads")
}

/// Budgets' settings: this computer's own project list `local`, if any,
/// over the shared list `shared`, read together as the settings service
/// answers both halves.
pub(crate) fn install(s: &mut App, local: Option<&Value>, shared: &Value) {
    let path = Category::Project.path();
    let user = match local {
        Some(list) => json!({"spend_limits": {"project": list}}),
        None => json!({}),
    };
    let upper = json!({"spend_limits": {"project": shared}});
    let mut effective = upper.clone();
    let mut shown_sources = Map::new();
    match local {
        Some(list) => {
            effective["spend_limits"]["project"] = list.clone();
            sources(list, path, "user", &mut shown_sources);
        }
        None => sources(shared, path, "fleet", &mut shown_sources),
    }
    let mut above_sources = Map::new();
    sources(shared, path, "fleet", &mut above_sources);
    let show = |effective: &Value, sources: Map<String, Value>, layers: Value| -> Show {
        serde_json::from_value(json!({
            "module_id": limits::MODULE, "base_generation": 1, "stamped": true,
            "effective": effective, "sources": sources, "layers": layers
        }))
        .expect("a settings read")
    };
    let default = json!({"layer": "default", "document": {}});
    let shown = show(
        &effective,
        shown_sources,
        json!([default, {"layer": "user", "document": user}]),
    );
    let mut above = show(&upper, above_sources, json!([default]));
    above.through = Some("fleet".into());
    s.data
        .settings
        .schemas
        .insert(limits::MODULE.into(), Ok(schema()));
    Driver::sample_shows(&mut s.data, &limits::key(), shown, above);
}

/// The three projects in Studio.
pub(crate) fn registry(s: &mut App) {
    s.data.projects.registry = Some(
        serde_json::from_value(json!({
            "workspaces": [{"workspaceId": STUDIO, "name": "Studio"}],
            "projects": [
                {"projectId": BILLING, "workspaceId": STUDIO, "name": "Billing"},
                {"projectId": WEBSITE, "workspaceId": STUDIO, "name": "Website"},
                {"projectId": DESIGN, "workspaceId": STUDIO, "name": "Design"}
            ]
        }))
        .expect("a registry listing"),
    );
}

const NANOS_PER_DOLLAR: u64 = 1_000_000_000;

/// Show $3, $2 and $1 spent on the three projects in each period, against
/// their daily and monthly limits in dollars.
fn spent(s: &mut App, limits: [(u64, u64); 3]) {
    Shown::apply(&mut s.data.spending, |held| {
        let Some(Ok(read)) = held.read.as_mut() else {
            return false;
        };
        let status = &mut read.status;
        let reset = |period: &Option<Period>| period.as_ref().and_then(|p| p.resets_at_ms);
        let resets = (reset(&status.overall.day), reset(&status.overall.month));
        let period = |dollars: u64, limit: u64, resets_at_ms| Period {
            priced_nanos: dollars * NANOS_PER_DOLLAR,
            limit_nanos: Some(limit * NANOS_PER_DOLLAR),
            resets_at_ms,
            ..Period::default()
        };
        status.project = Some(
            [(BILLING, 3), (WEBSITE, 2), (DESIGN, 1)]
                .into_iter()
                .zip(limits)
                .map(|((id, dollars), (day, month))| {
                    (
                        id.to_owned(),
                        wire::Row {
                            day: period(dollars, day, resets.0),
                            month: period(dollars, month, resets.1),
                        },
                    )
                })
                .collect(),
        );
        status.skipped.project.clear();
        true
    });
}

/// Scroll the first window to the projects. The spending report shows this
/// computer's own limits when it has a local list, otherwise the shared ones.
pub(crate) fn stage(s: &mut App, local: Option<&Value>, shared: &Value) {
    budgets_scenes::stage(s, Sample::InPeriod);
    registry(s);
    install(s, local, shared);
    let list = local.unwrap_or(shared);
    let limit = |id: &str, period: &str| list[id][period].as_u64().unwrap_or_default();
    spent(
        s,
        [BILLING, WEBSITE, DESIGN].map(|id| (limit(id, "day_usd"), limit(id, "month_usd"))),
    );
    let window = s.windows.first_id();
    s.windows.get_mut(window).panes.budgets.landing = Landing {
        section: Some("projects"),
        field: None,
    };
}

/// Billing's row opened in the first window with its day typed as `day`,
/// kept open or settled as Done settles it.
pub(crate) fn edit_billing(s: &mut App, day: &str, open: bool) {
    let window = s.windows.first_id();
    let owner = Driver::owner(s, window);
    let scope = Scope::Project(BILLING.into());
    let Ok(ticket) = s
        .panes
        .settings
        .budgets
        .open(owner, &scope, &s.data.settings)
    else {
        return;
    };
    let editors = &mut s.panes.settings.budgets;
    let typed = editors.type_row(owner, ticket, &mut s.data.settings, [Some(day), None]);
    debug_assert_eq!(typed, Ok(true), "the picture's copy is held");
    if open {
        let pane = budget_edit::pane_of(s, window);
        let views = &mut s.windows.get_mut(window).panes.budgets;
        views.buffers.insert(
            scope.clone(),
            Buffer {
                ticket,
                typed: [Some(day.to_owned()), None],
            },
        );
        views.landing.field = pane.map(|pane| budget_edit::field_key(pane, &scope, DAY));
    } else {
        let _ = s.panes.settings.budgets.done(owner, ticket);
    }
}

/// The plan's rows for a whole list going from `before`, which layer
/// `from` holds, to `after`, which layer `to` would hold: one for every
/// amount of either list, the ones whose amount stays the same included,
/// as their layer changes.
pub(crate) fn rows(before: &Value, from: &str, after: &Value, to: &str) -> Value {
    let path = Category::Project.path();
    let mut ids: Vec<&String> = before
        .as_object()
        .into_iter()
        .chain(after.as_object())
        .flat_map(Map::keys)
        .collect();
    ids.sort();
    ids.dedup();
    let side = |list: &Value, id: &str, period: &str, layer: &str| {
        let value = list.get(id).and_then(|row| row.get(period)).cloned();
        let layer = if value.is_some() { layer } else { "default" };
        (value.unwrap_or(Value::Null), layer.to_owned())
    };
    let mut rows = Vec::new();
    for id in ids {
        for period in [limits::DAY, limits::MONTH] {
            let (old, old_source) = side(before, id, period, from);
            let (new, new_source) = side(after, id, period, to);
            if old.is_null() && new.is_null() {
                continue;
            }
            rows.push(json!({
                "module_id": limits::MODULE, "project_id": null,
                "path": format!("{path}/{id}/{period}"),
                "old": {"kind": "value", "value": old}, "old_source": old_source,
                "new": {"kind": "value", "value": new}, "new_source": new_source,
                "apply": "live", "reasons": []
            }));
        }
    }
    Value::Array(rows)
}

/// The list the draft holds for the projects.
fn held(s: &App) -> Option<Value> {
    let draft = s.data.settings.drafts.get(&limits::key())?;
    match &draft
        .held()
        .iter()
        .find(|edit| edit.path == Category::Project.path())?
        .action
    {
        EditAction::Set(list) => Some(list.clone()),
        EditAction::Remove => None,
    }
}

/// The review of the draft in the first window, over a plan with `rows`,
/// as `opened` words it. Its plan, when the review opened.
fn review(s: &mut App, rows: Value, opened: impl FnOnce(PlanId, u64) -> Opened) -> Option<PlanId> {
    let window = s.windows.first_id();
    let owner = Driver::owner(s, window);
    let key = limits::key();
    let pane = budget_edit::pane_of(s, window)?;
    Driver::sample_review(&mut s.data, owner, &key, plan_of(rows), None);
    let plan = Driver::level_review(&s.data)
        .card(&s.data.settings, Driver::level_reads(&s.data), &key, owner)
        .map(|card| card.id)?;
    if matches!(&*s.windows.get(window).dialog, Some(Dialog::Budget(_))) {
        s.close_dialog(window);
    }
    s.open_dialog(window, Dialog::Budget(Box::new(opened(plan.clone(), pane))));
    s.panes.settings.budget_review = Some(plan.clone());
    Some(plan)
}

/// The review of the copy the draft holds, over the shared list `shared`;
/// `since` is what the shared list changed since the review it replaces.
fn review_copy(
    s: &mut App,
    shared: &Value,
    since: Option<(Category, Comparison)>,
) -> Option<PlanId> {
    let after = held(s)?;
    let rows = rows(shared, "fleet", &after, "user");
    review(s, rows, move |plan, pane| match since {
        None => Opened::review(plan, pane),
        Some(since) => Opened::Named(Box::new(Form {
            plan,
            pane,
            restore: None,
            since: Some(since),
        })),
    })
}

/// Set up the first window for one example of a project budget list.
pub(crate) fn lists(s: &mut App, state: State) {
    match state {
        State::Following => stage(s, None, &shared(6)),
        State::Local => stage(s, Some(&local()), &shared(6)),
        State::EditLocal => {
            stage(s, None, &shared(5));
            edit_billing(s, "15.00", true);
        }
        State::ReviewLocal => {
            stage(s, None, &shared(5));
            edit_billing(s, "15.00", false);
            review_copy(s, &shared(5), None);
        }
        State::Stale | State::FreshReview => {
            stage(s, None, &shared(5));
            edit_billing(s, "15.00", false);
            let Some(plan) = review_copy(s, &shared(5), None) else {
                return;
            };
            // Raising Website's shared daily limit from $5 to $6 makes the
            // open review stale, even though Billing hasn't changed.
            install(s, None, &shared(6));
            if state == State::FreshReview {
                // Review again, as its press opens the new review.
                let since = dialog::since(s, &plan);
                let window = s.windows.first_id();
                let owner = Driver::owner(s, window);
                review_copy(s, &shared(6), since);
                Driver::update_level_review(s, |review| {
                    review.close_named_comparison(owner);
                });
            }
        }
        State::Restore => {
            stage(s, Some(&local()), &shared(6));
            let mut staged = false;
            Shown::apply(&mut s.data.settings, |settings| {
                staged = named_maps::stage_restore(settings, Category::Project.path()) == Ok(true);
                staged
            });
            if !staged {
                return;
            }
            budget_edit::draft_changed(s);
            let rows = rows(&local(), "user", &shared(6), "fleet");
            review(s, rows, |plan, pane| {
                Opened::Named(Box::new(Form {
                    plan,
                    pane,
                    restore: Some(Category::Project),
                    since: None,
                }))
            });
        }
    }
}

/// The switch back with [`LONG`] in every name it shows: each project and
/// the workspace.
pub(crate) fn long_names(s: &mut App) {
    lists(s, State::Restore);
    if let Some(listing) = s.data.projects.registry.as_mut() {
        for (at, project) in listing.projects.iter_mut().flatten().enumerate() {
            project.name = format!("{LONG} Project {at}");
        }
        for workspace in listing.workspaces.iter_mut().flatten() {
            workspace.name = format!("{LONG} Workspace");
        }
    }
}
