//! What a preferred account order says about itself: the caption its entry
//! row and its summary share, what the list does under the account
//! selection strategy that applies at its level, and the note under the
//! direction setting while that strategy pays no heed to direction.
//!
//! The caption shows wherever the order is routing's, read-only or not.
//! What the list does and the direction note show only on the Routing
//! page: a module that merely declares routing may not be the one that
//! routes, so nothing in its settings says how accounts are chosen.

use serde_json::Value;

use super::{OrderRule, OrderView, Role, Stored, order_rule};
use crate::panes::settings::editing::{Draft, known_field};
use crate::wire::settings::Schema;

/// Joins the parts of a caption.
const SEPARATOR: &str = " \u{b7} ";

/// An order set to an empty list, or not set where nothing else applies:
/// routing prefers no account over another.
pub const NO_PREFERENCE: &str = "No preference";
/// After [`NO_PREFERENCE`]: the order every provider follows isn't set, so
/// its default applies.
pub const DEFAULT: &str = "Default";
/// Before what the order every provider follows holds: a provider without
/// its own order follows that one.
pub const USE_DEFAULT: &str = "Use default";
/// After what a provider's own order holds: it applies instead of the order
/// every provider follows.
pub const OVERRIDES_DEFAULT: &str = "Overrides default";
/// An order that isn't a list of account ids, or that holds an item still
/// being typed or still waiting for its value.
pub const UNREADABLE: &str = "Unreadable";

/// The caption of the order `view` shows, as its entry row and its summary
/// both read it.
pub fn caption(view: &OrderView) -> String {
    let joined = |first: &str, second: &str| format!("{first}{SEPARATOR}{second}");
    match (&view.inherited, holds(&view.own)) {
        (None, None) => joined(NO_PREFERENCE, DEFAULT),
        (None, Some(own)) => own,
        // An unset default prefers no account, as an empty one does.
        (Some(inherited), None) => joined(
            USE_DEFAULT,
            &holds(inherited).unwrap_or_else(|| NO_PREFERENCE.to_owned()),
        ),
        (Some(_), Some(own)) => joined(&own, OVERRIDES_DEFAULT),
    }
}

/// The caption of the order at `path` in a module of `role`, with
/// `value_of` and `draft` as [`OrderView::of`] takes them. None where the
/// order isn't routing's, so its row reads as any other list's, and for
/// any other setting.
pub fn order_caption(
    role: Role,
    path: &str,
    value_of: &dyn Fn(&str) -> Option<Value>,
    draft: Option<&Draft>,
) -> Option<String> {
    if order_rule(role, path) == OrderRule::Generic {
        return None;
    }
    OrderView::of(path, value_of, draft).map(|view| caption(&view))
}

/// What a list holds on its own; None while it isn't set.
fn holds(stored: &Stored) -> Option<String> {
    Some(match stored {
        Stored::Unset => return None,
        Stored::Ids(ids) => match ids.len() {
            0 => NO_PREFERENCE.to_owned(),
            1 => "1 account".to_owned(),
            n => format!("{n} accounts"),
        },
        Stored::Unreadable => UNREADABLE.to_owned(),
    })
}

/// How routing picks an account for a provider (`strategy`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strategy {
    /// `sticky`: conversations keep their account, and new ones go to the
    /// account whose unused quota would expire first.
    Sticky,
    /// `hybrid`: conversations keep their account, and new ones go to the
    /// account with the fewest runs in progress.
    Hybrid,
    /// `round_robin`: every run goes to the account with the fewest runs in
    /// progress.
    RoundRobin,
    /// `ordered`: accounts are tried by their place in the order.
    Ordered,
}

impl Strategy {
    /// The strategy `value` names, byte for byte; None for any other value.
    fn of(value: &Value) -> Option<Self> {
        Some(match value.as_str()? {
            "sticky" => Self::Sticky,
            "hybrid" => Self::Hybrid,
            "round_robin" => Self::RoundRobin,
            "ordered" => Self::Ordered,
            _ => return None,
        })
    }
}

/// Which end of the order routing reads first (`ordered`). It never
/// reverses the stored ids, the rows shown or their numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    /// `main-first`: from the top of the order down.
    MainFirst,
    /// `fallback-first`: from the bottom of the order up.
    FallbackFirst,
}

impl Direction {
    /// The direction `value` names, byte for byte; None for any other
    /// value.
    fn of(value: &Value) -> Option<Self> {
        Some(match value.as_str()? {
            "main-first" => Self::MainFirst,
            "fallback-first" => Self::FallbackFirst,
            _ => return None,
        })
    }
}

/// The account settings every provider follows unless it sets its own.
const ACCOUNTS: &str = "/accounts";

/// The account selection that applies at one level: None for a strategy or
/// a direction that isn't known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    pub strategy: Option<Strategy>,
    pub direction: Option<Direction>,
}

impl Selection {
    /// The selection that applies where the account setting at `path`
    /// stands (`/accounts/<name>` or `/providers/<id>/accounts/<name>`),
    /// with `value_of` giving each setting's value at the level shown, the
    /// person's changes counted. None for any other setting.
    ///
    /// Strategy and direction each resolve on their own: a provider's own
    /// setting, else the one every provider follows, as Routing's schema
    /// declares a provider's to inherit. A value that is set but isn't one
    /// this app knows is unknown, and nothing behind it is read instead.
    /// With neither set, the strategy is the default the schema declares
    /// for every provider, unknown when it declares none, and the
    /// direction is main-first.
    pub fn at(
        schema: &Schema,
        path: &str,
        value_of: &dyn Fn(&str) -> Option<Value>,
    ) -> Option<Self> {
        let (level, _) = account_setting(path)?;
        let applying = |name: &str| {
            let own = value_of(&format!("{level}/{name}"));
            if own.is_some() || level == ACCOUNTS {
                return own;
            }
            value_of(&format!("{ACCOUNTS}/{name}"))
        };
        let strategy = match applying("strategy") {
            Some(value) => Strategy::of(&value),
            None => known_field(schema, "/accounts/strategy")
                .and_then(|field| field.default.as_ref())
                .and_then(Strategy::of),
        };
        let direction = match applying("ordered") {
            Some(value) => Direction::of(&value),
            None => Some(Direction::MainFirst),
        };
        Some(Self {
            strategy,
            direction,
        })
    }

    /// What the order does under this selection. Sticky reads the same
    /// whichever the direction, as it pays direction no heed. An unknown
    /// strategy, or an unknown direction under a strategy that heeds it,
    /// claims nothing about how accounts are ranked.
    /// Before the first Routing reply, only the order for new chats is known.
    pub fn about(self, ordered_keeps_account: Option<bool>) -> &'static str {
        use Direction::{FallbackFirst, MainFirst};
        use Strategy::{Hybrid, Ordered, RoundRobin, Sticky};
        match (self.strategy, self.direction) {
            (Some(Sticky), _) => STICKY,
            (Some(Hybrid), Some(MainFirst)) => HYBRID,
            (Some(Hybrid), Some(FallbackFirst)) => HYBRID_BOTTOM_UP,
            (Some(RoundRobin), Some(MainFirst)) => ROUND_ROBIN,
            (Some(RoundRobin), Some(FallbackFirst)) => ROUND_ROBIN_BOTTOM_UP,
            (Some(Ordered), Some(MainFirst)) => match ordered_keeps_account {
                Some(true) => KEEP_ORDERED,
                Some(false) => ORDERED,
                None => "New chats use the first available account in this list.",
            },
            (Some(Ordered), Some(FallbackFirst)) => match ordered_keeps_account {
                Some(true) => KEEP_ORDERED_BOTTOM_UP,
                Some(false) => ORDERED_BOTTOM_UP,
                None => "New chats use the last available account in this list.",
            },
            _ => UNKNOWN,
        }
    }

    /// The note under the direction setting: [`DIRECTION_IGNORED`] while
    /// the strategy is sticky, whether the direction is known or not.
    pub fn direction_note(self) -> Option<&'static str> {
        (self.strategy == Some(Strategy::Sticky)).then_some(DIRECTION_IGNORED)
    }
}

/// What the order at `path` does under the selection that applies at its
/// level, shown below its entry row and on its page instead of the
/// schema's description. Only on the Routing page; None elsewhere and for
/// any other setting.
pub fn order_about(
    role: Role,
    schema: &Schema,
    path: &str,
    ordered_keeps_account: Option<bool>,
    value_of: &dyn Fn(&str) -> Option<Value>,
) -> Option<&'static str> {
    if order_rule(role, path) != OrderRule::Picker {
        return None;
    }
    Selection::at(schema, path, value_of).map(|selection| selection.about(ordered_keeps_account))
}

/// The note under the direction setting at `path` (`/accounts/ordered`,
/// or a provider's own) while the strategy that applies at its level is
/// sticky. Only on the Routing page; None elsewhere and for any other
/// setting.
pub fn direction_note(
    role: Role,
    schema: &Schema,
    path: &str,
    value_of: &dyn Fn(&str) -> Option<Value>,
) -> Option<&'static str> {
    if !role.page() || account_setting(path).map(|(_, name)| name) != Some("ordered") {
        return None;
    }
    Selection::at(schema, path, value_of)?.direction_note()
}

/// The level of the account setting at `path` (`/accounts`, or
/// `/providers/<id>/accounts` with the id as the pointer escapes it) and
/// the setting's name there.
fn account_setting(path: &str) -> Option<(&str, &str)> {
    let (level, name) = path.rsplit_once('/')?;
    (level == ACCOUNTS || super::provider_segment(level).is_some()).then_some((level, name))
}

pub const STICKY: &str = "For new conversations, routing prefers accounts whose unused quota would expire first. This list breaks ties. Changing the order won’t move existing conversations.";
pub const HYBRID: &str = "For new conversations, routing prefers accounts with fewer runs in progress. This list breaks ties.";
pub const HYBRID_BOTTOM_UP: &str = "For new conversations, routing prefers accounts with fewer runs in progress. This list breaks ties. Routing reads this list from the bottom up.";
pub const ROUND_ROBIN: &str =
    "For each run, routing prefers accounts with fewer runs in progress. This list breaks ties.";
pub const ROUND_ROBIN_BOTTOM_UP: &str = "For each run, routing prefers accounts with fewer runs in progress. This list breaks ties. Routing reads this list from the bottom up.";
pub const KEEP_ORDERED: &str = "New chats use the first available account in this list. Existing chats keep their account while it’s available, even if you change the order.";
pub const KEEP_ORDERED_BOTTOM_UP: &str = "New chats use the last available account in this list. Existing chats keep their account while it’s available, even if you change the order.";
pub const ORDERED: &str = "For each new turn, routing uses the first account in this list that is available. A changed order also counts in existing chats, from their next turn on.";
pub const ORDERED_BOTTOM_UP: &str = "For each new turn, routing uses the last account in this list that is available. A changed order also counts in existing chats, from their next turn on.";
/// What the order does while the strategy, or the direction a strategy
/// heeds, isn't known: no claim about direction or ranking.
pub const UNKNOWN: &str = "Account selection determines how this list is used.";
/// The note under the direction setting while the strategy is sticky.
pub const DIRECTION_IGNORED: &str = "Direction does not affect this selection method.";

#[cfg(test)]
mod tests;
