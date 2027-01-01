//! The rows of Check a task. Routing chooses the model and orders the
//! alternatives. The catalog supplies their names, not an eligibility test.

use crate::model::money;
use crate::wire::catalog::ModelEntry;
use crate::wire::head_model::Billing;
use crate::wire::route_preview::{Candidate, Decision, Excluded, Pick, Query, Task};
use crate::wire::settings::{FieldKind, Level, Schema};
use alfonso_wire::model_options::Options;

pub const TITLE: &str = "Check a task";
pub const EXPLANATION: &str =
    "Based on saved rules for a typical task. A real request can have extra requirements.";
pub const ACCOUNT: &str = "Chosen when the request starts.";
pub const ACCOUNT_TITLE: &str = "Account";
pub const NOT_PREDICTED: &str = "Not predicted";
pub const MODEL_CHOICE: &str = "Model choice";
pub const OTHER_MODELS: &str = "Other models";
pub const NO_PICK: &str = "No model meets the requirements.";
pub const VIEW_RULE: &str = "View rule";
pub const EXCLUDED: &str = "Excluded";
/// The three menus, and the words on their buttons.
pub const TASK: &str = "Task";
pub const REASONING: &str = "Reasoning";
pub const JUDGMENT: &str = "Judgment";
pub const CHECK_AGAIN: &str = "Check again";
pub const TRY_AGAIN: &str = "Try again";
/// What the page says in place of a result.
pub const CHECKING: &str = "Checking\u{2026}";
pub const CHANGED: &str = "Choose Check again to see the new result.";
pub const CHOOSE_TASK: &str = "Choose a task.";
pub const NO_TASKS: &str = "No tasks are available.";
pub const LIST_FAILED: &str = "The list of tasks couldn\u{2019}t be read.";
pub const CHECK_FAILED: &str = "This task couldn\u{2019}t be checked.";
/// The searchable lists the menus open.
pub const TASKS_LIST: &str = "Tasks";
pub const FIND_TASK: &str = "Find a task";
pub const NO_TASK_MATCHES: &str = "No task matches.";
pub const FIND_LEVEL: &str = "Find a level";
pub const NO_LEVEL_MATCHES: &str = "No level matches.";

/// The whole numbers the Reasoning and Judgment menus offer.
pub const LEVELS: std::ops::RangeInclusive<u8> = 0..=100;

/// A level menu's button: its name and the number chosen.
pub fn level_words(menu: &str, level: u8) -> String {
    format!("{menu}: {level}")
}

/// A task as Check a task names it: the title Routing gave that exact id,
/// else Routing's known name for the two tasks that have one, else the
/// exact id as Routing returned it. A dotted child has only its own title.
pub fn task_words(task: &Task) -> &str {
    task.title
        .as_deref()
        .or_else(|| super::routing::task_name(&task.id))
        .unwrap_or(&task.id)
}

/// The Task menu button's spoken label: the task's name, then its exact id
/// where the name is not the id, so the exact task is always heard.
pub fn task_spoken(task: &Task) -> String {
    let words = task_words(task);
    if words == task.id {
        format!("{TASK}: {words}")
    } else {
        format!("{TASK}: {words}, {}", task.id)
    }
}

/// Whether View rule may open the setting at `pointer`, the escaped JSON
/// pointer Routing's preview gave, kept whole, in `schema` at Everywhere. Each segment
/// must name exactly one declaration (a named member, one matching key
/// pattern, or a map's entries), and Everywhere must be allowed to change
/// it. A pointer that two declarations could match, that none declares, or
/// that the Routing page never offers gets no link: the row says only
/// that the model is excluded.
pub fn opens_rule(schema: &Schema, pointer: &str) -> bool {
    if super::editing::covers(super::routing::GLOBAL_FALLBACK, pointer)
        || super::editing::allowed_field(schema, &Level::User, pointer).is_none()
    {
        return false;
    }
    let Some((token, _, mut tail)) = super::editing::split(pointer) else {
        return false;
    };
    let mut top = schema.fields.iter().filter(|field| field.pointer == token);
    let (Some(mut field), None) = (top.next(), top.next()) else {
        return false;
    };
    while let Some((_, name, rest)) = super::editing::split(tail) {
        field = if field.kind == FieldKind::Array {
            match (name.parse::<usize>(), field.items.as_deref()) {
                (Ok(_), Some(item)) => item,
                _ => return false,
            }
        } else {
            let mut found = super::validation::members(field, &name);
            let (Some(one), None) = (found.next(), found.next()) else {
                return false;
            };
            one
        };
        tail = rest;
    }
    true
}

/// A selection belongs to the window. It can outlast the list of tasks (for
/// instance when Back returns to the preview after a rule was changed).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    pub task: String,
    pub reasoning: u8,
    pub judgment: u8,
}

impl Default for Selection {
    fn default() -> Self {
        Self {
            task: "prefrontal.mason".into(),
            reasoning: 70,
            judgment: 0,
        }
    }
}

impl Selection {
    /// Ask about the two numbers actually shown, even when the task has a
    /// nonzero default judgment. An unlisted task is never silently replaced.
    pub fn query(&self, tasks: &[Task]) -> Option<Query> {
        if self.reasoning > 100 || self.judgment > 100 || !tasks.iter().any(|t| t.id == self.task) {
            return None;
        }
        Some(Query {
            consumer: self.task.clone(),
            iqs: [self.reasoning],
            eq: Some(self.judgment),
        })
    }
}

/// A single visit has a single task list. A corrected selection alone does
/// not start another read: the person presses Check again. A new visit asks
/// for a new list before checking, even if the selection is unchanged.
#[derive(Debug)]
pub enum Visit {
    ReadingTasks,
    ListFailed,
    Listed {
        tasks: Vec<Task>,
        result: ResultState,
    },
}

#[derive(Debug)]
pub enum ResultState {
    ChooseTask,
    Checking,
    Changed,
    Failed,
    Ready(Report),
}

impl Visit {
    pub fn listed(tasks: Result<Vec<Task>, ()>, selection: &Selection) -> (Self, Option<Query>) {
        let Ok(tasks) = tasks else {
            return (Self::ListFailed, None);
        };
        let request = selection.query(&tasks);
        let result = if request.is_some() {
            ResultState::Checking
        } else {
            ResultState::ChooseTask
        };
        (Self::Listed { tasks, result }, request)
    }

    /// A user may return to the same selection, but an answer that was in
    /// flight when they left it is not an answer to a later check.
    pub fn changed(&mut self, selection: &Selection) {
        if let Self::Listed { tasks, result } = self {
            *result = if selection.query(tasks).is_some() {
                ResultState::Changed
            } else {
                ResultState::ChooseTask
            };
        }
    }

    pub fn check(&mut self, selection: &Selection) -> Option<Query> {
        self.check_with_previous(selection).map(|(query, _)| query)
    }

    /// Begin the same check, returning the last result for display only.
    pub fn check_with_previous(&mut self, selection: &Selection) -> Option<(Query, ResultState)> {
        let Self::Listed { tasks, result } = self else {
            return None;
        };
        if matches!(result, ResultState::Checking) {
            return None;
        }
        let request = selection.query(tasks)?;
        Some((request, std::mem::replace(result, ResultState::Checking)))
    }

    /// The caller checks window, request and provider identity before passing
    /// in an answer. Refusing to pick is a decision, not a read failure.
    pub fn finish(&mut self, reply: Result<Report, ()>) -> bool {
        let Self::Listed { result, .. } = self else {
            return false;
        };
        if !matches!(result, ResultState::Checking) {
            return false;
        }
        *result = reply.map_or(ResultState::Failed, ResultState::Ready);
        true
    }
}
pub const PRICING: &str =
    "An estimate covers a typical task. Actual charges depend on the request.";

/// The service may select a configured model outside the ranking. Never
/// promote the top alternative to a choice or use its price for the pick.
#[derive(Debug)]
pub struct Report {
    choice: Option<Pick>,
    price: Option<f64>,
    eligible: Vec<Candidate>,
    excluded: Vec<Excluded>,
}

impl From<Decision> for Report {
    fn from(mut answer: Decision) -> Self {
        let price = answer.picked_cost_usd();
        if let Some(pick) = &answer.pick {
            answer.adequate.retain(|row| row.route != pick.route);
        }
        Self {
            choice: answer.pick,
            price,
            eligible: answer.adequate,
            excluded: answer.excluded,
        }
    }
}

/// One visible row. A rule is a candidate destination: only the editor can
/// decide that the exact field is available in this scope and schema.
#[derive(Debug, PartialEq, Eq)]
pub struct Row<'a> {
    pub route: &'a str,
    pub name: &'a str,
    pub explanation: String,
    pub label: &'static str,
    pub rule: Option<&'a str>,
}

impl Report {
    pub fn choice<'a>(&'a self, catalog: &'a [ModelEntry]) -> Option<Row<'a>> {
        let pick = self.choice.as_ref()?;
        let variant = pick.variant.as_deref().filter(|v| !v.is_empty());
        let (name, provider) = model(catalog, &pick.route, variant);
        let mut explanation = provider.to_owned();
        if let Some(effort) = variant {
            if !explanation.is_empty() {
                explanation.push_str(" · ");
            }
            explanation.push_str(&Options::Effort.words(effort));
            explanation.push_str(" effort");
        }
        Some(Row {
            route: &pick.route,
            name,
            explanation: priced(explanation, pick.billing, self.price),
            label: billing(pick.billing),
            rule: None,
        })
    }

    pub fn other_count(&self) -> usize {
        self.eligible.len() + self.excluded.len()
    }

    /// Where the row for `route` stands among the other models, the
    /// eligible ones first, as [`Self::other`] counts them.
    pub fn position(&self, route: &str) -> Option<usize> {
        self.eligible
            .iter()
            .map(|row| row.route.as_str())
            .chain(self.excluded.iter().map(|row| row.route.as_str()))
            .position(|shown| shown == route)
    }

    /// Whether any row shows a charge estimate, which the page's note on
    /// what an estimate covers goes with.
    pub fn estimates(&self) -> bool {
        self.choice
            .as_ref()
            .is_some_and(|pick| estimate(pick.billing, self.price).is_some())
            || self
                .eligible
                .iter()
                .any(|row| estimate(row.billing, row.typical_cost_usd()).is_some())
    }

    /// There can be thousands of exclusions. Form the words only for rows
    /// that the window actually asks to draw.
    pub fn other<'a>(&'a self, index: usize, catalog: &'a [ModelEntry]) -> Option<Row<'a>> {
        if let Some(row) = self.eligible.get(index) {
            let (name, provider) = model(catalog, &row.route, None);
            return Some(Row {
                route: &row.route,
                name,
                explanation: priced(
                    join(provider, "Eligible"),
                    row.billing,
                    row.typical_cost_usd(),
                ),
                label: billing(row.billing),
                rule: None,
            });
        }
        let row = self.excluded.get(index - self.eligible.len())?;
        let (name, provider) = model(catalog, &row.route, None);
        Some(Row {
            route: &row.route,
            name,
            explanation: join(provider, reason(row)),
            label: EXCLUDED,
            rule: row.rule_pointer(),
        })
    }
}

fn join(prefix: &str, words: &str) -> String {
    if prefix.is_empty() {
        words.into()
    } else {
        format!("{prefix} · {words}")
    }
}

fn model<'a>(
    catalog: &'a [ModelEntry],
    route: &'a str,
    effort: Option<&str>,
) -> (&'a str, &'a str) {
    // A configured choice can append /effort. A slash inside a model id
    // belongs to the id, so look up the complete route first.
    let lookup = |id: &str| catalog.iter().find(|row| row.id == id);
    let found = lookup(route).or_else(|| {
        let (base, suffix) = route.rsplit_once('/')?;
        if Some(suffix) == effort {
            lookup(base)
        } else {
            None
        }
    });
    match found {
        Some(entry) => (
            entry
                .name
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or(route),
            &entry.provider,
        ),
        None => (route, ""),
    }
}

fn billing(kind: Billing) -> &'static str {
    match kind {
        Billing::Subscription => "Subscription",
        Billing::PayPerToken => "Pay per use",
        Billing::Free => "Free",
        Billing::Unknown => "",
    }
}

fn priced(words: String, kind: Billing, usd: Option<f64>) -> String {
    match estimate(kind, usd) {
        Some(price) => join(
            &words,
            &format!("Estimated cost for a typical task: {price}."),
        ),
        None => words,
    }
}

/// The estimate a row shows: only for a known metered price.
fn estimate(kind: Billing, usd: Option<f64>) -> Option<String> {
    let usd = usd.filter(|_| kind == Billing::PayPerToken)?;
    let nanos = (usd * 1e9).round();
    if nanos >= i64::MAX as f64 {
        return None;
    }
    // A positive fraction of a nano still isn't a zero estimate.
    Some(if usd > 0. && usd < 0.01 {
        "<$0.01".into()
    } else {
        money("USD", nanos as i64)
    })
}

fn reason(row: &Excluded) -> &'static str {
    // A rule's diagnostic can contain internal names and account details.
    // Never parse that text to construct a link or show it to the person.
    match row.reason.as_str() {
        "below_floor" => "Below the task’s requirements.",
        "decommissioned" => "This model has been retired.",
        "deprecated_upstream" => "The provider is retiring this model.",
        "unscored_awaiting_placement" => "This model hasn’t been rated yet.",
        "workload_excluded" => "This model is excluded for this kind of work.",
        "workload_minimum_unreachable" => "Below the minimum for this kind of work.",
        "no_eligible_account" => "No eligible account is available.",
        kind if kind.starts_with("not_chat_model:") => "Not a chat model.",
        "excluded_by_operator" => "Excluded by the saved rules.",
        _ if row.rule_pointer().is_some() => "Excluded by the saved rules.",
        _ => "Not available for this task.",
    }
}

#[cfg(test)]
mod tests;
