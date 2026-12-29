//! Cost and remaining monthly allowance on an expanded API key. The amount
//! left comes from Spending Tracker, never from subtracting usage here.

use super::{BalanceState, Coordinator};
use crate::panes::spending::money::group_digits;
use crate::sign_ins::uses::{Section, sections};
use crate::wire::connectors::{
    Connector, Kind, State,
    cost::{Basis, Metadata, Source, Unit},
};
use crate::wire::spend_limits::{Sent, Status};

/// What a key's calls do to the spending limits while nobody has said how it
/// is paid. Spending Tracker leaves out the calls of such a key whose
/// provider it can't tell either.
const UNCOUNTED: &str =
    "Calls through this key don’t count toward your spending limits until you say how it is paid.";
/// The key's calls this month went to models of a provider Spending Tracker
/// knows the price of.
const COUNTED: &str = "Its calls count toward your spending limits at the provider’s public price until you say how it is paid.";
/// The key had no paid call this month, and which of the two happens depends
/// on the models it is used for. It is the longest of the three.
const NOT_USED: &str = "Until you say how this key is paid, calls to a known provider’s models count toward your spending limits at the public price.";

/// The sentence whose room a page keeps while Spending Tracker hasn't
/// answered, so that nothing below it moves once one of the three comes.
pub const UNSAID_ROOM: &str = NOT_USED;

/// What the calls of `key` do to the spending limits while nobody has said
/// how it is paid, going by what Spending Tracker counted this month. None
/// until it has answered.
pub fn unsaid(limits: Option<&Status>, key: &str) -> Option<&'static str> {
    let limits = limits?;
    let uncounted = matches!(&limits.unknown_payer, Sent::Read(listed)
        if listed.items.iter().any(|row| row.credential_id == key));
    if uncounted {
        return Some(UNCOUNTED);
    }
    let counted = limits
        .sign_in
        .as_ref()
        .and_then(|rows| rows.get(key))
        .is_some_and(|row| row.month.counted_nanos() > 0);
    Some(if counted { COUNTED } else { NOT_USED })
}

pub struct Row {
    pub basis: &'static str,
    /// Empty when there is nothing beside the basis.
    pub detail: String,
    pub warning: Option<String>,
    /// Nobody has said how the key is paid. The warning is then one of the
    /// sentences of [`unsaid`], for which the row keeps [`UNSAID_ROOM`].
    pub unsaid: bool,
}

/// A key can have a usage cost when at least one of its uses is metered.
/// A key for a service connection alone does not need a spending warning.
pub fn metered_use(row: &Connector) -> bool {
    row.kind == Kind::ApiKey
        && sections(row).into_iter().any(|section| {
            matches!(
                section,
                Section::AiModels | Section::Embeddings | Section::Search | Section::VoiceMedia
            )
        })
}

impl Coordinator {
    /// `limits` is Spending Tracker's last answer, none before the first.
    pub fn cost_row(
        &self,
        row: &Connector,
        limits: Option<&Status>,
        name: impl Fn(&str) -> Option<String>,
    ) -> Option<Row> {
        if row.kind != Kind::ApiKey
            || row.home_computer.is_some()
            || row.sync_conflict.is_some()
            || row.status.state == State::Damaged
            || !(matches!(row.cost, Metadata::Known { .. }) || metered_use(row))
        {
            return None;
        }
        let mut said = describe(&row.cost, self.balances.state_for(row), name);
        if said.unsaid {
            said.warning = unsaid(limits, &row.id).map(Into::into);
        }
        Some(said)
    }
}

fn describe(cost: &Metadata, balance: &BalanceState, name: impl Fn(&str) -> Option<String>) -> Row {
    let Metadata::Known {
        basis,
        source,
        allowance,
    } = cost
    else {
        return Row {
            basis: "Unknown",
            detail: String::new(),
            warning: None,
            // One this app can't read may be said already.
            unsaid: matches!(cost, Metadata::Unknown),
        };
    };
    let basis = match basis {
        Basis::MeteredApi => "Pay per use",
        Basis::SubscriptionIncluded => "Covered by a plan",
    };
    let Some(allowance) = allowance else {
        let detail = match source {
            Source::Override => "Set by you",
            Source::Method | Source::Plan => "Default",
        };
        return Row {
            basis,
            detail: detail.into(),
            warning: None,
            unsaid: false,
        };
    };
    let unit = allowance.unit();
    let total = amount(allowance.amount(), unit);
    let mut detail = format!("Free each month: {total}");
    let warning = match balance {
        BalanceState::Pending => None,
        BalanceState::Unavailable => {
            Some("Spending Tracker couldn’t check how much is left.".into())
        }
        BalanceState::UnitNotBilled => Some(format!(
            "This provider has no price per {}. Change the unit to count the allowance.",
            unit_name(unit)
        )),
        BalanceState::Active {
            left,
            computers_missing,
            ..
        } => {
            detail = format!("Free this month: {} of {total} left", amount(left, unit));
            match computers_missing.as_slice() {
                [] => None,
                ids => {
                    let mut labels: Vec<_> = ids
                        .iter()
                        .filter_map(|id| name(id).filter(|s| !s.trim().is_empty()))
                        .collect();
                    match ids.len() - labels.len() {
                        0 => (),
                        1 => labels.push("another computer".into()),
                        n => labels.push(format!("{n} other computers")),
                    }
                    Some(format!(
                        "Usage from {} is missing. The amount left may be lower.",
                        labels.join(", ")
                    ))
                }
            }
        }
    };
    Row {
        basis,
        detail,
        warning,
        unsaid: false,
    }
}

fn unit_name(unit: Unit) -> &'static str {
    match unit {
        Unit::Usd => "US dollar",
        Unit::Token => "token",
        Unit::Second => "second",
        Unit::Character => "character",
        Unit::Image => "image",
        Unit::Request => "request",
        Unit::Result => "result",
        Unit::Video => "video",
        Unit::Utf8Byte => "UTF-8 byte",
        Unit::Utf16Unit => "UTF-16 unit",
    }
}

pub fn amount(value: &str, unit: Unit) -> String {
    let (whole, part) = value.split_once('.').unwrap_or((value, ""));
    let digits = whole.trim_start_matches('0');
    let digits = if digits.is_empty() { "0" } else { digits };
    let grouped = group_digits(digits);
    if unit == Unit::Usd {
        // Show whole cents only. Rounding up could promise
        // more free usage than the service reports.
        return format!("${grouped}.{part:0<2.2}");
    }
    let plural = if digits == "1" { "" } else { "s" };
    format!("{grouped} {}{plural}", unit_name(unit))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::connectors::cost::Allowance;
    use crate::wire::spend_limits::status_reply;
    use serde_json::{Value, json};

    #[test]
    fn cost_row_requires_a_metered_use_or_a_cost_stated_by_the_vault() {
        let coordinator = Coordinator::new(super::super::tests::FIRST);
        let mut key = super::super::tests::key("key");
        key.cost = Metadata::Unknown;
        key.category = Some("communication".into());
        key.groups = vec!["connector".into()];
        let shown = |key: &Connector| coordinator.cost_row(key, None, |_| None);
        assert!(shown(&key).is_none());
        for use_group in [
            "llm-provider",
            "embedding-provider",
            "web-search",
            "media-provider",
        ] {
            key.groups.push(use_group.into());
            assert!(shown(&key).unwrap().unsaid, "{use_group}");
            key.groups.pop();
        }
        key.cost = Metadata::Known {
            basis: Basis::MeteredApi,
            source: Source::Method,
            allowance: None,
        };
        assert!(!shown(&key).unwrap().unsaid);
    }

    #[test]
    fn a_partial_balance_reports_missing_usage_and_does_not_round_up() {
        let cost = Metadata::Known {
            basis: Basis::MeteredApi,
            source: Source::Override,
            allowance: Some(Allowance::new("5", Unit::Usd).unwrap()),
        };
        let balance = BalanceState::Active {
            used: "1.20".into(),
            left: "3.809999999".into(),
            computers_missing: vec!["studio".into()],
        };
        let row = describe(&cost, &balance, |id| {
            assert_eq!(id, "studio");
            Some("Studio".into())
        });
        assert_eq!(row.basis, "Pay per use");
        assert_eq!(row.detail, "Free this month: $3.80 of $5.00 left");
        assert_eq!(
            row.warning.as_deref(),
            Some("Usage from Studio is missing. The amount left may be lower.")
        );
        for state in [BalanceState::Pending, BalanceState::Unavailable] {
            let row = describe(&cost, &state, |_| None);
            assert_eq!(row.detail, "Free each month: $5.00");
            assert_eq!(row.warning.is_some(), state == BalanceState::Unavailable);
        }
    }

    /// The status reply in `fixture`, with `month` as this month's spend of
    /// the sign-in or key `id`.
    fn status(fixture: &[u8], month: Option<(&str, Value)>) -> Status {
        let mut reply: Value = serde_json::from_slice(fixture).unwrap();
        if reply.get("reply").is_some() {
            reply = reply["reply"].take();
        }
        if let Some((id, amounts)) = month {
            let mut row = reply["result"]["overall"].clone();
            for (name, nanos) in amounts.as_object().unwrap() {
                row["month"][name] = nanos.clone();
            }
            reply["result"]["sign_in"][id] = row;
        }
        let (status, unreadable) = status_reply(&serde_json::to_vec(&reply).unwrap()).unwrap();
        assert_eq!(unreadable, [""; 0]);
        status
    }

    const UNPAID: &[u8] = fixture_bytes!("budget-unknown-payer-v1/one-key.json");
    const SPENT: &[u8] = fixture_bytes!("budget-owner-v1.2/status-day-one.reply.json");

    #[test]
    fn a_key_nobody_said_how_it_is_paid_says_what_its_calls_do_to_the_limits() {
        // The recorded reply lists this key with 12 calls no limit counts.
        assert_eq!(
            unsaid(Some(&status(UNPAID, None)), "apikey:nano-gpt"),
            Some(
                "Calls through this key don’t count toward your spending limits until you say how it is paid."
            )
        );
        // And this one has money counted for it this month.
        assert_eq!(
            unsaid(Some(&status(SPENT, None)), "example-sign-in"),
            Some(
                "Its calls count toward your spending limits at the provider’s public price until you say how it is paid."
            )
        );
        // A key in neither list had no paid call yet, whether or not the
        // reply lists other keys.
        for reply in [UNPAID, SPENT] {
            assert_eq!(
                unsaid(Some(&status(reply, None)), "apikey:openai:work"),
                Some(
                    "Until you say how this key is paid, calls to a known provider’s models count toward your spending limits at the public price."
                )
            );
        }
        assert_eq!(unsaid(None, "apikey:nano-gpt"), None);
    }

    #[test]
    fn a_limit_on_a_key_that_spent_nothing_is_no_count() {
        let key = "apikey:openai:work";
        let limit = json!({"limit_nanos": 5_000_000_000_u64});
        assert_eq!(
            unsaid(Some(&status(UNPAID, Some((key, limit)))), key),
            Some(NOT_USED)
        );
        // The key was used with a known provider's models and with others.
        let listed = "apikey:nano-gpt";
        let spent = json!({"priced_nanos": 1});
        assert_eq!(
            unsaid(Some(&status(UNPAID, Some((listed, spent.clone())))), listed),
            Some(UNCOUNTED)
        );
        assert_eq!(
            unsaid(Some(&status(UNPAID, Some((key, spent)))), key),
            Some(COUNTED)
        );
    }

    #[test]
    fn only_an_unsaid_cost_keeps_room_for_the_sentence() {
        let row = describe(&Metadata::Unknown, &BalanceState::Pending, |_| None);
        assert_eq!((row.basis, row.detail.as_str()), ("Unknown", ""));
        assert!(row.unsaid && row.warning.is_none());
        let row = describe(&Metadata::Unreadable, &BalanceState::Pending, |_| None);
        assert!(!row.unsaid && row.warning.is_none());
        let longest = |words: &str| words.chars().count() <= UNSAID_ROOM.chars().count();
        assert!([UNCOUNTED, COUNTED, NOT_USED].into_iter().all(longest));
    }

    #[test]
    fn whole_units_do_not_pass_through_floating_point_or_machine_size() {
        assert_eq!(amount("1000", Unit::Request), "1,000 requests");
        assert_eq!(amount("01", Unit::Image), "1 image");
        assert_eq!(
            amount("999999999999999999999", Unit::Token),
            "999,999,999,999,999,999,999 tokens"
        );
        assert_eq!(amount("000001.2", Unit::Usd), "$1.20");
    }
}
