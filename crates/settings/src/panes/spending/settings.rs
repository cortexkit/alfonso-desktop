//! Where the Spending page writes in the Spending Tracker's settings, all in
//! one place: `/spend_limits/…` in Astrocyte's user settings, dollars as JSON
//! numbers, a member left out for no limit. Every object takes only the
//! members named here.

use serde_json::{Map, Value};

use super::Scope;
use super::money;
use crate::panes::settings::editing::join;
use crate::wire::settings::{DraftKey, DraftPart, Edit, EditAction, Level};

/// The module whose settings hold the limits.
pub const MODULE: &str = "astrocyte";

/// The settings group that holds every limit. The Spending Tracker's own
/// Settings page leaves it out: the Spending page is its one place.
pub const ROOT: &str = "/spend_limits";

/// What happens at a limit: `"refuse"` (also when absent) or `"card"`.
pub const AT_LIMIT: &str = "/spend_limits/at_limit";

/// What paid work under a limit does while this computer can't sync with
/// the others: `"keep_going"` or `"stop"`.
pub const WHEN_UNREACHABLE: &str = "/spend_limits/when_unreachable";

/// The time zone whose midnight starts the day and the month, by its IANA
/// name. Without one, each computer counts in its own.
pub const TIME_ZONE: &str = "/spend_limits/time_zone";

/// A day's limit and a month's, in each limit's object.
pub const DAY: &str = "day_usd";
pub const MONTH: &str = "month_usd";

/// The limits live in this computer's own settings, never a workspace's or
/// a project's. The Spending page's edits are a draft of their own, apart
/// from the edits made on the Spending Tracker's own page.
pub fn key() -> DraftKey {
    DraftKey::new(MODULE, Level::User).with_part(DraftPart::SpendLimits)
}

/// The object that holds one row's limits.
pub fn object(scope: &Scope) -> String {
    match scope {
        Scope::Overall => format!("{ROOT}/overall"),
        Scope::EveryAlfonso => format!("{ROOT}/alfonso_default"),
        Scope::Alfonso(id) => join(&format!("{ROOT}/alfonso"), id),
        Scope::Project(id) => join(&format!("{ROOT}/project"), id),
        Scope::SignIn(id) => join(&format!("{ROOT}/sign_in"), id),
    }
}

/// The row a settings path belongs to, if it is a limit's object or inside
/// one.
pub fn scope_of(path: &str) -> Option<Scope> {
    let tail = path.strip_prefix(ROOT)?.strip_prefix('/')?;
    let mut parts = tail.split('/');
    let unescape = |token: &str| token.replace("~1", "/").replace("~0", "~");
    match parts.next()? {
        "overall" => Some(Scope::Overall),
        "alfonso_default" => Some(Scope::EveryAlfonso),
        "alfonso" => Some(Scope::Alfonso(unescape(parts.next()?))),
        "project" => Some(Scope::Project(unescape(parts.next()?))),
        "sign_in" => Some(Scope::SignIn(unescape(parts.next()?))),
        _ => None,
    }
}

/// A row's limits as its object holds them: the day's and the month's, in
/// cents, each absent for no limit.
pub fn limits_of(value: &Value) -> (Option<u64>, Option<u64>) {
    (
        value.get(DAY).and_then(money::cents_of_usd),
        value.get(MONTH).and_then(money::cents_of_usd),
    )
}

/// The object for a row's limits, with a member only for a limit set.
pub fn object_value(day: Option<u64>, month: Option<u64>) -> Value {
    let mut members = Map::new();
    if let Some(day) = day {
        members.insert(DAY.into(), money::usd(day));
    }
    if let Some(month) = month {
        members.insert(MONTH.into(), money::usd(month));
    }
    Value::Object(members)
}

/// What a row's settings become: its object with the limits set, or, with
/// none set, no object at all. For an Alfonso no object means it uses the
/// limit for every Alfonso; an empty object is never left behind.
pub fn action(day: Option<u64>, month: Option<u64>) -> EditAction {
    if day.is_none() && month.is_none() {
        EditAction::Remove
    } else {
        EditAction::Set(object_value(day, month))
    }
}

/// What happens at a limit, as the setting holds it.
pub fn at_limit_value(card: bool) -> Value {
    Value::from(if card { "card" } else { "refuse" })
}

/// The row a held edit changes, or none for the choice of what happens at
/// a limit and anything else.
pub fn changed_scope(edit: &Edit) -> Option<Scope> {
    (edit.module_id == MODULE).then(|| scope_of(&edit.path))?
}
