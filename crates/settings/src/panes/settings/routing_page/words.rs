//! Every sentence the page shows or speaks, with its names, percentages and
//! counts, and the general sentence for a code this app doesn't know. The
//! page's other files work out what stands where and take the words from
//! here.
//!
//! A task, a model and a sign-in have the name routing serves, or their id
//! without one. A plan has the name the app gives that provider everywhere.
//! A number is only ever one the reply carries: where a sentence
//! needs one that is missing, its form without the number stands.

use std::collections::{HashMap, HashSet};

use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::analytics::provider_name;
use crate::clock::Zone;
use crate::model::{number, written_at};
use crate::panes::settings::navigation::Tab;
use crate::phrases::{and_list, capitalized};
use crate::wire::routing_page as wire;
use crate::wire::routing_page::{
    AccountState, AccountTrouble, BelowBar, Billing, CatalogState, CellState, Changes, ChoiceKind,
    EntryState, InvalidReason, LeftOutReason, Locked, NoPick, NoticeAccount, NoticeCode, Number,
    Page, PaidKey, QuotaReason, Range, Refused, RuleChange, SeatMissing, SettingChange, Share,
    Speed, Strategy, Task, Unavailable, UnknownReason, Why,
};
use alfonso_wire::model_options::Options;

/* ---------------------------------------------------------------- names */

/// The tasks, plans and models of a page reply by id, and what each is
/// called.
pub struct Names<'a> {
    tasks: HashMap<&'a str, &'a Task>,
    plans: HashMap<&'a str, &'a wire::Plan>,
    models: HashMap<&'a str, &'a wire::Model>,
    /// The names more than one model has.
    shared: HashSet<&'a str>,
    /// Names the vault's rows give accounts that routing gave no label of
    /// its own, by routing's `account_id`. None until the vault's list has
    /// come: an account it lacks then is one the vault doesn't know.
    accounts: Option<HashMap<String, String>>,
    /// Each account on the page and its label from routing.
    account_labels: HashMap<&'a str, &'a Option<String>>,
}

impl<'a> Names<'a> {
    pub fn of(page: &'a Page) -> Self {
        let mut once = HashSet::new();
        Self {
            tasks: every_task(page)
                .into_iter()
                .map(|task| (task.id.as_str(), task))
                .collect(),
            plans: by_id(&page.plans, |plan| &plan.id),
            models: by_id(&page.models, |model| &model.id),
            shared: page
                .models
                .iter()
                .filter_map(|model| given(&model.name))
                .filter(|name| !once.insert(*name))
                .collect(),
            accounts: None,
            account_labels: page
                .plans
                .iter()
                .flat_map(|plan| &plan.accounts)
                .map(|account| (account.account_id.as_str(), &account.label))
                .collect(),
        }
    }

    /// Also names accounts from the vault's rows where routing gave no label
    /// (`accounts` maps routing's `account_id` to the name Sign-ins & keys
    /// shows). A label routing gives always comes first. None says that the
    /// vault's list hasn't come yet.
    pub fn with_accounts(mut self, accounts: Option<HashMap<String, String>>) -> Self {
        self.accounts = accounts;
        self
    }

    /// What a sign-in or key is called on this page: routing's label, else
    /// the vault's name from the lookup, else its id once the vault's list
    /// has come without it. None until then: its name may be on its way, and
    /// an id that a name replaces a moment later says nothing to anybody.
    pub fn account(&self, id: &str, label: &Option<String>) -> Option<String> {
        match given(label) {
            Some(label) => Some(label.to_owned()),
            None => {
                let listed = self.accounts.as_ref()?;
                Some(listed.get(id).map_or(id, String::as_str).to_owned())
            }
        }
    }

    /// The account's name where `plan` (an id in the question about a paid
    /// key) is itself one of the page's account ids, or its company's until
    /// the name is known. None when `plan` names no account directly, so the
    /// question calls it by its company.
    pub fn account_plan(&self, plan: &str) -> Option<String> {
        let label = self.account_labels.get(plan)?;
        self.account(plan, label).or_else(|| {
            let company = plan.strip_prefix(KEY_ID)?.split(':').next()?;
            Some(provider_name(company))
        })
    }

    /// The task with this id, whether it stands on its own or is part of
    /// another.
    pub fn task_row(&self, id: &str) -> Option<&'a Task> {
        self.tasks.get(id).copied()
    }

    /// None for a plan that has no row of its own on the page.
    pub fn plan_row(&self, id: &str) -> Option<&'a wire::Plan> {
        self.plans.get(id).copied()
    }

    pub fn model_row(&self, id: &str) -> Option<&'a wire::Model> {
        self.models.get(id).copied()
    }

    pub fn task(&self, id: &str) -> String {
        name_or_id(self.task_row(id).map(|task| &task.title), id)
    }

    /// Also for a plan that has no row on the page: its name comes from its
    /// id alone.
    pub fn plan(&self, id: &str) -> String {
        provider_name(id)
    }

    /// A model's name anywhere but among its own plan's models: two models
    /// that share a name are told apart by their plans.
    pub fn model(&self, id: &str) -> String {
        let name = self.model_in_plan(id);
        match self.model_row(id) {
            Some(model) if self.shared.contains(name.as_str()) => {
                format!("{name} ({})", self.plan(&model.plan))
            }
            _ => name,
        }
    }

    /// A model's name in the list of its plan's models, which already says
    /// whose it is.
    pub fn model_in_plan(&self, id: &str) -> String {
        name_or_id(self.model_row(id).map(|model| &model.name), id)
    }
}

fn by_id<'a, T>(rows: &'a [T], id: impl Fn(&'a T) -> &'a String) -> HashMap<&'a str, &'a T> {
    rows.iter().map(|row| (id(row).as_str(), row)).collect()
}

fn given(name: &Option<String>) -> Option<&str> {
    name.as_deref().filter(|name| !name.is_empty())
}

fn name_or_id(name: Option<&Option<String>>, id: &str) -> String {
    name.and_then(given).unwrap_or(id).to_owned()
}

/// Every task of the page, each followed by the parts it has.
pub fn every_task(page: &Page) -> Vec<&Task> {
    fn add<'a>(tasks: &'a [Task], all: &mut Vec<&'a Task>) {
        for task in tasks {
            all.push(task);
            add(&task.children, all);
        }
    }
    let mut all = Vec::new();
    add(&page.tasks, &mut all);
    all
}

/// How the vault's id of an API key starts, before its company.
const KEY_ID: &str = "apikey:";

/// What a sign-in or key is called while its name isn't known yet.
pub fn unnamed(id: &str) -> &'static str {
    if id.starts_with(KEY_ID) {
        "API key"
    } else {
        "Sign-in"
    }
}

/// Whether `tab` names an account routing gave no label of its own, so a
/// name for it can only come from the vault. The plans tab names each plan's
/// accounts, the tasks tab names an account in its notices, and the
/// simulation names the account its job runs on (`pick`). While `bar` is
/// true the bar's warnings stand on every tab, and `question` (the open
/// question about paid keys) also stands on every tab. Names from the vault
/// only, or names routing gives, are not told apart here: the caller reads
/// this only to ask for the vault's list.
pub fn names_unlabelled(
    page: &Page,
    tab: Tab,
    pick: Option<&wire::Pick>,
    bar: bool,
    question: Option<&wire::PaidChoice>,
) -> bool {
    fn unlabelled_in(notice: &wire::Notice) -> bool {
        notice
            .account
            .as_ref()
            .is_some_and(|account| given(&account.label).is_none())
    }
    let on_tab = match tab {
        Tab::Plans => page
            .plans
            .iter()
            .flat_map(|plan| &plan.accounts)
            .any(|account| given(&account.label).is_none()),
        Tab::Tasks => page.notices.iter().any(unlabelled_in),
        Tab::Simulation => pick
            .filter(|pick| pick.billing != Billing::PayPerToken)
            .and_then(|pick| pick.account.as_ref())
            .is_some_and(|account| account.account_id.is_some() && given(&account.label).is_none()),
        Tab::Models | Tab::Advanced => false,
    };
    on_tab
        || (bar
            && page.changes.as_ref().is_some_and(|changes| {
                changes.warnings.iter().any(|warning| {
                    page.notices.iter().any(|notice| {
                        notice.code == warning.code
                            && notice.task == warning.task
                            && unlabelled_in(notice)
                    })
                })
            }))
        || question.is_some_and(|question| {
            question.plans.iter().any(|plan| {
                page.plans
                    .iter()
                    .flat_map(|row| &row.accounts)
                    .any(|account| account.account_id == plan.id && given(&account.label).is_none())
            })
        })
}

/// A group of reviewers. Routing names it only by a code such as
/// `code_review`, which reads "Code review".
pub fn reviewers_of(class: &str) -> String {
    capitalized(&class.replace(['_', '-'], " "))
}

/// A sentence's words where they follow others: "Out of quota" becomes
/// "out of quota".
fn continued(words: &str) -> String {
    let mut chars = words.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_lowercase().chain(chars).collect()
    })
}

/// How hard a model thinks before it answers, as an order's entry or a seat
/// names it. None is what the model does by itself, which is not the same
/// as not thinking.
pub fn level(variant: Option<&str>) -> String {
    match variant {
        None | Some("") => "Default".to_owned(),
        Some("none") => "No thinking".to_owned(),
        Some(level) => format!("{} thinking", Options::Effort.words(level)),
    }
}

/* -------------------------------------------------------------- numbers */

/// What stands in the place of a value the reply doesn't give.
pub const NOT_KNOWN: &str = "Not known";

/// A percentage: whole from 10 up, with one decimal below that where it has
/// one, and never "0%" for a share that isn't nothing.
pub fn percent(share: f64) -> String {
    if share > 0. && share < 1. {
        return "under 1%".to_owned();
    }
    let tenths = (share * 10.).round() / 10.;
    if tenths >= 10. || tenths.fract() == 0. {
        format!("{:.0}%", share.round())
    } else {
        format!("{tenths:.1}%")
    }
}

/// "1 job", "6,120 jobs".
pub fn jobs(count: u64) -> String {
    counted(count, "job", "jobs")
}

fn counted(count: u64, one: &str, many: &str) -> String {
    let noun = if count == 1 { one } else { many };
    format!("{} {noun}", number(count as f64))
}

/// All jobs of a task, within a sentence.
fn jobs_of(names: &Names, task: &str) -> String {
    match task {
        super::tasks::DELEGATED => "delegated jobs".to_owned(),
        _ => format!("jobs for {}", names.task(task)),
    }
}

/* ------------------------------------------------- the page and its draft */

pub const TITLE: &str = "AI Model Routing";
pub const TASKS_TAB: &str = "Tasks";
pub const MODELS_TAB: &str = "Models";
pub const PLANS_TAB: &str = "Sign-ins and quota";
pub const SIMULATION_TAB: &str = "Simulation";
pub const ADVANCED_TAB: &str = "Advanced";

/// Under Advanced's controls while the page's own draft holds a change.
pub const FINISH_ON_TABS: &str = "Save or discard your changes on the other tabs first.";
/// Under the other tabs' controls while Advanced's draft holds one.
pub const FINISH_IN_ADVANCED: &str = "Save or discard your changes in Advanced first.";
pub const CANT_TAKE_CHANGES: &str =
    "Routing can’t take changes right now. Your changes are kept here.";

pub const READING: &str = "Reading these settings…";
pub const READ_FAILED: &str = "Couldn’t read these settings.";
pub const TRY_AGAIN: &str = "Try again";
/// A press that was dropped because the settings under it are others now.
pub const PRESS_DROPPED: &str = "These settings changed, so your last click wasn’t used.";
/// A press that was dropped because the connection was made anew.
pub const PRESS_LOST_LINK: &str = "The connection changed, so your last click wasn’t used.";
/// The saved settings are no longer the ones the draft started from.
pub const STALE: &str =
    "These settings changed since you started. Discard your changes to see the current ones.";
pub const CHANGE_FAILED: &str = "Couldn’t work out this change.";

/// The line under a control whose change routing refused.
pub fn invalid(reason: Option<&InvalidReason>) -> &'static str {
    match reason {
        Some(InvalidReason::ModelNotAvailableForTask) => "This model can’t do this task.",
        Some(InvalidReason::Unknown(_)) | None => "That isn’t possible here.",
    }
}

/* ------------------------------------------------------ the bar and saving */

pub const NOT_SAVED_YET: &str = "Not saved yet";
pub const WHAT_CHANGES: &str = "What changes when you save:";
pub const DISCARD: &str = "Discard";
pub const SAVE: &str = "Save changes";
pub const SHOW_ALL_CHANGES: &str = "Show all changes";
pub const BEFORE: &str = "Before";
pub const AFTER: &str = "After";
/// Who sits on a panel that has nobody.
pub const NOBODY: &str = "nobody";

/// Tasks pick models by themselves and had recent jobs, and none of those
/// jobs would go to another model.
pub const NO_TASK_CHANGES: &str = "No task gets another model right now.";
/// The same where some task had no jobs to show it by.
pub const NO_JOB_CHANGES: &str = "No recent job would get another model.";

/// An edit this page may not save, or one made elsewhere that it can't
/// show.
pub const SAVE_IN_ADVANCED: &str = "This change can’t be saved here. Make it in Advanced.";
/// What the edits are checked against hasn't been read.
pub const CANT_CHECK_YET: &str = "These settings can’t be checked yet.";

/// While a save runs. While this computer's own check may be open, the words
/// of [`crate::panes::settings::safety::waiting`] stand in its place.
pub const SAVING: &str = "Saving…";
pub const SAVED: &str = "Saved. New jobs use it at once. Jobs already running keep their model.";
pub const CHECK_DECLINED: &str = "Not saved. The check was declined.";
pub const EFFECT_CHANGED: &str = "The effect changed. Look again before you save.";
pub const CHANGE_UNCHECKED: &str = "Not saved. Couldn’t check the change.";
pub const PLAN_DIFFERS: &str = "Not saved. The plan didn’t match your changes.";
pub const NO_ANSWER: &str = "Not saved. No answer came.";
pub const LINK_CHANGED: &str = "Not saved. The connection changed.";
/// The save was sent, and no answer says whether it was made.
pub const CANT_TELL: &str =
    "It can’t be told whether this was saved. Discard your changes to see the current settings.";

/// The save was refused, with the reason in the words Settings already has
/// for it ([`crate::wire::settings::said`]).
pub fn not_saved(reason: &str) -> String {
    format!("Not saved. {}", sentence(reason))
}

/// Saved, but not in use yet. `when` is what Settings says about the timing
/// ([`crate::panes::settings::rows::apply_label`]).
pub fn saved_for_later(when: &str) -> String {
    format!("Saved. {}", sentence(when))
}

/// `words` with a full stop, unless they already end like a sentence.
fn sentence(words: &str) -> String {
    let words = words.trim();
    if words.ends_with(['.', '!', '?', '…']) {
        words.to_owned()
    } else {
        format!("{words}.")
    }
}

/// How many tasks the bar lists before the rest wait behind
/// [`SHOW_ALL_CHANGES`].
const TASKS_LISTED: usize = 4;

/// What a draft changes, as the bar under the tabs lists it. Routing works
/// it out for all edits together, against the saved settings.
#[derive(Clone, Debug, PartialEq)]
pub struct Effect {
    pub tasks: Vec<TaskEffect>,
    /// A line for each setting of the page that changes, other than a rule.
    pub settings: Vec<String>,
    /// How many rules for models change. The Models tab shows which.
    pub rules: Option<String>,
    pub panels: Vec<PanelEffect>,
    /// How the list of models a person picks from in a chat changes.
    pub chat: Option<String>,
    /// The tasks whose rules or settings change but whose jobs couldn't be
    /// counted.
    pub uncounted: Vec<String>,
    /// That no job, seat or chat gets another model, where routing knows it.
    pub nothing: Option<&'static str>,
    /// Why part of the effect isn't known, each reason once.
    pub unknown: Vec<&'static str>,
    pub warnings: Vec<String>,
}

/// Who does one task's jobs before and after: its recent ones where there
/// were any, else who would get a job of which difficulty, as on every new
/// computer. None where routing says neither.
#[derive(Clone, Debug, PartialEq)]
pub struct TaskEffect {
    pub task: String,
    pub name: String,
    pub before: Option<Vec<Taker>>,
    pub after: Option<Vec<Taker>>,
}

/// One model of a task's side, or none for the jobs no model takes, with
/// what it gets in words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Taker {
    pub model: Option<String>,
    pub said: String,
}

/// One change of a task, both sides told the same way so that they compare:
/// by recent jobs, or by difficulty where neither side has any.
fn task_effect(names: &Names, change: &wire::TaskChange) -> TaskEffect {
    let counted = |of: &wire::Outcome| {
        parts(names, of.mix.as_deref(), of.refused.as_ref())
            .filter(|parts| !parts.is_empty())
            .map(|parts| {
                let taker = |part: Part| Taker {
                    said: part.count(),
                    model: part.model,
                };
                parts.into_iter().map(taker).collect::<Vec<_>>()
            })
    };
    let (mut before, mut after) = (counted(&change.before), counted(&change.after));
    if before.is_none() && after.is_none() {
        before = by_difficulty(names, change.before.ranges.as_deref());
        after = by_difficulty(names, change.after.ranges.as_deref());
    }
    TaskEffect {
        task: change.id.clone(),
        name: names.task(&change.id),
        before,
        after,
    }
}

/// Who gets a job of which difficulty, each model once: "Terra for difficulty
/// 1 to 46". A model that gets them all needs no numbers.
fn by_difficulty(names: &Names, ranges: Option<&[Range]>) -> Option<Vec<Taker>> {
    let mut takers: Vec<(Option<&str>, Vec<String>)> = Vec::new();
    for range in ranges? {
        let model = range.model.as_deref();
        let span = if range.from_iq == range.to_iq {
            range.from_iq.to_string()
        } else {
            format!("{} to {}", range.from_iq, range.to_iq)
        };
        match takers.iter_mut().find(|(taker, _)| *taker == model) {
            Some((_, spans)) => spans.push(span),
            None => takers.push((model, vec![span])),
        }
    }
    let alone = takers.len() == 1;
    let takers = takers.into_iter().map(|(model, spans)| {
        let name = model.map_or_else(|| NO_MODEL.to_owned(), |model| names.model(model));
        Taker {
            model: model.map(str::to_owned),
            said: if alone {
                name
            } else {
                format!("{name} for difficulty {}", spans.join(" and "))
            },
        }
    });
    Some(takers.collect()).filter(|takers: &Vec<_>| !takers.is_empty())
}

/// Who sits on one group of reviewers before and after.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PanelEffect {
    pub task: String,
    pub name: String,
    pub before: Vec<Named>,
    pub after: Vec<Named>,
}

/// A model with its name: the id gives it its colour.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    pub model: String,
    pub name: String,
}

impl Named {
    pub fn of(names: &Names, model: &str) -> Self {
        Self {
            model: model.to_owned(),
            name: names.model(model),
        }
    }
}

impl Effect {
    /// None for a page as saved.
    pub fn of(page: &Page, names: &Names) -> Option<Self> {
        let changes = page.changes.as_ref()?;
        let tasks: Vec<TaskEffect> = changes
            .tasks
            .iter()
            .map(|change| task_effect(names, change))
            .collect();
        let panels: Vec<PanelEffect> = changes
            .panels
            .iter()
            .map(|change| {
                let seats = |models: &[String]| {
                    models.iter().map(|model| Named::of(names, model)).collect()
                };
                PanelEffect {
                    task: change.task.clone(),
                    name: panel_of(&names.task(&change.task), &change.class),
                    before: seats(&change.before),
                    after: seats(&change.after),
                }
            })
            .collect();
        let chat = chat_list(changes.chat.added.len(), changes.chat.removed.len());
        // Who sits on a panel doesn't come from its jobs, and `panels` says
        // what another number of seats does.
        let of_settings = changes
            .settings
            .iter()
            .filter(|setting| setting.kind() != Some(PANEL_SEATS))
            .filter_map(SettingChange::task);
        let uncounted = once(
            changes
                .rules
                .iter()
                .filter_map(RuleChange::task)
                .chain(of_settings)
                .filter_map(|task| names.task_row(task))
                .filter(|task| task.jobs.is_none())
                .map(|task| {
                    format!(
                        "{}: recent jobs can’t show this change.",
                        names.task(&task.id)
                    )
                }),
        );
        // Where the effect isn't fully known, an empty list doesn't mean
        // that nothing changes, and the reasons stand instead.
        let shows_nothing = changes.complete
            && tasks.is_empty()
            && panels.is_empty()
            && chat.is_none()
            && uncounted.is_empty();
        Some(Self {
            nothing: shows_nothing.then(|| nothing_changes(page)),
            unknown: if changes.complete {
                Vec::new()
            } else if changes.unknown.is_empty() {
                vec![EFFECT_NOT_KNOWN]
            } else {
                once(changes.unknown.iter().map(unknown))
            },
            warnings: once(
                changes
                    .warnings
                    .iter()
                    .map(|warning| self::warning(page, names, warning).line()),
            ),
            settings: changed_settings(page, names, changes),
            rules: changed_rules(changes),
            tasks,
            panels,
            chat,
            uncounted,
        })
    }

    /// The tasks to list: the first few, or `all` after the person asked.
    pub fn listed(&self, all: bool) -> &[TaskEffect] {
        let end = if all { usize::MAX } else { TASKS_LISTED };
        &self.tasks[..self.tasks.len().min(end)]
    }

    /// Whether some tasks wait behind [`SHOW_ALL_CHANGES`].
    pub fn folds(&self) -> bool {
        self.tasks.len() > TASKS_LISTED
    }
}

/// Which sentence says that no recent job goes elsewhere: about the tasks
/// where every task that picks by itself had jobs to tell it by, and about
/// the jobs alone where one had none.
fn nothing_changes(page: &Page) -> &'static str {
    let mut automatic = every_task(page)
        .into_iter()
        .filter(|task| task.choice.value == ChoiceKind::Automatic)
        .peekable();
    if automatic.peek().is_some()
        && automatic.all(|task| task.jobs.as_ref().is_some_and(|jobs| jobs.total > 0))
    {
        NO_TASK_CHANGES
    } else {
        NO_JOB_CHANGES
    }
}

/// The [`SettingChange::kind`] of the number of reviewers.
const PANEL_SEATS: &str = "panel_seats";
/// For every changed setting this app has no words for, once.
const ANOTHER_SETTING: &str = "Another setting on this page changed.";

fn changed_settings(page: &Page, names: &Names, changes: &Changes) -> Vec<String> {
    let lines: Vec<Option<String>> = changes
        .settings
        .iter()
        .map(|change| changed_setting(page, names, change))
        .collect();
    // A rule is always for a task. A row of the rules without one is another
    // setting, as routing listed them before it had `settings` for them.
    let among_rules = changes.rules.iter().any(|rule| rule.task().is_none());
    let another = (among_rules || lines.contains(&None)).then(|| ANOTHER_SETTING.to_owned());
    lines.into_iter().flatten().chain(another).collect()
}

fn changed_rules(changes: &Changes) -> Option<String> {
    let rules = changes.rules.iter().filter(|rule| rule.task().is_some());
    match rules.count() {
        0 => None,
        1 => Some("1 rule for models changes.".to_owned()),
        many => Some(format!("{} rules for models change.", number(many as f64))),
    }
}

/// What one setting becomes and what it was, in the words of the control
/// that sets it. None for a setting this app doesn't know, one whose task
/// isn't on the page, and a value it can't read.
fn changed_setting(page: &Page, names: &Names, change: &SettingChange) -> Option<String> {
    let task = || Some(names.task(&names.task_row(change.task()?)?.id));
    let plan = || Some(names.plan(change.plan()?));
    let from_to = |what: String, [was, now]: [&str; 2]| format!("{what} “{now}”, was “{was}”.");
    Some(match change.kind()? {
        "quality_scale" => {
            let [was, now] = both(change, |score: &Option<Number>| Some(*score))?;
            let now = match now {
                Some(score) => {
                    let (means, score) = scale_at(page, names, score);
                    score.map_or(means.clone(), |score| format!("{means} {score}"))
                }
                None => "100 follows the strongest model".to_owned(),
            };
            match was {
                Some(score) => format!("{now}, was a score of {score}."),
                None => format!("{now}, was the strongest model’s score."),
            }
        }
        "task_choice" => from_to(format!("{}:", task()?), both(change, task_choice)?),
        "task_order" => format!("{}: its model order changed.", task()?),
        "below_bar" => from_to(
            format!("{}: {},", task()?, continued(BELOW_BAR)),
            both(change, below_bar)?,
        ),
        "speed" => {
            let [was, now] = both(change, speed)?.map(continued);
            format!("{}: {} {now}, was {was}.", task()?, continued(SPEED))
        }
        "keep_free" => {
            let stops_at = |kept: &Number| Some(100. - kept.get());
            let [was, now] = both(change, stops_at)?;
            let becomes = format!("{}: {}", plan()?, continued(&automatic_work(now)));
            if was <= 0. {
                format!("{becomes}, before there was none.")
            } else if now <= 0. {
                format!(
                    "{becomes}, before it stopped when {} of the week was used.",
                    percent(was)
                )
            } else {
                format!("{becomes}, was {}.", percent(was))
            }
        }
        "strategy" => {
            // Without a plan it is the setting that all of them share.
            let what = match change.plan() {
                Some(plan) => format!("{} with several sign-ins:", names.plan(plan)),
                None => format!("{SEVERAL_SIGN_INS}:"),
            };
            from_to(what, both(change, |way: &Strategy| Some(strategy(way)?.0))?)
        }
        "paid_automatic" => match read(change.after())? {
            true => format!("{}: may be used for automatic jobs now.", plan()?),
            false => format!("{}: only used when you name it now.", plan()?),
        },
        // An answer to the question whether tasks may use it by themselves. A
        // yes is what the plan's switch does. A no changes no job, and an
        // answer can be taken back.
        "paid_choice" => match read::<Option<bool>>(change.after())? {
            Some(true) => format!("{}: may be used for automatic jobs now.", plan()?),
            Some(false) => format!("{}: only when you pick the model.", plan()?),
            None => format!(
                "{}: your answer is taken back. It is only used when you pick the model.",
                plan()?
            ),
        },
        "paid_keys" => from_to(
            "Paid keys:".to_owned(),
            both(change, |value: &PaidKey| Some(paid_key(value)?.0))?,
        ),
        PANEL_SEATS => {
            let [was, now] = both(change, |seats: &u64| Some(*seats))?;
            format!(
                "{}: {}, was {was}.",
                panel_of(&task()?, change.class()?),
                counted(now, "reviewer", "reviewers")
            )
        }
        _ => return None,
    })
}

/// A setting's values from before and after, each as `said` puts it.
fn both<T: DeserializeOwned, S>(
    change: &SettingChange,
    said: impl Fn(&T) -> Option<S>,
) -> Option<[S; 2]> {
    let said = |value| said(&read(value)?);
    Some([said(change.before())?, said(change.after())?])
}

/// None for a value that is missing or has another type.
fn read<T: DeserializeOwned>(value: Option<&Value>) -> Option<T> {
    T::deserialize(value?).ok()
}

/// One group of a task's reviewers.
fn panel_of(task: &str, class: &str) -> String {
    format!("{task} · {}", reviewers_of(class))
}

fn chat_list(added: usize, hidden: usize) -> Option<String> {
    let models = |count: usize| counted(count as u64, "model", "models");
    Some(match (added, hidden) {
        (0, 0) => return None,
        (added, 0) => format!("{} added to the chat list", models(added)),
        (0, hidden) => format!("{} hidden from the chat list", models(hidden)),
        (added, hidden) => format!(
            "{} added to the chat list, {} hidden from it",
            models(added),
            models(hidden)
        ),
    })
}

/// The lines in their order, each once.
fn once<T: PartialEq>(lines: impl IntoIterator<Item = T>) -> Vec<T> {
    let mut kept = Vec::new();
    for line in lines {
        if !kept.contains(&line) {
            kept.push(line);
        }
    }
    kept
}

/// The jobs routing gives nobody.
pub const NO_MODEL: &str = "No model";
/// A task that had no jobs in the days routing counts. Never for a task
/// whose jobs couldn't be counted.
pub const NO_RECENT_JOBS: &str = "No recent jobs";

/// One model's part of a task's recent jobs, or the part no model takes.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    /// None for the jobs no model takes.
    pub model: Option<String>,
    pub name: String,
    pub jobs: u64,
    pub percent: f64,
}

impl Part {
    /// "GPT-6.2 Sol 470 jobs".
    pub fn count(&self) -> String {
        format!("{} {}", self.name, jobs(self.jobs))
    }

    /// "GPT-6.2 Sol 55%".
    pub fn share(&self) -> String {
        format!("{} {}", self.name, percent(self.percent))
    }

    /// Both, as a screen reader says them.
    pub fn spoken(&self) -> String {
        format!("{}, {}", self.share(), jobs(self.jobs))
    }
}

/// Who does a task's recent jobs, with the ones no model takes last. None
/// where routing doesn't say.
pub fn parts(names: &Names, mix: Option<&[Share]>, refused: Option<&Refused>) -> Option<Vec<Part>> {
    let models = mix?.iter().map(|share| Part {
        model: Some(share.model.clone()),
        name: names.model(&share.model),
        jobs: share.jobs,
        percent: share.percent,
    });
    let nobody = refused
        .filter(|refused| refused.jobs > 0)
        .map(|refused| Part {
            model: None,
            name: NO_MODEL.to_owned(),
            jobs: refused.jobs,
            percent: refused.percent,
        });
    Some(models.chain(nobody).collect())
}

/* ---------------------------------------------------- notices and warnings */

/// A notice's two lines. The first stands out from the second.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    pub head: String,
    pub more: Option<String>,
}

impl Said {
    fn only(head: impl Into<String>) -> Self {
        Self {
            head: head.into(),
            more: None,
        }
    }

    /// Both lines as one, for the bar and a screen reader.
    pub fn line(&self) -> String {
        match &self.more {
            Some(more) => format!("{} {more}", self.head),
            None => self.head.clone(),
        }
    }
}

const NEEDS_A_LOOK: &str = "Something here needs a look.";
const HAS_A_PROBLEM: &str = "Routing reports a problem with this setting.";
/// The list of models behind every score and pick was taken back. The same
/// sentence stands wherever routing says so: in a notice, for an empty seat,
/// for a job nobody gets, and for an effect that isn't known.
pub const CATALOG_WITHDRAWN: &str =
    "CortexKit stopped using this model list. Waiting for a verified one.";
const CATALOG_NOT_LOADED: &str = "The model list isn’t loaded yet.";
const CATALOG_NOT_AVAILABLE: &str = "The model list isn’t available.";
const EFFECT_NOT_KNOWN: &str = "Part of the effect isn’t known.";

pub const CHOOSE_MODELS: &str = "Choose models";
pub const ALLOW_ANOTHER: &str = "Allow another model";

/// What a notice or a warning is about, from the one row that says it.
struct About<'a> {
    code: &'a NoticeCode,
    task: Option<&'a str>,
    from_iq: Option<Number>,
    percent: Option<f64>,
    account: Option<&'a NoticeAccount>,
    plan: Option<&'a str>,
    left_out: Option<LeftOutReason>,
}

impl About<'_> {
    fn said(&self, names: &Names) -> Said {
        let said = match self.code {
            NoticeCode::NoModelLeft => self.no_model_left(names),
            NoticeCode::OneAccountLeft => self.one_account_left(names),
            NoticeCode::UsesPaidKey => self.task.map(|task| {
                Said::only(format!(
                    "{} can now use a key that costs money for every call.",
                    names.task(task)
                ))
            }),
            NoticeCode::RuleSplit => Some(Said::only(
                "One rule for several tasks became a rule for each of them. A task added later \
                 won’t have it.",
            )),
            NoticeCode::OrderChanged => self.task.map(|task| {
                Said::only(format!(
                    "{}: the models you switched off left its order.",
                    names.task(task)
                ))
            }),
            NoticeCode::CatalogWithdrawn => Some(Said::only(CATALOG_WITHDRAWN)),
            NoticeCode::KeepFreeLeftOut => self.keep_free_left_out(names),
            NoticeCode::Unknown(_) => Some(Said::only(NEEDS_A_LOOK)),
        };
        // The row leaves out what its sentence is about.
        said.unwrap_or_else(|| Said::only(HAS_A_PROBLEM))
    }

    fn keep_free_left_out(&self, names: &Names) -> Option<Said> {
        let more = match self.left_out.as_ref()? {
            LeftOutReason::NoQuotaReading => {
                "How much of it is left can\u{2019}t be read, so background work would stop there."
            }
            LeftOutReason::Unknown(_) => "That isn\u{2019}t possible for this plan right now.",
        };
        Some(Said {
            head: format!("Nothing is kept free of {}.", names.plan(self.plan?)),
            more: Some(more.into()),
        })
    }

    fn no_model_left(&self, names: &Names) -> Option<Said> {
        let Some(share) = self.percent else {
            return self.without_counts(names, "have no model.");
        };
        let task = self.task?;
        let then = match names
            .task_row(task)
            .and_then(|task| task.below_bar.as_ref())
        {
            Some(setting) => match setting.value {
                BelowBar::Refuse => {
                    " Jobs that only lack quota wait until there is some again. The others stop \
                     and say why."
                }
                BelowBar::BestEffort => " The closest model takes them.",
                BelowBar::Unknown(_) => "",
            },
            None => "",
        };
        Some(Said {
            head: format!(
                "{} of {} have no model.",
                percent(share),
                jobs_of(names, task)
            ),
            more: Some(format!(
                "No allowed model is good enough and has quota.{then}"
            )),
        })
    }

    fn one_account_left(&self, names: &Names) -> Option<Said> {
        let (Some(share), Some(only)) = (self.percent, self.account) else {
            return self.without_counts(names, "depend on one sign-in.");
        };
        let task = self.task?;
        Some(Said {
            head: format!(
                "{} of {} depend on one sign-in.",
                percent(share),
                jobs_of(names, task)
            ),
            more: Some(format!(
                "Only {} on {} has quota for those jobs.",
                names
                    .account(&only.account_id, &only.label)
                    .unwrap_or_else(|| "one sign-in".into()),
                names.plan(&only.plan)
            )),
        })
    }

    /// The form for jobs that weren't counted.
    fn without_counts(&self, names: &Names, what: &str) -> Option<Said> {
        Some(Said::only(format!(
            "{}: jobs from difficulty {} up {what}",
            names.task(self.task?),
            self.from_iq?
        )))
    }
}

pub fn notice(names: &Names, notice: &wire::Notice) -> Said {
    About {
        code: &notice.code,
        task: notice.task.as_deref(),
        from_iq: notice.from_iq,
        percent: notice.percent,
        account: notice.account.as_ref(),
        plan: None,
        left_out: None,
    }
    .said(names)
}

/// A warning in the bar. It carries no percentage and no account of its
/// own. It takes them only from the notice of the same reply that is about
/// the same thing in the same task, and never works one out from a count.
pub fn warning(page: &Page, names: &Names, warning: &wire::Warning) -> Said {
    let notice = page
        .notices
        .iter()
        .find(|notice| notice.code == warning.code && notice.task == warning.task);
    About {
        code: &warning.code,
        task: warning.task.as_deref(),
        from_iq: warning.from_iq,
        percent: notice.and_then(|notice| notice.percent),
        account: notice.and_then(|notice| notice.account.as_ref()),
        plan: warning.plan.as_deref(),
        left_out: warning.left_out(),
    }
    .said(names)
}

/// The button of a change routing offers beside a notice: by the model that
/// has the score, where exactly one is marked at it. None for an offer that
/// isn't about the scale, which this app has no words for.
pub fn suggestion(page: &Page, names: &Names, offer: &wire::Suggestion) -> Option<String> {
    let score = offer.change.top_score()?;
    let mut marked = page
        .quality_scale
        .marks
        .iter()
        .filter(|mark| mark.score == score);
    Some(match (marked.next(), marked.next()) {
        (Some(mark), None) => format!("Set 100 to {}", names.model(&mark.model)),
        _ => format!("Set 100 to {score}"),
    })
}

/// Why part of a draft's effect isn't known.
pub fn unknown(reason: &UnknownReason) -> &'static str {
    match reason {
        UnknownReason::CatalogWithdrawn => CATALOG_WITHDRAWN,
        UnknownReason::CatalogNotLoaded => CATALOG_NOT_LOADED,
        UnknownReason::JobCountsUnavailable => {
            "Recent jobs couldn’t be counted, so the effect isn’t known."
        }
        UnknownReason::PriceUnknown => "A price is missing, so the effect isn’t known.",
        UnknownReason::Unknown(_) => EFFECT_NOT_KNOWN,
    }
}

/// Why there are no scores and picks. None while the list of models behind
/// them is in use.
pub fn catalog(state: &CatalogState) -> Option<&'static str> {
    match state {
        CatalogState::Ready => None,
        CatalogState::NotLoaded => Some(CATALOG_NOT_LOADED),
        CatalogState::Withdrawn => Some(CATALOG_WITHDRAWN),
        CatalogState::Unknown(_) => Some(CATALOG_NOT_AVAILABLE),
    }
}

/* ------------------------------------------- why something can't be or run */

/// Why a setting can't be changed here.
pub fn locked(why: &Locked) -> &'static str {
    match why {
        Locked::ChosenInChat => "You choose this in each chat.",
        Locked::NoChoice => "Only one value works here.",
        Locked::SetForAllComputers => "Set for all your computers.",
        Locked::CatalogUnavailable => CATALOG_NOT_AVAILABLE,
        Locked::Unknown(_) => CANT_CHANGE,
    }
}

/// Also where several settings are locked, each for another reason.
pub const CANT_CHANGE: &str = "This can’t be changed here.";
const CANT_RUN: &str = "Can’t run now";
const OUT_OF_QUOTA: &str = "Out of quota";

/// Why a model can't run whatever its rule says.
pub fn unavailable(why: &Unavailable) -> &'static str {
    match why {
        Unavailable::NoScore => "No quality score yet",
        Unavailable::NoSignIn => "No sign-in",
        Unavailable::NotServed => "Not offered here",
        Unavailable::Retired => "Retired",
        Unavailable::Unknown(_) => CANT_RUN,
    }
}

/// Why an entry of a task's order can't run now. None when it can.
pub fn entry(state: &EntryState, reason: Option<&Unavailable>) -> Option<&'static str> {
    match state {
        EntryState::Ready => None,
        EntryState::OutOfQuota => Some(OUT_OF_QUOTA),
        EntryState::Unavailable => Some(reason.map_or(CANT_RUN, unavailable)),
        EntryState::Unknown(_) => Some(CANT_RUN),
    }
}

/// Why a model has no quota for a job.
pub fn no_quota(reason: Option<&QuotaReason>) -> &'static str {
    match reason {
        Some(QuotaReason::Exhausted) => OUT_OF_QUOTA,
        Some(QuotaReason::Simulated) => "Out of quota in this test",
        Some(QuotaReason::Unknown(_)) | None => CANT_RUN,
    }
}

/// Why a wanted seat on a panel is empty.
pub fn empty_seat(why: Option<&SeatMissing>) -> &'static str {
    match why {
        Some(SeatMissing::NoOtherMaker) => {
            "No other maker has an allowed model that is good enough and has quota."
        }
        Some(SeatMissing::SizeReduced) => "Not enough allowed models can run right now.",
        Some(SeatMissing::BelowFloor) => {
            "The other allowed models aren\u{2019}t good enough for this panel."
        }
        Some(SeatMissing::CatalogWithdrawn) => CATALOG_WITHDRAWN,
        Some(SeatMissing::CatalogNotLoaded) => CATALOG_NOT_LOADED,
        Some(SeatMissing::Unknown(_)) | None => "This seat has no model.",
    }
}

/* -------------------------------------------------------------- the picks */

/// Why routing picked a model.
pub fn why(why: &Why) -> &'static str {
    match why {
        Why::CheapestGoodEnough => "It is the cheapest model that is good enough and has quota.",
        Why::FirstInOrder => {
            "It is the first model in your order that has quota, or has it again within a few \
             minutes."
        }
        Why::ClosestBelowBar => "No model is good enough, so the closest one takes it.",
        Why::Unknown(_) => "Routing picked this model.",
    }
}

/// Why no model takes a job, and what becomes of it. A job that only lacks
/// quota is held until the first model has some again, and stops only where
/// nobody can say when that is.
pub fn no_pick(refused: Option<&wire::Refusal>, now: i64, zone: Zone) -> String {
    let Some(refused) = refused else {
        return "No model can take this job.".to_owned();
    };
    if refused.code == NoPick::OutOfQuota
        && let Some(back) = back_at(refused.resets_at_ms, now, zone)
    {
        // "14:05" today, "18 Jan 08:00" on another day.
        let when = match back.rsplit_once(' ') {
            Some((day, time)) => format!("on {day} at {time}"),
            None => format!("at {back}"),
        };
        return format!(
            "Every model that is good enough is out of quota. The first one is back {when}. The \
             job waits until then."
        );
    }
    let why = match refused.code {
        NoPick::NothingGoodEnough => "No allowed model is good enough.",
        NoPick::OutOfQuota => {
            return format!(
                "Every model that is good enough is out of quota. The job waits until one has \
                 quota again. {STOPS_WITHOUT_A_TIME}"
            );
        }
        NoPick::NoModelAllowed => "No model is allowed for this task.",
        NoPick::CatalogWithdrawn => return CATALOG_WITHDRAWN.to_owned(),
        NoPick::Unknown(_) => return "No model can take this job.".to_owned(),
    };
    format!("{why} The job stops and says why.")
}

/// What ends the wait of a job that only lacks quota.
const STOPS_WITHOUT_A_TIME: &str = "If nobody can say when, it stops and says why.";

/// Who gets the job once the picked plan is out of quota: another model, or
/// none.
pub fn runs_out(plan: &str, then: Option<&str>) -> String {
    match then {
        Some(model) => format!("If {plan} runs out: {model}."),
        None => format!(
            "If {plan} runs out: the job waits until there is quota again. {STOPS_WITHOUT_A_TIME}"
        ),
    }
}

/// The heading of the box that tries one job on a task's page.
pub fn goes_to(difficulty: Number, model: Option<&str>) -> String {
    format!(
        "A job of difficulty {difficulty} goes to {}",
        model.unwrap_or("no model")
    )
}

/// Why a model that was weighed for a job isn't the one that gets it.
/// `dearer` is whether it uses more quota than the one that does, where
/// both costs are known.
pub fn passed_over(name: &str, candidate: &wire::Candidate, dearer: bool) -> String {
    let short = |check: &wire::Check, of: &str| match check.reach {
        Some(reach) => format!("covers {of}up to {reach}"),
        None => "not good enough".to_owned(),
    };
    let why = if !candidate.quota.ok {
        continued(no_quota(candidate.quota.reason.as_ref()))
    } else if !candidate.iq.ok {
        short(&candidate.iq, "jobs ")
    } else if !candidate.eq.ok {
        short(&candidate.eq, "tone and judgment ")
    } else if candidate.stronger_than_needed {
        "stronger than this job needs".to_owned()
    } else if dearer {
        "good enough, but uses more quota".to_owned()
    } else {
        "good enough".to_owned()
    };
    format!("{name}: {why}")
}

/* ------------------------------------------------------------- the choices */

pub const AUTOMATIC: &str = "Automatic";
pub const ONLY_WHEN_NAMED: &str = "Only when named";
pub const NEVER: &str = "Never";
pub const IN_THE_LIST: &str = "In the list";
pub const HIDDEN: &str = "Hidden";

/// A rule's name and what it does. The chats' list only shows or hides a
/// model, so both rules that let a person name it read the same there.
/// None for a rule this app doesn't know.
pub fn rule(state: &CellState, chat: bool) -> Option<(&'static str, &'static str)> {
    Some(match (state, chat) {
        (CellState::Automatic, false) => (AUTOMATIC, "Routing may pick it"),
        (CellState::Named, false) => (ONLY_WHEN_NAMED, "Runs only when you or a Fonso asks for it"),
        (CellState::Never, false) => (NEVER, "Refused, even by name"),
        (CellState::Automatic | CellState::Named, true) => {
            (IN_THE_LIST, "You can pick it in a chat")
        }
        (CellState::Never, true) => (HIDDEN, "It is not in the chat’s list"),
        (CellState::Unknown(_), _) => return None,
    })
}

/// The choice that takes a model's own rule away.
pub fn same_as(plan: &str) -> String {
    format!("Same as {plan}")
}

pub fn task_choice(choice: &ChoiceKind) -> Option<&'static str> {
    match choice {
        ChoiceKind::Automatic => Some(AUTOMATIC),
        ChoiceKind::Order => Some("My order"),
        ChoiceKind::Panel | ChoiceKind::Chat | ChoiceKind::Unknown(_) => None,
    }
}

/// How a task gets its model, on its card.
pub fn task_state(choice: &ChoiceKind) -> Option<&'static str> {
    match choice {
        ChoiceKind::Chat => Some("You choose"),
        ChoiceKind::Automatic | ChoiceKind::Panel => Some(AUTOMATIC),
        ChoiceKind::Order => Some("Your order"),
        ChoiceKind::Unknown(_) => None,
    }
}

pub fn below_bar(action: &BelowBar) -> Option<&'static str> {
    match action {
        BelowBar::Refuse => Some("Stop and say why"),
        BelowBar::BestEffort => Some("Use the closest model"),
        BelowBar::Unknown(_) => None,
    }
}

pub fn speed(speed: &Speed) -> Option<&'static str> {
    match speed {
        Speed::Standard => Some("Standard"),
        Speed::Fast => Some("Fast"),
        Speed::Ultrafast => Some("Ultrafast"),
        Speed::Unknown(_) => None,
    }
}

/// Where a task runs at another speed, because one is set for a plan or a
/// model. A speed this app has no word for isn't mentioned.
pub fn other_speeds(names: &Names, exceptions: &[wire::Exception<Speed>]) -> Option<String> {
    let mut said: Vec<(&'static str, Vec<String>)> = Vec::new();
    for exception in exceptions {
        let target = &exception.target;
        let name = (target.plan.as_deref().map(|plan| names.plan(plan)))
            .or_else(|| target.model.as_deref().map(|model| names.model(model)));
        let (Some(speed), Some(name)) = (speed(&exception.value), name) else {
            continue;
        };
        match said.iter_mut().find(|(at, _)| *at == speed) {
            Some((_, names)) => names.push(name),
            None => said.push((speed, vec![name])),
        }
    }
    let lines: Vec<String> = said
        .iter()
        .map(|(speed, names)| format!("For {} it\u{2019}s {speed}.", and_list(names)))
        .collect();
    (!lines.is_empty()).then(|| lines.join(" "))
}

pub const FIXED_ORDER_KEEPS_ACCOUNT: &str =
    "New chats try sign-ins in order. Existing chats keep their sign-in while it’s available.";

/// A way to use several sign-ins: its title and what it does.
pub fn strategy(strategy: &Strategy) -> Option<(&'static str, &'static str)> {
    Some(match strategy {
        Strategy::Sticky => (
            "Keep conversations on their account",
            "Best for long chats. New ones start where unused quota would expire first.",
        ),
        Strategy::Hybrid => (
            "Keep conversations, spread new ones",
            "Running chats stay. New ones go to the least busy sign-in.",
        ),
        Strategy::RoundRobin => (
            "Spread every run",
            "Every run goes to the least busy sign-in. Long chats cost more quota this way.",
        ),
        Strategy::Ordered => (
            "Fixed order",
            "Uses the first sign-in until it is full, then the next.",
        ),
        Strategy::Unknown(_) => return None,
    })
}

/// Over the sign-ins of the way "Fixed order", where no plan has an order of
/// the person's own yet.
pub const NO_ORDER_YET: &str = "No order set yet, so for now:";
/// The link from that way to the setting that holds the order.
pub const CHANGE_ORDER: &str = "Change the order in Advanced";

/// How many sign-ins an order names before it counts the rest.
const ORDER_NAMES: usize = 3;

/// Sign-ins in the order routing takes them: "1. Work · 2. Home". A number
/// stays on the line its name begins on.
pub fn in_order(names: &[String]) -> String {
    let named: Vec<String> = names
        .iter()
        .take(ORDER_NAMES)
        .enumerate()
        .map(|(at, name)| format!("{}.\u{a0}{name}", at + 1))
        .collect();
    let named = named.join(" · ");
    match names.len().saturating_sub(ORDER_NAMES) {
        0 => named,
        more => format!("{named} and {more} more"),
    }
}

/// The same for one of several plans. `unset` is whether the line itself has
/// to say that the plan has no order yet, because another plan has one.
pub fn plan_in_order(plan: &str, unset: bool, in_order: &str) -> String {
    let unset = if unset { ", no order set yet" } else { "" };
    format!("{plan}{unset}: {in_order}")
}

/// A plan that doesn't follow the general way to use several sign-ins.
pub fn own_strategy(plan: &str, way: &Strategy) -> String {
    match strategy(way) {
        Some((title, _)) => {
            format!("{plan} has its own way: {title}. Change it in Advanced.")
        }
        None => format!("{plan} has its own way. Change it in Advanced."),
    }
}

/// When a key with a price per use takes a job: a tile's title and what it
/// does. None for a value this app doesn't know.
pub fn paid_key(value: &PaidKey) -> Option<(&'static str, &'static str)> {
    Some(match value {
        PaidKey::AfterPlans => (
            "Only when no plan can",
            "A key you pay by use takes a job only when none of your plans can do it.",
        ),
        PaidKey::ByPrice => (
            "Whenever it’s cheaper",
            "A key you pay by use takes a job when it costs less than your plans, even if a plan could do it.",
        ),
        PaidKey::Unknown(_) => return None,
    })
}

/* ------------------------------------------------------------- the Tasks tab */

pub const SCALE: &str = "How good is 100?";
pub const SCALE_ABOUT: &str =
    "Every job has a difficulty from 0 to 100. This sets which model quality counts as 100.";
pub const FOLLOW: &str = "Follow the strongest model";
pub const SCALE_LOW: &str = "Saves quota";
pub const SCALE_HIGH: &str = "Strongest model more often";
pub const SCALE_SPOKEN: &str = "Score that counts as difficulty 100";
pub const SCALE_MOVES: &str = "This moves by itself when a stronger model arrives, and every \
     level then needs a better model.";
pub const SCALE_STAYS: &str = "This stays where you put it. A new model can’t move it.";

/// What a difficulty of 100 asks for at `score`, by the first model marked
/// there.
pub fn scale_at(page: &Page, names: &Names, score: Number) -> (String, Option<String>) {
    let marks = &page.quality_scale.marks;
    let mark = marks.iter().find(|mark| mark.score == score);
    scale_means(score, mark.map(|mark| names.model(&mark.model)).as_deref())
}

/// What a difficulty of 100 asks for, with the score after it where a model
/// stands for it.
pub fn scale_means(score: Number, model: Option<&str>) -> (String, Option<String>) {
    match model {
        Some(model) => (
            format!("100 means as good as {model}"),
            Some(format!("(score {score})")),
        ),
        None => (format!("100 means a score of {score}"), None),
    }
}

/// A model marked on the scale, as a button for its score.
pub fn mark_spoken(model: &str, score: Number) -> String {
    format!("{model}, score {score}")
}

/// Over the bar that shows who would do a task's recent jobs.
pub fn would_go_to(names: &Names, task: &str, total: u64) -> String {
    format!(
        "Your last {} {} would go to",
        number(total as f64),
        jobs_of(names, task)
    )
}

pub const WHO_DOES_WHAT: &str = "Who does what";
pub const SIMULATE_A_JOB: &str = "Simulate a job";
pub const CHOOSE_IN_CHAT: &str = "Choose a model in each chat.";
pub const EMPTY_SEAT: &str = "Empty seat";

/* --------------------------------------------------------- a task's own page */

pub const ALL_TASKS: &str = "‹ All tasks";
pub const PARTS_OF_TASK: &str = "Parts of this task";
/// The spoken name of the choice between automatic and an order.
pub const HOW_CHOSEN: &str = "How this task gets its model";

pub const WHO_GETS_WHICH: &str = "Who gets which job";
const TAKES_CHEAPEST: &str = "Routing takes the cheapest model that is good enough and has quota.";

/// The line under [`WHO_GETS_WHICH`], with what the bars are where there
/// are any. `counted` is the number of jobs in them.
pub fn who_gets_about(names: &Names, task: &str, counted: Option<u64>) -> String {
    match counted {
        Some(total) => format!(
            "{TAKES_CHEAPEST} Bars show your last {} {}.",
            number(total as f64),
            jobs_of(names, task)
        ),
        None => TAKES_CHEAPEST.to_owned(),
    }
}

/// One bar, spoken and under the pointer: the difficulties it stands for
/// and whose jobs are in it.
pub fn bar(from: u32, to: u32, parts: &[(String, u64)]) -> String {
    let who = if parts.is_empty() {
        "no jobs".to_owned()
    } else {
        let parts: Vec<String> = parts
            .iter()
            .map(|(name, count)| format!("{name} {}", jobs(*count)))
            .collect();
        parts.join(", ")
    };
    format!("Difficulty {from} to {to}: {who}")
}

pub const DRAG_TO_TRY: &str = "Drag to try a job";
pub const DIFFICULTY_SPOKEN: &str = "Difficulty to try";
/// The words under the difficulty slider, from left to right.
pub const DIFFICULTIES: [&str; 4] = ["Easy", "Medium", "Hard", "Hardest"];

/// Up to which difficulty a model is good enough.
pub fn up_to(reach: Number) -> String {
    format!("up to {reach}")
}

/// How many of a plan's sign-ins have quota now. None for a plan that lists
/// none.
pub fn sign_ins_ready(plan: &wire::Plan) -> Option<String> {
    let all = plan.accounts.len();
    let ready = plan
        .accounts
        .iter()
        .filter(|account| account.state == AccountState::Ready)
        .count();
    let noun = if all == 1 { "sign-in" } else { "sign-ins" };
    (all > 0).then(|| format!("{ready} of {all} {noun} ready"))
}

pub const PAY_PER_USE: &str = "pay per use";

/// How a plan is paid for, where that isn't by a fixed price.
pub fn pays(billing: &Billing) -> Option<&'static str> {
    (*billing == Billing::PayPerToken).then_some(PAY_PER_USE)
}

pub const NOT_PICKED: &str = "Not picked automatically";
pub const NOT_PICKED_ABOUT: &str =
    "Routing never picks these by itself. A job can still ask for one set to “Only when named”.";
pub const HIDE: &str = "Hide";

pub fn show_models(count: usize) -> String {
    format!("Show {}", counted(count as u64, "model", "models"))
}

pub const BELOW_BAR: &str = "When no model is good enough";
pub const BELOW_BAR_ABOUT: &str =
    "Or when all of them are out of quota and nobody can say when there is some again";
pub const SPEED: &str = "Speed";
pub const SPEED_ABOUT: &str = "Fast uses more quota for the same answer";

pub const YOUR_ORDER: &str = "Your order";
pub const DRAG_TO_REORDER: &str = "Drag to reorder.";
pub const ORDER_ABOUT: &str = "Routing tries them from the top and takes the first one that has \
     quota, or has it again within a few minutes.";
pub const ADD_A_MODEL: &str = "Add a model…";
pub const THINKING_LEVEL: &str = "Thinking level";
pub const READING_MODELS: &str = "Reading the models…";
pub const MODELS_FAILED: &str = "Couldn’t read the models.";

pub fn move_up(model: &str) -> String {
    format!("Move {model} up")
}

pub fn move_down(model: &str) -> String {
    format!("Move {model} down")
}

pub fn remove(model: &str) -> String {
    format!("Remove {model}")
}

pub const PANEL: &str = "Who sits on a review";

/// Who routing seats in the groups of reviewers of one task, by the codes it
/// names the groups with. Each kind has its own way, so a task with one kind
/// says that one, and one with several tells the kinds apart.
pub fn panel_about(kinds: &[&str]) -> &'static str {
    match kinds {
        [_, _, ..] => {
            "Audits take the strongest allowed models, each from a different maker. Design \
             reviews go by judgment and style, explanations take the cheapest that is good enough."
        }
        ["audit" | "spec" | "diagnose" | "evaluate" | "lab"] => {
            "The strongest allowed models, each from a different maker, so they don’t share the \
             same blind spots."
        }
        ["design_review"] => "Chosen by judgment and style, each from a different maker.",
        ["explain"] => "The cheapest allowed model that is good enough.",
        _ => "Routing picks them from the allowed models.",
    }
}

pub const REVIEWERS: &str = "Reviewers";
pub const ALLOWED_MODELS: &str = "Allowed models";
pub const EMPTY: &str = "Empty";

pub fn reviewer(place: usize) -> String {
    format!("Reviewer {place}")
}

pub const CHAT: &str = "You choose the model in each chat";
pub const CHAT_ABOUT: &str = "Each chat keeps the model you picked for it. The Models tab decides \
     which models the list shows.";
pub const CHOOSE_LISTED: &str = "Choose the listed models";

/* ------------------------------------------------------------ the Models tab */

pub const FIND_MODEL: &str = "Find a model or plan";
pub const MODELS_ABOUT: &str =
    "Click a circle to change it. The grey row of a plan sets all its models.";
pub const PLACE_IN_ORDER: &str = "Place in your order";
pub const DIFFERS: &str = "Differs from its plan";
pub const MODEL_COLUMN: &str = "Model and quality score";
pub const OTHER_MODELS: &str = "Other models";
const NEW_MODELS_FOLLOW: &str = "New models follow this row.";

/// Where a new customer's models come from, while no plan is signed in to.
pub const NO_MODELS: &str =
    "No models yet. Sign in to an AI plan or save an API key, and its models show here.";
pub const NO_SIGN_INS: &str =
    "No sign-ins yet. Sign in to an AI plan or save an API key, and it shows here.";
pub const OPEN_SIGN_INS: &str = "Open Sign-ins & keys";

pub fn no_model_matches(query: &str) -> String {
    format!("No model matches “{query}”.")
}

/// The line under a plan's name in the table.
pub fn plan_about(plan: &wire::Plan) -> String {
    let mut first: Vec<String> = Vec::new();
    first.extend(sign_ins_ready(plan));
    first.extend(pays(&plan.billing).map(str::to_owned));
    if first.is_empty() {
        NEW_MODELS_FOLLOW.to_owned()
    } else {
        format!("{}. {NEW_MODELS_FOLLOW}", first.join(", "))
    }
}

/// The row that stands for every model of a plan, spoken.
pub fn all_models_of(plan: &str) -> String {
    format!("{plan}, all models")
}

/// What a cell of the table says, as a screen reader reads it.
pub fn cell_spoken(row: &str, task: &str, state: &str, own: bool, why: Option<&str>) -> String {
    let own = if own { ", differs from its plan" } else { "" };
    let why = why.map(|why| format!(". {why}")).unwrap_or_default();
    format!("{row}, {task}: {state}{own}{why}")
}

/// A model's place in a task's order, in place of its rule.
pub fn place_in_order(place: usize) -> String {
    format!("number {place} in your order")
}

/* ----------------------------------------------- the Sign-ins and quota tab */

/// The line over the plans. Two tasks stand for all automatic work, by the
/// names routing serves for them.
pub fn plans_about(names: &Names) -> String {
    use super::tasks::{DELEGATED, LOOKUPS};
    let stops = match (names.task_row(DELEGATED), names.task_row(LOOKUPS)) {
        (Some(_), Some(_)) => format!(
            "{}, {} and other automatic work stop there.",
            names.task(DELEGATED),
            names.task(LOOKUPS)
        ),
        _ => "Automatic work stops there.".to_owned(),
    };
    format!(
        "Drag a handle to keep part of a plan’s week for your own chats. {stops} Shorter limits, \
         such as the five hours, aren’t kept free."
    )
}

pub const USAGE_NOT_KNOWN: &str = "Usage isn’t known";

/// Why a sign-in can't take work, for one that has no quota to wait for. A
/// mark that isn't routing's comes from the vault, whose page says what to
/// do about it.
pub fn sign_in_trouble(
    state: &AccountState,
    reason: Option<&AccountTrouble>,
) -> Option<&'static str> {
    Some(match (state, reason) {
        (AccountState::Ready | AccountState::OutOfQuota, _) => return None,
        (AccountState::Unavailable, Some(AccountTrouble::NoCredit)) => "No credit left",
        (AccountState::Unavailable, Some(AccountTrouble::Refused)) => {
            "The provider refuses this sign-in"
        }
        (AccountState::Unavailable, Some(AccountTrouble::Paused)) => {
            "Paused after errors. Tried again soon."
        }
        (AccountState::Unavailable, _) => "Can’t be used right now",
        (AccountState::Unknown(_), _) => "Needs attention in Sign-ins & keys",
    })
}

pub fn used(share: f64) -> String {
    format!("{} used", percent(share))
}

/// When quota is back, as the time words after "Back" in [`full`]. None
/// where no time is given or it has already passed: a time in the past says
/// nothing about when quota returns.
fn back_at(back_at_ms: Option<i64>, now: i64, zone: Zone) -> Option<String> {
    back_at_ms
        .filter(|back| *back > now)
        .map(|back| written_at(back, now, zone))
        .filter(|back| !back.is_empty())
}

/// A sign-in without quota, and when it has some again. A time that has
/// passed says nothing about that, so it is left out.
pub fn full(back_at_ms: Option<i64>, now: i64, zone: Zone) -> String {
    match back_at(back_at_ms, now, zone) {
        Some(back) => format!("Full. Back {back}."),
        None => "Full".to_owned(),
    }
}

pub const AUTOMATIC_WORK: &str = "Automatic work";

const NO_AUTOMATIC_WORK: &str = "No automatic work";

/// How much of the week automatic work may use, as a sentence of its own.
pub fn automatic_work(stops_at: f64) -> String {
    if stops_at <= 0. {
        NO_AUTOMATIC_WORK.to_owned()
    } else {
        format!(
            "Automatic work stops when {} of the week is used",
            percent(stops_at)
        )
    }
}

/// The same beside the slider, whose row begins with [`AUTOMATIC_WORK`].
pub fn automatic_work_stops(stops_at: f64) -> String {
    if stops_at <= 0. {
        NO_AUTOMATIC_WORK.to_owned()
    } else {
        format!("Stops when {} of the week is used", percent(stops_at))
    }
}

pub fn automatic_work_spoken(plan: &str) -> String {
    format!("How much of {plan}’s week automatic work may use")
}

/// What automatic work leaves for the person.
pub fn kept(share: f64) -> String {
    if share <= 0. {
        "Nothing kept back".to_owned()
    } else {
        format!("{} of the week kept for your chats", percent(share))
    }
}

pub const USE_AUTOMATICALLY: &str = "Use for automatic jobs";
pub const COSTS_MONEY: &str = "These cost money for every call.";
pub const SPENDING_LIMITS: &str = "Spending limits are under Spending.";
pub const SEVERAL_SIGN_INS: &str = "When a plan has several sign-ins";
pub const PAID_KEYS: &str = "When to use a paid key";
pub const PAID_KEYS_ABOUT: &str = "This counts for the keys above that are used automatically.";

/* -------------------------------------------------------- the Simulation tab */

pub const WHO_WOULD: &str = "Who would get this job?";
pub const WHO_WOULD_ABOUT: &str = "Uses the settings on this page, also those you haven’t saved. \
     Nothing is sent and no quota is used.";
pub const TASK: &str = "Task";
/// The two scales of a job, each with what it stands for.
pub const IQ: (&str, &str) = ("IQ", "how hard the problem is");
pub const EQ: (&str, &str) = ("EQ", "how much tone and judgment matter");
pub const ROUTING_PICKS: &str = "Routing picks";
pub const NEXT_IN_LINE: &str = "Next in line:";
pub const SIMULATION_FAILED: &str = "Couldn’t work this out.";
/// Why the sliders are gone for a task whose order alone decides.
pub const ORDER_DECIDES: &str = "This task follows your order, so IQ and EQ don’t change the pick.";
pub const REVIEWERS_NOW: &str = "Reviewers right now";
pub const REVIEWERS_FIXED: &str = "The reviewers don’t depend on difficulty.";

/// Which plan and sign-in a picked model runs on. A pay-per-use key is the
/// plan itself, so no sign-in is named for it.
pub fn runs_on(names: &Names, pick: &wire::Pick) -> String {
    let plan = names.plan(&pick.plan);
    let sign_in = pick
        .account
        .as_ref()
        .filter(|_| pick.billing != Billing::PayPerToken)
        .and_then(|account| match given(&account.label) {
            Some(label) => Some(label.to_owned()),
            None => names.account(account.account_id.as_deref()?, &None),
        });
    match sign_in {
        Some(sign_in) => format!("{plan}, {sign_in} sign-in."),
        None => format!("{plan}."),
    }
}

/// The models asked after the pick, in their order.
pub fn next_in_line(names: &Names, next: &[wire::Next]) -> String {
    if next.is_empty() {
        return NOBODY.to_owned();
    }
    let next: Vec<String> = next.iter().map(|next| names.model(&next.model)).collect();
    next.join(", then ")
}

pub const MAP_SPOKEN: &str = "Map of the pick for every IQ and EQ";
pub const MAP_ABOUT: &str = "Click the map to try a point";

/// A point of the map and who gets the job there.
pub fn map_point(iq: Number, eq: Number, pick: &str) -> String {
    format!("IQ {iq}, EQ {eq}: {pick}")
}

pub const PRETEND: &str = "Pretend a plan is out of quota";

/// A plan that has no quota without any pretending.
pub fn really_out(plan: &str) -> String {
    format!("{plan} · really is")
}

pub const WHY: &str = "Why";
/// The columns of the table under [`WHY`].
pub const WHY_COLUMNS: [&str; 5] = ["Allowed model", "IQ", "EQ", "Has quota", "Quota it uses"];
pub const YES: &str = "yes";
pub const NO: &str = "no";
/// In place of a check the task's order never makes.
pub const NOT_USED: &str = "Not used";
pub const STRONGER: &str = "stronger than needed";
pub const WHY_ABOUT: &str = "A model must pass all three checks. The one that uses the least quota \
     wins. Models set to “Only when named” are not in this list.";
pub const WHY_ORDER_ABOUT: &str = "Routing takes the first model in your order that has quota, or \
     has it again within a few minutes.";

/* --------------------------------------------------------------- the tests */

/// The page replies kept as samples in `fixtures/route-settings-draft-3/`,
/// and ways to change one into a reply that no sample shows.
#[cfg(test)]
pub(super) mod samples {
    use serde_json::{Value, json};

    use crate::wire::routing_page::{Page, page_reply};

    pub const SAVED: &str = fixture!("route-settings-draft-3/page.reply.json");
    pub const CHANGED: &str = fixture!("route-settings-draft-3/page-change.reply.json");
    pub const WITHDRAWN: &str = fixture!("route-settings-draft-3/page-withdrawn.reply.json");

    /// Where the samples' delegated work, research and chat summaries stand
    /// among their tasks.
    pub const MASON: usize = 2;
    pub const RESEARCH: usize = 4;
    pub const SUMMARIES: usize = 5;

    pub fn sample(text: &str) -> Value {
        serde_json::from_str(text).unwrap()
    }

    /// A sample with `change` made to it, decoded.
    pub fn built(text: &str, change: impl FnOnce(&mut Value)) -> Page {
        let mut reply = sample(text);
        change(&mut reply);
        page_reply(reply.to_string().as_bytes()).unwrap()
    }

    pub fn page(text: &str) -> Page {
        built(text, |_| {})
    }

    /// The row with this id in one of the reply's lists.
    pub fn row<'a>(reply: &'a mut Value, list: &str, id: &str) -> &'a mut Value {
        reply[list]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|row| row["id"] == id)
            .unwrap()
    }

    /// Gives research a part of its own that picks automatically, and every
    /// plan and model a rule for it: the one research has.
    pub fn with_child(reply: &mut Value) {
        let mut child = reply["tasks"][MASON].clone();
        child["id"] = json!(CHILD);
        child["title"] = json!("Summary writer");
        reply["tasks"][RESEARCH]["children"] = json!([child]);
        for list in ["plans", "models"] {
            for row in reply[list].as_array_mut().unwrap() {
                row["tasks"][CHILD] = row["tasks"]["prefrontal.athena"].clone();
            }
        }
    }

    pub const CHILD: &str = "prefrontal.athena.synthesizer";
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::samples::{
        CHANGED, CHILD, MASON, RESEARCH, SAVED, SUMMARIES, WITHDRAWN, built, page, row, sample,
        with_child,
    };
    use super::*;

    const ATHENA: &str = "prefrontal.athena";
    const SOL: &str = "openai/gpt-6.2-sol";

    fn effect(page: &Page) -> Effect {
        Effect::of(page, &Names::of(page)).unwrap()
    }

    /// The one line the bar shows about the draft sample's warning, after
    /// `change`.
    fn only_warning(change: impl FnOnce(&mut Value)) -> String {
        let page = built(CHANGED, change);
        let warnings = effect(&page).warnings;
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        warnings.into_iter().next().unwrap()
    }

    /// The words between double quotes in a source file, tests left out.
    fn quoted(source: &str) -> Vec<String> {
        let code = source.split("#[cfg(test)]").next().unwrap();
        let mut found = Vec::new();
        for line in code.lines() {
            let line = line.trim_start();
            if !line.starts_with("//") {
                found.extend(line.split('"').skip(1).step_by(2).map(str::to_owned));
            }
        }
        found
    }

    #[test]
    fn a_plan_that_keeps_nothing_free_says_why() {
        let said = |reason: &str| {
            only_warning(|reply| {
                reply["changes"]["warnings"] = json!([
                    {"code": "keep_free_left_out", "plan": "openai", "reason": reason}
                ]);
            })
        };
        assert_eq!(
            said("no_quota_reading"),
            "Nothing is kept free of OpenAI. How much of it is left can\u{2019}t be read, so \
             background work would stop there."
        );
        assert_eq!(
            said("something_new"),
            "Nothing is kept free of OpenAI. That isn\u{2019}t possible for this plan right now."
        );
    }

    #[test]
    fn every_apostrophe_is_curly() {
        let sources = [
            include_str!("words.rs"),
            include_str!("tasks.rs"),
            include_str!("models.rs"),
            include_str!("plans.rs"),
            include_str!("simulation.rs"),
        ];
        assert!(quoted(sources[0]).len() > 200, "the words are found");
        for source in sources {
            for words in quoted(source) {
                assert!(!words.contains('\''), "{words}");
            }
        }
    }

    #[test]
    fn a_percentage_is_whole_from_ten_and_never_zero_for_something() {
        for (share, said) in [
            (0., "0%"),
            (0.2, "under 1%"),
            (0.99, "under 1%"),
            (1., "1%"),
            (3.3, "3.3%"),
            (4.5, "4.5%"),
            (9.94, "9.9%"),
            (9.96, "10%"),
            (10.4, "10%"),
            (40.4, "40%"),
            (96.7, "97%"),
            (100., "100%"),
        ] {
            assert_eq!(percent(share), said, "{share}");
        }
        assert_eq!(
            [jobs(1), jobs(852), jobs(6120)],
            ["1 job", "852 jobs", "6,120 jobs"]
        );
    }

    #[test]
    fn a_name_is_the_served_one_else_the_id() {
        let page = built(SAVED, |reply| {
            with_child(reply);
            row(reply, "models", "xai/grok-4.7")["name"] = Value::Null;
        });
        let names = Names::of(&page);
        assert_eq!(names.task("head"), "Fonso chats");
        assert_eq!(names.task("example.untitled"), "example.untitled");
        assert_eq!(names.task(CHILD), "Summary writer");
        assert_eq!(names.model("xai/grok-4.7"), "xai/grok-4.7");
        assert_eq!(
            names.model("example/retired-model"),
            "example/retired-model"
        );
        assert_eq!(names.model("nobody/knows"), "nobody/knows");
        assert_eq!(unnamed("apikey:xai:1"), "API key");
        assert_eq!(unnamed("acct-1"), "Sign-in");
    }

    #[test]
    fn a_plan_has_the_name_the_app_gives_its_provider() {
        let named = |reply: &mut Value| {
            for plan in reply["plans"].as_array_mut().unwrap() {
                plan["name"] = json!("Another name");
                plan["maker"] = json!("A maker");
            }
        };
        // The samples still name their plans. Nothing here reads that.
        let page = built(SAVED, named);
        assert_eq!(page, self::page(SAVED));
        let names = Names::of(&page);
        assert_eq!(
            ["openai", "xai", "openai-platform"].map(|plan| names.plan(plan)),
            ["OpenAI", "xAI", "OpenAI Platform"]
        );
        // A plan without a row of its own.
        assert_eq!(names.plan("google"), "Google");
    }

    #[test]
    fn two_models_with_one_name_are_told_apart_outside_their_plans() {
        let page = page(SAVED);
        let names = Names::of(&page);
        assert_eq!(names.model(SOL), "GPT-6.2 Sol (OpenAI)");
        assert_eq!(
            names.model("openai-platform/gpt-6.2-sol"),
            "GPT-6.2 Sol (OpenAI Platform)"
        );
        assert_eq!(names.model_in_plan(SOL), "GPT-6.2 Sol");
        assert_eq!(names.model("openai/gpt-6.1-terra"), "GPT-6.1 Terra");
        // Also where the words are spoken or stand in a sentence.
        assert_eq!(
            names
                .model_row(SOL)
                .map(|_| mark_spoken(&names.model(SOL), 1970.into())),
            Some("GPT-6.2 Sol (OpenAI), score 1970".into())
        );
        assert_eq!(
            goes_to(70.into(), Some(&names.model(SOL))),
            "A job of difficulty 70 goes to GPT-6.2 Sol (OpenAI)"
        );
    }

    #[test]
    fn a_thinking_level_is_named_as_a_level() {
        assert_eq!(
            [None, Some("none"), Some("high"), Some("xhigh")].map(level),
            [
                "Default",
                "No thinking",
                "High thinking",
                "Extra high thinking"
            ]
        );
    }

    /* The bar. */

    #[test]
    fn the_sample_bar_takes_its_percentage_from_the_notice_of_the_same_reply() {
        assert_eq!(
            only_warning(|_| {}),
            "3.3% of delegated jobs depend on one sign-in. Only Personal on Anthropic has \
             quota for those jobs."
        );
    }

    #[test]
    fn a_warning_without_that_notice_or_its_number_stands_without_numbers() {
        let plain = "Delegated work: jobs from difficulty 86 up depend on one sign-in.";
        let changes: [fn(&mut Value); 6] = [
            |reply| reply["notices"] = json!([]),
            |reply| reply["notices"][0]["percent"] = Value::Null,
            |reply| reply["notices"][0]["account"] = Value::Null,
            |reply| reply["notices"][0]["task"] = json!("prefrontal.sidekick"),
            |reply| reply["notices"][0]["code"] = json!("no_model_left"),
            // A count alone never becomes a percentage.
            |reply| {
                reply["notices"][0]["percent"] = Value::Null;
                reply["notices"][0]["jobs"] = json!(28);
            },
        ];
        for change in changes {
            assert_eq!(only_warning(change), plain);
        }
    }

    #[test]
    fn a_partial_refusal_names_the_served_share_and_not_the_affected_count() {
        let refusal = |reply: &mut Value| {
            reply["changes"]["warnings"] =
                json!([{"code": "no_model_left", "task": "prefrontal.mason", "from_iq": 90}]);
            // 28 of the 852 jobs have no model.
            reply["notices"] = json!([{
                "code": "no_model_left", "task": "prefrontal.mason", "from_iq": 90,
                "jobs": 28, "percent": 3.3
            }]);
        };
        assert_eq!(
            only_warning(refusal),
            "3.3% of delegated jobs have no model. No allowed model is good enough and has \
             quota. Jobs that only lack quota wait until there is some again. The others stop and \
             say why."
        );
        let below = |value: Value| {
            only_warning(|reply| {
                refusal(reply);
                reply["tasks"][MASON]["below_bar"] = value;
            })
        };
        let head =
            "3.3% of delegated jobs have no model. No allowed model is good enough and has quota.";
        let setting =
            |value: &str| json!({"value": value, "source": {"from": "own"}, "locked": null});
        assert_eq!(
            below(setting("best_effort")),
            format!("{head} The closest model takes them.")
        );
        assert_eq!(below(setting("later")), head);
        assert_eq!(below(Value::Null), head);
        assert_eq!(
            only_warning(|reply| {
                refusal(reply);
                reply["notices"] = json!([]);
            }),
            "Delegated work: jobs from difficulty 90 up have no model."
        );
    }

    #[test]
    fn every_other_warning_has_its_sentence() {
        let said = |code: &str, task: Value| {
            only_warning(|reply| {
                reply["notices"] = json!([]);
                reply["changes"]["warnings"] = json!([{"code": code, "task": task}]);
            })
        };
        let task = || json!("magic-context.summary");
        assert_eq!(
            said("uses_paid_key", task()),
            "Chat summaries can now use a key that costs money for every call."
        );
        assert_eq!(
            said("rule_split", task()),
            "One rule for several tasks became a rule for each of them. A task added later \
             won’t have it."
        );
        assert_eq!(
            said("order_changed", task()),
            "Chat summaries: the models you switched off left its order."
        );
        assert_eq!(said("catalog_withdrawn", Value::Null), CATALOG_WITHDRAWN);
        assert_eq!(said("later_code", task()), "Something here needs a look.");
        // A row that leaves out what its sentence is about.
        let bare = "Routing reports a problem with this setting.";
        assert_eq!(said("uses_paid_key", Value::Null), bare);
        assert_eq!(said("order_changed", Value::Null), bare);
        assert_eq!(said("no_model_left", task()), bare);
        assert_eq!(said("one_account_left", Value::Null), bare);
        // Only delegated work has a phrase of its own for its jobs. Any other
        // task's jobs go by the task's name.
        assert_eq!(
            only_warning(|reply| {
                reply["changes"]["warnings"][0]["task"] = task();
                reply["notices"][0]["task"] = task();
            }),
            "3.3% of jobs for Chat summaries depend on one sign-in. Only Personal on \
             Anthropic has quota for those jobs."
        );
    }

    #[test]
    fn the_sample_bar_lists_the_jobs_before_and_after() {
        let page = page(CHANGED);
        let effect = effect(&page);
        let counts = |side: &Option<Vec<Taker>>| -> Vec<String> {
            side.iter()
                .flatten()
                .map(|taker| taker.said.clone())
                .collect()
        };
        assert_eq!(effect.tasks.len(), 1);
        assert_eq!(effect.tasks[0].name, "Delegated work");
        assert_eq!(
            counts(&effect.tasks[0].before),
            [
                "GPT-6.2 Sol (OpenAI) 470 jobs",
                "Claude Opus 5.6 344 jobs",
                "GPT-6.1 Terra 38 jobs"
            ]
        );
        assert_eq!(
            counts(&effect.tasks[0].after),
            ["GPT-6.2 Sol (OpenAI) 824 jobs", "Claude Opus 5.6 28 jobs"]
        );
        assert_eq!(
            (
                effect.panels.len(),
                &effect.chat,
                effect.nothing,
                effect.folds()
            ),
            (0, &None, None, false)
        );
        assert!(effect.uncounted.is_empty() && effect.unknown.is_empty());
        assert_eq!(
            Effect::of(&self::page(SAVED), &Names::of(&self::page(SAVED))),
            None,
            "a page as saved has no bar"
        );
    }

    #[test]
    fn refused_jobs_read_no_model_also_when_every_job_is_refused() {
        let page = built(CHANGED, |reply| {
            let task = &mut reply["changes"]["tasks"][0];
            task["before"]["refused"] = json!({"jobs": 12, "percent": 1.4});
            task["after"]["mix"] = json!([]);
            task["after"]["refused"] = json!({"jobs": 852, "percent": 100.0});
        });
        let task = &effect(&page).tasks[0];
        assert_eq!(
            task.before.as_ref().unwrap().last().unwrap().said,
            "No model 12 jobs"
        );
        let after = task.after.as_ref().unwrap();
        assert_eq!(after.len(), 1);
        assert_eq!(after[0].said, "No model 852 jobs");
        assert_eq!(after[0].model, None);
    }

    #[test]
    fn a_side_routing_doesnt_count_is_absent() {
        let page = built(CHANGED, |reply| {
            let task = &mut reply["changes"]["tasks"][0];
            task["before"]["mix"] = Value::Null;
            task["before"]["refused"] = Value::Null;
        });
        let task = &effect(&page).tasks[0];
        assert_eq!(task.before, None);
        assert!(task.after.is_some());
    }

    /// A new computer has no recent jobs, and its person still has to see
    /// which model a yes to paid keys gives each task.
    #[test]
    fn a_task_without_recent_jobs_says_who_gets_which_difficulty() {
        let recorded: Value =
            serde_json::from_str(fixture!("route-settings-page-v1.1/paid-choice.json")).unwrap();
        let page: Page =
            serde_json::from_value(recorded["after-yes"]["reply"]["result"].clone()).unwrap();
        let said = |side: &Option<Vec<Taker>>| -> Vec<String> {
            side.iter()
                .flatten()
                .map(|taker| taker.said.clone())
                .collect()
        };
        let task = &effect(&page).tasks[0];
        assert_eq!(said(&task.before), ["No model"]);
        assert_eq!(
            said(&task.after),
            [
                "Example nova-mini for difficulty 0 to 85",
                "Example nova for difficulty 86 to 100"
            ]
        );
    }

    #[test]
    fn a_model_that_gets_two_ranges_stands_once() {
        let names = page(CHANGED);
        let names = Names::of(&names);
        let ranges: Vec<Range> = serde_json::from_value(json!([
            {"from_iq": 0, "to_iq": 0, "model": "openai/gpt-6.2-sol"},
            {"from_iq": 1, "to_iq": 46, "model": "openai/gpt-6.1-terra"},
            {"from_iq": 47, "to_iq": 100, "model": "openai/gpt-6.2-sol"},
        ]))
        .unwrap();
        let said: Vec<String> = by_difficulty(&names, Some(&ranges))
            .unwrap()
            .into_iter()
            .map(|taker| taker.said)
            .collect();
        assert_eq!(
            said,
            [
                "GPT-6.2 Sol (OpenAI) for difficulty 0 and 47 to 100",
                "GPT-6.1 Terra for difficulty 1 to 46"
            ]
        );
        assert_eq!(by_difficulty(&names, None), None);
        assert_eq!(by_difficulty(&names, Some(&[])), None);
    }

    #[test]
    fn more_than_four_tasks_fold() {
        let with = |count: usize| {
            built(CHANGED, |reply| {
                let task = reply["changes"]["tasks"][0].clone();
                reply["changes"]["tasks"] = json!(vec![task; count]);
            })
        };
        let four = effect(&with(4));
        assert_eq!((four.folds(), four.listed(false).len()), (false, 4));
        let five = effect(&with(5));
        assert_eq!((five.folds(), five.listed(false).len()), (true, 4));
        assert_eq!(five.listed(true).len(), 5);
    }

    #[test]
    fn the_bar_lists_the_seats_and_the_chats_list() {
        let page = built(CHANGED, |reply| {
            reply["changes"]["panels"] = json!([{
                "task": ATHENA, "class": "code_review", "before": [SOL], "after": []
            }]);
            reply["changes"]["chat"] = json!({"added": ["a/b"], "removed": ["a/c", "a/d"]});
        });
        let effect = effect(&page);
        assert_eq!(effect.panels[0].name, "Research · Code review");
        assert_eq!(
            effect.panels[0].before[0],
            Named {
                model: SOL.into(),
                name: "GPT-6.2 Sol (OpenAI)".into()
            }
        );
        assert!(effect.panels[0].after.is_empty());
        assert_eq!(
            effect.chat.as_deref(),
            Some("1 model added to the chat list, 2 models hidden from it")
        );
        assert_eq!(
            [chat_list(0, 0), chat_list(3, 0), chat_list(0, 1)],
            [
                None,
                Some("3 models added to the chat list".into()),
                Some("1 model hidden from the chat list".into())
            ]
        );
    }

    /// The lines of the settings in `rows`, each as routing serves it.
    fn setting_lines(rows: Value) -> Vec<String> {
        effect(&built(CHANGED, |reply| {
            reply["changes"]["rules"] = json!([]);
            reply["changes"]["settings"] = rows;
        }))
        .settings
    }

    #[test]
    fn each_changed_setting_has_a_line_in_the_words_of_its_control() {
        let mason = "prefrontal.mason";
        for (row, said) in [
            (
                json!({"kind": "keep_free", "plan": "openai", "before": 20, "after": 30}),
                "OpenAI: automatic work stops when 70% of the week is used, was 80%.",
            ),
            (
                json!({"kind": "keep_free", "plan": "openai", "before": 20, "after": 100}),
                "OpenAI: no automatic work, before it stopped when 80% of the week was used.",
            ),
            (
                json!({"kind": "keep_free", "plan": "openai", "before": 100, "after": 20}),
                "OpenAI: automatic work stops when 80% of the week is used, before there was none.",
            ),
            (
                json!({"kind": "speed", "task": mason, "before": "standard", "after": "fast"}),
                "Delegated work: speed fast, was standard.",
            ),
            (
                json!({"kind": "task_choice", "task": mason, "before": "automatic", "after": "order"}),
                "Delegated work: “My order”, was “Automatic”.",
            ),
            (
                json!({"kind": "below_bar", "task": mason, "before": "refuse", "after": "best_effort"}),
                "Delegated work: when no model is good enough, “Use the closest model”, was “Stop \
                 and say why”.",
            ),
            (
                json!({"kind": "task_order", "task": mason, "before": [], "after": ["a/b:high"]}),
                "Delegated work: its model order changed.",
            ),
            (
                json!({"kind": "strategy", "plan": null, "before": "sticky", "after": "ordered"}),
                "When a plan has several sign-ins: “Fixed order”, was “Keep conversations on \
                 their account”.",
            ),
            (
                json!({"kind": "strategy", "plan": "openai", "before": "hybrid", "after": "ordered"}),
                "OpenAI with several sign-ins: “Fixed order”, was “Keep conversations, spread new \
                 ones”.",
            ),
            (
                json!({"kind": "paid_automatic", "plan": "openai-platform", "before": false,
                    "after": true}),
                "OpenAI Platform: may be used for automatic jobs now.",
            ),
            (
                json!({"kind": "paid_automatic", "plan": "openai-platform", "before": true,
                    "after": false}),
                "OpenAI Platform: only used when you name it now.",
            ),
            (
                json!({"kind": "paid_choice", "plan": "openai", "before": null, "after": false}),
                "OpenAI: only when you pick the model.",
            ),
            (
                json!({"kind": "paid_choice", "plan": "openai", "before": false, "after": null}),
                "OpenAI: your answer is taken back. It is only used when you pick the model.",
            ),
            (
                json!({"kind": "paid_keys", "before": "after_plans", "after": "by_price"}),
                "Paid keys: “Whenever it’s cheaper”, was “Only when no plan can”.",
            ),
            (
                json!({"kind": "paid_keys", "before": "by_price", "after": "after_plans"}),
                "Paid keys: “Only when no plan can”, was “Whenever it’s cheaper”.",
            ),
            (
                json!({"kind": "panel_seats", "task": ATHENA, "class": "audit", "before": 4,
                    "after": 5}),
                "Research · Audit: 5 reviewers, was 4.",
            ),
            (
                json!({"kind": "panel_seats", "task": ATHENA, "class": "audit", "before": 2,
                    "after": 1}),
                "Research · Audit: 1 reviewer, was 2.",
            ),
            (
                json!({"kind": "quality_scale", "before": null, "after": 2189}),
                "100 means a score of 2189, was the strongest model’s score.",
            ),
            (
                json!({"kind": "quality_scale", "before": 2189, "after": 2198}),
                "100 means as good as GPT-6.3 Astra (score 2198), was a score of 2189.",
            ),
            (
                json!({"kind": "quality_scale", "before": 2189, "after": null}),
                "100 follows the strongest model, was a score of 2189.",
            ),
        ] {
            assert_eq!(setting_lines(json!([row])), [said]);
        }
    }

    #[test]
    fn settings_without_words_share_one_line_after_the_others() {
        let row = |kind: &str, before: Value, after: Value| {
            json!({"kind": kind, "task": "prefrontal.mason", "plan": "openai", "class": "audit",
                "before": before, "after": after})
        };
        let another = "Another setting on this page changed.";
        for unread in [
            row("a_later_one", json!(1), json!(2)),
            row("speed", json!("standard"), json!("a_later_one")),
            row("speed", json!(7), json!("fast")),
            row("strategy", Value::Null, json!("sticky")),
            row("keep_free", json!("20"), json!(30)),
            row("paid_automatic", json!(false), Value::Null),
            row("paid_keys", json!("after_plans"), json!("a_later_one")),
            row("paid_keys", json!("by_price"), Value::Null),
            row("panel_seats", json!(4), json!(-1)),
            // Neither value stands for following the strongest model.
            json!({"kind": "quality_scale", "after": 2189}),
            // Only its id is known, and an id is no name.
            json!({"kind": "speed", "task": "gone.task", "before": "standard", "after": "fast"}),
            json!({"kind": "keep_free", "before": 20, "after": 30}),
            json!({"task": "prefrontal.mason"}),
        ] {
            assert_eq!(setting_lines(json!([unread])), [another], "{unread}");
        }
        assert_eq!(
            setting_lines(json!([
                row("a_later_one", json!(1), json!(2)),
                row("task_order", json!([]), json!([])),
                row("another_one", json!(1), json!(2)),
                row("speed", json!("fast"), json!("standard")),
            ])),
            [
                "Delegated work: its model order changed.",
                "Delegated work: speed standard, was fast.",
                another
            ]
        );
    }

    /// The review line for a draft that changes only when a paid key is
    /// used, from the recording of that draft.
    #[test]
    fn the_recorded_paid_keys_draft_has_its_review_line() {
        let recorded: Value =
            serde_json::from_str(fixture!("route-settings-page-v1.2/page.json")).unwrap();
        let page = wire::page_reply(
            recorded["paid-keys-by-price"]["reply"]
                .to_string()
                .as_bytes(),
        )
        .unwrap();
        let effect = effect(&page);
        assert_eq!(
            effect.settings,
            ["Paid keys: “Whenever it’s cheaper”, was “Only when no plan can”."]
        );
        assert!(effect.rules.is_none() && effect.chat.is_none() && effect.tasks.is_empty());
    }

    #[test]
    fn the_bar_counts_the_rules_that_change() {
        let rules = |count: usize| {
            let effect = effect(&built(CHANGED, |reply| {
                let rule = reply["changes"]["rules"][1].clone();
                reply["changes"]["rules"] = json!(vec![rule; count]);
            }));
            assert!(effect.settings.is_empty());
            effect.rules
        };
        assert_eq!(rules(0), None);
        assert_eq!(rules(1).as_deref(), Some("1 rule for models changes."));
        assert_eq!(rules(3).as_deref(), Some("3 rules for models change."));
        // In the page reply kept as a sample, the new score of the scale is
        // a row among the rules. It isn't counted as a rule, and the bar
        // still says that it changes.
        let sample = effect(&page(CHANGED));
        assert_eq!(sample.rules.as_deref(), Some("1 rule for models changes."));
        assert_eq!(sample.settings, ["Another setting on this page changed."]);
    }

    #[test]
    fn a_settings_task_whose_jobs_werent_counted_is_named() {
        let changed = |row: Value| {
            effect(&built(CHANGED, |reply| {
                unseen(reply, "prefrontal.mason");
                reply["changes"]["settings"] = json!([row]);
            }))
        };
        let order = changed(
            json!({"kind": "task_order", "task": "magic-context.summary",
            "before": [], "after": []}),
        );
        assert_eq!(
            order.uncounted,
            ["Chat summaries: recent jobs can’t show this change."]
        );
        assert_eq!(order.nothing, None);
        // Reviewers aren't picked by a task's jobs.
        let seats = changed(
            json!({"kind": "panel_seats", "task": ATHENA, "class": "audit",
            "before": 3, "after": 4}),
        );
        assert!(seats.uncounted.is_empty());
        assert_eq!(seats.nothing, Some(NO_JOB_CHANGES));
    }

    /// A draft that changes nothing the bar can list, and names `task` in
    /// `rules`.
    fn unseen(reply: &mut Value, task: &str) {
        reply["changes"]["tasks"] = json!([]);
        reply["changes"]["warnings"] = json!([]);
        reply["changes"]["rules"] = json!([{"kind": "rule", "task": task}]);
    }

    #[test]
    fn a_rules_task_whose_jobs_werent_counted_is_named() {
        let page = built(CHANGED, |reply| {
            unseen(reply, "magic-context.summary");
            let rules = reply["changes"]["rules"].as_array_mut().unwrap();
            rules.push(json!({"kind": "speed", "task": "magic-context.summary"}));
            rules.push(json!({"kind": "speed", "task": "prefrontal.mason"}));
            rules.push(json!({"kind": "quality_scale", "before": null, "after": 2189}));
        });
        let effect = effect(&page);
        assert_eq!(
            effect.uncounted,
            ["Chat summaries: recent jobs can’t show this change."]
        );
        assert_eq!(effect.nothing, None);
    }

    #[test]
    fn no_visible_effect_has_two_sentences() {
        let nothing = |change: &dyn Fn(&mut Value)| {
            effect(&built(CHANGED, |reply| {
                unseen(reply, "prefrontal.mason");
                change(reply);
            }))
            .nothing
        };
        let count = |total: u64| json!({"days": 14, "total": total});
        let all_have_jobs = |reply: &mut Value| {
            for task in reply["tasks"].as_array_mut().unwrap() {
                if task["choice"]["value"] == "automatic" {
                    task["jobs"] = count(7);
                }
            }
        };
        // Two of the sample's automatic tasks had no recent jobs.
        assert_eq!(
            nothing(&|_| {}),
            Some("No recent job would get another model.")
        );
        assert_eq!(
            nothing(&all_have_jobs),
            Some("No task gets another model right now.")
        );
        // A part of a task counts like a task.
        assert_eq!(
            nothing(&|reply| {
                all_have_jobs(reply);
                with_child(reply);
            }),
            Some(NO_TASK_CHANGES)
        );
        for jobs in [count(0), Value::Null] {
            let said = nothing(&|reply| {
                all_have_jobs(reply);
                with_child(reply);
                reply["tasks"][RESEARCH]["children"][0]["jobs"] = jobs.clone();
            });
            assert_eq!(said, Some(NO_JOB_CHANGES));
        }
        // Without any automatic task there is none to speak about.
        assert_eq!(
            nothing(&|reply| {
                let summaries = reply["tasks"][SUMMARIES].clone();
                reply["tasks"] = json!([summaries]);
            }),
            Some(NO_JOB_CHANGES)
        );
    }

    #[test]
    fn an_effect_that_isnt_known_gives_its_reasons_and_never_says_nothing_changes() {
        let unknown = |reasons: Value| {
            effect(&built(CHANGED, |reply| {
                unseen(reply, "prefrontal.mason");
                reply["changes"]["complete"] = json!(false);
                reply["changes"]["unknown"] = reasons;
            }))
        };
        let effect = unknown(json!([
            "catalog_withdrawn",
            "job_counts_unavailable",
            "price_unknown",
            "catalog_not_loaded",
            "later_reason",
            "price_unknown",
            "another_reason"
        ]));
        assert_eq!(
            effect.unknown,
            [
                "CortexKit stopped using this model list. Waiting for a verified one.",
                "Recent jobs couldn’t be counted, so the effect isn’t known.",
                "A price is missing, so the effect isn’t known.",
                "The model list isn’t loaded yet.",
                "Part of the effect isn’t known."
            ]
        );
        assert_eq!(effect.nothing, None);
        assert_eq!(
            unknown(json!([])).unknown,
            ["Part of the effect isn’t known."]
        );
    }

    /* The codes. */

    /// A code this app doesn't know, of any kind.
    fn later<T: serde::de::DeserializeOwned>() -> T {
        serde_json::from_value(json!("later_code")).unwrap()
    }

    #[test]
    fn every_code_has_its_sentence_and_an_unknown_one_the_general_one() {
        assert_eq!(
            [
                invalid(Some(&InvalidReason::ModelNotAvailableForTask)),
                invalid(Some(&later())),
                invalid(None),
            ],
            [
                "This model can’t do this task.",
                "That isn’t possible here.",
                "That isn’t possible here."
            ]
        );
        assert_eq!(
            [
                locked(&Locked::ChosenInChat),
                locked(&Locked::NoChoice),
                locked(&Locked::SetForAllComputers),
                locked(&Locked::CatalogUnavailable),
                locked(&later()),
            ],
            [
                "You choose this in each chat.",
                "Only one value works here.",
                "Set for all your computers.",
                "The model list isn’t available.",
                "This can’t be changed here."
            ]
        );
        let reasons = [
            (Unavailable::NoScore, "No quality score yet"),
            (Unavailable::NoSignIn, "No sign-in"),
            (Unavailable::NotServed, "Not offered here"),
            (Unavailable::Retired, "Retired"),
            (later(), "Can’t run now"),
        ];
        for (reason, said) in &reasons {
            assert_eq!(unavailable(reason), *said);
            assert_eq!(entry(&EntryState::Unavailable, Some(reason)), Some(*said));
        }
        assert_eq!(entry(&EntryState::Ready, None), None);
        assert_eq!(entry(&EntryState::OutOfQuota, None), Some("Out of quota"));
        assert_eq!(entry(&EntryState::Unavailable, None), Some("Can’t run now"));
        assert_eq!(entry(&later(), None), Some("Can’t run now"));
        assert_eq!(
            [
                no_quota(Some(&QuotaReason::Exhausted)),
                no_quota(Some(&QuotaReason::Simulated)),
                no_quota(Some(&later())),
            ],
            ["Out of quota", "Out of quota in this test", "Can’t run now"]
        );
        assert_eq!(
            [
                empty_seat(Some(&SeatMissing::NoOtherMaker)),
                empty_seat(Some(&SeatMissing::SizeReduced)),
                empty_seat(Some(&SeatMissing::BelowFloor)),
                empty_seat(Some(&SeatMissing::CatalogWithdrawn)),
                empty_seat(Some(&SeatMissing::CatalogNotLoaded)),
                empty_seat(Some(&later())),
                empty_seat(None),
            ],
            [
                "No other maker has an allowed model that is good enough and has quota.",
                "Not enough allowed models can run right now.",
                "The other allowed models aren’t good enough for this panel.",
                CATALOG_WITHDRAWN,
                CATALOG_NOT_LOADED,
                "This seat has no model.",
                "This seat has no model."
            ]
        );
        assert_eq!(
            [
                catalog(&CatalogState::Ready),
                catalog(&CatalogState::Withdrawn),
                catalog(&CatalogState::NotLoaded),
                catalog(&later()),
            ],
            [
                None,
                Some("CortexKit stopped using this model list. Waiting for a verified one."),
                Some("The model list isn’t loaded yet."),
                Some("The model list isn’t available.")
            ]
        );
    }

    #[test]
    fn a_kind_of_review_says_who_does_it_and_several_are_told_apart() {
        const AUDIT: &str = "The strongest allowed models, each from a different maker, so they \
             don’t share the same blind spots.";
        for (kinds, about) in [
            (&["audit"][..], AUDIT),
            (&["lab"], AUDIT),
            (
                &["design_review"],
                "Chosen by judgment and style, each from a different maker.",
            ),
            (
                &["explain"],
                "The cheapest allowed model that is good enough.",
            ),
            // Neither a kind this version doesn't know nor a task without
            // any says how its reviewers are chosen.
            (
                &["a_kind_of_next_year"],
                "Routing picks them from the allowed models.",
            ),
            (&[], "Routing picks them from the allowed models."),
            (
                &["audit", "design_review", "explain"],
                "Audits take the strongest allowed models, each from a different maker. Design \
                 reviews go by judgment and style, explanations take the cheapest that is good \
                 enough.",
            ),
        ] {
            assert_eq!(panel_about(kinds), about, "{kinds:?}");
        }
    }

    #[test]
    fn every_reason_for_a_pick_has_its_sentence() {
        assert_eq!(
            [
                why(&Why::CheapestGoodEnough),
                why(&Why::FirstInOrder),
                why(&Why::ClosestBelowBar),
                why(&later()),
            ],
            [
                "It is the cheapest model that is good enough and has quota.",
                "It is the first model in your order that has quota, or has it again within a few \
                 minutes.",
                "No model is good enough, so the closest one takes it.",
                "Routing picked this model."
            ]
        );
        let at = |code: NoPick| refused(code, None);
        assert_eq!(
            [
                no_pick(Some(&at(NoPick::NothingGoodEnough)), NOW, Zone::Utc),
                no_pick(Some(&at(NoPick::OutOfQuota)), NOW, Zone::Utc),
                no_pick(Some(&at(NoPick::NoModelAllowed)), NOW, Zone::Utc),
                no_pick(Some(&at(NoPick::CatalogWithdrawn)), NOW, Zone::Utc),
                no_pick(Some(&at(NoPick::Unknown("later".into()))), NOW, Zone::Utc),
                no_pick(None, NOW, Zone::Utc),
            ],
            [
                "No allowed model is good enough. The job stops and says why.",
                WAITS,
                "No model is allowed for this task. The job stops and says why.",
                CATALOG_WITHDRAWN,
                "No model can take this job.",
                "No model can take this job."
            ]
        );
    }

    const NOW: i64 = 1_800_014_400_000;
    /// A job that only lacks quota, where no time is known.
    const WAITS: &str = "Every model that is good enough is out of quota. The job waits until one \
         has quota again. If nobody can say when, it stops and says why.";

    fn refused(code: NoPick, resets_at_ms: Option<i64>) -> wire::Refusal {
        wire::Refusal { code, resets_at_ms }
    }

    #[test]
    fn out_of_quota_names_when_quota_is_back_in_a_full_sign_ins_words() {
        // 15 Jan 2027, 12:00 UTC, and 14:05 the same day.
        let back = 1_800_021_900_000;
        assert_eq!(full(Some(back), NOW, Zone::Utc), "Full. Back 14:05.");
        assert_eq!(
            no_pick(
                Some(&refused(NoPick::OutOfQuota, Some(back))),
                NOW,
                Zone::Utc
            ),
            "Every model that is good enough is out of quota. The first one is back at 14:05. The \
             job waits until then."
        );
        // Another day names the day before the time.
        let next_day = 1_800_259_200_000;
        assert_eq!(
            full(Some(next_day), NOW, Zone::Utc),
            "Full. Back 18 Jan 08:00."
        );
        assert_eq!(
            no_pick(
                Some(&refused(NoPick::OutOfQuota, Some(next_day))),
                NOW,
                Zone::Utc
            ),
            "Every model that is good enough is out of quota. The first one is back on 18 Jan at \
             08:00. The job waits until then."
        );
        // With a time that has passed, or none, nobody can say how long the
        // job waits. For another reason it doesn't wait at all.
        for resets in [None, Some(NOW - 1), Some(NOW)] {
            assert_eq!(
                no_pick(Some(&refused(NoPick::OutOfQuota, resets)), NOW, Zone::Utc),
                WAITS
            );
        }
        assert_eq!(
            no_pick(
                Some(&refused(NoPick::NothingGoodEnough, Some(back))),
                NOW,
                Zone::Utc
            ),
            "No allowed model is good enough. The job stops and says why."
        );
        assert_eq!(
            no_pick(
                Some(&refused(NoPick::CatalogWithdrawn, Some(back))),
                NOW,
                Zone::Utc
            ),
            CATALOG_WITHDRAWN
        );
    }

    #[test]
    fn the_notices_offer_the_scale_by_the_one_model_at_its_score() {
        let button = |marks: Value| {
            let page = built(SAVED, |reply| reply["quality_scale"]["marks"] = marks);
            let offer = page.notices[0].suggestion.clone().unwrap();
            suggestion(&page, &Names::of(&page), &offer)
        };
        let mark = |model: &str| json!({"model": model, "score": 2189});
        assert_eq!(button(json!([])).as_deref(), Some("Set 100 to 2189"));
        assert_eq!(
            button(json!([mark(SOL), {"model": "xai/grok-4.7", "score": 1623}])).as_deref(),
            Some("Set 100 to GPT-6.2 Sol (OpenAI)")
        );
        assert_eq!(
            button(json!([mark(SOL), mark("xai/grok-4.7")])).as_deref(),
            Some("Set 100 to 2189")
        );
        // An offer of another kind has no words, so no button.
        let page = built(SAVED, |reply| {
            reply["notices"][0]["suggestion"]["change"] = json!({"kind": "later"});
        });
        let offer = page.notices[0].suggestion.clone().unwrap();
        assert_eq!(suggestion(&page, &Names::of(&page), &offer), None);
    }

    #[test]
    fn a_saves_ending_uses_the_words_settings_already_has() {
        assert_eq!(
            not_saved("CortexKit keeps no settings on this computer."),
            "Not saved. CortexKit keeps no settings on this computer."
        );
        assert_eq!(
            saved_for_later("Applies after AI Model Routing restarts"),
            "Saved. Applies after AI Model Routing restarts."
        );
    }

    #[test]
    fn a_full_sign_in_says_when_it_is_back_only_where_that_is_known() {
        let now = 1_797_900_000_000;
        let back = now + 3 * 86_400_000;
        assert_eq!(
            full(Some(back), now, Zone::Local),
            format!("Full. Back {}.", written_at(back, now, Zone::Local))
        );
        for unknown in [None, Some(0), Some(now)] {
            assert_eq!(full(unknown, now, Zone::Local), "Full");
        }
        assert_eq!(used(51.), "51% used");
    }

    #[test]
    fn the_line_over_the_plans_uses_the_served_titles() {
        let page = page(SAVED);
        assert_eq!(
            plans_about(&Names::of(&page)),
            "Drag a handle to keep part of a plan’s week for your own chats. Delegated work, Quick \
             lookups and other automatic work stop there. Shorter limits, such as the five hours, \
             aren’t kept free."
        );
        let page = built(SAVED, |reply| reply["tasks"] = json!([]));
        assert_eq!(
            plans_about(&Names::of(&page)),
            "Drag a handle to keep part of a plan’s week for your own chats. Automatic work stops \
             there. Shorter limits, such as the five hours, aren’t kept free."
        );
    }

    #[test]
    fn the_samples_are_the_ones_the_tests_name() {
        let saved = sample(SAVED);
        for (at, id) in [
            (MASON, super::super::tasks::DELEGATED),
            (RESEARCH, ATHENA),
            (SUMMARIES, "magic-context.summary"),
        ] {
            assert_eq!(saved["tasks"][at]["id"], id);
        }
        assert_eq!(page(WITHDRAWN).catalog.state, CatalogState::Withdrawn);
    }

    /// The recorded v1.2 page with five unlabelled keys, one labelled key and
    /// two alike on its subscription plan, and a lookup as the vault's rows
    /// would give it.
    fn recorded_with_keys() -> (Page, HashMap<String, String>) {
        let recorded: Value =
            serde_json::from_str(fixture!("route-settings-page-v1.2/page.json")).unwrap();
        let mut reply = recorded["built-in"]["reply"]["result"].clone();
        reply["plans"][1]["accounts"] = json!([
            {"account_id": "acct-xai-labelled", "label": null, "state": "ready"},
            {"account_id": "apikey:xai:plain", "label": null, "state": "ready"},
            {"account_id": "apikey:xai:twin-a", "label": null, "state": "ready"},
            {"account_id": "apikey:xai:twin-b", "label": null, "state": "ready"},
            {"account_id": "apikey:xai:unlisted", "label": null, "state": "ready"},
            {"account_id": "apikey:xai:routed", "label": "From routing", "state": "ready"},
        ]);
        let task = reply["tasks"][0]["id"].clone();
        reply["notices"] = json!([{
            "code": "one_account_left", "task": task, "percent": 100.0, "jobs": 40,
            "account": {"plan": "openai", "account_id": "apikey:xai:plain", "label": null},
        }]);
        reply["changes"] = json!({
            "complete": true, "unknown": [], "tasks": [], "panels": [],
            "chat": {"added": [], "removed": []}, "rules": [], "other": [],
            "warnings": [{"code": "one_account_left", "task": task}],
        });
        let lookup = HashMap::from([
            ("acct-xai-labelled".to_owned(), "Studio".to_owned()),
            (
                "apikey:xai:plain".to_owned(),
                "xAI · added 14 Nov".to_owned(),
            ),
            (
                "apikey:xai:twin-a".to_owned(),
                "xAI · added 2 Nov".to_owned(),
            ),
            (
                "apikey:xai:twin-b".to_owned(),
                "xAI · added 9 Nov".to_owned(),
            ),
            ("apikey:xai:routed".to_owned(), "A vault name".to_owned()),
        ]);
        let page = crate::wire::routing_page::page_reply(reply.to_string().as_bytes()).unwrap();
        (page, lookup)
    }

    #[test]
    fn a_vault_name_names_an_unlabelled_account_everywhere_the_page_names_one() {
        let (page, lookup) = recorded_with_keys();
        let until_read = Names::of(&page);
        let names = Names::of(&page).with_accounts(Some(lookup));

        // Until the vault's list is there, an account routing gave no label
        // says only what kind it is, since its name may be on its way.
        let before = super::super::plans::cards(&page, &until_read, 1_798_200_000_000, Zone::Utc);
        let before_names: Vec<&str> = before[1]
            .sign_ins
            .iter()
            .map(|sign_in| sign_in.name.as_str())
            .collect();
        assert_eq!(
            before_names,
            [
                "Sign-in",
                "API key",
                "API key",
                "API key",
                "API key",
                "From routing"
            ]
        );
        let named: Vec<bool> = before[1].sign_ins.iter().map(|one| one.named).collect();
        assert_eq!(named, [false, false, false, false, false, true]);
        assert_eq!(
            notice(&until_read, &page.notices[0]).more.as_deref(),
            Some("Only one sign-in on OpenAI has quota for those jobs.")
        );
        assert_eq!(
            until_read.account_plan("apikey:xai:plain").as_deref(),
            Some("xAI"),
            "the company, in \u{201c}your xAI key\u{201d}"
        );

        // Plans tab: label from vault, name with what tells it apart, two
        // alike told apart, unlisted id as today, routing's label first.
        let after = super::super::plans::cards(&page, &names, 1_798_200_000_000, Zone::Utc);
        let after_names: Vec<&str> = after[1]
            .sign_ins
            .iter()
            .map(|sign_in| sign_in.name.as_str())
            .collect();
        assert_eq!(
            after_names,
            [
                "Studio",
                "xAI · added 14 Nov",
                "xAI · added 2 Nov",
                "xAI · added 9 Nov",
                "apikey:xai:unlisted",
                "From routing",
            ]
        );
        assert!(after[1].sign_ins.iter().all(|sign_in| sign_in.named));

        // Simulation: the picked sign-in is named by the same words.
        let sim = crate::wire::routing_page::simulation_reply(
            fixture!("route-settings-draft-3/simulate.reply.json").as_bytes(),
        )
        .unwrap();
        let mut pick = sim.pick.clone().unwrap();
        pick.plan = "openai".to_owned();
        for (id, label, expected) in [
            (Some("apikey:xai:plain"), None, Some("xAI · added 14 Nov")),
            (Some("acct-xai-labelled"), None, Some("Studio")),
            (
                Some("apikey:xai:unlisted"),
                None,
                Some("apikey:xai:unlisted"),
            ),
            (
                Some("apikey:xai:routed"),
                Some("From routing"),
                Some("From routing"),
            ),
            (None, None, None),
        ] {
            pick.account = Some(wire::PickAccount {
                account_id: id.map(str::to_owned),
                label: label.map(str::to_owned),
            });
            if label.is_none() {
                assert_eq!(runs_on(&until_read, &pick), "OpenAI.", "{id:?}");
            }
            let said = runs_on(&names, &pick);
            match expected {
                Some(sign_in) => assert_eq!(said, format!("OpenAI, {sign_in} sign-in."), "{id:?}"),
                None => assert_eq!(said, "OpenAI.", "{said}"),
            }
        }

        // Notices, the bar's warnings and what a screen reader says of them.
        let notice_said = notice(&names, &page.notices[0]);
        assert_eq!(
            notice_said.more.as_deref(),
            Some("Only xAI · added 14 Nov on OpenAI has quota for those jobs.")
        );
        let effect = Effect::of(&page, &names).unwrap();
        assert_eq!(effect.warnings.len(), 1);
        assert!(
            effect.warnings[0].contains("Only xAI · added 14 Nov on OpenAI has quota"),
            "{}",
            effect.warnings[0]
        );
        assert!(
            !effect.warnings[0].contains("apikey:xai:plain"),
            "{}",
            effect.warnings[0]
        );

        // The question about a paid key when its plan is named by an account id.
        assert_eq!(
            names.account_plan("apikey:xai:plain").as_deref(),
            Some("xAI · added 14 Nov")
        );
        assert_eq!(names.account_plan("openai"), None);
    }

    #[test]
    fn the_vault_is_read_only_for_tabs_that_name_an_unlabelled_account() {
        let raw: Value =
            serde_json::from_str(fixture!("route-settings-page-v1.2/page.json")).unwrap();
        let mut reply = raw["built-in"]["reply"]["result"].clone();
        reply["plans"][1]["accounts"] = json!([
            {"account_id": "apikey:xai:plain", "label": null, "state": "ready"},
        ]);
        reply["notices"] = json!([]);
        reply["changes"] = json!(null);
        let decode = |reply: &Value| {
            crate::wire::routing_page::page_reply(reply.to_string().as_bytes()).unwrap()
        };
        let bare = decode(&reply);
        let mut raw_sim: Value =
            serde_json::from_str(fixture!("route-settings-draft-3/simulate.reply.json")).unwrap();
        if let Some(result) = raw_sim.get("result").cloned() {
            raw_sim = result;
        }
        let mut pick_value = raw_sim["pick"].clone();
        pick_value["billing"] = json!("subscription");
        pick_value["account"] = json!({"account_id": "apikey:xai:plain", "label": null});
        let pick: wire::Pick = serde_json::from_value(pick_value.clone()).unwrap();

        assert!(names_unlabelled(&bare, Tab::Plans, None, false, None));
        assert!(!names_unlabelled(&bare, Tab::Models, None, false, None));
        assert!(!names_unlabelled(&bare, Tab::Advanced, None, false, None));
        assert!(!names_unlabelled(&bare, Tab::Tasks, None, false, None));
        assert!(names_unlabelled(
            &bare,
            Tab::Simulation,
            Some(&pick),
            false,
            None
        ));
        assert!(!names_unlabelled(&bare, Tab::Simulation, None, false, None));

        // A notice on Tasks, a bar warning on Models.
        let task = reply["tasks"][0]["id"].as_str().unwrap().to_owned();
        reply["notices"] = json!([{
            "code": "one_account_left", "task": task, "percent": 100.0,
            "account": {"plan": "openai", "account_id": "apikey:xai:plain", "label": null},
        }]);
        reply["changes"] = json!({
            "complete": true, "unknown": [], "tasks": [], "panels": [],
            "chat": {"added": [], "removed": []}, "rules": [], "other": [],
            "warnings": [{"code": "one_account_left", "task": task}],
        });
        let noticed = decode(&reply);
        assert!(names_unlabelled(&noticed, Tab::Tasks, None, false, None));
        assert!(!names_unlabelled(&noticed, Tab::Models, None, false, None));
        assert!(names_unlabelled(&noticed, Tab::Models, None, true, None));

        // The paid-key question: only when its plan id is an unlabelled account id.
        let account_question: wire::PaidChoice = serde_json::from_value(
            json!({"jobs_refused": true, "plans": [{"id": "apikey:xai:plain", "locked": null}]}),
        )
        .unwrap();
        assert!(names_unlabelled(
            &bare,
            Tab::Models,
            None,
            false,
            Some(&account_question)
        ));
        let company_question: wire::PaidChoice = serde_json::from_value(
            json!({"jobs_refused": true, "plans": [{"id": "openai", "locked": null}]}),
        )
        .unwrap();
        assert!(!names_unlabelled(
            &bare,
            Tab::Models,
            None,
            false,
            Some(&company_question)
        ));

        // Every label from routing present: nothing left for the vault to name.
        for account in reply["plans"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .flat_map(|plan| plan["accounts"].as_array_mut().unwrap())
        {
            account["label"] = json!("Labelled");
        }
        reply["notices"][0]["account"]["label"] = json!("Labelled");
        let labelled = decode(&reply);
        assert!(!names_unlabelled(&labelled, Tab::Plans, None, false, None));
        assert!(!names_unlabelled(&labelled, Tab::Tasks, None, true, None));
        assert!(!names_unlabelled(
            &labelled,
            Tab::Models,
            None,
            true,
            Some(&account_question)
        ));

        // A simulation pick for a pay-per-token key names no sign-in (`runs_on`).
        pick_value["billing"] = json!("pay_per_token");
        pick_value["account"] = json!({"account_id": "apikey:xai:plain", "label": null});
        let paid_pick: wire::Pick = serde_json::from_value(pick_value).unwrap();
        assert!(!names_unlabelled(
            &bare,
            Tab::Simulation,
            Some(&paid_pick),
            false,
            None
        ));
    }
}
