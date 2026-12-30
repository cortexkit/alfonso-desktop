//! Changing the account's storage limit from the Storage card: the field's
//! words, the limit typed in GB, and why a limit is refused. engram raises
//! the limit at once and asks this computer's check before lowering it; a
//! limit below what the account already stores is refused.

use crate::wire::backup::Failure;

use super::jobs::{self, Action};
use super::size;

/// The Storage card's button that opens the field.
pub const CHANGE: &str = "Change the limit\u{2026}";
/// Before the field.
pub const LABEL: &str = "Limit";
/// After the field: the limit is typed in gigabytes.
pub const UNIT: &str = "GB";
/// Under the field: engram's rule for raising and lowering.
pub const SAYS: &str = "A higher limit takes effect at once. For a lower one, this computer asks you to verify it\u{2019}s you.";
/// What the field takes, when it holds something else.
pub const NOT_A_NUMBER: &str = "Type the limit in GB, as a number such as 100.";

/// A gigabyte as storage is sold, and as the place words every size.
const GB: f64 = 1e9;

/// The field's words when it opens: the limit set now, in GB, without
/// trailing zeros ("1", "2.5"); empty when engram hasn't said it.
pub fn field_words(limit: Option<u64>) -> String {
    let Some(limit) = limit else {
        return String::new();
    };
    let words = format!("{:.3}", limit as f64 / GB);
    words.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// What the person typed, read against the limit set now and what the
/// account already stores.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Typed {
    /// The limit set now: nothing to send.
    Unchanged,
    /// A new limit, in bytes.
    Set(u64),
    /// Not a limit engram would take, in plain words.
    Refused(String),
}

pub fn typed(words: &str, limit: Option<u64>, used: Option<u64>, maximum: Option<u64>) -> Typed {
    let Some(bytes) = bytes(words) else {
        return Typed::Refused(NOT_A_NUMBER.into());
    };
    // The field shows the limit to a thousandth of a GB, so its own words can
    // stand for a few bytes more or less than the limit they were made from.
    if Some(bytes) == limit || limit.is_some() && Some(bytes) == self::bytes(&field_words(limit)) {
        return Typed::Unchanged;
    }
    if used.is_some_and(|used| bytes < used) {
        return Typed::Refused(below_used(used));
    }
    if let Some(maximum) = maximum.filter(|&maximum| bytes > maximum) {
        return Typed::Refused(account_ceiling(maximum));
    }
    Typed::Set(bytes)
}

pub fn account_ceiling(maximum: u64) -> String {
    format!("At most {} GB for one account.", field_words(Some(maximum)))
}

/// The bytes `words` name in GB, or none when they aren't a number a limit
/// can be.
fn bytes(words: &str) -> Option<u64> {
    let words = crate::typed_number::normalize(words)?;
    let digits = !words.is_empty()
        && words.chars().all(|c| c.is_ascii_digit() || c == '.')
        && words.chars().filter(|&c| c == '.').count() <= 1;
    let gb = digits.then(|| words.parse::<f64>().ok()).flatten()?;
    let bytes = (gb * GB).round();
    (bytes.is_finite() && bytes < u64::MAX as f64).then_some(bytes as u64)
}

/// Whether a new limit is lower than the one set now, so engram asks this
/// computer's check before it answers.
pub fn lowers(bytes: u64, limit: Option<u64>) -> bool {
    limit.is_some_and(|limit| bytes < limit)
}

/// A limit lower than what the account already stores.
pub fn below_used(used: Option<u64>) -> String {
    match used {
        Some(used) => format!(
            "You already store {}, so the limit can\u{2019}t be lower than that.",
            size(used)
        ),
        None => "The limit can\u{2019}t be lower than what you already store.".into(),
    }
}

/// A limit engram refused, or whose answer was lost, in plain words.
/// `used` is what the place last read the account to store, for a refusal
/// that doesn't name it.
pub fn failure(failure: &Failure, used: Option<u64>) -> String {
    match failure.refusal() {
        Some(refusal) if refusal.code == "quota_below_used" => {
            below_used(refusal.used_bytes().or(used))
        }
        Some(refusal)
            if refusal.code == "quota_above_account_limit"
                && !refusal.message.trim().is_empty() =>
        {
            refusal.message.clone()
        }
        _ => jobs::failure(Action::Limit, failure),
    }
}
