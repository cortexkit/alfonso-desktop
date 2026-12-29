//! Pictures of Generated media in Budgets with no connection, in
//! thirteen states. Each is drawn from the Spending Tracker's published `budget-media-v1.5` replies whole:
//! the status read is the published status, with its overall limits, its
//! Alfonso and project rows and no breakdown by computer, and the accepted
//! settings hold the published media rules over its published declaration
//! (`settings-declaration-v2`). The replies' example ids name the sample
//! fleet's first Alfonso Budgets can set limits for, and the pinned project
//! registry's first project and its workspace, so every rule names a real
//! target. A picture shows the published names and amounts.
//!
//! Every dialog is set up the way its control opens it, without a window
//! of its own to press in: nothing is sent and nothing is saved. A review
//! shows a plan made over from the daemon's pinned plan sample to the
//! staged list, and Check an Alfonso shows the published check.

use alfonso_core::analytics::Tab;
use alfonso_core::panes::spending::media::editor::{AmountField, Choices, ModeChoice};
use alfonso_core::panes::spending::media::view::Who;
use alfonso_core::panes::spending::media::{Covers, MediaKind, PATH, RuleTarget, exact_cents};
use alfonso_core::panes::spending::{self as rules, settings as limits};
use alfonso_core::wire::settings::{EditAction, PlanView, Show, decode_plan, decode_schema};
use alfonso_core::wire::spend_limits::{self as wire, CheckParams};
use rune::TextEdit;
use serde_json::{Value, json};

use super::budget_edit::{self, draft_changed};
use super::budget_media;
use super::budgets_scenes::{LONG, RECORDED};
use crate::Scene;
use crate::dialog::Dialog;
use crate::dialog::budget::check::{Basis, Form as CheckForm, State as CheckState};
use crate::dialog::budget::{Opened, media::Form};
use crate::panes::settings::{SpendingPicture, spending_scene};
use crate::shown::Shown;
use crate::source::settings_reads::Driver;
use crate::state::App;

#[cfg(test)]
tests_in! { analytics:
    #[path = "budget_media_scenes_tests.rs"]
    mod tests;
}

/// The Generated media pictures, one for each state.
pub(crate) const SCENES: &[Scene] = &[
    ("media-budgets-home", |s| media(s, State::Home)),
    ("media-budgets-limits", |s| media(s, State::Limits)),
    ("media-budgets-new", |s| media(s, State::New)),
    ("media-budgets-once", |s| media(s, State::Once)),
    ("media-budgets-ask-all", |s| media(s, State::AskAll)),
    ("media-budgets-review-media", |s| {
        media(s, State::ReviewMedia)
    }),
    ("media-budgets-overlap", |s| media(s, State::Overlap)),
    ("media-budgets-top-up", |s| media(s, State::TopUp)),
    ("media-budgets-top-review", |s| media(s, State::TopReview)),
    ("media-budgets-remove", |s| media(s, State::Remove)),
    ("media-budgets-blocked", |s| media(s, State::Blocked)),
    ("media-budgets-check", |s| media(s, State::Check)),
    ("media-budgets-exception", |s| media(s, State::Exception)),
    // The published rules with a long name in every place a name goes.
    ("media-budgets-long-names", |s| long_names(s, State::Limits)),
];

/// The states of Generated media.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum State {
    /// No media rule: only what applies when none matches.
    Home,
    /// The published rules, each with what it has left.
    Limits,
    /// Add rule… over no rules, choosing an Alfonso's videos that ask.
    New,
    /// Add rule… over no rules, choosing a one-off amount of $20 for an
    /// Alfonso's videos.
    Once,
    /// A rule that asks open in its Edit, for everyone and all media.
    AskAll,
    /// The review of the one-off amount the Once dialog stages.
    ReviewMedia,
    /// A daily allowance's facts.
    Overlap,
    /// The published one-off amount open in its Edit, raised to $30.
    TopUp,
    /// The review of that raise.
    TopReview,
    /// The review of the published one-off amount's removal.
    Remove,
    /// A monthly allowance's facts.
    Blocked,
    /// Check an Alfonso over the published rules, for the Alfonso and the
    /// project they name, showing the published check.
    Check,
    /// The published status with one explicit rule that asks for every
    /// Alfonso's videos, which the settings hold as it reports it.
    Exception,
}

impl State {
    /// Every state, in its listed order, with the file name its reference
    /// picture has (`home-980.png` and so on).
    #[cfg(test)]
    pub(crate) const ALL: [(Self, &'static str); 13] = [
        (Self::Home, "home"),
        (Self::Limits, "limits"),
        (Self::Exception, "exception"),
        (Self::Once, "once"),
        (Self::Remove, "remove"),
        (Self::TopReview, "top-review"),
        (Self::Check, "check"),
        (Self::Blocked, "blocked"),
        (Self::AskAll, "ask-all"),
        (Self::New, "new"),
        (Self::TopUp, "top-up"),
        (Self::ReviewMedia, "review-media"),
        (Self::Overlap, "overlap"),
    ];

    /// The published replies the state is drawn from.
    fn sample(self) -> Sample {
        match self {
            Self::Home | Self::New | Self::Once | Self::ReviewMedia => Sample::NoRules,
            Self::Exception => Sample::RuleAsk,
            _ => Sample::Rules,
        }
    }
}

/// Which published status, and the settings that go with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sample {
    /// `status.reply.json` over `settings.json`: rules at every scope.
    Rules,
    /// `default-ask.status.reply.json`: `media: []`, with nothing saved.
    NoRules,
    /// `rule-ask.status.reply.json`: one rule for every Alfonso's videos
    /// that asks, saved as the status reports it.
    RuleAsk,
}

/// The rule the published settings name `agent-videos`: a one-off amount
/// for an Alfonso's videos.
pub(crate) const ONE_OFF: &str = "agent-videos";
/// The published rule for a workspace's images, a daily allowance.
pub(crate) const DAILY: &str = "workspace-images";
/// The published rule for a project's media, a monthly allowance.
pub(crate) const MONTHLY: &str = "project-media";
/// The published rule that asks for everyone's speech.
pub(crate) const SPEECH: &str = "speech";
/// The id the scenes give a rule Done adds, so every picture is the same.
pub(crate) const ADDED: &str = "media-scene-rule";

/// The ids the published replies' examples stand for here.
pub(crate) struct Ids {
    pub(crate) agent: String,
    pub(crate) project: String,
    pub(crate) workspace: String,
}

/// The sample fleet's first Alfonso that Budgets can set limits for, the
/// pinned registry's first project, and its workspace.
pub(crate) fn ids(s: &App) -> Ids {
    let agent = crate::panes::settings::with_spending_inputs(s, |inputs| {
        inputs.agents.first().map(|agent| agent.id.clone())
    })
    .unwrap_or_default();
    let registry = s.data.projects.registry.as_ref();
    let project = registry
        .map(rules::projects)
        .and_then(|projects| projects.first().map(|row| row.id.clone()))
        .unwrap_or_default();
    let workspace = registry
        .and_then(|listing| listing.workspaces.as_deref())
        .and_then(|workspaces| workspaces.first())
        .and_then(|workspace| workspace.workspace_id.clone())
        .unwrap_or_default();
    Ids {
        agent,
        project,
        workspace,
    }
}

/// `body` with each example id the published replies use replaced by the
/// one it stands for here. Only whole quoted ids are replaced.
fn named(body: &[u8], ids: &Ids) -> Vec<u8> {
    let mut text = String::from_utf8(body.to_vec()).expect("a published sample is text");
    for (example, id) in [
        ("example-agent", &ids.agent),
        ("example-project", &ids.project),
        ("example-workspace", &ids.workspace),
    ] {
        text = text.replace(&format!("\"{example}\""), &format!("\"{id}\""));
    }
    text.into_bytes()
}

/// A published Spending Tracker sample is the operation's body; the daemon
/// sends it wrapped in `{"result": …}`, the shape the app reads.
fn wrapped(body: &[u8]) -> Vec<u8> {
    let body: Value = serde_json::from_slice(body).expect("a published sample");
    serde_json::to_vec(&json!({ "result": body })).expect("a reply")
}

fn status_bytes(sample: Sample) -> &'static [u8] {
    match sample {
        Sample::Rules => include_bytes!("../../../fixtures/budget-media-v1.5/status.reply.json"),
        Sample::NoRules => {
            include_bytes!("../../../fixtures/budget-media-v1.5/default-ask.status.reply.json")
        }
        Sample::RuleAsk => {
            include_bytes!("../../../fixtures/budget-media-v1.5/rule-ask.status.reply.json")
        }
    }
}

/// The published status for `sample`, as the daemon sends it.
pub(crate) fn status_reply(sample: Sample, ids: &Ids) -> Value {
    serde_json::from_slice(&wrapped(&named(status_bytes(sample), ids))).expect("a published status")
}

/// The published status for `sample`, as the app reads it.
pub(crate) fn status(sample: Sample, ids: &Ids) -> wire::Status {
    read_status(&status_reply(sample, ids))
}

/// A status reply as the app reads it.
pub(crate) fn read_status(reply: &Value) -> wire::Status {
    wire::status_reply(&serde_json::to_vec(reply).expect("a status"))
        .expect("the status reads")
        .0
}

/// This computer's saved settings for `sample`: the published settings
/// for its rules; nothing saved with no rules; and for the one rule that
/// asks, that rule as the status reports it.
pub(crate) fn saved(sample: Sample, ids: &Ids) -> Value {
    match sample {
        Sample::Rules => serde_json::from_slice(&named(
            include_bytes!("../../../fixtures/budget-media-v1.5/settings.json"),
            ids,
        ))
        .expect("the published settings"),
        Sample::NoRules => json!({}),
        Sample::RuleAsk => json!({"spend_limits": {"media": [{
            "id": "video-review", "kind": "video", "mode": "ask", "scope": {"overall": true}
        }]}}),
    }
}

/// Every value `user` holds, by its path, as the user layer's.
fn sources(value: &Value, path: &str, out: &mut serde_json::Map<String, Value>) {
    match value {
        Value::Object(members) if !members.is_empty() => {
            for (name, member) in members {
                sources(member, &format!("{path}/{name}"), out);
            }
        }
        _ if path.is_empty() => {}
        _ => {
            out.insert(path.to_owned(), json!("user"));
        }
    }
}

/// Budgets' settings as this computer's user layer holds `user`, over the
/// Spending Tracker's published declaration.
pub(crate) fn install_settings(s: &mut App, user: &Value) {
    let schema: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/settings-declaration-v2/schema.json"
    ))
    .expect("the published declaration");
    let schema = decode_schema(
        &serde_json::to_vec(&json!({
            "module_id": limits::MODULE,
            "schema_digest": "sha256:settings-declaration-v2",
            "schema": schema
        }))
        .expect("a declaration"),
    )
    .expect("the published declaration reads");
    let mut leaves = serde_json::Map::new();
    sources(user, "", &mut leaves);
    let show = |effective: &Value, sources: Value, layers: Value| -> Show {
        serde_json::from_value(json!({
            "module_id": limits::MODULE, "base_generation": 1, "stamped": true,
            "effective": effective, "sources": sources, "layers": layers
        }))
        .expect("a settings read")
    };
    let default = json!({"layer": "default", "document": {}});
    let shown = show(
        user,
        Value::Object(leaves),
        json!([default, {"layer": "user", "document": user}]),
    );
    let mut above = show(&json!({}), json!({}), json!([default]));
    above.through = Some("fleet".into());
    s.data
        .settings
        .schemas
        .insert(limits::MODULE.into(), Ok(schema));
    Driver::sample_shows(&mut s.data, &limits::key(), shown, above);
}

/// Budgets in the first window over `sample`'s published replies, at the
/// time they were recorded, with no dialog open.
pub(crate) fn stage(s: &mut App, sample: Sample) {
    // The sample fleet, the project registry and the vault's sign-ins.
    spending_scene(s, SpendingPicture::Set);
    let ids = ids(s);
    install_settings(s, &saved(sample, &ids));
    Shown::quiet(&mut s.data.spending).take(Ok(wire::Read {
        status: status(sample, &ids),
        events: Vec::new(),
        cursor: None,
        unreadable: Vec::new(),
    }));
    s.model.now = RECORDED;
    s.data.analytics.tab = Tab::Budgets;
    s.show_view_keyed("Analytics");
}

/// Budgets in the first window in state `state`, with
/// [`LONG`] in every name a rule or a check can show: each Alfonso,
/// project and workspace.
pub(crate) fn long_names(s: &mut App, state: State) {
    media(s, state);
    for (at, agent) in s.model.agents.iter_mut().enumerate() {
        agent.name = format!("{LONG} Fonso {at}");
    }
    if let Some(listing) = s.data.projects.registry.as_mut() {
        for (at, project) in listing.projects.iter_mut().flatten().enumerate() {
            project.name = format!("{LONG} Project {at}");
        }
        for (at, workspace) in listing.workspaces.iter_mut().flatten().enumerate() {
            workspace.name = format!("{LONG} Workspace {at}");
        }
    }
}

/// Budgets in the first window in state `state`.
pub(crate) fn media(s: &mut App, state: State) {
    stage(s, state.sample());
    let window = s.windows.first_id();
    let Some(pane) = budget_edit::pane_of(s, window) else {
        return;
    };
    let ids = ids(s);
    // An Alfonso's videos, as Add rule… is drawn choosing them.
    let videos = |mode: ModeChoice, amount: Option<&str>| {
        let agent = RuleTarget::Alfonso(ids.agent.clone());
        let amount = amount.map(|text| AmountField::Typed(text.into()));
        move |choices: &mut Choices| {
            choices.target = Some(agent);
            choices.covers = Some(Covers::Only(MediaKind::Video));
            choices.mode = Some(mode);
            if let Some(amount) = amount {
                choices.amount = amount;
            }
        }
    };
    // The one-off amount raised from the published $2 to $30.
    let raised = |choices: &mut Choices| choices.amount = AmountField::Typed("30.00".into());
    match state {
        State::Home | State::Limits | State::Exception => {}
        State::New => open_media(s, pane, None, videos(ModeChoice::Ask, None)),
        State::Once => open_media(s, pane, None, videos(ModeChoice::Once, Some("20.00"))),
        State::AskAll => open_media(s, pane, Some(SPEECH), |choices| {
            choices.covers = Some(Covers::AllMedia);
        }),
        State::TopUp => open_media(s, pane, Some(ONE_OFF), raised),
        State::ReviewMedia => {
            open_media(s, pane, None, videos(ModeChoice::Once, Some("20.00")));
            done(s, pane);
        }
        State::TopReview => {
            open_media(s, pane, Some(ONE_OFF), raised);
            done(s, pane);
        }
        State::Remove => {
            open_media(s, pane, Some(ONE_OFF), |_| {});
            remove(s, pane);
        }
        State::Overlap => facts(s, pane, DAILY),
        State::Blocked => facts(s, pane, MONTHLY),
        State::Check => check(s, pane, &ids),
    }
}

/// The media rule dialog in the first window, as Add rule… (`rule` none)
/// or rule `rule`'s Edit opens it, with `pick` chosen in it.
fn open_media(s: &mut App, pane: u64, rule: Option<&str>, pick: impl FnOnce(&mut Choices)) {
    let window = s.windows.first_id();
    let me = Driver::owner(s, window);
    let Ok(ticket) = s
        .panes
        .settings
        .budgets
        .open_media(me, rule, &s.data.settings)
    else {
        return;
    };
    let _ = s.panes.settings.budgets.pick_media(me, ticket, pick);
    let Some(choices) = budget_edit::editors(s)
        .media()
        .map(|dialog| dialog.choices.clone())
    else {
        return;
    };
    let amount = match &choices.amount {
        AmountField::Typed(text) => text.clone(),
        AmountField::Opened(Some(value)) => exact_cents(value).map_or_else(
            || alfonso_core::wire::settings::displayed(value),
            alfonso_core::panes::spending::money::typed,
        ),
        AmountField::Opened(None) => String::new(),
    };
    let form = Form {
        ticket,
        pane,
        who: choices.target.as_ref().map(Who::of),
        amount: TextEdit::new(amount),
        refused: None,
    };
    s.open_dialog(
        window,
        Dialog::Budget(Box::new(Opened::Media(Box::new(form)))),
    );
}

/// The ticket of the media rule dialog the first window shows.
fn ticket(s: &App) -> Option<alfonso_core::panes::spending::editors::Ticket> {
    match &*s.windows.get(s.windows.first_id()).dialog {
        Some(Dialog::Budget(opened)) => match &**opened {
            Opened::Media(form) => Some(form.ticket),
            _ => None,
        },
        _ => None,
    }
}

/// Done in the media rule dialog: the rule it shows is staged, and Review
/// opens on the plan of the staged list, Back from which opens the dialog
/// again on that rule.
fn done(s: &mut App, pane: u64) {
    let window = s.windows.first_id();
    let Some(ticket) = ticket(s) else { return };
    let me = Driver::owner(s, window);
    let people = budget_media::people(s);
    let now = s.model.now;
    let editors = &mut s.panes.settings.budgets;
    let mut staged = false;
    Shown::apply(&mut s.data.settings, |state| {
        staged = editors
            .media_done(me, ticket, state, &people.roster(), now, &mut || {
                ADDED.to_owned()
            })
            .is_ok();
        staged
    });
    s.close_dialog(window);
    if staged {
        draft_changed(s);
        let rule = budget_media::record(s).and_then(|record| {
            record
                .changes()
                .iter()
                .find(|change| change.after.is_some())
                .map(|change| change.id.clone())
        });
        review(s, pane, rule);
    }
}

/// Remove… in the media rule dialog: the rule's removal is staged, and
/// Review opens on it.
fn remove(s: &mut App, pane: u64) {
    let window = s.windows.first_id();
    let Some(ticket) = ticket(s) else { return };
    let me = Driver::owner(s, window);
    let editors = &mut s.panes.settings.budgets;
    let mut changed = false;
    Shown::apply(&mut s.data.settings, |state| {
        changed = editors.media_remove(me, ticket, state) == Ok(true);
        changed
    });
    s.close_dialog(window);
    if changed {
        draft_changed(s);
        review(s, pane, None);
    }
}

/// The daemon's plan with `rows`, made over from its pinned plan sample
/// (`fixtures/config-settings-v1/plan-edit.json`) to the Spending Tracker:
/// its one write is the Spending Tracker's own settings file.
pub(crate) fn plan_of(rows: Value) -> PlanView {
    let mut body: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/config-settings-v1/plan-edit.json"
    ))
    .expect("the pinned plan");
    let changeset = &mut body["reply"]["view"]["plan"]["changeset"];
    changeset["apply_plan"]["edit_plan"]["write_back"][0]["module_id"] = json!(limits::MODULE);
    changeset["fields"] = rows;
    let mut plan = decode_plan(&serde_json::to_vec(&body["reply"]).expect("a plan"))
        .expect("the pinned plan reads");
    // The sample comes from a computer whose settings aren't protected
    // yet; the pictures draw a protected one, as Budgets' other scenes do.
    plan.unstamped = false;
    plan
}

/// The plan's one row for the media list: the saved list, or none with
/// nothing saved, against the list the draft holds.
fn media_row(s: &App) -> Option<Value> {
    let key = limits::key();
    let held = s
        .data
        .settings
        .drafts
        .get(&key)?
        .held()
        .iter()
        .find(|edit| edit.path == PATH)?;
    let EditAction::Set(after) = &held.action else {
        return None;
    };
    let before = s.data.settings.show_pairs.get(&key)?.shown.value_at(PATH);
    let (old, old_source) = match before {
        Some(list) => (list.clone(), "user"),
        None => (Value::Null, "default"),
    };
    Some(json!({
        "module_id": limits::MODULE, "project_id": null, "path": PATH,
        "old": {"kind": "value", "value": old}, "old_source": old_source,
        "new": {"kind": "value", "value": after}, "new_source": "user",
        "apply": "live", "reasons": []
    }))
}

/// Review of the draft in the first window, over the plan of its media
/// list. `rule` is the rule whose Done opened it.
fn review(s: &mut App, pane: u64, rule: Option<String>) {
    let window = s.windows.first_id();
    let owner = Driver::owner(s, window);
    let key = limits::key();
    let Some(row) = media_row(s) else { return };
    Driver::sample_review(&mut s.data, owner, &key, plan_of(json!([row])), None);
    let Some(plan) = Driver::level_review(&s.data)
        .card(&s.data.settings, Driver::level_reads(&s.data), &key, owner)
        .map(|card| card.id)
    else {
        return;
    };
    s.open_dialog(
        window,
        Dialog::Budget(Box::new(Opened::Review {
            plan: plan.clone(),
            pane,
            media: rule,
        })),
    );
    s.panes.settings.budget_review = Some(plan);
}

/// Rule `rule`'s facts, as its amount opens them.
fn facts(s: &mut App, pane: u64, rule: &str) {
    let window = s.windows.first_id();
    s.open_dialog(
        window,
        Dialog::Budget(Box::new(Opened::Facts {
            rule: rule.to_owned(),
            pane,
        })),
    );
}

/// The published check, read for the Alfonso and the project the
/// published replies name.
pub(crate) fn published_check(ids: &Ids) -> (CheckParams, wire::MediaCheck) {
    let asked = CheckParams::new(&ids.agent, Some(&ids.project)).expect("a complete choice");
    let reply = wrapped(&named(
        include_bytes!("../../../fixtures/budget-media-v1.5/media-check.reply.json"),
        ids,
    ));
    let check = wire::media_check_reply(&reply, &asked)
        .expect("the published check reads")
        .0;
    (asked, check)
}

/// Check an Alfonso in the first window, with the published check shown
/// for its Alfonso and project. A picture's window only looks, so it never
/// reads a check of its own.
fn check(s: &mut App, pane: u64, ids: &Ids) {
    let window = s.windows.first_id();
    let (_, check) = published_check(ids);
    let dialog = Shown::quiet(&mut s.data.media_check).next();
    let basis = Basis::now(s);
    s.open_dialog(
        window,
        Dialog::Budget(Box::new(Opened::Check(Box::new(CheckForm {
            pane,
            dialog,
            agent: Some(ids.agent.clone()),
            project: Some(ids.project.clone()),
            state: CheckState::Shown {
                check: Box::new(check),
                basis,
            },
        })))),
    );
}
