//! The Generated media section of Budgets: which rules are listed, what
//! each says, which balance sits under which rule, and which controls can
//! act. Two sources decide it, each on its own: the Spending Tracker's
//! status says what is in force and what it counted, and the accepted
//! settings with their schema say what can be edited.
//!
//! - The status leaves `media` out (an older Spending Tracker): no default
//!   row and no balances. Saved rules are listed from the settings without
//!   amounts, Add rule… and Edit work where the settings take the list,
//!   and Check an Alfonso… is off.
//! - The status's `media` couldn't be read: the section says so, saved
//!   rules are listed without balances, and Check is off.
//! - The status sent a list, but the settings aren't read or don't take
//!   the list here: the reported rules are listed read-only, with their
//!   balances, and Check works.
//!
//! Rules from the settings are listed in the saved order, each staged
//! change in place and new rules after them, marked as not saved and with
//! no balance. A rule the draft removes stays where it was, marked as
//! being removed, with Undo in place of Edit. A balance appears only under
//! the saved rule it counts for ([`super::counts_for`]).

use crate::panes::settings::state::SettingsState;
use crate::panes::spending::base::{BASE_UNREAD, READING_BASE};
use crate::panes::spending::{LIST_UNREAD, money};
use crate::wire::settings::{Schema, ShowPair};
use crate::wire::spend_limits::{
    self as wire, Balance as Reported, Counted, Listed, MediaRule, RuleMode, Sent,
};

use super::record::{Record, apply};
use super::{
    ASK, ASK_DEFAULT, Bar, Covers, EVERYONE, Mode, Period, Roster, RuleTarget, Saved, counts_for,
    editable, reported_terms, rule_of, terms, title, what,
};

/// Why Check an Alfonso… is off while the Spending Tracker doesn't report
/// media rules.
pub const CHECK_NOT_OFFERED: &str =
    "This computer\u{2019}s Spending Tracker can\u{2019}t check media yet.";

/// A rule not saved yet.
pub const UNSAVED: &str = "Not saved";
/// A rule the draft removes.
pub const REMOVING: &str = "Removing";
/// The control in a removed rule's Edit slot.
pub const UNDO: &str = "Undo";
/// The control that opens a rule's dialog.
pub const EDIT: &str = "Edit";
/// The default row's line: it applies when no rule does.
pub const WHEN_NO_RULE: &str = "When no rule matches";

/// What the status said of media rules.
#[derive(Clone, Copy, Debug)]
pub enum StatusMedia<'a> {
    /// The status hasn't answered.
    Reading,
    /// The status's `media` couldn't be read.
    Failed,
    /// The status left `media` out.
    Absent,
    Read(&'a Listed<MediaRule>),
}

impl<'a> StatusMedia<'a> {
    /// The media part of a status read.
    pub fn of(read: Option<&'a Result<wire::Read, wire::Unread>>) -> Self {
        match read {
            None => Self::Reading,
            Some(Err(_)) => Self::Failed,
            Some(Ok(read)) => match &read.status.media {
                Sent::Absent => Self::Absent,
                Sent::Unreadable => Self::Failed,
                Sent::Read(listed) => Self::Read(listed),
            },
        }
    }

    fn rules(self) -> Option<&'a [MediaRule]> {
        match self {
            Self::Read(listed) => Some(&listed.items),
            _ => None,
        }
    }
}

/// The accepted settings the section reads, and the changes the draft
/// confirmed.
#[derive(Clone, Copy, Debug)]
pub enum Settings<'a> {
    Reading,
    Unread,
    Read {
        pair: &'a ShowPair,
        schema: Option<&'a Schema>,
        record: Option<&'a Record>,
    },
}

impl<'a> Settings<'a> {
    /// Budgets' accepted settings in `state`; `reading` while a read of
    /// them is under way and none has answered.
    pub fn of(state: &'a SettingsState, reading: bool) -> Self {
        let key = crate::panes::spending::settings::key();
        match state.show_pairs.get(&key) {
            Some(pair) => Self::Read {
                pair,
                schema: state
                    .schemas
                    .get(&key.module_id)
                    .and_then(|schema| schema.as_ref().ok()),
                record: state
                    .drafts
                    .get(&key)
                    .and_then(|draft| draft.media_record()),
            },
            None if reading => Self::Reading,
            None => Self::Unread,
        }
    }
}

/// How a listed rule stands in the draft.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// As saved, or as reported when the settings aren't read.
    Saved,
    /// A new rule, not saved yet.
    Added,
    /// A saved rule with a change not saved yet.
    Changed,
    /// A saved rule the draft removes.
    Removing,
}

/// What a rule's Edit slot holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Slot {
    /// Edit, or why it is off.
    Edit(Result<(), &'static str>),
    /// Undo of a removal, or why it is off.
    Undo(Result<(), &'static str>),
}

/// What a rule counted, under the rule it counts for.
#[derive(Clone, Debug, PartialEq)]
pub struct Balance {
    pub counted: Counted,
    /// How long the allowance counts before it starts again.
    pub period: Period,
    pub limit_nanos: u64,
    /// The bar shows the current balance, not an earlier refusal.
    pub reached: bool,
    pub resets_at_ms: Option<i64>,
    /// "$7.40 left".
    pub left: String,
    /// How full the bar is: what was spent of the limit, from none to all.
    pub part: f32,
}

impl Balance {
    fn of(allowance: &wire::Allowance) -> Option<Self> {
        let Reported::Counted(counted) = &allowance.balance else {
            return None;
        };
        let part = if allowance.limit_nanos == 0 {
            if counted.spent_nanos > 0 { 1.0 } else { 0.0 }
        } else {
            (counted.spent_nanos as f64 / allowance.limit_nanos as f64).clamp(0.0, 1.0) as f32
        };
        Some(Self {
            counted: counted.clone(),
            period: allowance.span,
            limit_nanos: allowance.limit_nanos,
            reached: counted.spent_nanos >= allowance.limit_nanos,
            resets_at_ms: allowance.resets_at_ms,
            left: format!("{} left", money::of_nanos(counted.remaining_nanos)),
            part,
        })
    }
}

/// One listed rule.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// The rule's id, which the row keeps for as long as the rule does.
    pub id: String,
    pub target: RuleTarget,
    pub covers: Covers,
    /// "CMO · Video".
    pub title: String,
    /// "One-off $20", "$5 a day", "Ask every time".
    pub terms: String,
    pub state: State,
    /// None for a rule that asks, a staged rule, or one whose balance the
    /// status doesn't report for this exact rule.
    pub balance: Option<Balance>,
    /// An allowance that is in force but shows no balance: its amounts are
    /// unavailable, which is never zero.
    pub unavailable: bool,
    pub slot: Slot,
}

impl Row {
    /// The mark beside a rule the draft changes: not saved yet, or being
    /// removed. None for a rule as saved.
    pub fn mark(&self) -> Option<&'static str> {
        match self.state {
            State::Saved => None,
            State::Added | State::Changed => Some(UNSAVED),
            State::Removing => Some(REMOVING),
        }
    }
}

impl Slot {
    /// The control's name.
    pub fn label(&self) -> &'static str {
        match self {
            Self::Edit(_) => EDIT,
            Self::Undo(_) => UNDO,
        }
    }
}

/// The default row: what applies when no rule matches.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DefaultRow {
    pub title: String,
    pub terms: &'static str,
    pub line: &'static str,
}

/// The whole section.
#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub rows: Vec<Row>,
    /// Shown only once the status sent its list of rules.
    pub default_row: Option<DefaultRow>,
    /// A rule the status or the settings hold couldn't be read.
    pub incomplete: bool,
    /// Add rule…, or why it is off.
    pub add: Result<(), &'static str>,
    /// Check an Alfonso…, or why it is off.
    pub check: Result<(), &'static str>,
    /// The section's notice when the status's rules couldn't be read.
    pub notice: Option<&'static str>,
}

/// Why the list can't change, by the accepted settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Why {
    Reading,
    Unread,
    Bar(Bar),
}

impl Why {
    fn words(self) -> &'static str {
        match self {
            Self::Reading => READING_BASE,
            Self::Unread => BASE_UNREAD,
            Self::Bar(bar) => bar.words(),
        }
    }
}

/// Whether the list can change, by the accepted settings.
fn editing(settings: Settings<'_>) -> Result<Saved, Why> {
    match settings {
        Settings::Reading => Err(Why::Reading),
        Settings::Unread => Err(Why::Unread),
        Settings::Read { schema: None, .. } => Err(Why::Bar(Bar::Unread)),
        Settings::Read {
            pair,
            schema: Some(schema),
            ..
        } => editable(pair, schema).map_err(Why::Bar),
    }
}

/// The section, from the status and the accepted settings.
pub fn section(status: StatusMedia<'_>, settings: Settings<'_>, roster: &Roster<'_>) -> Section {
    let edit = editing(settings);
    let reported = status.rules();
    let saved = saved_of(settings);
    let rows = match (&edit, &saved, settings) {
        // The settings take the list: saved rules, then staged ones.
        (Ok(saved), _, Settings::Read { record, .. }) => {
            saved_rows(saved, record, reported, roster)
        }
        // A saved entry this app can't read: the rules it can read are
        // listed as saved, and none can change.
        (Err(why @ Why::Bar(Bar::Unfamiliar)), Some(saved), _) => {
            let mut rows = saved_rows(saved, None, reported, roster);
            for row in &mut rows {
                row.slot = Slot::Edit(Err(why.words()));
            }
            rows
        }
        (Err(why), _, _) => reported.map_or_else(Vec::new, |rules| {
            reported_rows(rules, saved.as_ref(), roster, why.words())
        }),
        (Ok(_), _, _) => Vec::new(),
    };
    let listed_incomplete = match status {
        StatusMedia::Read(listed) => !listed.complete(),
        _ => false,
    };
    let saved_incomplete = saved.as_ref().is_some_and(|saved| !saved.familiar());
    Section {
        rows,
        default_row: matches!(status, StatusMedia::Read(_)).then(|| DefaultRow {
            title: format!("{EVERYONE} \u{b7} {}", what(Covers::AllMedia)),
            terms: ASK_DEFAULT,
            line: WHEN_NO_RULE,
        }),
        incomplete: listed_incomplete || saved_incomplete,
        add: edit.map(|_| ()).map_err(Why::words),
        check: match status {
            StatusMedia::Read(_) => Ok(()),
            StatusMedia::Absent => Err(CHECK_NOT_OFFERED),
            StatusMedia::Reading => Err(READING_BASE),
            StatusMedia::Failed => Err(LIST_UNREAD),
        },
        notice: matches!(status, StatusMedia::Failed).then_some(LIST_UNREAD),
    }
}

fn saved_of(settings: Settings<'_>) -> Option<Saved> {
    match settings {
        Settings::Read { pair, .. } => Some(Saved::of(pair)),
        _ => None,
    }
}

/// The saved rules in their order, each with its staged change, and the
/// rules the draft adds after them.
fn saved_rows(
    saved: &Saved,
    record: Option<&Record>,
    reported: Option<&[MediaRule]>,
    roster: &Roster<'_>,
) -> Vec<Row> {
    let empty = Record::default();
    let record = record
        .filter(|record| apply(saved, record).is_ok())
        .unwrap_or(&empty);
    let mut rows = Vec::new();
    for rule in saved.rules() {
        let change = record.change(&rule.id);
        let (state, shown) = match change.map(|change| &change.after) {
            None => (State::Saved, rule.clone()),
            Some(None) => (State::Removing, rule.clone()),
            Some(Some(after)) => match rule_of(after) {
                Some(after) => (State::Changed, after),
                None => continue,
            },
        };
        // Only the saved rule as it is in force counts; a changed one waits
        // for its own balance after it is applied.
        let balance = match state {
            State::Saved | State::Removing => reported.and_then(|reported| {
                reported
                    .iter()
                    .find(|reported| counts_for(rule, reported))
                    .and_then(|reported| match &reported.mode {
                        RuleMode::Limit(allowance) => Balance::of(allowance),
                        RuleMode::Ask => None,
                    })
            }),
            State::Added | State::Changed => None,
        };
        let allowance = matches!(shown.mode, Mode::Allowance { .. });
        rows.push(Row {
            id: rule.id.clone(),
            target: rule.target.clone(),
            covers: rule.covers,
            title: title(&rule.target, rule.covers, roster),
            terms: terms(&shown.mode),
            unavailable: allowance
                && balance.is_none()
                && matches!(state, State::Saved | State::Removing),
            balance,
            state,
            slot: match state {
                State::Removing => Slot::Undo(Ok(())),
                _ => Slot::Edit(Ok(())),
            },
        });
    }
    for change in record.changes() {
        if saved.find(&change.id).is_some() {
            continue;
        }
        let Some(rule) = change.after.as_ref().and_then(rule_of) else {
            continue;
        };
        rows.push(Row {
            id: rule.id.clone(),
            target: rule.target.clone(),
            covers: rule.covers,
            title: title(&rule.target, rule.covers, roster),
            terms: terms(&rule.mode),
            state: State::Added,
            balance: None,
            unavailable: false,
            slot: Slot::Edit(Ok(())),
        });
    }
    rows
}

/// The rules the status reports, in its order, read-only. A one-off
/// amount shows a balance only when the accepted settings hold the same
/// rule with the same start.
fn reported_rows(
    rules: &[MediaRule],
    saved: Option<&Saved>,
    roster: &Roster<'_>,
    why: &'static str,
) -> Vec<Row> {
    rules
        .iter()
        .map(|rule| {
            let (shown_terms, balance) = match &rule.mode {
                RuleMode::Ask => (ASK.to_owned(), None),
                RuleMode::Limit(allowance) => {
                    let started = allowance.span != Period::Once
                        || saved
                            .and_then(|saved| saved.find(&rule.rule_id))
                            .is_some_and(|(_, saved, _)| counts_for(saved, rule));
                    (
                        reported_terms(allowance.span, allowance.limit_nanos),
                        started.then(|| Balance::of(allowance)).flatten(),
                    )
                }
            };
            Row {
                id: rule.rule_id.clone(),
                target: rule.target.clone(),
                covers: rule.covers,
                title: title(&rule.target, rule.covers, roster),
                terms: shown_terms,
                unavailable: matches!(rule.mode, RuleMode::Limit(_)) && balance.is_none(),
                balance,
                state: State::Saved,
                slot: Slot::Edit(Err(why)),
            }
        })
        .collect()
}
