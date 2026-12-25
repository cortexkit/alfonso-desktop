//! What Budgets' Review says of each media rule the person changed: the
//! rule by whom and what it is for, its Current and New terms, and what
//! the change means for the rule itself. It never predicts which of
//! several rules wins, never promises that a removal leaves requests
//! free, and never says that removing a rule cancels work.
//!
//! The Current side is the accepted settings', the New side the confirmed
//! change. Only a one-off amount whose start the status reports exactly as
//! the accepted settings hold it says how much it has already counted.

use super::record::{Kind, Record, apply};
use super::{
    ASK_DEFAULT, Mode, NO_RULE, Period, Roster, Rule, Saved, allowance_words, exact_nanos, rule_of,
    terms, title, what_lower, who,
};
use crate::panes::spending::money;
use crate::wire::spend_limits::{Balance, MediaRule, RuleMode, Span};

/// Where a media change sits, as the bar under the list names it.
pub const GENERATED_MEDIA: &str = "Generated media";

/// A rule that asks.
pub const ASKS: &str = "Every request that uses this rule needs your approval.";
/// What a removal means, whatever else applies.
pub const REMOVED: &str = "Other matching rules still apply. If none matches, each new request \
     needs approval. Removing a rule does not cancel work already approved.";
/// A new one-off amount.
pub const STARTS_AT_APPLY: &str = "It starts when you apply the change and never resets.";
/// A one-off amount whose amount changes.
pub const SAME_START: &str = "The start date stays the same.";

/// An allowance a rule grants when it is added or becomes one.
pub fn allowance_sentence(period: Period, limit: &serde_json::Value) -> String {
    format!(
        "When this rule applies, the allowance is {}. Other spending limits still apply.",
        allowance_words(period, limit)
    )
}

/// One changed media rule as Review shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuleReview {
    pub id: String,
    pub kind: Kind,
    /// Whom and what the rule is for: "CMO · Video".
    pub title: String,
    pub current: String,
    pub new: String,
    /// What the change means, sentence by sentence.
    pub consequences: Vec<String>,
}

impl RuleReview {
    /// The change on one line, as the bar under the list says it when it
    /// is the only one.
    pub fn line(&self) -> String {
        format!("{GENERATED_MEDIA} \u{b7} {}", self.title)
    }
}

/// What a one-off amount has already counted, from the status, when the
/// status reports the saved rule itself: the same id, target and kind, a
/// one-off amount, and exactly the start the accepted settings hold.
fn counted(saved: &Rule, status: &[MediaRule]) -> Option<u64> {
    let start = saved.mode.since_ms()?;
    status.iter().find_map(|reported| {
        let RuleMode::Limit(allowance) = &reported.mode else {
            return None;
        };
        let Balance::Counted(counted) = &allowance.balance else {
            return None;
        };
        (reported.rule_id == saved.id
            && reported.target == saved.target
            && reported.covers == saved.covers
            && allowance.span == Span::Once
            && allowance.since_ms == Some(start))
        .then_some(counted.spent_nanos)
    })
}

/// Every media rule the draft changes, in the order confirmed. `status` is
/// the media list the status reported, when it reported one.
pub fn reviewed(
    saved: &Saved,
    record: &Record,
    status: Option<&[MediaRule]>,
    roster: &Roster<'_>,
) -> Vec<RuleReview> {
    let after_empty = apply(saved, record).is_ok_and(|list| list.is_empty());
    let none_side = |empty: bool| if empty { ASK_DEFAULT } else { NO_RULE }.to_owned();
    record
        .changes()
        .iter()
        .map(|change| {
            let kind = Record::kind(change, saved);
            let was = saved.find(&change.id).map(|(_, rule, _)| rule);
            let now = change.after.as_ref().and_then(rule_of);
            let current = was.map_or_else(|| none_side(saved.is_empty()), |rule| terms(&rule.mode));
            let new = now
                .as_ref()
                .map_or_else(|| none_side(after_empty), |rule| terms(&rule.mode));
            let consequences = match (&now, was) {
                (None, _) => vec![REMOVED.to_owned()],
                (Some(now), was) => consequences(now, was, status, roster),
            };
            RuleReview {
                id: change.id.clone(),
                kind,
                title: title(&change.target, change.covers, roster),
                current,
                new,
                consequences,
            }
        })
        .collect()
}

/// What a rule `now` would mean, `was` being the saved rule it follows on
/// from: the sentences Review gives the change, which the rule dialog also
/// shows under its choices.
pub fn effect(
    now: &Rule,
    was: Option<&Rule>,
    status: Option<&[MediaRule]>,
    roster: &Roster<'_>,
) -> Vec<String> {
    consequences(now, was, status, roster)
}

fn consequences(
    now: &Rule,
    was: Option<&Rule>,
    status: Option<&[MediaRule]>,
    roster: &Roster<'_>,
) -> Vec<String> {
    let Mode::Allowance { period, limit, .. } = &now.mode else {
        return vec![ASKS.to_owned()];
    };
    let was_once = was.is_some_and(|was| was.mode.period() == Some(Period::Once));
    if *period == Period::Once && was_once {
        // A one-off amount with a new total keeps what it counted.
        let was = was.expect("a saved one-off amount");
        let mut said = Vec::new();
        if let (Some(spent), Some(total)) = (
            status.and_then(|status| counted(was, status)),
            exact_nanos(limit),
        ) {
            let left = total.saturating_sub(spent);
            said.push(format!(
                "{} already counts. {} has {} left for {}, with no reset.",
                money::of_nanos(spent),
                who(&now.target, roster),
                money::of_nanos(left),
                what_lower(now.covers)
            ));
        }
        said.push(SAME_START.to_owned());
        return said;
    }
    let mut said = vec![allowance_sentence(*period, limit)];
    if *period == Period::Once {
        said.push(STARTS_AT_APPLY.to_owned());
    }
    said
}

/// How many media rules change: each added, updated or removed rule once,
/// however the list is written.
pub fn count(record: Option<&Record>) -> usize {
    record.map_or(0, Record::len)
}
