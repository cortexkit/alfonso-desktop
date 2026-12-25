//! The words for work a spending limit stopped, agreed with the phone: a
//! run paused in its chat, a delegated worker paused the same way, and
//! Voice and Media refusing a voice message or ending dictation, which
//! can't pause.

use crate::clock::Zone;
use crate::money;
use serde::Deserialize;

/// A limit on spending that stopped or paused work.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct SpendLimit {
    /// Scope and period are open strings so new values stay distinct.
    pub scope: String,
    /// Unscoped limits do not name a project or agent.
    #[serde(default)]
    pub id: Option<String>,
    pub period: String,
    pub limit_nanos: u64,
    pub spent_nanos: u64,
    pub resets_at_ms: i64,
}

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

/// What a delegated worker's row says while a spending limit holds it.
pub const WORKER_STATE: &str = "Paused: spending limit";

/// A voice message Voice and Media wouldn't turn into text.
pub const VOICE_MESSAGE: &str = "Not turned into text: a spending limit was reached.";

/// The same, while an approval card for the limit is open.
pub const VOICE_MESSAGE_CARD: &str =
    "Not turned into text: a spending limit was reached. Approve the card, then try again.";

/// Dictation Voice and Media ended at a limit; what was heard stays.
pub const DICTATION: &str = "Dictation stopped: a spending limit was reached.";

/// What dictation that Voice and Media ended says, from its ending's
/// failure code: none for any failure but a spending limit.
pub fn dictation_ended(code: &str) -> Option<&'static str> {
    (code == "spend_limit_reached").then_some(DICTATION)
}

/// What any limit this app can't name says.
const UNNAMED: &str = "Paused: a spending limit was reached.";

fn period(limit: &SpendLimit) -> Option<(&'static str, &'static str)> {
    match limit.period.as_str() {
        "day" => Some(("daily", "today")),
        "month" => Some(("monthly", "this month")),
        _ => None,
    }
}

/// Who reached which limit.
fn reached(limit: &SpendLimit) -> String {
    let Some((adjective, _)) = period(limit) else {
        return UNNAMED.into();
    };
    let amount = money::of_nanos(limit.limit_nanos);
    match limit.scope.as_str() {
        "alfonso" => format!("Paused: the Fonso reached its {amount} {adjective} spending limit."),
        "project" => {
            format!("Paused: the project reached its {amount} {adjective} spending limit.")
        }
        "sign_in" => format!(
            "Paused: the Fonso\u{2019}s sign-in reached its {amount} {adjective} spending limit."
        ),
        "overall" => format!("Paused: your {amount} {adjective} spending limit is reached."),
        _ => UNNAMED.into(),
    }
}

/// What was spent, only when it differs from the limit in whole cents.
fn spent(limit: &SpendLimit) -> Option<String> {
    let (_, when) = period(limit)?;
    matches!(
        limit.scope.as_str(),
        "alfonso" | "project" | "sign_in" | "overall"
    )
    .then_some(())?;
    (money::cents(limit.spent_nanos) != money::cents(limit.limit_nanos))
        .then(|| format!("{} spent {when}.", money::of_nanos(limit.spent_nanos)))
}

/// When the limit resets, as the usage-limit line says it: "in 2 h 14 min,
/// at 00:00", "in 3 days, on Fri at 00:00".
fn resets_in(resets_at: i64, now: i64, zone: Zone) -> Option<Result<String, String>> {
    let at = zone.at(resets_at)?;
    let left = resets_at.saturating_sub(now);
    let clock = || crate::clock::clock(resets_at, zone);
    let day = || at.format("%a");
    Some(match left {
        ..=0 if zone.at(now)?.date_naive() == at.date_naive() => Err(format!("at {}", clock())),
        ..=0 => Err(format!("on {} at {}", day(), clock())),
        1..MINUTE => Ok("in under a minute".into()),
        MINUTE..HOUR => Ok(format!("in {} min", left / MINUTE)),
        HOUR..DAY => {
            let hours = left / HOUR;
            let minutes = left % HOUR / MINUTE;
            if minutes == 0 {
                Ok(format!("in {hours} h, at {}", clock()))
            } else {
                Ok(format!("in {hours} h {minutes} min, at {}", clock()))
            }
        }
        _ => {
            let days = left / DAY;
            let unit = if days == 1 { "day" } else { "days" };
            Ok(format!("in {days} {unit}, on {} at {}", day(), clock()))
        }
    })
}

/// When the work goes on: when the limit resets, or when the person
/// approves the card that is open for it.
fn goes_on(limit: &SpendLimit, card: bool, now: i64, zone: Zone) -> Option<String> {
    Some(match resets_in(limit.resets_at_ms, now, zone)? {
        Ok(span) if card => {
            format!("It goes on when you approve the card, or when the limit resets {span}.")
        }
        Ok(span) => format!("It goes on when the limit resets {span}."),
        Err(at) => format!("The limit reset {at}."),
    })
}

/// The sentences for work paused at `limit`: who reached which limit, what
/// was spent when it differs, and when it goes on. `card` says an approval
/// card for it is open.
pub fn paused(limit: &SpendLimit, card: bool, now: i64, zone: Zone) -> String {
    let mut words = reached(limit);
    for sentence in [spent(limit), goes_on(limit, card, now, zone)]
        .into_iter()
        .flatten()
    {
        words.push(' ');
        words.push_str(&sentence);
    }
    words
}

/// When the words of [`paused`] next change: at the next whole minute of
/// the countdown, or at the reset itself in its last minute.
pub fn next_change(limit: &SpendLimit, now: i64, zone: Zone) -> Option<i64> {
    zone.at(limit.resets_at_ms)?;
    let left = limit.resets_at_ms.saturating_sub(now);
    match left {
        ..=0 => None,
        1..MINUTE => Some(limit.resets_at_ms),
        // Whole minutes round down, so the shown span drops just after the
        // remaining time crosses a whole minute.
        _ => Some(now.saturating_add(left % MINUTE + 1)),
    }
}
