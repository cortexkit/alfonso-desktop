use std::borrow::Cow;

use super::rows::can_set_plan;
use crate::panes::spending::money::dollars;
use crate::wire::connectors::Connector;
use crate::wire::plans::{PlanPrice, PricedPlan};

pub const NO_PLANS: &str = "No plans are listed for this provider";
pub const LET_VAULT_FIND_PLAN: &str = "Let the vault find it";
/// Shown in place of the plans while Model Catalog has withdrawn its list.
pub const WITHDRAWN: &str = "CortexKit no longer trusts its list of AI models and prices. You can choose a plan when it has a verified list again.";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PriceRead<'a> {
    /// `None` means the provider's price list has never answered successfully.
    pub last_good: Option<&'a [PricedPlan]>,
    /// The latest reachability sentence, cleared when a new read begins.
    pub failure: Option<&'a str>,
    /// Whether the last read to end confirmed these prices. Prices kept
    /// through a failed read still show, but no plan is saved from them.
    pub confirmed: bool,
    /// Model Catalog no longer trusts its list, so there are no prices.
    pub withdrawn: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanPicker<'a> {
    pub plans: Vec<&'a PricedPlan>,
    pub empty: Option<&'static str>,
    pub failure: Option<&'a str>,
    pub clear: Option<&'static str>,
    /// Whether one of `plans` may be saved now.
    pub can_set: bool,
    /// The sentence that stands in place of the plans, and of every other
    /// word and choice here, while the list is withdrawn.
    pub withdrawn: Option<&'static str>,
}

/// The plan's published name. Some tiers have none (OpenAI publishes no
/// name for its Pro 100, Pro 200 and Pro 500 tiers), so the provider and the
/// price name them instead: "OpenAI, $100 a month". The tier ID is the last
/// fallback, for a row whose price can't be read.
pub fn plan_name(plan: &PricedPlan) -> Cow<'_, str> {
    if let Some(name) = plan.name.as_deref() {
        return Cow::Borrowed(name);
    }
    let Some(price) = plan.price.as_ref().and_then(price_words) else {
        return Cow::Borrowed(&plan.tier);
    };
    match plan
        .provider_name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
    {
        Some(provider) => Cow::Owned(format!("{provider}, {price}")),
        None => Cow::Owned(price),
    }
}

/// A price as the picker writes it: "$100 a month", or "EUR 100 a month"
/// for a currency other than US dollars. `None` when the amount or period
/// can't be written.
fn price_words(price: &PlanPrice) -> Option<String> {
    let period = price.period.trim();
    let currency = price.currency.trim();
    if period.is_empty() || currency.is_empty() {
        return None;
    }
    let scale = 10u64.checked_pow(price.exponent)?;
    let (whole, part) = (price.minor_units / scale, price.minor_units % scale);
    // US dollars use the Spending page's "$1,234.50" when the price is whole
    // cents, without ".00" on a whole-dollar price.
    let cents = if price.exponent <= 2 {
        price.minor_units.checked_mul(10u64.pow(2 - price.exponent))
    } else {
        let per_cent = 10u64.pow(price.exponent - 2);
        price
            .minor_units
            .is_multiple_of(per_cent)
            .then(|| price.minor_units / per_cent)
    };
    if let Some(cents) = cents.filter(|_| currency == "USD") {
        let amount = dollars(cents);
        let amount = amount.strip_suffix(".00").unwrap_or(&amount);
        return Some(format!("{amount} a {period}"));
    }
    let amount = if part == 0 {
        whole.to_string()
    } else {
        format!("{whole}.{part:0width$}", width = price.exponent as usize)
    };
    Some(format!("{currency} {amount} a {period}"))
}

/// The row uses the vault's reviewed name, not a price-list name or tier ID.
pub fn plan_label(row: &Connector) -> Option<&str> {
    row.plan
        .as_ref()?
        .name
        .as_deref()
        .filter(|name| !name.trim().is_empty())
}

pub fn plan_picker<'a>(row: &Connector, prices: PriceRead<'a>) -> Option<PlanPicker<'a>> {
    let id = row
        .fusiform_provider_id
        .as_ref()
        .filter(|_| can_set_plan(row))?;
    if prices.withdrawn {
        return Some(PlanPicker {
            plans: Vec::new(),
            empty: None,
            failure: None,
            clear: None,
            can_set: false,
            withdrawn: Some(WITHDRAWN),
        });
    }
    let plans: Vec<_> = prices
        .last_good
        .unwrap_or_default()
        .iter()
        .filter(|choice| &choice.provider_id == id)
        .collect();
    let empty = (prices.last_good.is_some() && plans.is_empty()).then_some(NO_PLANS);
    let clear = row
        .plan
        .as_ref()
        .is_some_and(|plan| plan.source == "operator")
        .then_some(LET_VAULT_FIND_PLAN);
    Some(PlanPicker {
        plans,
        empty,
        failure: prices.failure,
        clear,
        can_set: prices.confirmed,
        withdrawn: None,
    })
}
