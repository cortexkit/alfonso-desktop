//! The media rules `spend.limits.status` lists in its `media` member, and
//! the rows of a rule that `spend.limits.media_check` repeats under each
//! kind of media it covers. Media is what an Alfonso asks a generator for:
//! images, video, speech, transcription and music.
//!
//! An older Spending Tracker leaves `media` out, which says nothing about
//! whether rules are set or whether the check is offered. Only a present
//! `media: []` means that no rule is set. A `media` that is present but not
//! a list, null included, is a gap in what is known, never an empty list.
//!
//! Each row is read on its own. One this app can't read is dropped and
//! counted, so the list shows as incomplete while the rest still stand.
//! A row's figures are checked against each other with checked arithmetic:
//! when they overflow or disagree, the row keeps its terms and its reported
//! `reached`, and every amount is withheld.
//!
//! Lines for the log name members and row positions, never rule ids,
//! targets or amounts.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use super::Sent;
use crate::money::{MAX_CENTS, NANOS_PER_CENT};

/// The most a limit can be, in nanodollars: the Spending Tracker's
/// settings take up to a million dollars. A larger one can't have come
/// from a saved rule.
const MAX_LIMIT_NANOS: u64 = MAX_CENTS * NANOS_PER_CENT;

/// A kind of media an Alfonso can ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MediaKind {
    Image,
    Video,
    Speech,
    Transcription,
    Music,
}

impl MediaKind {
    /// Every kind, in the order the Spending Tracker's settings list them.
    pub const ALL: [Self; 5] = [
        Self::Image,
        Self::Video,
        Self::Speech,
        Self::Transcription,
        Self::Music,
    ];

    /// Its word on the wire and in the settings alike.
    pub fn word(self) -> &'static str {
        match self {
            Self::Image => "image",
            Self::Video => "video",
            Self::Speech => "speech",
            Self::Transcription => "transcription",
            Self::Music => "music",
        }
    }

    pub(super) fn of(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.word() == word)
    }
}

/// What one rule covers: every kind of media, or a single kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Covers {
    /// Every kind. The settings write it `all`; the status and the check
    /// report it as `media`.
    AllMedia,
    Only(MediaKind),
}

impl Covers {
    pub fn includes(self, kind: MediaKind) -> bool {
        match self {
            Self::AllMedia => true,
            Self::Only(only) => only == kind,
        }
    }
}

/// Whom a rule is for. The ids are stable ids, compared exactly as sent,
/// never names.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RuleTarget {
    /// Every Alfonso.
    Overall,
    Alfonso(String),
    Project(String),
    Workspace(String),
}

/// How long an allowance counts before it starts again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Span {
    Day,
    Month,
    /// A one-off amount: it counts from its start and never resets.
    Once,
}

impl Span {
    fn of(word: &str) -> Option<Self> {
        match word {
            "day" => Some(Self::Day),
            "month" => Some(Self::Month),
            "once" => Some(Self::Once),
            _ => None,
        }
    }
}

/// What was counted against an allowance, every figure as sent and all
/// of them in agreement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Counted {
    /// Charges the Spending Tracker has priced.
    pub priced_nanos: u64,
    /// Money reserved for jobs that are still running.
    pub held_nanos: u64,
    /// Finished jobs whose calls are not priced yet.
    pub estimated_nanos: u64,
    /// Priced, held and estimated together. Where the reply sent
    /// `spent_nanos` too, it is the same amount.
    pub spent_nanos: u64,
    /// The limit less what was spent, never below zero. Where the reply
    /// sent `remaining_nanos` too, it is the same amount.
    pub remaining_nanos: u64,
}

/// What a reported allowance shows of its use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Balance {
    Counted(Counted),
    /// A one-off amount that came without a start this app can read. What
    /// it counted can't be tied to the saved rule it counted for, so no
    /// amount is kept.
    NoStart,
    /// A figure was left out, the figures overflow when added, or they
    /// disagree with each other. No amount is kept, since either side of a
    /// disagreement could pass for money still available, and the row is
    /// incomplete.
    Unreconciled,
}

/// An allowance's terms and what counted against it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Allowance {
    pub span: Span,
    /// When a one-off amount started counting, in milliseconds since the
    /// epoch, read only for one-off amounts. Absent when it wasn't sent,
    /// as from a Spending Tracker that predates it, or wasn't a whole
    /// number of milliseconds a calendar can place.
    pub since_ms: Option<i64>,
    pub limit_nanos: u64,
    /// The Spending Tracker's own word, taken as sent: it is never worked
    /// out from the amounts, nor they from it.
    pub reached: bool,
    /// When a daily or monthly allowance starts again, in milliseconds
    /// since the epoch. Absent when it wasn't sent or can't be placed on a
    /// calendar, and always for a one-off amount, which never resets.
    pub resets_at_ms: Option<i64>,
    pub balance: Balance,
}

/// What a rule does with the requests it applies to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RuleMode {
    /// Every request needs the person's approval.
    Ask,
    /// Requests go ahead within an allowance.
    Limit(Allowance),
}

/// One media rule as the Spending Tracker reports it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaRule {
    /// The id the saved rule carries.
    pub rule_id: String,
    pub target: RuleTarget,
    pub covers: Covers,
    pub mode: RuleMode,
}

/// The rows of a list that could be read, in the order sent, and how many
/// were dropped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed<T> {
    pub items: Vec<T>,
    /// Rows this app couldn't read, or that repeated another's rule id,
    /// target or period. Any makes the list incomplete.
    pub dropped: usize,
}

impl<T> Listed<T> {
    pub fn complete(&self) -> bool {
        self.dropped == 0
    }
}

/// Why a member is refused for being in the settings' form: the settings
/// write a rule one way, the status and the check report it another, and a
/// reply in the settings' form can't be read as a report.
pub(super) fn settings_form(name: &str) -> String {
    format!("{name} is in the settings' form, not a report's")
}

/// A member that must be sent as a word.
pub(super) fn word<'a>(members: &'a Map<String, Value>, name: &str) -> Result<&'a str, String> {
    match members.get(name) {
        None => Err(format!("no {name}")),
        Some(Value::String(word)) => Ok(word),
        Some(_) => Err(format!("{name} is not a word")),
    }
}

/// An id that, when sent, must be text that isn't blank: a blank one would
/// match any other blank one.
pub(super) fn id(members: &Map<String, Value>, name: &str) -> Result<Option<String>, String> {
    match members.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(id)) if !id.trim().is_empty() => Ok(Some(id.clone())),
        Some(Value::String(_)) => Err(format!("{name} is blank")),
        Some(_) => Err(format!("{name} is not a word")),
    }
}

/// An amount that, when sent, must be a whole number of nanodollars. Null
/// is not an amount.
fn amount(members: &Map<String, Value>, name: &str) -> Result<Option<u64>, String> {
    members
        .get(name)
        .map(|value| {
            value
                .as_u64()
                .ok_or_else(|| format!("{name} is not a whole amount"))
        })
        .transpose()
}

/// Whom a reported row is for: its `scope` word, and the `id` every scope
/// but the overall one names.
fn target(members: &Map<String, Value>) -> Result<RuleTarget, String> {
    let scope = match members.get("scope") {
        Some(Value::Object(_)) => return Err(settings_form("scope")),
        _ => word(members, "scope")?,
    };
    let id = id(members, "id")?;
    match (scope, id) {
        ("overall", None) => Ok(RuleTarget::Overall),
        ("overall", Some(_)) => Err("an overall rule names a target".into()),
        ("alfonso" | "project" | "workspace", None) => Err(format!("a {scope} rule names no id")),
        ("alfonso", Some(id)) => Ok(RuleTarget::Alfonso(id)),
        ("project", Some(id)) => Ok(RuleTarget::Project(id)),
        ("workspace", Some(id)) => Ok(RuleTarget::Workspace(id)),
        _ => Err("a scope this app doesn't know".into()),
    }
}

fn covers(members: &Map<String, Value>) -> Result<Covers, String> {
    if !members.contains_key("covers") && members.contains_key("kind") {
        return Err(settings_form("kind"));
    }
    match word(members, "covers")? {
        "media" => Ok(Covers::AllMedia),
        "all" => Err(settings_form("covers")),
        other => MediaKind::of(other)
            .map(Covers::Only)
            .ok_or_else(|| "a covers this app doesn't know".into()),
    }
}

/// Whether a time is a whole number of milliseconds after the epoch that
/// both the UTC and the local calendar can show.
fn instant(value: &Value) -> Option<i64> {
    value.as_i64().filter(|&ms| super::placeable(ms))
}

/// Priced, held and estimated added up and checked against the `spent` and
/// `remaining` the reply sent, if it sent them.
fn counted(
    figures: [Option<u64>; 3],
    spent: Option<u64>,
    remaining: Option<u64>,
    limit_nanos: u64,
) -> Result<Counted, &'static str> {
    let [Some(priced_nanos), Some(held_nanos), Some(estimated_nanos)] = figures else {
        return Err("a figure is missing");
    };
    let spent_nanos = priced_nanos
        .checked_add(held_nanos)
        .and_then(|sum| sum.checked_add(estimated_nanos))
        .ok_or("its figures overflow")?;
    if spent.is_some_and(|spent| spent != spent_nanos) {
        return Err("spent_nanos is not priced, held and estimated together");
    }
    // Remaining is floored at zero: spending past the limit leaves nothing,
    // not a debt. Only this subtraction stops at a bound; the sum above
    // refuses to overflow instead.
    let remaining_nanos = limit_nanos.saturating_sub(spent_nanos);
    if remaining.is_some_and(|remaining| remaining != remaining_nanos) {
        return Err("remaining_nanos is not the limit less what was spent");
    }
    Ok(Counted {
        priced_nanos,
        held_nanos,
        estimated_nanos,
        spent_nanos,
        remaining_nanos,
    })
}

/// Reads an allowance's terms and figures, with a line in `notes` for each
/// part that stands without what it couldn't read. `spans` are the periods
/// the list may hold. A wrong kind of value, a word this app doesn't know
/// or an impossible limit is an error that drops the row.
pub(super) fn allowance(
    members: &Map<String, Value>,
    spans: &[Span],
    notes: &mut Vec<String>,
) -> Result<Allowance, String> {
    let span = Span::of(word(members, "period")?)
        .filter(|span| spans.contains(span))
        .ok_or("a period this app doesn't know")?;
    let limit_nanos = match amount(members, "limit_nanos")? {
        Some(limit) => limit,
        None if members.contains_key("limit") => return Err(settings_form("limit")),
        None => return Err("no limit_nanos".into()),
    };
    if limit_nanos > MAX_LIMIT_NANOS {
        return Err("limit_nanos is more than a limit can be".into());
    }
    let reached = members
        .get("reached")
        .and_then(Value::as_bool)
        .ok_or("no reached of true or false")?;
    let figures = [
        amount(members, "priced_nanos")?,
        amount(members, "held_nanos")?,
        amount(members, "estimated_nanos")?,
    ];
    let spent = amount(members, "spent_nanos")?;
    let remaining = amount(members, "remaining_nanos")?;
    let (resets_at_ms, since_ms) = if span == Span::Once {
        if members.contains_key("resets_at_ms") {
            notes.push("a one-off amount sent a reset, which is not read".into());
        }
        // A Spending Tracker that predates the start leaves it out, which
        // is no fault in the reply; one it can't read is.
        let since_ms = members.get("since_ms").and_then(|value| {
            let start = instant(value);
            if start.is_none() {
                notes.push("invalid since_ms".into());
            }
            start
        });
        (None, since_ms)
    } else {
        let reset = members.get("resets_at_ms").map(instant);
        match reset {
            None => notes.push("no resets_at_ms".into()),
            Some(None) => notes.push("invalid resets_at_ms".into()),
            Some(Some(_)) => {}
        }
        (reset.flatten(), None)
    };
    let balance = match counted(figures, spent, remaining, limit_nanos) {
        Err(why) => {
            notes.push(format!("{why}; its amounts are withheld"));
            Balance::Unreconciled
        }
        Ok(_) if span == Span::Once && since_ms.is_none() => Balance::NoStart,
        Ok(counted) => Balance::Counted(counted),
    };
    Ok(Allowance {
        span,
        since_ms,
        limit_nanos,
        reached,
        resets_at_ms,
        balance,
    })
}

/// Reads one media rule as the status or the check reports it, with a
/// line in `notes` for each part that stands without what it couldn't read.
/// With `limits_only`, as in a check's list of limits, a rule that asks is
/// out of place.
fn rule(value: &Value, limits_only: bool, notes: &mut Vec<String>) -> Result<MediaRule, String> {
    let members = value.as_object().ok_or("not an object")?;
    if !["rule_id", "covers", "mode"]
        .iter()
        .any(|name| members.contains_key(*name))
    {
        return Err("an ordinary limit, not a media rule".into());
    }
    let rule_id = id(members, "rule_id")?.ok_or("no rule_id")?;
    let target = target(members)?;
    let covers = covers(members)?;
    let mode = match members.get("mode") {
        Some(Value::Object(_)) => return Err(settings_form("mode")),
        _ => match word(members, "mode")? {
            "ask" if limits_only => return Err("an ask rule among limits".into()),
            "ask" => RuleMode::Ask,
            "limit" => RuleMode::Limit(allowance(
                members,
                &[Span::Day, Span::Month, Span::Once],
                notes,
            )?),
            _ => return Err("a mode this app doesn't know".into()),
        },
    };
    Ok(MediaRule {
        rule_id,
        target,
        covers,
        mode,
    })
}

/// Reads a list of media rules row by row. `what` names a row in the log
/// lines; `limits_only` is as for [`rule`]. A rule id sent on more than
/// one row, or a target and kind on more than one rule, can't say which
/// row is the rule: every row that shares one is dropped.
pub(super) fn rules(
    what: &str,
    entries: &[Value],
    limits_only: bool,
    unreadable: &mut Vec<String>,
) -> Listed<MediaRule> {
    // Count every row that names an id, read or not, so a good row is not
    // taken for the rule when a broken one claims the same id.
    let mut ids: BTreeMap<&str, usize> = BTreeMap::new();
    for entry in entries {
        if let Some(id) = entry.get("rule_id").and_then(Value::as_str) {
            *ids.entry(id).or_default() += 1;
        }
    }
    let mut read = Vec::new();
    let mut dropped = 0;
    for (at, entry) in entries.iter().enumerate() {
        let mut notes = Vec::new();
        match rule(entry, limits_only, &mut notes) {
            Ok(rule) => {
                unreadable.extend(notes.into_iter().map(|note| format!("{what} {at}: {note}")));
                read.push((at, rule));
            }
            Err(error) => {
                unreadable.push(format!("cannot read {what} {at}: {error}"));
                dropped += 1;
            }
        }
    }
    let mut pairs: BTreeMap<(&RuleTarget, Covers), usize> = BTreeMap::new();
    for (_, rule) in &read {
        *pairs.entry((&rule.target, rule.covers)).or_default() += 1;
    }
    let mut repeated = Vec::new();
    for (at, rule) in &read {
        if ids[rule.rule_id.as_str()] > 1 {
            repeated.push((*at, "repeats another row's rule_id"));
        } else if pairs[&(&rule.target, rule.covers)] > 1 {
            repeated.push((*at, "has the target and kind of another rule"));
        }
    }
    for (at, why) in &repeated {
        unreadable.push(format!("cannot read {what} {at}: it {why}"));
    }
    dropped += repeated.len();
    let items = read
        .into_iter()
        .filter(|(at, _)| !repeated.iter().any(|(gone, _)| gone == at))
        .map(|(_, rule)| rule)
        .collect();
    Listed { items, dropped }
}

/// Reads the status's `media` member.
pub(super) fn status_rules(
    value: Option<&Value>,
    unreadable: &mut Vec<String>,
) -> Sent<Listed<MediaRule>> {
    match value {
        None => Sent::Absent,
        Some(Value::Array(entries)) => Sent::Read(rules("media row", entries, false, unreadable)),
        Some(_) => {
            unreadable.push("cannot read media: not a list".into());
            Sent::Unreadable
        }
    }
}

#[cfg(test)]
mod tests;
