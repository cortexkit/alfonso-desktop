//! The cost and deduced cost cells of the Runs table, and the note under
//! its totals.
//!
//! A cell says what Spending Tracker served for that figure and nothing
//! more. "No calls yet", a plan's cover, a recorded zero and no price at all
//! are different cases and read differently. Pricing counts come only from
//! the scope that served them, never from a larger or smaller one, and list
//! value never stands in for a price. Every currency keeps its own line, in
//! the service's order, and nothing is converted or added up here.

use crate::model::{money, number};
use crate::wire::analytics::report::Deduced;
use crate::wire::runs::Item;
use crate::wire::runs::v2::{Figures, GroupFigures, Money, Totals};

/// What a cell shows when the figure isn't available.
pub const DASH: &str = "\u{2014}";

/// Said with a recorded charge in another currency than dollars: the
/// deduced cost is worked out in dollars only and no amount is converted.
pub const NOT_IN_USD_ESTIMATE: &str = "Not included in USD estimate. No currency conversion.";

/// Said beneath the money when some of the figure's measurements have no
/// price yet or none at all, so the money is only what is known so far.
pub const KNOWN_COST: &str = "Known cost";

/// Said under the totals when the service gave no coverage count, or one
/// this app can't read: the totals then can't be called complete.
pub const SOME_UNAVAILABLE: &str = "Some figures are unavailable.";

/// Between the parts of the note under the totals. The parts are kept
/// apart so a narrow table can wrap between them.
pub const NOTE_SEPARATOR: &str = " \u{b7} ";

/// How many of a figure's measurements still wait for a price and how many
/// have none. Only a scope that supplies these counts has them: the totals,
/// and a detail once every page of its items is loaded.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pricing {
    pub pending: u64,
    pub unpriced: u64,
}

impl Pricing {
    fn gaps(self) -> bool {
        self.pending > 0 || self.unpriced > 0
    }
}

/// What the cost column says for one figure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cost {
    /// The execution has made no calls at all.
    NoCallsYet,
    /// The execution made calls, but none in the chosen dates.
    NoCallsInRange,
    /// Every call was covered by a plan and nothing was charged.
    Plan,
    /// The recorded charges, zero included, one line per currency.
    Charged {
        amounts: Vec<Money>,
        /// Some measurements wait for a price or have none, or a charge
        /// contradicts the figure's own counts: the money is only what is
        /// known.
        known_only: bool,
        /// What the charge contradicts, when anything does. The money is
        /// kept and the figure is marked incomplete.
        contradiction: Option<Contradiction>,
    },
    /// No charge, and some measurements have no price.
    Unpriced,
    /// No charge yet, and some measurements wait for a price.
    Pricing,
    /// No charge, and a plan covered only some of the calls.
    PartlyCovered,
    /// Nothing the service gave says what this cost.
    Unavailable,
}

/// What a nonzero charge contradicts. It is shown all the same: a charge is
/// never hidden behind words that say there was none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Contradiction {
    /// A plan covered every call.
    Plan,
    /// The execution says it made no calls, or none in the chosen dates.
    /// There is still no deduced cost to show.
    NoCalls,
}

/// One line of a cost cell, with what it leaves out when it says so.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub words: String,
    pub note: Option<&'static str>,
}

impl Line {
    fn plain(words: &str) -> Self {
        Line {
            words: words.into(),
            note: None,
        }
    }
}

impl Cost {
    /// The cell's lines: the money in each currency, or the words in its
    /// place.
    pub fn lines(&self) -> Vec<Line> {
        match self {
            Cost::NoCallsYet => vec![Line::plain("No calls yet")],
            Cost::NoCallsInRange => vec![Line::plain("No calls in range")],
            Cost::Plan => vec![Line::plain("Plan")],
            Cost::Charged { amounts, .. } => amounts
                .iter()
                .map(|amount| Line {
                    words: money(&amount.currency, amount.nanos),
                    note: (amount.currency != "USD").then_some(NOT_IN_USD_ESTIMATE),
                })
                .collect(),
            Cost::Unpriced => vec![Line::plain("Unpriced")],
            Cost::Pricing => vec![Line::plain("Pricing\u{2026}")],
            Cost::PartlyCovered => vec![Line::plain("Partly covered")],
            Cost::Unavailable => vec![Line::plain(DASH)],
        }
    }

    /// The line beneath the money, when the money is only what is known.
    pub fn beneath(&self) -> Option<&'static str> {
        match self {
            Cost::Charged {
                known_only: true, ..
            } => Some(KNOWN_COST),
            _ => None,
        }
    }

    /// Whether the figure contradicts itself, which marks the data
    /// incomplete.
    pub fn incomplete(&self) -> bool {
        matches!(
            self,
            Cost::Charged {
                contradiction: Some(_),
                ..
            }
        )
    }

    /// Whether the deduced cost beside it is shown: not for an execution
    /// with no calls to deduce a cost from, even when it was charged.
    fn has_calls(&self) -> bool {
        !matches!(
            self,
            Cost::NoCallsYet
                | Cost::NoCallsInRange
                | Cost::Charged {
                    contradiction: Some(Contradiction::NoCalls),
                    ..
                }
        )
    }

    /// The amounts and their currency notes. A totals row gives the
    /// qualification about incomplete pricing in its own heading.
    pub fn spoken_value(&self) -> String {
        self.lines()
            .into_iter()
            .map(|line| match line.note {
                Some(note) => format!("{}. {note}", line.words),
                None => line.words,
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// The standalone cell, including its qualification when present.
    pub fn spoken(&self) -> String {
        let value = self.spoken_value();
        match self.beneath() {
            Some(note) => format!("{value}, {note}"),
            None => value,
        }
    }
}

/// The figure's own counts, the rules' only input.
struct Scope<'a> {
    /// `None` when the scope gives no call count to measure cover against.
    calls: Option<u64>,
    covered: u64,
    cost: &'a [Money],
    pricing: Option<Pricing>,
}

/// The rules after the execution's own call counts, in order: a plan's
/// whole cover, then the money, then why there is none.
fn ordered(scope: Scope) -> Cost {
    let nonzero = scope.cost.iter().any(|amount| amount.nanos != 0);
    let gaps = scope.pricing.is_some_and(Pricing::gaps);
    let whole_cover = scope
        .calls
        .is_some_and(|calls| calls > 0 && scope.covered == calls);
    if whole_cover && !nonzero && !gaps {
        return Cost::Plan;
    }
    if !scope.cost.is_empty() {
        let contradicts_plan = whole_cover && nonzero;
        return Cost::Charged {
            amounts: scope.cost.to_vec(),
            known_only: gaps || contradicts_plan,
            contradiction: contradicts_plan.then_some(Contradiction::Plan),
        };
    }
    let pricing = scope.pricing.unwrap_or_default();
    let part_cover = scope
        .calls
        .is_some_and(|calls| scope.covered > 0 && scope.covered < calls);
    if pricing.unpriced > 0 {
        Cost::Unpriced
    } else if pricing.pending > 0 {
        Cost::Pricing
    } else if part_cover {
        Cost::PartlyCovered
    } else {
        Cost::Unavailable
    }
}

/// The cost of an execution, or of one of its models, over `part` of it:
/// its calls in the chosen dates, or all of them. `whole` tells calls
/// outside the dates from no calls at all. `no_calls` is the execution's
/// own flag, which reads the same over any part. `pricing` is given only
/// where it counts exactly `part`'s measurements. A nonzero charge in
/// `part` beside either no-calls case is shown, in the service's order, as
/// a known part of a figure that contradicts itself.
pub fn figure(
    no_calls: bool,
    part: Option<&Figures>,
    whole: &Figures,
    pricing: Option<Pricing>,
) -> Cost {
    // A missing range is not the whole run's figures.
    let Some(part) = part else {
        return if no_calls {
            Cost::NoCallsYet
        } else {
            Cost::Unavailable
        };
    };
    let without_calls = if no_calls {
        Some(Cost::NoCallsYet)
    } else if part.calls == 0 && whole.calls > 0 {
        Some(Cost::NoCallsInRange)
    } else {
        None
    };
    if let Some(without_calls) = without_calls {
        if part.cost.iter().all(|amount| amount.nanos == 0) {
            return without_calls;
        }
        return Cost::Charged {
            amounts: part.cost.clone(),
            known_only: true,
            contradiction: Some(Contradiction::NoCalls),
        };
    }
    ordered(Scope {
        calls: Some(part.calls),
        covered: part.covered_by_plan_calls,
        cost: &part.cost,
        pricing,
    })
}

/// The pricing counts of a detail's items, once every page of them is
/// loaded and read: before then they count only some of the calls.
pub fn item_pricing(items: &[Item], complete: bool) -> Option<Pricing> {
    complete.then(|| {
        items.iter().fold(Pricing::default(), |sum, item| {
            let cost = item.cost();
            Pricing {
                pending: sum.pending + cost.pending_measurements,
                unpriced: sum.unpriced + cost.unpriced_measurements,
            }
        })
    })
}

/// The totals' cost: the calls the service counted for its coverage are
/// the ones a plan's cover is measured against.
pub fn totals(totals: &Totals) -> Cost {
    ordered(Scope {
        calls: totals.deduced_coverage.map(|coverage| coverage.calls),
        covered: totals.covered_by_plan_calls,
        cost: &totals.cost,
        pricing: Some(Pricing {
            pending: totals.pending_measurements,
            unpriced: totals.unpriced_measurements,
        }),
    })
}

/// The cost of calls outside any execution. These come with no plan or
/// pricing counts, so only the money they carry is said.
pub fn group(figures: &GroupFigures) -> Cost {
    if figures.cost.is_empty() {
        Cost::Unavailable
    } else {
        Cost::Charged {
            amounts: figures.cost.clone(),
            known_only: false,
            contradiction: None,
        }
    }
}

/// A deduced cost cell: an estimate, so "≈" before the money, and the days
/// whose fees are still to be spread beneath it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeducedCell {
    pub words: String,
    pub beneath: Option<String>,
}

impl DeducedCell {
    fn dash() -> Self {
        DeducedCell {
            words: DASH.into(),
            beneath: None,
        }
    }

    /// The cell as a screen reader says it.
    pub fn spoken(&self) -> String {
        let words = self.words.replace('\u{2248}', "about");
        match &self.beneath {
            Some(beneath) => format!("{words}, {beneath}"),
            None => words,
        }
    }
}

fn approximate(amount: &Money) -> String {
    format!("\u{2248} {}", money(&amount.currency, amount.nanos))
}

/// "1 day pending", "12 days pending": the days whose fees aren't spread yet.
pub fn pending(days: u64) -> String {
    counted(days, "day pending", "days pending")
}

/// The deduced cost beside `cost`, as served: a dash when there is none,
/// and for an execution with no calls in the cell's part.
pub fn deduced(cost: &Cost, deduced: Option<&Deduced>) -> DeducedCell {
    let Some(deduced) = deduced.filter(|_| cost.has_calls()) else {
        return DeducedCell::dash();
    };
    let beneath = match deduced.pending_days {
        0 => None,
        days => Some(pending(days)),
    };
    DeducedCell {
        words: approximate(&Money {
            currency: deduced.currency.clone(),
            nanos: deduced.nanos,
        }),
        beneath,
    }
}

/// A plan fee no call carried, as served: shown on its own, never added to
/// or taken from the deduced total.
pub fn fee(amount: &Money) -> DeducedCell {
    DeducedCell {
        words: approximate(amount),
        beneath: None,
    }
}

fn counted(n: u64, one: &str, many: &str) -> String {
    format!("{} {}", number(n as f64), if n == 1 { one } else { many })
}

/// What the totals leave out, in order: measurements awaiting prices,
/// unpriced measurements, and the calls the deduced cost covers. A count of
/// zero says nothing, and full coverage says nothing. A coverage the
/// service didn't give is never taken as complete. Joined with
/// [`NOTE_SEPARATOR`]; empty when the totals are complete.
pub fn totals_note(totals: &Totals) -> Vec<String> {
    let mut parts = Vec::new();
    if let Some(extra) = totals.paid_extras {
        parts.push(crate::analytics::credit::dollars(extra));
    }
    if totals.pending_measurements > 0 {
        parts.push(counted(
            totals.pending_measurements,
            "measurement awaiting prices",
            "measurements awaiting prices",
        ));
    }
    if totals.unpriced_measurements > 0 {
        parts.push(counted(
            totals.unpriced_measurements,
            "unpriced measurement",
            "unpriced measurements",
        ));
    }
    match totals.deduced_coverage {
        Some(coverage) if coverage.valued_calls == coverage.calls => {}
        Some(coverage) => parts.push(format!(
            "Deduced cost covers {} of {}",
            number(coverage.valued_calls as f64),
            counted(coverage.calls, "call", "calls")
        )),
        None => parts.push(SOME_UNAVAILABLE.into()),
    }
    parts
}
