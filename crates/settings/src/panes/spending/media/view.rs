//! The words Budgets draws around the media rules: the
//! Generated media section's head, the rule dialog's labels and the line
//! under its choices, one rule's facts, and Check an Alfonso's labels.
//! What a line says is decided here; the app only draws it.

use serde_json::Value;

use super::editor::{AmountField, Choices, ModeChoice};
use super::list::{Balance, Row};
use super::review::{ASKS, effect};
use super::{
    EVERYONE, Mode, PROJECT as PROJECT_WORD, Period, Roster, Rule, RuleTarget, Saved,
    WORKSPACE as WORKSPACE_WORD,
};
use crate::clock::Zone;
use crate::panes::spending::{DAILY_LIMIT, MONTHLY_LIMIT, money};
use crate::wire::spend_limits::MediaRule;

/// The section's title, as Review names where a media change sits.
pub const SECTION: &str = super::review::GENERATED_MEDIA;
/// The line under the section's title.
pub const EXPLANATION: &str = "Media made by Fonsos counts across computers with the same rule \
     and period. Voice messages, dictation and calls don\u{2019}t count.";
/// The section's two controls.
pub const ADD_RULE: &str = "Add rule\u{2026}";
pub const CHECK: &str = "Check a Fonso\u{2026}";
/// Under the section's title when a rule the status or the settings hold
/// couldn't be read: the list shown is not the whole list.
pub const INCOMPLETE: &str = "Some rules couldn\u{2019}t be read.";

/// The rule dialog's titles, its place line and its labels.
pub const ADD_TITLE: &str = "Add media rule";
pub const EDIT_TITLE: &str = "Edit media rule";
pub const THIS_COMPUTER: &str = "This computer";
pub const WHO: &str = "Who";
pub const MEDIA: &str = "Media";
pub const RULE: &str = "Rule";
pub const AMOUNT: &str = "Amount ($)";
/// What a screen reader calls the amount field.
pub const AMOUNT_SPOKEN: &str = "Amount in dollars";
pub const REMOVE: &str = "Remove\u{2026}";
/// A choice not made yet.
pub const CHOOSE: &str = "Choose\u{2026}";
/// The kind of target that is one Alfonso.
pub const ALFONSO: &str = "Fonso";

/// The rules a dialog offers, in the order its menu lists them.
pub const MODES: [ModeChoice; 4] = [
    ModeChoice::Ask,
    ModeChoice::Day,
    ModeChoice::Month,
    ModeChoice::Once,
];
pub const DAILY: &str = "Daily amount";
pub const MONTHLY: &str = "Monthly amount";
pub const ONE_OFF: &str = "One-off amount";

/// One rule's facts.
pub const CHARGED: &str = "Charged";
pub const HELD: &str = "Held";
pub const ESTIMATED: &str = "Estimated";
pub const LEFT_TODAY: &str = "Left today";
pub const LEFT_THIS_MONTH: &str = "Left this month";
pub const LEFT: &str = "Left";
pub const RESETS: &str = "Resets";
pub const FACTS_NOTE: &str = "All matching limits apply, including the overall budget. A \
     separate approval does not remove a limit.";
/// Under a limit while the Spending Tracker holds money for it, which is
/// work still running.
pub const IN_PROGRESS: &str = "This limit includes work still in progress.";

/// Check an Alfonso's title and its two choices.
pub const CHECK_TITLE: &str = "Check a Fonso";
pub const PROJECT: &str = "Project";
pub const NO_PROJECT: &str = "No project";

/// A rule's name in the dialog's Rule menu.
pub fn mode_words(mode: ModeChoice) -> &'static str {
    match mode {
        ModeChoice::Ask => super::ASK,
        ModeChoice::Day => DAILY,
        ModeChoice::Month => MONTHLY,
        ModeChoice::Once => ONE_OFF,
    }
}

/// The kinds of target a rule can be for, as Who's first menu lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    Everyone,
    Alfonso,
    Project,
    Workspace,
}

impl Who {
    pub const ALL: [Self; 4] = [
        Self::Everyone,
        Self::Alfonso,
        Self::Project,
        Self::Workspace,
    ];

    /// The kind of `target`.
    pub fn of(target: &RuleTarget) -> Self {
        match target {
            RuleTarget::Overall => Self::Everyone,
            RuleTarget::Alfonso(_) => Self::Alfonso,
            RuleTarget::Project(_) => Self::Project,
            RuleTarget::Workspace(_) => Self::Workspace,
        }
    }

    pub fn words(self) -> &'static str {
        match self {
            Self::Everyone => EVERYONE,
            Self::Alfonso => ALFONSO,
            Self::Project => PROJECT_WORD,
            Self::Workspace => WORKSPACE_WORD,
        }
    }

    /// The target of this kind with `id`; Everyone takes no id, and `id` is
    /// ignored for it.
    pub fn target(self, id: &str) -> RuleTarget {
        match self {
            Self::Everyone => RuleTarget::Overall,
            Self::Alfonso => RuleTarget::Alfonso(id.to_owned()),
            Self::Project => RuleTarget::Project(id.to_owned()),
            Self::Workspace => RuleTarget::Workspace(id.to_owned()),
        }
    }

    /// The entries of the roster a target of this kind is picked from.
    pub fn listed<'a>(self, roster: &Roster<'a>) -> &'a [crate::panes::spending::Named] {
        match self {
            Self::Everyone => &[],
            Self::Alfonso => roster.agents,
            Self::Project => roster.projects,
            Self::Workspace => roster.workspaces,
        }
    }
}

/// A target's own name, as a picker shows it: never another's, with a
/// short part of its id when another entry shares the name, or the neutral
/// name of a target this computer doesn't list.
pub fn name_of(target: &RuleTarget, roster: &Roster<'_>) -> String {
    match target {
        RuleTarget::Overall => EVERYONE.into(),
        RuleTarget::Alfonso(id) => {
            super::named(roster.agents, id).unwrap_or_else(|| super::UNKNOWN_ALFONSO.into())
        }
        RuleTarget::Project(id) => {
            super::named(roster.projects, id).unwrap_or_else(|| super::UNKNOWN_PROJECT.into())
        }
        RuleTarget::Workspace(id) => {
            super::named(roster.workspaces, id).unwrap_or_else(|| super::UNKNOWN_WORKSPACE.into())
        }
    }
}

/// The amount the dialog's field gives, exactly as the rule would hold
/// it, or none while it reads as no amount.
fn amount_of(field: &AmountField) -> Option<Value> {
    match field {
        AmountField::Opened(value) => value.clone(),
        AmountField::Typed(text) => money::parse(text).ok().flatten().map(money::usd),
    }
}

/// The line under the dialog's choices: what the rule it shows would do,
/// in the words Review uses for it. A one-off amount kept for the same
/// target and kind says what it has already counted only when the status
/// reports the saved rule with the start the accepted settings hold.
/// `opened_on` is the rule the dialog edits, by id; `saved` the accepted
/// settings' list. None until a rule, and for an amount, an amount is
/// chosen.
pub fn note(
    choices: &Choices,
    opened_on: Option<&str>,
    saved: Option<&Saved>,
    status: Option<&[MediaRule]>,
    roster: &Roster<'_>,
) -> Option<String> {
    let period = match choices.mode? {
        ModeChoice::Ask => return Some(ASKS.to_owned()),
        mode => mode.period()?,
    };
    let limit = amount_of(&choices.amount)?;
    let (Some(target), Some(covers)) = (choices.target.clone(), choices.covers) else {
        return Some(super::review::allowance_sentence(period, &limit));
    };
    // Only the saved rule itself, for the same target and kind, is what a
    // new amount would follow on from; a pending draft never is.
    let was = opened_on
        .and_then(|id| saved?.find(id))
        .map(|(_, rule, _)| rule)
        .filter(|rule| rule.target == target && rule.covers == covers);
    let now = Rule {
        id: opened_on.unwrap_or_default().to_owned(),
        target,
        covers,
        mode: Mode::Allowance {
            period,
            limit,
            since_ms: None,
        },
    };
    Some(effect(&now, was, status, roster).join(" "))
}

/// One fact of a rule: its name, its value, and whether it is the one the
/// facts lead with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fact {
    pub label: &'static str,
    pub value: String,
    pub strong: bool,
}

/// What a rule's facts dialog shows: the rule, where it sits, what its
/// allowance counted, and what that means.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Facts {
    pub title: String,
    /// "Generated media · Project".
    pub place: String,
    pub facts: Vec<Fact>,
    pub notes: Vec<&'static str>,
}

/// The facts of a listed rule with a balance, in the Spending Tracker's
/// zone (`tracker`) as Budgets' header says its resets; none for a rule
/// with no balance, whose amounts aren't known.
pub fn facts(row: &Row, tracker: Option<&str>, viewer: &str) -> Option<Facts> {
    let balance: &Balance = row.balance.as_ref()?;
    let counted = &balance.counted;
    let (limit, left) = match balance.period {
        Period::Day => (DAILY_LIMIT, LEFT_TODAY),
        Period::Month => (MONTHLY_LIMIT, LEFT_THIS_MONTH),
        Period::Once => (ONE_OFF, LEFT),
    };
    let fact = |label, nanos: u64, strong| Fact {
        label,
        value: money::of_nanos(nanos),
        strong,
    };
    let mut facts = vec![
        fact(limit, balance.limit_nanos, false),
        fact(CHARGED, counted.priced_nanos, false),
        fact(HELD, counted.held_nanos, false),
        fact(ESTIMATED, counted.estimated_nanos, false),
        fact(left, counted.remaining_nanos, true),
    ];
    if let Some(when) = balance
        .resets_at_ms
        .and_then(|ms| reset_words(ms, balance.period, tracker, viewer))
    {
        facts.push(Fact {
            label: RESETS,
            value: when,
            strong: false,
        });
    }
    let mut notes = vec![FACTS_NOTE];
    // Held money is work still running; a limit reached says nothing of it.
    if counted.held_nanos > 0 {
        notes.push(IN_PROGRESS);
    }
    Some(Facts {
        title: row.title.clone(),
        place: format!("{SECTION} \u{b7} {}", Who::of(&row.target).words()),
        facts,
        notes,
    })
}

/// When an allowance starts again, in the Spending Tracker's own zone as
/// Budgets' header says its day's reset: "00:00 UTC" for a day, "1
/// February · 00:00 UTC" for a month. None for a one-off amount, which
/// never resets, and for a zone the viewer's calendar can't show.
pub fn reset_words(ms: i64, period: Period, tracker: Option<&str>, viewer: &str) -> Option<String> {
    let tracker = tracker?;
    let zone = if tracker == "UTC" {
        Zone::Utc
    } else if tracker == viewer {
        Zone::Local
    } else {
        return None;
    };
    let at = zone.at(ms)?;
    let clock = crate::model::clock(ms, zone);
    match period {
        Period::Day => Some(format!("{clock} {tracker}")),
        Period::Month => Some(format!("{} \u{b7} {clock} {tracker}", at.format("%-d %B"))),
        Period::Once => None,
    }
}
