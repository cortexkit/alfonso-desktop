//! Generated media rules as this computer's user settings hold them: the
//! one list at `/spend_limits/media` in the Spending Tracker's settings.
//! Each rule is for one target (everyone, an Alfonso, a project or a
//! workspace, the last three by stable id) and one kind of media, and
//! either asks every time or grants a daily, monthly or one-off allowance.
//!
//! The list is only ever written whole, from the saved list with exactly
//! the changes the person confirmed (see [`record`]). An entry this app
//! can't read is never dropped or rebuilt: while the saved list holds one,
//! the list can't be changed here at all.
//!
//! The settings write a rule in their own form (`scope` an object, `kind`
//! `all` for every kind, `mode` an object holding `limit` in dollars),
//! which is not the form the status and the check report it in.

use std::collections::BTreeSet;

use serde_json::{Map, Value};

use super::{Named, draft, money, settings};
use crate::panes::settings::editing::allowed_field;
use crate::wire::settings::{Level, Schema, ShowPair, displayed};
pub use crate::wire::spend_limits::{Covers, MediaKind, RuleTarget, Span as Period};

pub mod check;
pub mod editor;
pub mod list;
pub mod record;
pub mod review;
pub mod view;

#[cfg(test)]
mod check_tests;
#[cfg(test)]
mod editor_tests;
#[cfg(test)]
mod list_tests;
#[cfg(test)]
mod record_tests;
#[cfg(test)]
mod review_tests;
#[cfg(test)]
pub(crate) mod test_data;

/// The one setting media rules are written at.
pub const PATH: &str = "/spend_limits/media";

/// Where the module declares the list in its raw schema.
const DECLARED_AT: &str = "/properties/spend_limits/properties/media";

/// The words of each kind the settings take, `all` first, as the module's
/// schema lists them.
const KIND_WORDS: [&str; 6] = ["all", "image", "video", "speech", "transcription", "music"];

/// The members a saved rule has, all of them required.
const MEMBERS: [&str; 4] = ["id", "kind", "mode", "scope"];

/// The name the person reads for a target that covers every Alfonso.
pub const EVERYONE: &str = "Everyone";
/// A target whose Alfonso, project or workspace isn't in this computer's
/// lists: it is never named after someone else.
pub const UNKNOWN_ALFONSO: &str = "Unavailable Fonso";
pub const UNKNOWN_PROJECT: &str = "Unavailable project";
pub const UNKNOWN_WORKSPACE: &str = "Unavailable workspace";
/// What follows a project's or a workspace's name.
pub const PROJECT: &str = "Project";
pub const WORKSPACE: &str = "Workspace";

/// A rule that asks every time, and the default when no rule applies.
pub const ASK: &str = "Ask every time";
pub const ASK_DEFAULT: &str = "Ask every time (default)";
/// The side of a review where a target and kind has no rule.
pub const NO_RULE: &str = "No rule";

/// What a saved or wanted rule does with requests it applies to.
#[derive(Clone, Debug, PartialEq)]
pub enum Mode {
    Ask,
    Allowance {
        period: Period,
        /// The dollar amount as the settings hold it, kept exactly as
        /// written: a saved amount that is not a whole number of cents is
        /// never rounded on its way back.
        limit: Value,
        /// When a one-off amount started counting, in milliseconds since
        /// the epoch. Only a one-off amount has one.
        since_ms: Option<i64>,
    },
}

impl Mode {
    pub fn period(&self) -> Option<Period> {
        match self {
            Self::Ask => None,
            Self::Allowance { period, .. } => Some(*period),
        }
    }

    pub fn limit(&self) -> Option<&Value> {
        match self {
            Self::Ask => None,
            Self::Allowance { limit, .. } => Some(limit),
        }
    }

    pub fn since_ms(&self) -> Option<i64> {
        match self {
            Self::Ask => None,
            Self::Allowance { since_ms, .. } => *since_ms,
        }
    }
}

/// One rule as the settings hold it, read in full.
#[derive(Clone, Debug, PartialEq)]
pub struct Rule {
    pub id: String,
    pub target: RuleTarget,
    pub covers: Covers,
    pub mode: Mode,
}

impl Rule {
    /// Whom and what the rule is for, which no two rules share.
    pub fn tuple(&self) -> (RuleTarget, Covers) {
        (self.target.clone(), self.covers)
    }
}

/// The settings' word for a kind.
pub fn kind_word(covers: Covers) -> &'static str {
    match covers {
        Covers::AllMedia => "all",
        Covers::Only(kind) => kind.word(),
    }
}

fn covers_of(word: &str) -> Option<Covers> {
    match word {
        "all" => Some(Covers::AllMedia),
        _ => MediaKind::ALL
            .into_iter()
            .find(|kind| kind.word() == word)
            .map(Covers::Only),
    }
}

/// A target as the settings write it: `{"overall": true}`, or the one
/// member naming an Alfonso, a project or a workspace.
pub fn scope_value(target: &RuleTarget) -> Value {
    let (name, id) = match target {
        RuleTarget::Overall => return serde_json::json!({"overall": true}),
        RuleTarget::Alfonso(id) => ("alfonso", id),
        RuleTarget::Project(id) => ("project", id),
        RuleTarget::Workspace(id) => ("workspace", id),
    };
    Value::Object(Map::from_iter([(name.to_owned(), Value::from(id.clone()))]))
}

fn target_of(value: &Value) -> Option<RuleTarget> {
    let members = value.as_object()?;
    let [(name, value)] = members.iter().collect::<Vec<_>>()[..] else {
        return None;
    };
    if name == "overall" {
        return (value == &Value::Bool(true)).then_some(RuleTarget::Overall);
    }
    let id = value
        .as_str()
        .filter(|id| !id.trim().is_empty())?
        .to_owned();
    match name.as_str() {
        "alfonso" => Some(RuleTarget::Alfonso(id)),
        "project" => Some(RuleTarget::Project(id)),
        "workspace" => Some(RuleTarget::Workspace(id)),
        _ => None,
    }
}

fn period_word(period: Period) -> &'static str {
    match period {
        Period::Day => "day",
        Period::Month => "month",
        Period::Once => "once",
    }
}

fn period_of(word: &str) -> Option<Period> {
    match word {
        "day" => Some(Period::Day),
        "month" => Some(Period::Month),
        "once" => Some(Period::Once),
        _ => None,
    }
}

/// A mode as the settings write it.
pub fn mode_value(mode: &Mode) -> Value {
    match mode {
        Mode::Ask => Value::from("ask"),
        Mode::Allowance {
            period,
            limit,
            since_ms,
        } => {
            let mut members = Map::new();
            members.insert("limit".into(), limit.clone());
            members.insert("period".into(), Value::from(period_word(*period)));
            if let Some(since_ms) = since_ms {
                members.insert("since_ms".into(), Value::from(*since_ms));
            }
            Value::Object(members)
        }
    }
}

/// A new rule as the settings write it, members in the order the
/// module's own samples write them.
pub fn rule_value(rule: &Rule) -> Value {
    let mut members = Map::new();
    members.insert("id".into(), Value::from(rule.id.clone()));
    members.insert("kind".into(), Value::from(kind_word(rule.covers)));
    members.insert("mode".into(), mode_value(&rule.mode));
    members.insert("scope".into(), scope_value(&rule.target));
    Value::Object(members)
}

/// Whether a dollar amount is one a rule can hold: a number from zero to
/// a million dollars.
fn limit_in_range(value: &Value) -> bool {
    value
        .as_f64()
        .is_some_and(|dollars| (0.0..=1_000_000.0).contains(&dollars))
}

/// Whether a start is a time after the epoch, in milliseconds, that both
/// the UTC and the local calendar can show, as the status reader takes it.
pub fn placeable(ms: i64) -> bool {
    use crate::clock::Zone;
    ms > 0 && Zone::Utc.at(ms).is_some() && Zone::Local.at(ms).is_some()
}

fn mode_of(value: &Value) -> Option<Mode> {
    if value == "ask" {
        return Some(Mode::Ask);
    }
    let members = value.as_object()?;
    let period = period_of(members.get("period")?.as_str()?)?;
    let limit = members.get("limit").filter(|limit| limit_in_range(limit))?;
    let since_ms = match (period, members.get("since_ms")) {
        (Period::Once, Some(since)) => Some(since.as_i64().filter(|&ms| placeable(ms))?),
        (Period::Once, None) | (_, Some(_)) => return None,
        (_, None) => None,
    };
    let known = ["limit", "period", "since_ms"];
    if members.keys().any(|name| !known.contains(&name.as_str())) {
        return None;
    }
    Some(Mode::Allowance {
        period,
        limit: limit.clone(),
        since_ms,
    })
}

/// A saved entry read in full, or none for one this app can't read: one
/// with a member, a target, a kind, a mode or an amount it doesn't know.
pub fn rule_of(value: &Value) -> Option<Rule> {
    let members = value.as_object()?;
    if members.len() != MEMBERS.len() || !MEMBERS.iter().all(|name| members.contains_key(*name)) {
        return None;
    }
    let id = members["id"]
        .as_str()
        .filter(|id| !id.trim().is_empty())?
        .to_owned();
    Some(Rule {
        id,
        target: target_of(&members["scope"])?,
        covers: covers_of(members["kind"].as_str()?)?,
        mode: mode_of(&members["mode"])?,
    })
}

/// One saved entry: its value exactly as saved, and the rule, when this
/// app can read it and no other entry shares its id or its target and
/// kind.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub value: Value,
    pub rule: Option<Rule>,
}

/// The media rules this computer's user settings hold.
#[derive(Clone, Debug, PartialEq)]
pub struct Saved {
    /// The value at [`PATH`], none when the user settings don't hold one,
    /// which is not a saved empty list.
    pub value: Option<Value>,
    /// Each entry in the saved order; empty when the value isn't a list.
    pub entries: Vec<Entry>,
}

impl Saved {
    /// Reads what the user settings hold at [`PATH`] in an accepted read.
    pub fn of(pair: &ShowPair) -> Self {
        Self::from_value(draft::saved_user(pair, PATH))
    }

    pub fn from_value(value: Option<Value>) -> Self {
        let mut entries: Vec<Entry> = value
            .as_ref()
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|value| Entry {
                value: value.clone(),
                rule: rule_of(value),
            })
            .collect();
        // Two entries with one id, or one target and kind, can't say which
        // is the rule: neither is read.
        let rules: Vec<&Rule> = entries.iter().filter_map(|e| e.rule.as_ref()).collect();
        let ids: Vec<String> = repeated(rules.iter().map(|rule| rule.id.clone()));
        let tuples: Vec<(RuleTarget, Covers)> = repeated(rules.iter().map(|rule| rule.tuple()));
        for entry in &mut entries {
            if entry
                .rule
                .as_ref()
                .is_some_and(|rule| ids.contains(&rule.id) || tuples.contains(&rule.tuple()))
            {
                entry.rule = None;
            }
        }
        Self { value, entries }
    }

    /// Whether every saved entry is one this app can read and rewrite
    /// exactly, so the list may change here.
    pub fn familiar(&self) -> bool {
        self.value.as_ref().is_none_or(Value::is_array)
            && self.entries.iter().all(|entry| entry.rule.is_some())
    }

    /// The rules read, in the saved order.
    pub fn rules(&self) -> impl Iterator<Item = &Rule> {
        self.entries.iter().filter_map(|entry| entry.rule.as_ref())
    }

    /// The saved rule with `id`, its place in the list and its value.
    pub fn find(&self, id: &str) -> Option<(usize, &Rule, &Value)> {
        self.entries.iter().enumerate().find_map(|(at, entry)| {
            let rule = entry.rule.as_ref().filter(|rule| rule.id == id)?;
            Some((at, rule, &entry.value))
        })
    }

    /// The saved rule for a target and kind.
    pub fn with_tuple(&self, target: &RuleTarget, covers: Covers) -> Option<&Rule> {
        self.rules()
            .find(|rule| rule.target == *target && rule.covers == covers)
    }

    /// Whether any saved entry, read or not, carries `id`.
    pub fn holds_id(&self, id: &str) -> bool {
        self.entries
            .iter()
            .any(|entry| entry.value.get("id").and_then(Value::as_str) == Some(id))
    }

    /// Whether the saved list has no entry: absent or empty.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

fn repeated<T: Ord + Clone>(items: impl Iterator<Item = T>) -> Vec<T> {
    let mut seen = BTreeSet::new();
    let mut twice = BTreeSet::new();
    for item in items {
        if !seen.insert(item.clone()) {
            twice.insert(item);
        }
    }
    twice.into_iter().collect()
}

/// Whether the module's declared schema takes the media list here: present
/// at [`PATH`], written in this computer's user settings and nowhere else,
/// a list, and declaring exactly the targets, kinds and modes this app
/// writes. A schema that declares more, or other, can hold rules this app
/// would misread, so the list stays read-only.
pub fn supported(schema: &Schema) -> bool {
    let Some(field) = allowed_field(schema, &Level::User, PATH) else {
        return false;
    };
    let declared = |pointer: &str| schema.raw.pointer(&format!("{DECLARED_AT}{pointer}"));
    let words = |value: Option<&Value>| -> Option<BTreeSet<String>> {
        value?
            .as_array()?
            .iter()
            .map(|word| word.as_str().map(str::to_owned))
            .collect()
    };
    let branches = |pointer: &str| -> Vec<&Value> {
        declared(pointer)
            .and_then(Value::as_array)
            .map(|branches| branches.iter().collect())
            .unwrap_or_default()
    };
    let user_only = field.layers == ["user"];
    let list = declared("/type") == Some(&Value::from("array"));
    let members = declared("/items/properties")
        .and_then(Value::as_object)
        .is_some_and(|members| {
            members.len() == MEMBERS.len() && MEMBERS.iter().all(|name| members.contains_key(*name))
        });
    let closed = declared("/items/additionalProperties") == Some(&Value::Bool(false));
    let kinds = words(declared("/items/properties/kind/enum"))
        == Some(KIND_WORDS.iter().map(|word| (*word).to_owned()).collect());
    let scopes: BTreeSet<String> = branches("/items/properties/scope/oneOf")
        .into_iter()
        .filter_map(|branch| words(branch.get("required")))
        .flatten()
        .collect();
    let modes: BTreeSet<String> = branches("/items/properties/mode/oneOf")
        .into_iter()
        .filter_map(|branch| {
            branch
                .get("const")
                .or_else(|| branch.pointer("/properties/period/const"))
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .collect();
    let want = |words: &[&str]| words.iter().map(|word| (*word).to_owned()).collect();
    user_only
        && list
        && members
        && closed
        && kinds
        && scopes == want(&["alfonso", "overall", "project", "workspace"])
        && modes == want(&["ask", "day", "month", "once"])
}

/// Whether the media list can be edited against this accepted read and
/// schema, or why not.
pub fn editable(pair: &ShowPair, schema: &Schema) -> Result<Saved, Bar> {
    if !supported(schema) {
        return Err(Bar::Unsupported);
    }
    let saved = Saved::of(pair);
    // This computer's own list counts in place of the shared one, never
    // beside it: its first rule would switch off every shared one here.
    if saved.value.is_none() && pair.above.value_at(PATH).is_some() {
        return Err(Bar::Shared);
    }
    if !saved.familiar() {
        return Err(Bar::Unfamiliar);
    }
    Ok(saved)
}

/// Why the media list, or one change to it, can't be made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bar {
    /// The accepted settings or the schema aren't read.
    Unread,
    /// The schema doesn't take the list here, as this app writes it.
    Unsupported,
    /// The rules that all computers share count here, and this computer has
    /// none of its own.
    Shared,
    /// The saved list holds an entry this app can't read, which a whole
    /// list write would lose or change.
    Unfamiliar,
    /// Another rule, saved or waiting to be saved, has this target and kind.
    Collides,
    /// The change isn't one the person confirmed against this saved list.
    Mismatch,
}

/// Why the list can't change while the saved list holds an entry this
/// app can't read.
pub const UNFAMILIAR: &str =
    "These rules include one this app can\u{2019}t read, so they can\u{2019}t be changed here.";

/// Why this computer can't get a rule of its own while the shared ones count.
pub const SHARED: &str = "The media rules for all computers count here. A rule for this computer alone would switch them all off here, so it can\u{2019}t be added in Alfonso.";

/// Why a rule can't be saved for a target and kind another rule has.
pub const COLLIDES: &str = "Another rule already covers this media for the same target.";

impl Bar {
    /// In words for the person, reusing Budgets' words where they fit.
    pub fn words(self) -> &'static str {
        match self {
            Self::Unread => super::base::BASE_UNREAD,
            Self::Unsupported => super::CANNOT_SAVE,
            Self::Shared => SHARED,
            Self::Unfamiliar => UNFAMILIAR,
            Self::Collides => COLLIDES,
            Self::Mismatch => draft::NOT_ADDED,
        }
    }
}

/// The accepted pair and schema Budgets' draft edits against.
pub(super) fn reads(
    state: &crate::panes::settings::state::SettingsState,
) -> Option<(&ShowPair, &Schema)> {
    let key = settings::key();
    let pair = state.show_pairs.get(&key)?;
    let schema = state.schemas.get(&key.module_id)?.as_ref().ok()?;
    Some((pair, schema))
}

/* ------------------------------------------------------------ words */

/// The Alfonsos, projects and workspaces a target's id is named from, and
/// the sign-ins an ordinary limit in a check can be for.
#[derive(Clone, Copy, Debug, Default)]
pub struct Roster<'a> {
    pub agents: &'a [Named],
    pub projects: &'a [Named],
    pub workspaces: &'a [Named],
    pub sign_ins: &'a [Named],
}

/// Characters of an id shown after a name that another entry shares.
const SHORT_ID: usize = 6;

/// One entry's name, with a short part of its id when another entry of
/// the list has the same name: two Alfonsos called the same are still two.
fn named(list: &[Named], id: &str) -> Option<String> {
    let entry = list.iter().find(|named| named.id == id)?;
    let name = entry.name.trim();
    if name.is_empty() {
        return None;
    }
    let others: Vec<&str> = list
        .iter()
        .filter(|other| other.id != id && other.name.trim() == name)
        .map(|other| other.id.as_str())
        .collect();
    if others.is_empty() {
        return Some(name.to_owned());
    }
    // The shortest start of the id, from a few characters up, that no
    // other entry of that name begins with.
    let chars: Vec<char> = id.chars().collect();
    let short: String = (SHORT_ID.min(chars.len())..=chars.len())
        .map(|len| chars[..len].iter().collect::<String>())
        .find(|short| !others.iter().any(|other| other.starts_with(short.as_str())))
        .unwrap_or_else(|| id.to_owned());
    Some(format!("{name} ({short})"))
}

/// Whom a rule is for, as the person reads it: never an id in place of a
/// name, and never another target's name.
pub fn who(target: &RuleTarget, roster: &Roster<'_>) -> String {
    match target {
        RuleTarget::Overall => EVERYONE.into(),
        RuleTarget::Alfonso(id) => {
            named(roster.agents, id).unwrap_or_else(|| UNKNOWN_ALFONSO.into())
        }
        RuleTarget::Project(id) => named(roster.projects, id).map_or_else(
            || UNKNOWN_PROJECT.into(),
            |name| format!("{name} \u{b7} {PROJECT}"),
        ),
        RuleTarget::Workspace(id) => named(roster.workspaces, id).map_or_else(
            || UNKNOWN_WORKSPACE.into(),
            |name| format!("{name} \u{b7} {WORKSPACE}"),
        ),
    }
}

/// Whether a target names an Alfonso, project or workspace that the
/// roster lists, so a new rule can be made for it.
pub fn known(target: &RuleTarget, roster: &Roster<'_>) -> bool {
    let listed = |list: &[Named], id: &str| list.iter().any(|named| named.id == id);
    match target {
        RuleTarget::Overall => true,
        RuleTarget::Alfonso(id) => listed(roster.agents, id),
        RuleTarget::Project(id) => listed(roster.projects, id),
        RuleTarget::Workspace(id) => listed(roster.workspaces, id),
    }
}

/// A kind of media as the person reads it.
pub fn what(covers: Covers) -> &'static str {
    match covers {
        Covers::AllMedia => "All generated media",
        Covers::Only(MediaKind::Image) => "Images",
        Covers::Only(MediaKind::Video) => "Video",
        Covers::Only(MediaKind::Speech) => "Speech",
        Covers::Only(MediaKind::Transcription) => "Transcription",
        Covers::Only(MediaKind::Music) => "Music",
    }
}

/// A kind of media inside a sentence.
pub fn what_lower(covers: Covers) -> &'static str {
    match covers {
        Covers::AllMedia => "generated media",
        Covers::Only(MediaKind::Image) => "images",
        Covers::Only(MediaKind::Video) => "video",
        Covers::Only(MediaKind::Speech) => "speech",
        Covers::Only(MediaKind::Transcription) => "transcription",
        Covers::Only(MediaKind::Music) => "music",
    }
}

/// A rule's heading: whom it is for and what it covers.
pub fn title(target: &RuleTarget, covers: Covers, roster: &Roster<'_>) -> String {
    format!("{} \u{b7} {}", who(target, roster), what(covers))
}

/// The cents in a saved amount, only when it is exactly a whole number of
/// cents.
pub fn exact_cents(value: &Value) -> Option<u64> {
    if let Some(dollars) = value.as_u64() {
        return dollars
            .checked_mul(100)
            .filter(|&cents| cents <= money::MAX_CENTS);
    }
    let dollars = value.as_f64()?;
    let cents = money::cents_of_usd(value)?;
    (cents as f64 / 100.0 == dollars).then_some(cents)
}

/// The nanodollars in a saved amount, exactly, or none when the amount
/// has more places than a nanodollar or isn't written as plain digits.
pub fn exact_nanos(value: &Value) -> Option<u64> {
    if !limit_in_range(value) {
        return None;
    }
    let text = displayed(value);
    let (whole, part) = text.split_once('.').unwrap_or((&text, ""));
    if part.len() > 9
        || !whole
            .chars()
            .chain(part.chars())
            .all(|c| c.is_ascii_digit())
    {
        return None;
    }
    let whole: u64 = whole.parse().ok()?;
    let part: u64 = format!("{part:0<9}").parse().ok()?;
    whole
        .checked_mul(1_000_000_000)
        .and_then(|nanos| nanos.checked_add(part))
}

/// A whole-cent amount in a rule's terms: "$20" for whole dollars, else
/// "$12.50".
pub fn cents_words(cents: u64) -> String {
    let full = money::dollars(cents);
    match full.strip_suffix(".00") {
        Some(whole) => whole.to_owned(),
        None => full,
    }
}

/// A saved amount in words, every place it was saved with shown: a whole
/// number of cents as [`cents_words`] writes it, any other amount in full
/// (`$1.234`), so a change to it is never hidden by rounding.
pub fn amount_words(value: &Value) -> String {
    match exact_cents(value) {
        Some(cents) => cents_words(cents),
        None => format!("${}", displayed(value)),
    }
}

/// A rule's terms: "Ask every time", "$5 a day", "$10 a month" or
/// "One-off $20".
pub fn terms(mode: &Mode) -> String {
    match mode {
        Mode::Ask => ASK.into(),
        Mode::Allowance { period, limit, .. } => {
            let amount = amount_words(limit);
            match period {
                Period::Day => format!("{amount} a day"),
                Period::Month => format!("{amount} a month"),
                Period::Once => format!("One-off {amount}"),
            }
        }
    }
}

/// An allowance's amount and period inside a sentence: "$5 a day", "$10 a
/// month" or "$20 in total".
pub fn allowance_words(period: Period, limit: &Value) -> String {
    let amount = amount_words(limit);
    match period {
        Period::Day => format!("{amount} a day"),
        Period::Month => format!("{amount} a month"),
        Period::Once => format!("{amount} in total"),
    }
}

/// A reported amount of nanodollars as a rule's terms write it: a whole
/// number of cents as [`cents_words`] writes it, any other amount with
/// every place it has.
pub fn nanos_words(nanos: u64) -> String {
    if nanos.is_multiple_of(money::NANOS_PER_CENT) {
        return cents_words(nanos / money::NANOS_PER_CENT);
    }
    let whole = nanos / 1_000_000_000;
    let part = format!("{:09}", nanos % 1_000_000_000);
    format!("${whole}.{}", part.trim_end_matches('0'))
}

/// A reported allowance's terms, from the status or a check, as [`terms`]
/// writes a saved rule's.
pub fn reported_terms(period: Period, limit_nanos: u64) -> String {
    let amount = nanos_words(limit_nanos);
    match period {
        Period::Day => format!("{amount} a day"),
        Period::Month => format!("{amount} a month"),
        Period::Once => format!("One-off {amount}"),
    }
}

/// A reported allowance's amount and period inside a sentence.
pub fn reported_allowance(period: Period, limit_nanos: u64) -> String {
    let amount = nanos_words(limit_nanos);
    match period {
        Period::Day => format!("{amount} a day"),
        Period::Month => format!("{amount} a month"),
        Period::Once => format!("{amount} in total"),
    }
}

/// Whether a reported allowance counts for this saved rule: the same id,
/// target, kind, period and limit, and for a one-off amount exactly the
/// start the accepted settings hold. A pending draft never stands in for
/// the saved rule, and a rule that differs in any of these gets no balance.
pub fn counts_for(saved: &Rule, reported: &crate::wire::spend_limits::MediaRule) -> bool {
    use crate::wire::spend_limits::RuleMode;
    let RuleMode::Limit(allowance) = &reported.mode else {
        return false;
    };
    let Mode::Allowance {
        period,
        limit,
        since_ms,
    } = &saved.mode
    else {
        return false;
    };
    reported.rule_id == saved.id
        && reported.target == saved.target
        && reported.covers == saved.covers
        && allowance.span == *period
        && Some(allowance.limit_nanos) == exact_nanos(limit)
        && (*period != Period::Once || (since_ms.is_some() && allowance.since_ms == *since_ms))
}
