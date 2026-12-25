//! What Check an Alfonso shows from `spend.limits.media_check`: one row
//! for each of the five kinds of media with the rule that decides it (or
//! the default, when the reply says so), every other media allowance that
//! would also count a request of that kind, and the ordinary spending
//! limits below them. It shows the rules in force, never a draft.
//!
//! An allowance one rule shares across several kinds is named once, with
//! its amount, in the caption above the rows; each row it covers calls it
//! the shared allowance and never repeats what is left. Nothing here says
//! which rule wins over another, or what happens once an allowance runs
//! out: the reply doesn't say. A kind whose answer is in doubt (a limit for
//! someone else, a selected rule missing from its limits, copies of one
//! allowance that disagree, an unnamed rule) shows no decision at all, and
//! a one-off amount whose start doesn't match the saved rule shows no
//! amount left.

use std::collections::BTreeMap;

use crate::panes::spending::money;
use crate::wire::spend_limits::{
    Balance, CheckMode, Doubt, KindCheck, MediaCheck, MediaKind, MediaRule, OrdinaryLimit,
    OrdinaryScope, RuleMode, Selected, Sent,
};

use super::{
    ASK, ASK_DEFAULT, Covers, Period, Roster, Saved, counts_for, reported_allowance,
    reported_terms, title, what, what_lower, who,
};

/// The name each row covered by a shared allowance gives it.
pub const SHARED: &str = "Shared allowance";
/// The name of the overall ordinary limit.
pub const OVERALL: &str = "Overall";
/// A sign-in this computer doesn't list.
pub const UNKNOWN_SIGN_IN: &str = "Unavailable sign-in";

/// One kind's row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KindRow {
    pub kind: MediaKind,
    /// "Images", "Video", ….
    pub label: &'static str,
    /// The rule that decides the kind and, where it is known, what is
    /// left; none when the reply left the kind out or its answer is in
    /// doubt, which promises nothing.
    pub decision: Option<String>,
    /// Each other media allowance that also counts this kind.
    pub also: Vec<String>,
}

/// One ordinary spending limit that applies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrdinaryRow {
    /// "Overall · This month".
    pub label: String,
    /// "$86.00 left"; none when it can't be told.
    pub left: Option<String>,
}

/// The check as the dialog shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckView {
    /// One line for each allowance shared across kinds.
    pub captions: Vec<String>,
    /// Always the five kinds, in the settings' order.
    pub rows: Vec<KindRow>,
    pub ordinary: Vec<OrdinaryRow>,
    /// Whether everything the reply sent could be read and promised.
    pub complete: bool,
}

/// Whether a reported allowance's start is the one the accepted settings
/// hold for the same rule; any allowance but a one-off amount needs none.
fn started(limit: &MediaRule, saved: Option<&Saved>) -> bool {
    let RuleMode::Limit(allowance) = &limit.mode else {
        return false;
    };
    allowance.span != Period::Once
        || saved
            .and_then(|saved| saved.find(&limit.rule_id))
            .is_some_and(|(_, rule, _)| counts_for(rule, limit))
}

/// What is left of an allowance, when it may be said.
fn left(limit: &MediaRule, saved: Option<&Saved>) -> Option<u64> {
    let RuleMode::Limit(allowance) = &limit.mode else {
        return None;
    };
    match &allowance.balance {
        Balance::Counted(counted) if started(limit, saved) => Some(counted.remaining_nanos),
        _ => None,
    }
}

fn period_words(period: Period) -> &'static str {
    match period {
        Period::Day => "today",
        Period::Month => "this month",
        Period::Once => "in total",
    }
}

/// The doubts that leave a kind's answer promising nothing. A one-off
/// amount without a start only withholds its amount.
fn doubtful(check: &KindCheck) -> bool {
    check.doubts.iter().any(|doubt| *doubt != Doubt::NoStart)
}

/// The kinds each shared allowance covers, by rule id, in the settings'
/// order of kinds.
fn shared(check: &MediaCheck) -> BTreeMap<&str, Vec<MediaKind>> {
    let mut kinds: BTreeMap<&str, Vec<MediaKind>> = BTreeMap::new();
    for (kind, answer) in &check.kinds {
        for limit in &answer.limits {
            kinds.entry(limit.rule_id.as_str()).or_default().push(*kind);
        }
    }
    kinds.retain(|_, kinds| kinds.len() > 1);
    kinds
}

fn kinds_words(kinds: &[MediaKind]) -> String {
    if kinds.len() == MediaKind::ALL.len() {
        return format!("all {}", what_lower(Covers::AllMedia));
    }
    let words: Vec<&str> = kinds
        .iter()
        .map(|kind| what_lower(Covers::Only(*kind)))
        .collect();
    match words.split_last() {
        Some((last, [])) => (*last).to_owned(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
        None => String::new(),
    }
}

/// The view of a check. `saved` is the accepted settings' list, against
/// which a one-off amount's start is matched; none when they aren't read,
/// so no one-off amount shows what is left.
pub fn view(check: &MediaCheck, saved: Option<&Saved>, roster: &Roster<'_>) -> CheckView {
    let shared = shared(check);
    let several = shared.len() > 1;
    let mut captions = Vec::new();
    let mut named: Vec<&str> = Vec::new();
    for answer in check.kinds.values() {
        for limit in &answer.limits {
            let Some(kinds) = shared.get(limit.rule_id.as_str()) else {
                continue;
            };
            if named.contains(&limit.rule_id.as_str()) {
                continue;
            }
            named.push(&limit.rule_id);
            let RuleMode::Limit(allowance) = &limit.mode else {
                continue;
            };
            let divergent = check.kinds.values().any(|answer| {
                answer.doubts.contains(&Doubt::Divergent)
                    && answer
                        .limits
                        .iter()
                        .any(|other| other.rule_id == limit.rule_id)
            });
            // Copies that disagree can't say the allowance's amount.
            if divergent {
                continue;
            }
            let amount = reported_allowance(allowance.span, allowance.limit_nanos);
            let mut caption = format!(
                "{} shares {amount} across {}",
                who(&limit.target, roster),
                kinds_words(kinds)
            );
            if let Some(left) = left(limit, saved) {
                caption.push_str(&format!(" \u{b7} {} left", money::of_nanos(left)));
            }
            caption.push('.');
            captions.push(caption);
        }
    }
    let shared_name = |limit: &MediaRule| {
        if several {
            format!("{SHARED} \u{b7} {}", who(&limit.target, roster))
        } else {
            SHARED.to_owned()
        }
    };
    let rows = MediaKind::ALL
        .into_iter()
        .map(|kind| {
            let label = what(Covers::Only(kind));
            let Some(answer) = check.kinds.get(&kind).filter(|answer| !doubtful(answer)) else {
                return KindRow {
                    kind,
                    label,
                    decision: None,
                    also: Vec::new(),
                };
            };
            let selected = match &answer.selected {
                Selected::Rule(id) => Some(id.as_str()),
                Selected::Default | Selected::Unnamed => None,
            };
            let decision = match (answer.mode, &answer.selected) {
                (CheckMode::Ask, Selected::Default) => Some(ASK_DEFAULT.to_owned()),
                // A rule that asks isn't among the limits: it is named from
                // the saved settings, or not at all.
                (CheckMode::Ask, Selected::Rule(id)) => {
                    saved.and_then(|saved| saved.find(id)).map(|(_, rule, _)| {
                        format!("{} \u{b7} {ASK}", title(&rule.target, rule.covers, roster))
                    })
                }
                (CheckMode::Limit, Selected::Rule(id)) => answer
                    .limits
                    .iter()
                    .find(|limit| limit.rule_id == *id)
                    .and_then(|limit| decision(limit, &shared, saved, roster, shared_name(limit))),
                _ => None,
            };
            let also = answer
                .limits
                .iter()
                .filter(|limit| Some(limit.rule_id.as_str()) != selected)
                .map(|limit| also(limit, &shared, saved, roster, shared_name(limit)))
                .collect();
            KindRow {
                kind,
                label,
                decision,
                also,
            }
        })
        .collect();
    let (ordinary, ordinary_complete) = match &check.ordinary {
        Sent::Read(listed) => (
            listed
                .items
                .iter()
                .map(|limit| ordinary_row(limit, roster))
                .collect(),
            listed.complete(),
        ),
        Sent::Absent => (Vec::new(), true),
        Sent::Unreadable => (Vec::new(), false),
    };
    let complete = check.dropped_kinds == 0
        && ordinary_complete
        && MediaKind::ALL
            .iter()
            .all(|kind| check.kinds.get(kind).is_some_and(KindCheck::promises));
    CheckView {
        captions,
        rows,
        ordinary,
        complete,
    }
}

/// The selected allowance's words: the shared allowance by that name, or
/// whom it is for, its terms and what is left.
fn decision(
    limit: &MediaRule,
    shared: &BTreeMap<&str, Vec<MediaKind>>,
    saved: Option<&Saved>,
    roster: &Roster<'_>,
    shared_name: String,
) -> Option<String> {
    if shared.contains_key(limit.rule_id.as_str()) {
        return Some(shared_name);
    }
    let RuleMode::Limit(allowance) = &limit.mode else {
        return None;
    };
    let mut words = format!(
        "{} \u{b7} {}",
        who(&limit.target, roster),
        reported_terms(allowance.span, allowance.limit_nanos)
    );
    if let Some(left) = left(limit, saved) {
        words.push_str(&format!(" \u{b7} {} left", money::of_nanos(left)));
    }
    Some(words)
}

/// Another allowance that also counts a kind.
fn also(
    limit: &MediaRule,
    shared: &BTreeMap<&str, Vec<MediaKind>>,
    saved: Option<&Saved>,
    roster: &Roster<'_>,
    shared_name: String,
) -> String {
    if shared.contains_key(limit.rule_id.as_str()) {
        return format!("Also limited by: {shared_name}.");
    }
    let RuleMode::Limit(allowance) = &limit.mode else {
        return format!("Also limited by {}.", who(&limit.target, roster));
    };
    match left(limit, saved) {
        Some(left) => format!(
            "Also limited by {}: {} left {}.",
            who(&limit.target, roster),
            money::of_nanos(left),
            period_words(allowance.span)
        ),
        None => format!(
            "Also limited by {}: {}.",
            who(&limit.target, roster),
            reported_terms(allowance.span, allowance.limit_nanos)
        ),
    }
}

fn ordinary_row(limit: &OrdinaryLimit, roster: &Roster<'_>) -> OrdinaryRow {
    use super::RuleTarget;
    let name = match &limit.scope {
        OrdinaryScope::Overall => OVERALL.to_owned(),
        OrdinaryScope::Alfonso(id) => who(&RuleTarget::Alfonso(id.clone()), roster),
        OrdinaryScope::Project(id) => who(&RuleTarget::Project(id.clone()), roster),
        OrdinaryScope::SignIn(id) => roster
            .sign_ins
            .iter()
            .find(|named| named.id == *id)
            .map_or_else(|| UNKNOWN_SIGN_IN.to_owned(), |named| named.name.clone()),
    };
    let period = match limit.allowance.span {
        Period::Day => crate::panes::spending::TODAY,
        Period::Month | Period::Once => crate::panes::spending::THIS_MONTH,
    };
    let left = match &limit.allowance.balance {
        Balance::Counted(counted) if !limit.foreign => {
            Some(format!("{} left", money::of_nanos(counted.remaining_nanos)))
        }
        _ => None,
    };
    OrdinaryRow {
        label: format!("{name} \u{b7} {period}"),
        left,
    }
}
