//! The Overview and Explore tabs' rules: which of Astrocyte's spend reports
//! they need, when each is read again, and how a report's rows become the
//! figures, stacked bars, ranked lists and tables they draw.
//!
//! Astrocyte serves rows per bucket and group key. Where a tab needs one
//! figure per group over the whole span, the rows are added up here; a row
//! counting a measurement whose quantity is unknown makes its sum a lower
//! bound, which the views say as "at least". A group key Astrocyte doesn't
//! know is its own series, "Not known", never dropped or merged.

use super::display::SpendView;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::Instant;

use crate::clock::Zone;
use crate::computer_labels::Machines;
use crate::phrases::capitalized;
use chrono::{DateTime, Days, NaiveDate, TimeZone};
use cortexkit_agent_identity::Presence;

use super::{
    Analytics, Notice, Page, PendingRead, Place, REREAD, RETRY_AFTER, ReadSession, ReadTicket,
    Span, Tab, Target, failure_words, read_or_notice,
};

mod retention;
use crate::wire::analytics::Failure;
use crate::wire::analytics::computers::{Computers, Coverage};
use crate::wire::analytics::first_recorded::Origin;
use crate::wire::analytics::report::{
    Amounts, ComputerReport, Grain, Grouping, IngestFreshness, Range, Report, Request,
    ScopedReport, Tokens, UNKNOWN_WORKER_REPOSITORY, reply_too_large,
};

/// A figure in words: tokens and calls short ("138m"), money as money, in
/// dollars when Astrocyte valued it, and an estimate marked "≈".
pub fn figure(metric: Metric, value: f64, currency: &str) -> String {
    if !metric.money() {
        return crate::model::tokens(value);
    }
    let currency = if metric.valued() { "USD" } else { currency };
    let money = crate::model::money(currency, (value * 1e9).round() as i64);
    if metric.estimate() {
        format!("\u{2248} {money}")
    } else {
        money
    }
}

/// [`figure`] as a screen reader says it: "about" for "≈", "at least" for "≥".
fn spoken(words: &str) -> String {
    words.replace('\u{2248}', "about").replace('≥', "at least")
}

/// What a figure Astrocyte hasn't valued yet says in its place.
const NOT_VALUED: &str = "Not yet valued";

/// A sum of figures in words, as every list and total says it: "≥" before a
/// lower bound, in place of the "≈" it would have, the minus of a saving that
/// was a loss, and words in place of a figure that isn't valued yet.
fn worded(figures: &Figures, metric: Metric, currency: &str) -> String {
    match figures.amount(metric, currency) {
        Some(amount) => {
            let words = figure(metric, amount, currency);
            if figures.bound(metric) {
                format!("≥ {}", words.trim_start_matches("\u{2248} "))
            } else {
                words
            }
        }
        None => NOT_VALUED.into(),
    }
}

/// A runner by its plain name, as the person knows it.
fn runner_name(runner: &str) -> String {
    crate::module_names::label(runner).into()
}

/// What the fleet calls the ids Astrocyte keys attribution splits by:
/// Alfonsos, projects and workspaces. An id neither the fleet nor the list of
/// projects has, such as a deleted project's, shows as itself.
#[derive(Default)]
pub struct Names {
    // The Runs tab names its rows and filter choices by the same ids.
    pub(super) alfonsos: HashMap<String, String>,
    pub(super) projects: HashMap<String, String>,
    pub(super) workspaces: HashMap<String, String>,
}

impl Names {
    /// Names of the Alfonsos, projects and workspaces the fleet last reported.
    pub fn of(fleet: &crate::wire::fleet::Fleet) -> Names {
        let mut names = Names::default();
        for agent in fleet.agents.values() {
            names
                .alfonsos
                .insert(agent.agent_id.clone(), agent.display_name.clone());
            // `Presence` may gain variants; only a present value names one.
            if let Presence::Present(project) = &agent.project {
                names
                    .projects
                    .insert(project.id.clone(), project.name.clone());
            }
            if let Presence::Present(workspace) = &agent.workspace {
                names
                    .workspaces
                    .insert(workspace.id.clone(), workspace.name.clone());
            }
        }
        names
    }

    /// Adds the projects and workspaces no Fonso works in now, from the list
    /// of all of them. The fleet's own names stay.
    pub fn with_listed(mut self, listing: Option<&crate::wire::projects::Listing>) -> Names {
        let listed = super::runs::words::Registry::of(listing);
        for (id, name) in listed.projects {
            self.projects.entry(id).or_insert(name);
        }
        for (id, name) in listed.workspaces {
            self.workspaces.entry(id).or_insert(name);
        }
        self
    }
}

/// The id a Fonso group carries, without inferring one from its display name.
fn agent_id(grouping: Grouping, key: &Key) -> Option<&str> {
    match (grouping, key) {
        (Grouping::Alfonso | Grouping::ParentAlfonso, Key::Named(id)) => Some(id),
        _ => None,
    }
}

/// A group key as the rest of the app names it: Alfonsos, projects and
/// workspaces as the fleet names them, programs, runners and providers by
/// their names, a kind of payment or workload in words, other keys as
/// Astrocyte sends them.
pub(super) fn display(grouping: Grouping, key: &Key, names: &Names) -> String {
    let Key::Named(name) = key else {
        // Astrocyte names no runner for a call that none ran: one from a
        // person's own sessions, which it reads from their files.
        if grouping == Grouping::Runner {
            return "Outside a runner".into();
        }
        // A null attribution key covers calls no publisher attributed and
        // calls whose attribution names nothing for this dimension (a
        // delegated worker's calls name the Alfonso that launched it, not one
        // of their own), so it can't say which.
        match grouping {
            Grouping::Alfonso if key == &Key::Unknown => return "No Fonso named".into(),
            Grouping::ParentAlfonso if key == &Key::Unknown => {
                return "No delegating Fonso named".into();
            }
            Grouping::Workload if key == &Key::Unknown => return "No workload named".into(),
            Grouping::ProjectId if key == &Key::Unknown => return "No project named".into(),
            Grouping::Workspace if key == &Key::Unknown => return "No workspace named".into(),
            _ => {}
        }
        return key.label().to_string();
    };
    let named = |by: &HashMap<String, String>| by.get(name).unwrap_or(name).clone();
    match grouping {
        Grouping::Alfonso | Grouping::ParentAlfonso => named(&names.alfonsos),
        Grouping::ProjectId => named(&names.projects),
        Grouping::Workspace => named(&names.workspaces),
        Grouping::Producer | Grouping::Harness => crate::panes::runs::harness_name(name),
        Grouping::Runner => runner_name(name),
        Grouping::Provider => super::provider_name(name),
        // Astrocyte's own names for calls no single plan covers.
        Grouping::Plan => match name.as_str() {
            "api" => "API keys".into(),
            "none" => "No plan".into(),
            "pending" => NOT_VALUED.into(),
            "pool_conflict" => "More than one plan".into(),
            _ => name.clone(),
        },
        Grouping::PlanAccount if name == "account_unknown" => "Account not known".into(),
        Grouping::ChargeBasis | Grouping::WorkClass | Grouping::Workload => {
            capitalized(&name.replace('_', " "))
        }
        _ => name.clone(),
    }
}

/// The first button in the trail back to the whole fleet.
pub const ALL_WORK: &str = "All work";
/// The spoken label of the trail's first button.
pub const ALL_WORK_LABEL: &str = "All work: back to the whole fleet";
/// The caption beside the trail's back shortcut.
pub const BACK: &str = "Back";
/// The key hint that accompanies Back.
pub const BACK_HINT: &str = "⌫";
/// The mark between steps in the trail.
pub const TRAIL_SEPARATOR: &str = "›";
/// The mark on the button that drops one step.
pub const TRAIL_DROP: &str = "×";

/// One step shown in the trail, with the words spoken by its remove button.
pub struct TrailStep {
    /// The group the step holds a dimension to.
    pub name: String,
    /// What a screen reader says for the step's remove button.
    pub drop_label: String,
}

/// The trail of dimensions held to one value, in the order they were picked.
pub fn trail(analytics: &Analytics, names: &Names) -> Vec<TrailStep> {
    analytics
        .drills
        .iter()
        .map(|drill| {
            let key = drill.value.clone().map_or(Key::Unknown, Key::Named);
            let name = format!(
                "{}: {}",
                split_label(drill.grouping),
                group_name(drill.grouping, &key, names, drill.folded_project)
            );
            TrailStep {
                drop_label: format!("Stop holding {name}"),
                name,
            }
        })
        .collect()
}

/// What the heading above an Alfonso's or model's page shows and says aloud.
pub struct PageHeading {
    pub name: String,
    /// What the page gathers, such as "Every Alfonso's work on this model".
    pub detail: &'static str,
    /// Name and detail as one spoken line.
    pub label: String,
}

/// The whole fleet doesn't need a heading below the trail; a named page does.
pub fn page_heading(analytics: &Analytics, names: &Names) -> Option<PageHeading> {
    let (grouping, value, detail) = match analytics.spend_view().page() {
        Page::Fleet => return None,
        Page::Alfonso(value) => (
            Grouping::Alfonso,
            value,
            "Its own work and the work it delegated, by workload",
        ),
        Page::Model(value) => (Grouping::Model, value, "Every Fonso’s work on this model"),
    };
    let name = display(grouping, &value.map_or(Key::Unknown, Key::Named), names);
    Some(PageHeading {
        label: format!("{name}: {detail}"),
        name,
        detail,
    })
}

fn read<'a>(
    analytics: &SpendView<'a>,
    key: &ReportKey,
    unlinked: bool,
) -> Result<&'a Report, Notice<'a>> {
    read_or_notice(
        analytics.reports.get(key),
        unlinked,
        "Spend appears once the app reaches CortexKit.",
        "Reading the ledger…",
    )
}

/// A report's latest refusal, even when its earlier figures still stand.
pub fn damaged(analytics: &Analytics) -> Option<(&crate::wire::DamagedRead, bool)> {
    let analytics = analytics.spend_view();
    let key = match analytics.tab {
        super::Tab::Overview => analytics.key(vec![analytics.split()], false, RowUse::Buckets),
        super::Tab::Explore => analytics.explore_key(),
        _ => return None,
    };
    let reports = &analytics.reports;
    let damage = reports.latest_error(&key)?.damage()?;
    Some((damage, reports.get(&key).is_some_and(Result::is_ok)))
}

/// A row that looks closer at a group when pressed, and whether it is selected.
#[derive(Clone)]
pub struct Pick {
    /// What a press on the row looks closer at.
    pub target: Target,
    /// The keyboard's pick stands on this row.
    pub selected: bool,
}

fn pick(analytics: &SpendView<'_>, target: Target) -> Pick {
    Pick {
        selected: analytics.picked.as_ref() == Some(&target),
        target,
    }
}

/// What a row opens. Other contains several groups and opens none.
pub(super) fn target(place: Place, grouping: Grouping, key: &Key) -> Option<Target> {
    (*key != Key::Other).then(|| Target {
        place,
        steps: vec![(grouping, key.clone())],
    })
}

/// The meaning of a change, so a caller can choose a matching colour.
pub enum Tone {
    Quiet,
    Neutral,
    Good,
    Warning,
}

fn movement(metric: Metric, by: f64) -> Tone {
    match metric {
        Metric::Saved if by >= 0. => Tone::Good,
        Metric::Saved => Tone::Warning,
        m if m.money() && by > 0. => Tone::Warning,
        m if m.money() => Tone::Good,
        _ => Tone::Neutral,
    }
}

/// The value, lower-bound mark and previous-period change on one Overview card.
pub struct MetricCard {
    pub metric: Metric,
    /// The chart and the lists show this card's metric.
    pub selected: bool,
    /// The figure, or the words for one that is not valued yet.
    pub value: String,
    /// The card as a screen reader says it.
    pub label: String,
    /// Whether the value is a number rather than an explanation of missing valuation.
    pub valued: bool,
    /// "at least", when the figure is a lower bound.
    pub bound: Option<&'static str>,
    /// The last day the figure covers, such as "until 24 Dec", when a later
    /// day of the span is still missing from it.
    pub until: Option<String>,
    /// The change from the period before, such as "+12% vs before", and
    /// /// whether it is good or bad news.
    pub comparison: Option<(String, Tone)>,
}

/// `now` is the whole span, which the card shows. `compared` is the part of
/// it that is over beside the same part of the period before, and is only
/// used for the percentage.
fn metric_card(
    metric: Metric,
    selected: bool,
    now: &Figures,
    compared: Option<&(Figures, Figures)>,
    until: Option<String>,
    currency: &str,
) -> MetricCard {
    let value = now.amount(metric, currency);
    let bound = value.is_some() && now.bound(metric);
    let comparison = compared.and_then(|(now, before)| {
        // What is missing from a lower bound would read as a drop, or hide one.
        let whole = |figures: &Figures| {
            figures
                .amount(metric, currency)
                .filter(|_| !figures.bound(metric))
        };
        let (value, then) = (whole(now)?, whole(before)?);
        Some(if then == 0. {
            ("no use before".to_string(), Tone::Quiet)
        } else {
            let share = (value - then) / then.abs();
            let sign = if share >= 0. { "+" } else { "\u{2212}" };
            let words = format!("{sign}{} vs before", crate::model::percent(share.abs()));
            (words, movement(metric, share))
        })
    });
    let shown = value.map_or_else(
        || NOT_VALUED.to_string(),
        |value| figure(metric, value, currency),
    );
    let label = format!(
        "{}: {}{}{}",
        metric.label(),
        if bound { "at least " } else { "" },
        spoken(&shown),
        until
            .as_ref()
            .map(|until| format!(", {until}"))
            .unwrap_or_default(),
    );
    MetricCard {
        metric,
        selected,
        label,
        value: shown,
        valued: value.is_some(),
        bound: bound.then_some("at least"),
        until,
        comparison,
    }
}

/// The colour slot shared by a named group and its bar; unnamed groups use grey.
#[derive(Clone, Copy)]
pub enum Series {
    Named(usize),
    Unnamed,
}

fn series_color(index: usize, key: &Key) -> Series {
    match key {
        Key::Named(_) => Series::Named(index),
        _ => Series::Unnamed,
    }
}

/// The words and key on a control that steps through choices.
pub struct Stepper {
    /// The choice shown.
    pub value: &'static str,
    /// The key that steps to the next choice.
    pub key: &'static str,
    /// The control as a screen reader says it, with its key.
    pub label: String,
}

fn stepper(value: &'static str, key: &'static str) -> Stepper {
    Stepper {
        value,
        key,
        label: format!("{value}, press {key} for the next"),
    }
}

/// The Overview switch that adds the period before to the figures and the plot.
pub struct CompareSwitch {
    pub words: &'static str,
    /// The key that turns it on and off.
    pub key: &'static str,
    pub on: bool,
    /// Why the span shown can't be compared, whether the switch is on or off.
    pub why_not: Option<&'static str>,
}

/// A single stack in the plot, with its visible and spoken inspection text.
pub struct ChartBar {
    /// Fraction of the whole plot's height.
    pub height: f32,
    /// From top to bottom, each with its fraction of the stack's height.
    pub segments: Vec<(Series, f32)>,
    /// What the stack shows under the pointer: its slot and each series' figure.
    pub tooltip: String,
    /// The same, as a screen reader says it.
    pub label: String,
}

/// One interval in the plot, even if no calls fell in it.
pub struct ChartSlot {
    /// The slot's date or hour under the plot. Empty where labels are thinned
    /// /// out so that they do not run into each other.
    pub axis: String,
    /// None when no call fell in the slot.
    pub bar: Option<ChartBar>,
}

/// A key to the colours of the Overview chart, or a row to look closer at.
pub struct LegendEntry {
    /// Also the spoken label.
    pub name: String,
    pub series: Series,
    pub pick: Option<Pick>,
}

/// The Overview plot and the controls and labels attached to it.
pub struct Chart {
    /// The metric and its interval, such as "Deduced cost per day".
    pub title: String,
    /// The word between the title and the split control: "by".
    pub split_prefix: &'static str,
    pub split: Stepper,
    pub compare: CompareSwitch,
    /// Scale labels from the top of the plot down to zero.
    pub scale: [String; 3],
    pub slots: Vec<ChartSlot>,
    /// Points on the line of the period before, in fractions across and down the plot.
    pub previous: Vec<(f32, f32)>,
    pub legend: Vec<LegendEntry>,
    /// The legend's entry for the comparison line, while Compare is on.
    pub previous_legend: Option<&'static str>,
}

struct Slot {
    start: i64,
    end: i64,
}

// Include every day or hour even when it held no work.
fn slots(span: Span, now: DateTime<Zone>, hourly: bool) -> Vec<Slot> {
    let (from, to) = span.bounds(now);
    let mut slots = Vec::new();
    if hourly {
        let hour = 60 * 60 * 1000;
        let mut start = from;
        while start < to {
            slots.push(Slot {
                start,
                end: start + hour,
            });
            start += hour;
        }
        return slots;
    }
    let zone = now.timezone();
    let mut day = zone
        .timestamp_millis_opt(from)
        .single()
        .map_or(now.date_naive(), |at| at.date_naive());
    while let Some(start) = super::range::midnight(&zone, day) {
        if start >= to {
            break;
        }
        let next = day.checked_add_days(Days::new(1)).unwrap_or(day);
        let end = super::range::midnight(&zone, next).unwrap_or(start + 24 * 60 * 60 * 1000);
        if start < end {
            slots.push(Slot { start, end });
        }
        if next == day {
            break;
        }
        day = next;
    }
    slots
}

/// A bucket's start on this computer's clock, such as “14:00” or “9 Nov”.
pub(super) fn bucket_words(at_ms: i64, span: Span, zone: Zone) -> String {
    let Some(at) = zone.at(at_ms) else {
        return String::new();
    };
    match span {
        Span::Today => at.format("%H:%M").to_string(),
        _ => at.format("%-d %b").to_string(),
    }
}

#[allow(clippy::too_many_arguments)]
fn chart(
    analytics: &SpendView<'_>,
    names: &Names,
    stack: &Stack,
    before: Option<&[(i64, i64, Figures)]>,
    currency: &str,
    now: DateTime<Zone>,
    by_day: bool,
    why_not: Option<&'static str>,
) -> Chart {
    let metric = analytics.metric;
    let split = analytics.split();
    let days = analytics.span.days(now.date_naive());
    let hourly = days == 1 && !by_day;
    let slots = slots(analytics.span, now, hourly);
    let slot_of = |at| {
        slots
            .iter()
            .position(|slot| slot.start <= at && at < slot.end)
    };
    // Each slot's work by series, and what the period before had there.
    let mut held: Vec<Option<Vec<Figures>>> = vec![None; slots.len()];
    for bar in &stack.bars {
        if let Some(i) = slot_of(bar.start_ms) {
            let series = held[i].get_or_insert_with(|| vec![Figures::default(); bar.figures.len()]);
            for (sum, part) in series.iter_mut().zip(&bar.figures) {
                sum.merge(part);
            }
        }
    }
    // Keep the same local hour or day after crossing a clock change.
    let mut past: Vec<Option<Figures>> = vec![None; slots.len()];
    for (start, _, part) in before.unwrap_or_default() {
        if let Some(i) = later(&now.timezone(), *start, days).and_then(slot_of) {
            past[i].get_or_insert_with(Figures::default).merge(part);
        }
    }
    let height = |figures: &Figures| figures.value(metric, currency);
    let totals: Vec<f64> = held
        .iter()
        .map(|series| series.iter().flatten().map(height).sum())
        .collect();
    let top = totals
        .iter()
        .copied()
        .chain(past.iter().flatten().map(height))
        .fold(0_f64, f64::max);
    let colors: Vec<_> = stack
        .keys
        .iter()
        .enumerate()
        .map(|(i, key)| series_color(i, key))
        .collect();
    let legend: Vec<_> = stack
        .keys
        .iter()
        .enumerate()
        .map(|(i, key)| LegendEntry {
            name: display(split, key, names),
            series: colors[i],
            pick: target(Place::Legend, split, key).map(|t| pick(analytics, t)),
        })
        .collect();
    let every = (slots.len() / 8).max(1);
    let count = slots.len().max(1) as f32;
    let slots = slots
        .into_iter()
        .enumerate()
        .map(|(i, slot)| {
            let start = bucket_words(
                slot.start,
                if hourly { Span::Today } else { Span::Week },
                now.timezone(),
            );
            let bar = held[i].as_ref().map(|series| {
                let mut whole = Figures::default();
                for part in series {
                    whole.merge(part);
                }
                let mut lines = vec![match whole.amount(metric, currency) {
                    Some(amount) => format!(
                        "{start}: {}{}",
                        if whole.bound(metric) { "at least " } else { "" },
                        figure(metric, amount, currency)
                    ),
                    None => format!("{start}: {NOT_VALUED}"),
                }];
                // Where nothing is valued yet, the first line says it for all.
                if whole.amount(metric, currency).is_some() {
                    for (entry, part) in legend.iter().zip(series) {
                        let words = match part.amount(metric, currency) {
                            Some(0.) => continue,
                            Some(amount) => figure(metric, amount, currency),
                            None if part.calls == 0 => continue,
                            None => NOT_VALUED.into(),
                        };
                        lines.push(format!("{}: {words}", entry.name));
                    }
                }
                if let Some(then) = &past[i] {
                    let words = then
                        .amount(metric, currency)
                        .map_or(NOT_VALUED.into(), |then| figure(metric, then, currency));
                    lines.push(format!("Period before: {words}"));
                }
                let values: Vec<f64> = series.iter().map(height).collect();
                ChartBar {
                    height: if top > 0. {
                        (totals[i] / top) as f32
                    } else {
                        0.
                    },
                    segments: values
                        .iter()
                        .enumerate()
                        .rev()
                        .filter(|(_, v)| **v > 0.)
                        .map(|(k, v)| (colors[k], (v / totals[i].max(f64::MIN_POSITIVE)) as f32))
                        .collect(),
                    tooltip: lines.join("\n"),
                    label: lines.join(", "),
                }
            });
            ChartSlot {
                axis: if i % every == 0 { start } else { String::new() },
                bar,
            }
        })
        .collect();
    let previous = if top > 0. {
        past.iter()
            .enumerate()
            .filter_map(|(i, then)| {
                let then = height(then.as_ref()?);
                Some(((i as f32 + 0.5) / count, 1. - (then / top) as f32))
            })
            .collect()
    } else {
        Vec::new()
    };
    let per = if hourly { "hour" } else { "day" };
    Chart {
        title: format!("{} per {per}", metric.label()),
        split_prefix: "by",
        split: stepper(split_label(split), "s"),
        compare: CompareSwitch {
            words: "Compare with the period before",
            key: "c",
            on: analytics.compare,
            why_not,
        },
        scale: [top, top / 2., 0.].map(|value| figure(metric, value, currency)),
        slots,
        previous,
        legend,
        previous_legend: before.is_some().then_some("┄ Period before"),
    }
}

/// How many of the span's calls came without saying whom they were for, under
/// a split by Alfonso, workload, project or workspace. The split's "No …
/// named" group can't tell those apart from calls that name another of the
/// four, so this says how many name none. Nothing where every call does. Astrocyte counts
/// every call in the span here, whatever the report's filters keep.
fn coverage(report: &Report) -> Option<String> {
    let counts = report.attribution_coverage.as_ref()?;
    let calls = |n: u64| figure(Metric::Calls, n as f64, "USD");
    let total = counts.attributed_calls + counts.unattributed_calls;
    match (counts.unattributed_calls, total) {
        (0, _) => None,
        (_, 1) => Some("The one call doesn\u{2019}t say which Fonso or project it was for.".into()),
        (1, _) => Some(format!(
            "1 of {} calls doesn\u{2019}t say which Fonso or project it was for.",
            calls(total)
        )),
        (rest, _) => Some(format!(
            "{} of {} calls don\u{2019}t say which Fonso or project they were for.",
            calls(rest),
            calls(total)
        )),
    }
}

/// What the valued figures leave out, one quiet line each: work Astrocyte
/// hasn't valued yet, plan fees no work in the span carried, and plans whose
/// fees aren't part of the estimate of what the fleet paid.
fn valuation_notes(report: &Report, now: &Figures) -> Vec<String> {
    let mut lines = Vec::new();
    if now.list_value == Some(Valuation::Pending) {
        lines.push(
            concat!(
                crate::module_name!(ASTROCYTE),
                " is still valuing this span\u{2019}s work at API list prices."
            )
            .to_string(),
        );
    }
    if let Some(fees) = usd_fee_diagnostics(report) {
        if let Some(nanos) = fees.unspread_nanos.filter(|nanos| *nanos > 0) {
            lines.push(format!(
                "Plan fees with no work recorded under the plan’s account: {}",
                crate::model::money("USD", nanos)
            ));
        }
        let plans = |count: u64| {
            if count == 1 {
                "1 plan".to_string()
            } else {
                format!("{count} plans")
            }
        };
        if let Some(count) = fees.non_usd_plans.filter(|count| *count > 0) {
            lines.push(format!(
                "{} paid in another currency {} in the deduced cost.",
                plans(count),
                if count == 1 {
                    "isn\u{2019}t"
                } else {
                    "aren\u{2019}t"
                }
            ));
        }
        if let Some(count) = fees.conflict_plans.filter(|count| *count > 0) {
            lines.push(format!(
                "{} could belong to more than one plan, so {} fees are counted as unused.",
                plans(count),
                if count == 1 { "its" } else { "their" }
            ));
        }
    }
    lines
}

/// Whether a plan's fee is still to be added for some of this work.
fn fee_pending(amounts: &Amounts) -> bool {
    amounts
        .deduced
        .as_ref()
        .is_some_and(|deduced| deduced.pending_days > 0)
}

/// What the plans saved over the days whose fees are in, and the last of
/// those days. None when no fee is missing, and for a single day, which has
/// no such part. A day after a missing one is left out too, so that "until"
/// is true of every day before it.
fn settled_part<Tz: TimeZone>(
    report: &Report,
    span: Span,
    now: &DateTime<Tz>,
) -> Option<(Figures, NaiveDate)> {
    if span.days(now.date_naive()) == 1 {
        return None;
    }
    let missing = report
        .rows
        .iter()
        .filter(|row| fee_pending(&row.amounts))
        .map(|row| row.bucket_start_ms)
        .min()?;
    let mut figures = Figures::default();
    for row in &report.rows {
        if row.bucket_start_ms < missing {
            figures.add(&row.amounts);
        }
    }
    let missing = now.timezone().timestamp_millis_opt(missing).single()?;
    Some((figures, missing.date_naive().pred_opt()?))
}

/// Astrocyte spreads a plan's fee over a day's calls once that day has ended,
/// and its days are UTC's. Until then every figure with the fee in it is short
/// of it, which this line explains.
fn fee_note<Tz: TimeZone>(report: &Report, now: &DateTime<Tz>) -> Option<String> {
    let day = 24 * 60 * 60 * 1000;
    let start = now.timestamp_millis().div_euclid(day) * day;
    let waiting = report
        .rows
        .iter()
        .any(|row| row.bucket_end_ms > start && fee_pending(&row.amounts));
    if !waiting {
        return None;
    }
    let end = now.timezone().timestamp_millis_opt(start + day).single()?;
    Some(format!(
        "A plan\u{2019}s fee for today is added when the day has ended, at {}.",
        end.naive_local().format("%H:%M")
    ))
}

/// One group in a ranked list, named and sized over the shown period.
pub struct RankedRow {
    pub name: String,
    /// The Fonso id when this row is one of the Fonso groups.
    pub agent: Option<String>,
    /// The group's figure over the span.
    pub value: String,
    /// Its share of the total, such as "25%".
    pub share_words: String,
    /// The row as a screen reader says it.
    pub label: String,
    /// Fraction of the list's total, used as the width of this group's bar.
    pub share: f32,
    /// The colour of the row's share bar.
    pub series: Series,
    pub pick: Option<Pick>,
}

/// A link to see the remaining groups of a ranked list in Explore.
pub struct More {
    /// Both the visible and spoken text.
    pub words: String,
    /// The dimensions Explore will open with: down, then across.
    pub dimensions: (Grouping, Grouping),
}

impl More {
    /// Applies the Explore choice the link offers and opens that tab.
    pub fn open(dimensions: (Grouping, Grouping), analytics: &mut Analytics) {
        analytics.explore = Some(dimensions);
        analytics.tab = Tab::Explore;
    }
}

/// A ranked list's rows, and the link below them when more groups exist.
pub struct RankedRows {
    pub rows: Vec<RankedRow>,
    pub more: Option<More>,
}

/// One Overview card listing the largest groups under a dimension.
pub struct RankedList<'a> {
    pub grouping: Grouping,
    /// Where this list differs from the main figures, or uses an older read.
    pub computers: Option<super::coverage::Line>,
    pub title: &'static str,
    /// The metric's name, at the far end of the card's heading.
    pub metric: &'static str,
    pub body: Result<RankedRows, Notice<'a>>,
}

fn ranked_list<'a>(
    analytics: &SpendView<'a>,
    grouping: Grouping,
    names: &Names,
    computers: &Machines<'_>,
    currency: &str,
) -> RankedList<'a> {
    let metric = analytics.metric;
    let title = match grouping {
        Grouping::Alfonso => "Fonsos",
        Grouping::Workload => "Workloads",
        Grouping::Model => "Models",
        Grouping::ProjectId => "Projects",
        Grouping::Provider => "Providers",
        Grouping::Harness => "Programs",
        other => split_label(other),
    };
    let body =
        read_or_notice(analytics.list_report(grouping), false, "", "Reading…").map(|report| {
            let ranked = ranked(report, grouping, metric, currency);
            let total: f64 = ranked.iter().map(|(_, f)| f.value(metric, currency)).sum();
            let more = ranked.len().saturating_sub(LIST_ROWS);
            let rows = ranked
                .into_iter()
                .take(LIST_ROWS)
                .enumerate()
                .map(|(i, (key, figures))| {
                    let value = figures.value(metric, currency);
                    let share = if total > 0. { value / total } else { 0. };
                    let value = worded(&figures, metric, currency);
                    let name = display(grouping, &key, names);
                    let share_words = crate::model::percent(share);
                    RankedRow {
                        label: format!("{name}: {}, {share_words}", spoken(&value)),
                        name,
                        agent: agent_id(grouping, &key).map(str::to_owned),
                        value,
                        share_words,
                        share: share as f32,
                        series: series_color(i, &key),
                        pick: target(Place::List(grouping), grouping, &key)
                            .map(|t| pick(analytics, t)),
                    }
                })
                .collect();
            let more = (more > 0).then(|| {
                let (_, across) = analytics.explore();
                let across = if across == grouping {
                    next_split(grouping)
                } else {
                    across
                };
                More {
                    words: format!("{more} more in Explore"),
                    dimensions: (grouping, across),
                }
            });
            RankedRows { rows, more }
        });
    RankedList {
        grouping,
        computers: analytics.reports.difference(
            &analytics.key(vec![analytics.split()], false, RowUse::Buckets),
            &analytics.list_key(grouping),
            computers,
        ),
        title,
        metric: metric.label(),
        body,
    }
}

/// One group on the biggest changes card, with its previous and current figures.
pub struct ChangeRow {
    pub name: String,
    /// The Fonso id when the Overview is split by Fonso.
    pub agent: Option<String>,
    /// Previous and current figures, joined by an arrow.
    pub from_to: String,
    /// The signed change, such as "+$3.10".
    pub value: String,
    /// The row as a screen reader says it, with the figure before and now.
    pub label: String,
    /// Whether the change is good or bad news.
    pub tone: Tone,
    pub pick: Option<Pick>,
}

/// The biggest changes by the Overview's split, even when comparison is off.
pub struct Changes<'a> {
    pub title: &'static str,
    /// The split and the stretch compared, beside the title.
    pub detail: String,
    pub previous_computers: Option<super::coverage::Line>,
    pub body: Result<Vec<ChangeRow>, Notice<'a>>,
}

const DIFFERENT_COMPUTERS: &str = "Can’t compare periods that include different computers.";

fn changes_card<'a>(
    analytics: &SpendView<'a>,
    names: &Names,
    computers: &Machines<'_>,
    currency: &str,
    now: DateTime<Zone>,
) -> Changes<'a> {
    let split = analytics.split();
    let metric = analytics.metric;
    let main = analytics.key(vec![split], false, RowUse::Buckets);
    let previous = analytics.key(vec![split], true, RowUse::Buckets);
    let today = now.date_naive();
    let by_day = analytics
        .reports
        .by_day(&main)
        .or(analytics.reports.by_day(&previous));
    let why_not = why_not(analytics.span, today, by_day);
    let whole = if analytics.span.days(today) == 1 && by_day.is_none() {
        "whole hours"
    } else {
        "whole days"
    };
    let body = match why_not.map_or_else(|| Ok(analytics.changes(now)), Err) {
        Err(why_not) => Err(Notice::Empty(why_not)),
        Ok(None) => match analytics.reports.get(&previous) {
            Some(Err(reason)) => Err(Notice::Failed(reason)),
            Some(Ok(_)) => Err(Notice::Failed(DIFFERENT_COMPUTERS)),
            _ => Err(Notice::Unread("Reading the period before…")),
        },
        Ok(Some(moves)) if moves.rows.is_empty() => Err(Notice::Empty(if moves.unvalued {
            NOT_VALUED
        } else {
            "Nothing moved."
        })),
        Ok(Some(moves)) => Ok(moves
            .rows
            .into_iter()
            .map(|change| {
                let name = display(split, &change.key, names);
                let moved = change.now - change.before;
                let sign = if moved >= 0. { "+" } else { "−" };
                // An estimate's mark goes before the sign: “≈ +$3.10”.
                let size = figure(metric, moved.abs(), currency);
                let value = match size.strip_prefix("≈ ") {
                    Some(money) => format!("≈ {sign}{money}"),
                    None => format!("{sign}{size}"),
                };
                let then = figure(metric, change.before, currency);
                let now = figure(metric, change.now, currency);
                ChangeRow {
                    label: format!(
                        "{name}: {}, from {} to {}",
                        spoken(&value),
                        spoken(&then),
                        spoken(&now)
                    ),
                    name,
                    agent: agent_id(split, &change.key).map(str::to_owned),
                    from_to: format!("{then} → {now}"),
                    value,
                    tone: movement(metric, moved),
                    pick: target(Place::Changes, split, &change.key).map(|t| pick(analytics, t)),
                }
            })
            .collect()),
    };
    Changes {
        title: "Biggest changes",
        previous_computers: analytics.reports.difference(&main, &previous, computers),
        detail: format!(
            "{} · {whole}, against the period before",
            split_label(split)
        ),
        body,
    }
}

/// The Overview's cards, chart, ranked lists and notes after its main report answers.
pub struct Overview<'a> {
    pub cards: [MetricCard; 6],
    pub computers: Option<super::coverage::Line>,
    pub shared_credit: Option<super::coverage::Line>,
    pub comparison_note: Option<super::coverage::Line>,
    pub valuation_notes: Vec<String>,
    /// Why the latest main report failed, when a previous answer is still shown.
    pub stale: Option<String>,
    /// Why the comparison still uses its last answer, if separately stale.
    pub comparison_stale: Option<String>,
    pub coverage: Option<String>,
    pub grain_note: Option<&'static str>,
    pub chart: Chart,
    pub lists: Vec<RankedList<'a>>,
    pub changes: Changes<'a>,
}

/// The Overview's data in drawing order. Before the main read succeeds, the
/// heading and drill trail can still be shown above the returned notice.
pub fn overview<'a>(
    analytics: &'a Analytics,
    names: &Names,
    computers: &Machines<'_>,
    unlinked: bool,
    now: DateTime<Zone>,
) -> Result<Overview<'a>, Notice<'a>> {
    let now = analytics.spend_time(now);
    let (chosen_metric, chosen_split, chosen_compare) =
        (analytics.metric, analytics.split(), analytics.compare);
    let view = analytics.spend_view();
    let analytics = &view;
    let split = analytics.split();
    let key = analytics.key(vec![split], false, RowUse::Buckets);
    let main = read(analytics, &key, unlinked)?;
    let currency = currency(main);
    let metric = analytics.metric;
    let previous_key = analytics.key(Vec::new(), true, RowUse::Buckets);
    let reports = &analytics.reports;
    let main_by_day = reports.by_day(&key);
    let previous_by_day = reports.by_day(&previous_key).filter(|_| analytics.compare);
    let why_not = why_not(
        analytics.span,
        now.date_naive(),
        main_by_day.or(previous_by_day),
    );
    let previous = analytics
        .compare
        .then(|| reports.get(&previous_key))
        .flatten()
        .and_then(|read| read.as_ref().ok())
        .filter(|_| why_not.is_none());
    let mismatch =
        previous.is_some() && !reports.comparable(analytics.computers, &key, &previous_key);
    let previous = previous.filter(|_| !mismatch);
    let by_day = main_by_day.or(previous_by_day.filter(|_| previous.is_some()));
    let comparison_scope = || {
        reports.difference_using(&key, &previous_key, |key| {
            reports.scope_line(key, computers)
        })
    };
    let comparison_note = if mismatch {
        let mut words = DIFFERENT_COMPUTERS.to_owned();
        if let Some(line) = comparison_scope() {
            words.push_str(&format!(" Previous period: {}", line.words));
        }
        Some(super::coverage::Line {
            words,
            warning: true,
        })
    } else if analytics.compare {
        comparison_scope().map(|mut line| {
            line.words = format!("Previous period: {}", line.words);
            line
        })
    } else {
        None
    };
    let figures = totals(main);
    let compared = previous
        .and_then(|previous| compared(analytics.span, main, previous, now, by_day.is_some()));
    // A saving is only known where the fee is, so a span that is short of a
    // day's fee shows what was saved until then.
    let settled = settled_part(main, analytics.span, &now)
        .filter(|(part, _)| part.amount(Metric::Saved, &currency).is_some())
        .filter(|_| figures.amount(Metric::Saved, &currency).is_none());
    let card = |metric: Metric, selected: bool| {
        let (figures, until) = match &settled {
            Some((part, last)) if metric == Metric::Saved => {
                (part, Some(format!("until {}", last.format("%-d %b"))))
            }
            _ => (&figures, None),
        };
        metric_card(
            metric,
            selected,
            figures,
            compared.as_ref(),
            until,
            &currency,
        )
    };
    let stack = stack(main, split, metric, &currency, TOP);
    let before_line = previous.map(series);
    Ok(Overview {
        computers: reports.scope_line(&key, computers),
        shared_credit: reports
            .coverage(&key)
            .and_then(super::coverage::credit_line),
        comparison_note,
        cards: Metric::ALL.map(|m| card(m, m == chosen_metric)),
        valuation_notes: valuation_notes(main, &figures)
            .into_iter()
            .chain(super::credit::report_note(main))
            .chain(fee_note(main, &now))
            .collect(),
        stale: reports.stale(&key),
        comparison_stale: previous
            .and_then(|_| reports.stale(&previous_key))
            .map(|words| format!("Previous period: {words}")),
        coverage: coverage(main),
        grain_note: by_day.map(ByDay::note),
        chart: Chart {
            split: stepper(split_label(chosen_split), "s"),
            compare: CompareSwitch {
                on: chosen_compare,
                words: "Compare with the period before",
                key: "c",
                why_not,
            },
            ..chart(
                analytics,
                names,
                &stack,
                before_line.as_deref(),
                &currency,
                now,
                by_day.is_some(),
                why_not,
            )
        },
        lists: analytics
            .lists()
            .into_iter()
            .map(|grouping| ranked_list(analytics, grouping, names, computers, &currency))
            .collect(),
        changes: changes_card(analytics, names, computers, &currency, now),
    })
}

/// A dimension in Explore's menu, with its visible name and selected state.
pub struct Dimension {
    pub grouping: Grouping,
    pub name: &'static str,
    pub selected: bool,
}

/// The control, tooltip and menu for one dimension of Explore's table.
pub struct DimensionPicker {
    /// "Rows" or "Columns".
    pub heading: &'static str,
    /// The dimension chosen.
    pub name: &'static str,
    pub tooltip: String,
    /// The control as a screen reader says it, with its key.
    pub label: String,
    pub choices: Vec<Dimension>,
}

fn dimension_picker(
    heading: &'static str,
    picked: Grouping,
    other: Grouping,
    key: &str,
    worker_folders: bool,
) -> DimensionPicker {
    let name = split_label(picked);
    let mut tooltip = format!("Pick from the list, or press {key} for the next");
    if picked == Grouping::Project && worker_folders {
        tooltip
            .push_str(". Work in a worker’s own checkout counts for the repository it came from.");
    }
    DimensionPicker {
        heading,
        name,
        tooltip,
        label: format!("{name}, press {key} for the next"),
        choices: SPLITS
            .into_iter()
            .filter(|g| *g != other)
            .map(|grouping| Dimension {
                grouping,
                name: split_label(grouping),
                selected: grouping == picked,
            })
            .collect(),
    }
}

/// A column name or row name that can be pressed to hold its dimension.
pub struct ExploreHeading {
    pub name: String,
    pub worker_checkouts: Option<String>,
    pub folder_path: bool,
    /// The Fonso id when this heading names a Fonso group.
    pub agent: Option<String>,
    pub pick: Option<Pick>,
}

impl ExploreHeading {
    pub fn spoken(&self) -> String {
        self.worker_checkouts.as_ref().map_or_else(
            || self.name.clone(),
            |count| format!("{} with {count}", self.name),
        )
    }
}

/// A figure in one of the table's columns, which are too narrow for the
/// words "Not yet valued".
pub struct ExploreFigure {
    /// The figure, a dash for one that isn't valued yet, or nothing where the
    /// two groups have no work in common.
    pub words: String,
    /// What the pointer and a screen reader get for the dash.
    pub help: Option<&'static str>,
}

impl ExploreFigure {
    fn of(figures: Option<&Figures>, metric: Metric, currency: &str) -> Self {
        let valued = figures.is_none_or(|figures| figures.amount(metric, currency).is_some());
        Self {
            words: match figures {
                _ if !valued => "—".into(),
                Some(figures) => worded(figures, metric, currency),
                None => String::new(),
            },
            help: (!valued).then_some(NOT_VALUED),
        }
    }

    /// The figure as a screen reader says it.
    pub fn spoken(&self) -> String {
        match self.help {
            Some(help) => help.into(),
            None if self.words.is_empty() => "none".into(),
            None => spoken(&self.words),
        }
    }
}

/// One cell of Explore's table: pressing it holds both of its dimensions.
pub struct ExploreCell {
    /// The figure where the row's group meets the column's.
    pub value: ExploreFigure,
    /// The cell as a screen reader says it, with both groups' names.
    pub label: String,
    /// The share of the largest cell, for the cell's shading.
    pub weight: Option<f64>,
    pub pick: Option<Pick>,
}

/// One row of Explore's table, with its group name, cells and total.
pub struct ExploreRow {
    pub heading: ExploreHeading,
    pub cells: Vec<ExploreCell>,
    pub total: ExploreFigure,
}

/// Explore's pivot table and the notes that explain its figures.
pub struct ExploreTable {
    pub shared_credit: Option<super::coverage::Line>,
    pub credit: Option<String>,
    /// How much of the span's work names a group.
    pub coverage: Option<String>,
    /// The figure picked, or the whole table's, which Show runs opens.
    pub path: ExplorePath,
    /// The top-left cell: which dimension runs down and which across.
    pub corner: String,
    pub folded_folder_rows: bool,
    pub columns: Vec<ExploreHeading>,
    pub rows: Vec<ExploreRow>,
    pub total_heading: &'static str,
    /// Each column's total, under the rows.
    pub column_totals: Vec<ExploreFigure>,
    /// The total of the whole table, in words where it isn't valued yet.
    pub total: String,
}

/// The line above Explore's table: the figure the keyboard picked, by its
/// row's and column's names, or the table's total with nothing picked; and
/// the steps down a Show runs from it adds to the trail. A row's name and a
/// column's are their totals: no step for the axis they total.
#[derive(Clone, Debug, PartialEq)]
pub struct ExplorePath {
    /// The row's name, the column's, or Total.
    pub name: String,
    /// The Fonso id behind the primary name, if it names one.
    pub agent: Option<String>,
    /// The column's name beside a cell's row.
    pub detail: Option<String>,
    /// The Fonso id behind the secondary name, if it names one.
    pub detail_agent: Option<String>,
    pub figure: String,
    /// The line as a screen reader says it.
    pub label: String,
    pub steps: Vec<(Grouping, Key)>,
}

/// Explore's controls remain visible while its table is unread or failed.
pub struct ExploreControls {
    pub origin: Option<Stepper>,
    pub rows: DimensionPicker,
    pub columns: DimensionPicker,
    pub values_heading: &'static str,
    pub metric: Stepper,
}

pub struct Explore<'a> {
    pub computers: Option<super::coverage::Line>,
    /// Why the table still shows the last answer rather than a new one.
    pub stale: Option<String>,
    pub table: Result<ExploreTable, Notice<'a>>,
}

/// One cell's drill, except where a side is the aggregate Other group.
pub(super) fn cell_target(
    down: Grouping,
    row: &Key,
    across: Grouping,
    column: &Key,
) -> Option<Target> {
    (*row != Key::Other && *column != Key::Other).then(|| Target {
        place: Place::Cell {
            row: row.clone(),
            column: Some(column.clone()),
        },
        steps: vec![(down, row.clone()), (across, column.clone())],
    })
}

/// Explore's table and the choices of what goes down, across and into it.
pub fn explore<'a>(
    analytics: &'a Analytics,
    names: &Names,
    computers: &Machines<'_>,
    unlinked: bool,
) -> Explore<'a> {
    let unavailable = analytics.outside_unavailable() && !analytics.waiting().pending();
    let view = analytics.spend_view();
    let analytics = &view;
    let (down, across) = analytics.explore();
    let metric = analytics.explore_metric();
    let key = analytics.explore_key();
    let table = read(analytics, &key, unlinked).map(|report| {
        let worker_counts = analytics.reports.worker_checkout_counts(&key);
        let heading_name = |group, value| group_name(group, value, names, key.worker_folders);
        let folder_path = |group, value: &Key| {
            key.worker_folders
                && group == Grouping::Project
                && matches!(value, Key::Named(path) if path != UNKNOWN_WORKER_REPOSITORY)
        };
        let worker_checkouts = |group, value: &Key| match value {
            Key::Named(path) if group == Grouping::Project => worker_counts
                .get(path.as_str())
                .copied()
                .flatten()
                .map(checkout_words),
            _ => None,
        };
        let currency = currency(report);
        let table = table(report, down, across, metric, &currency, EXPLORE_SIZE);
        let drawn = |figures: &Figures| figures.value(metric, &currency);
        let top = table
            .cells
            .iter()
            .flatten()
            .flatten()
            .map(drawn)
            .fold(0_f64, f64::max);
        let columns: Vec<_> = table
            .columns
            .iter()
            .map(|key| ExploreHeading {
                name: heading_name(across, key),
                worker_checkouts: worker_checkouts(across, key),
                folder_path: folder_path(across, key),
                agent: agent_id(across, key).map(str::to_owned),
                pick: target(Place::Column(key.clone()), across, key).map(|t| pick(analytics, t)),
            })
            .collect();
        let rows: Vec<ExploreRow> = table
            .rows
            .iter()
            .enumerate()
            .map(|(r, row)| {
                let name = heading_name(down, row);
                let heading = ExploreHeading {
                    name: name.clone(),
                    worker_checkouts: worker_checkouts(down, row),
                    folder_path: folder_path(down, row),
                    agent: agent_id(down, row).map(str::to_owned),
                    pick: target(
                        Place::Cell {
                            row: row.clone(),
                            column: None,
                        },
                        down,
                        row,
                    )
                    .map(|t| pick(analytics, t)),
                };
                let cells = table.cells[r]
                    .iter()
                    .enumerate()
                    .map(|(c, held)| {
                        let value = ExploreFigure::of(held.as_ref(), metric, &currency);
                        let weight = held.as_ref().map_or(0., drawn);
                        ExploreCell {
                            label: format!("{name}, {}: {}", columns[c].name, value.spoken()),
                            value,
                            weight: (weight > 0.).then(|| weight / top),
                            pick: cell_target(down, row, across, &table.columns[c])
                                .map(|t| pick(analytics, t)),
                        }
                    })
                    .collect();
                ExploreRow {
                    heading,
                    cells,
                    total: ExploreFigure::of(Some(&table.row_totals[r]), metric, &currency),
                }
            })
            .collect();
        let column_totals = table
            .column_totals
            .iter()
            .map(|sum| ExploreFigure::of(Some(sum), metric, &currency))
            .collect();
        // The line above the table and the table's last corner have room for
        // the words a narrow column leaves to the pointer.
        let say = |figures: &Figures| worded(figures, metric, &currency);
        let total = say(&table.total);
        let path =
            explore_path(analytics, &table, &rows, &columns, say).unwrap_or_else(|| ExplorePath {
                name: "Total".into(),
                agent: None,
                detail: None,
                detail_agent: None,
                label: format!("Total: {}", spoken(&total)),
                figure: total.clone(),
                steps: Vec::new(),
            });
        ExploreTable {
            shared_credit: analytics
                .reports
                .coverage(&key)
                .and_then(super::coverage::credit_line),
            credit: (metric == Metric::Paid)
                .then(|| super::credit::report_note(report))
                .flatten(),
            coverage: coverage(report),
            path,
            corner: format!("{} ↓ {} →", split_label(down), split_label(across)),
            folded_folder_rows: key.worker_folders && down == Grouping::Project,
            columns,
            rows,
            total_heading: "Total",
            column_totals,
            total,
        }
    });
    Explore {
        computers: analytics.reports.scope_line(&key, computers),
        stale: analytics.reports.stale(&key),
        table: if unavailable {
            Err(Notice::Failed(
                "Spending Tracker can’t separate outside usage. Check for updates.",
            ))
        } else {
            table
        },
    }
}

pub fn explore_controls(analytics: &Analytics) -> ExploreControls {
    let (down, across) = analytics.explore();
    ExploreControls {
        origin: analytics.can_switch_usage().then(|| {
            stepper(
                if analytics.unmanaged() {
                    "Unmanaged"
                } else {
                    "CortexKit"
                },
                "u",
            )
        }),
        rows: dimension_picker("Rows", down, across, "y", analytics.worker_folders),
        columns: dimension_picker("Columns", across, down, "x", analytics.worker_folders),
        values_heading: "Values",
        metric: stepper(analytics.explore_metric().label(), "m"),
    }
}

fn group_name(group: Grouping, value: &Key, names: &Names, folded: bool) -> String {
    if folded && group == Grouping::Project {
        match value {
            Key::Unknown => return "No folder".into(),
            Key::Named(name) if name == UNKNOWN_WORKER_REPOSITORY => {
                return "Worker checkouts of an unknown repository".into();
            }
            _ => {}
        }
    }
    display(group, value, names)
}

fn checkout_words(count: u64) -> String {
    if count == 1 {
        "1 worker checkout".into()
    } else {
        format!("{count} worker checkouts")
    }
}

/// The line above Explore's table for what the keyboard picked, or `None`
/// with nothing picked in the table shown.
fn explore_path(
    analytics: &SpendView<'_>,
    table: &Table,
    rows: &[ExploreRow],
    columns: &[ExploreHeading],
    say: impl Fn(&Figures) -> String,
) -> Option<ExplorePath> {
    let picked = analytics.picked.as_ref()?;
    let row_at = |key: &Key| table.rows.iter().position(|row| row == key);
    let column_at = |key: &Key| table.columns.iter().position(|column| column == key);
    let (name, agent, detail, detail_agent, figure) = match &picked.place {
        Place::Cell {
            row,
            column: Some(column),
        } => {
            let (r, c) = (row_at(row)?, column_at(column)?);
            (
                rows[r].heading.name.clone(),
                rows[r].heading.agent.clone(),
                Some(columns[c].name.clone()),
                columns[c].agent.clone(),
                say(&table.cells[r][c].clone().unwrap_or_default()),
            )
        }
        Place::Cell { row, column: None } => {
            let r = row_at(row)?;
            (
                rows[r].heading.name.clone(),
                rows[r].heading.agent.clone(),
                None,
                None,
                say(&table.row_totals[r]),
            )
        }
        Place::Column(column) => {
            let c = column_at(column)?;
            (
                columns[c].name.clone(),
                columns[c].agent.clone(),
                None,
                None,
                say(&table.column_totals[c]),
            )
        }
        Place::Legend | Place::List(_) | Place::Changes => return None,
    };
    let label = match &detail {
        Some(detail) => format!("{name}, {detail}: {}", spoken(&figure)),
        None => format!("{name}: {}", spoken(&figure)),
    };
    Some(ExplorePath {
        name,
        agent,
        detail,
        detail_agent,
        figure,
        label,
        steps: picked.steps.clone(),
    })
}

/// What the Overview's chart and ranked lists count.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Metric {
    /// Paid on API keys, plus each plan's fee spread over the work the plan
    /// covered: an estimate, and the figure the place opens on.
    #[default]
    Deduced,
    /// Every call priced at its provider's published API rates on its day.
    ListValue,
    /// Money a provider charged per token, on API keys.
    Paid,
    /// What the plans saved: the work at list price less its deduced cost.
    Saved,
    Tokens,
    Calls,
}

impl Metric {
    pub const ALL: [Metric; 6] = [
        Metric::Deduced,
        Metric::ListValue,
        Metric::Paid,
        Metric::Saved,
        Metric::Tokens,
        Metric::Calls,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Metric::Deduced => "Deduced cost",
            Metric::ListValue => "At API list price",
            Metric::Paid => "Paid on API keys",
            Metric::Saved => "Saved by plans",
            Metric::Tokens => "Tokens",
            Metric::Calls => "Model calls",
        }
    }

    pub fn next(self) -> Metric {
        let at = Self::ALL.iter().position(|m| *m == self).unwrap_or(0);
        Self::ALL[(at + 1) % Self::ALL.len()]
    }

    /// Whether the figure is money.
    pub fn money(self) -> bool {
        !matches!(self, Metric::Tokens | Metric::Calls)
    }

    /// Whether the figure is worked out by rule rather than recorded, which
    /// the place marks "≈".
    pub fn estimate(self) -> bool {
        matches!(self, Metric::Deduced | Metric::Saved)
    }

    /// Whether the figure is valued by Astrocyte, and so in dollars whatever
    /// currency the calls were charged in.
    pub fn valued(self) -> bool {
        matches!(self, Metric::Deduced | Metric::ListValue | Metric::Saved)
    }
}

/// The dimensions the place splits work by, in the order the chart's split
/// and Explore's rows and columns step through them.
pub const SPLITS: [Grouping; 13] = [
    Grouping::Model,
    Grouping::Alfonso,
    Grouping::ParentAlfonso,
    Grouping::Workload,
    Grouping::Workspace,
    Grouping::ProjectId,
    Grouping::Provider,
    Grouping::Harness,
    Grouping::Runner,
    Grouping::Project,
    Grouping::Account,
    Grouping::ChargeBasis,
    Grouping::Plan,
];

/// A dimension's name for the person.
pub fn split_label(grouping: Grouping) -> &'static str {
    match grouping {
        Grouping::Provider => "Provider",
        Grouping::Model => "Model",
        Grouping::Account => "Account",
        Grouping::AuthSelection => "Sign-in",
        Grouping::ChargeBasis => "What paid",
        Grouping::WorkClass => "Kind of work",
        // The folder the call ran in, which every call has; `ProjectId` is
        // the project a publisher attributed it to, by name.
        Grouping::Project => "Project folder",
        // What recorded the call: Thalamus's runner for every program it
        // runs, so not what the person would call the program.
        Grouping::Producer => "Recorded by",
        Grouping::Harness => "Program",
        Grouping::Runner => "Runner",
        Grouping::Plan => "Plan",
        Grouping::PlanAccount => "Plan account",
        Grouping::Alfonso => "Fonso",
        Grouping::ParentAlfonso => "Delegating Fonso",
        Grouping::Workload => "Workload",
        Grouping::ProjectId => "Project",
        Grouping::Workspace => "Workspace",
    }
}

/// How many series the chart shows on its own, and how many rows a ranked
/// list and the biggest changes show.
/// The Overview's ranked lists for the whole fleet, each read on its own.
pub const LISTS: [Grouping; 4] = [
    Grouping::Alfonso,
    Grouping::Workload,
    Grouping::Model,
    Grouping::ProjectId,
];

pub const TOP: usize = 6;
pub const LIST_ROWS: usize = 7;
pub const CHANGE_ROWS: usize = 6;
/// Explore's table: its largest rows and columns, each with an "Other".
pub const EXPLORE_SIZE: (usize, usize) = (14, 6);

/// The path a drill goes down when it is on the dimension the chart splits
/// by: the chart then splits by the next one, so each step shows the level
/// below.
pub const DRILL_PATH: [Grouping; 5] = [
    Grouping::Workspace,
    Grouping::ProjectId,
    Grouping::Alfonso,
    Grouping::Workload,
    Grouping::Model,
];

/// The split after `grouping`, wrapping.
pub fn next_split(grouping: Grouping) -> Grouping {
    let at = SPLITS.iter().position(|g| *g == grouping).unwrap_or(0);
    SPLITS[(at + 1) % SPLITS.len()]
}

/// Every token a measurement counted: what was sent, read from cache and
/// written to it, and what came back. Output already includes reasoning;
/// reasoning counts alone only where a row stated no output. None when no
/// role was stated, which is unknown, not zero.
pub fn token_total(tokens: &Tokens) -> Option<u64> {
    let parts = [
        tokens.input,
        tokens.cache_read,
        tokens.cache_write,
        tokens.output.or(tokens.reasoning),
    ];
    parts
        .iter()
        .any(Option::is_some)
        .then(|| parts.iter().flatten().sum())
}

/// A USD valuation can be absent (`None`), awaiting computation, or computed.
/// Computed lower bounds retain the amount already known without claiming it
/// covers pending hours, pending fee days or measurements lacking a usable rate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Valuation {
    Pending,
    Computed { nanos: i64, lower_bound: bool },
}

impl Valuation {
    fn new(nanos: i64, pending: bool, lower_bound: bool) -> Self {
        if pending && nanos == 0 {
            Self::Pending
        } else {
            Self::Computed {
                nanos,
                lower_bound: pending || lower_bound,
            }
        }
    }

    fn add(self, other: Self) -> Self {
        match (self, other) {
            (Self::Pending, Self::Pending) => Self::Pending,
            (Self::Pending, Self::Computed { nanos, .. })
            | (Self::Computed { nanos, .. }, Self::Pending) => Self::Computed {
                nanos,
                lower_bound: true,
            },
            (
                Self::Computed {
                    nanos: a,
                    lower_bound: a_bound,
                },
                Self::Computed {
                    nanos: b,
                    lower_bound: b_bound,
                },
            ) => Self::Computed {
                nanos: a + b,
                lower_bound: a_bound || b_bound,
            },
        }
    }

    /// Dollars for drawing, never a numeric zero for an uncomputed valuation.
    pub fn for_drawing(self) -> Option<f64> {
        match self {
            Self::Pending => None,
            Self::Computed { nanos, .. } => Some(nanos as f64 / 1e9),
        }
    }
}

/// One row's or served currency total's list value, without changing its basis
/// to recorded spend. Known missing rates and untested tiers make a lower bound.
pub fn list_value(amounts: &Amounts) -> Option<Valuation> {
    let value = amounts.list_value.as_ref()?;
    Some(Valuation::new(
        value.nanos,
        value.not_yet_valued_hours > 0,
        value.unvalued.measurements > 0 || value.base_rate_tier_untested_tokens > 0,
    ))
}

/// One recorded-USD row's or served USD total's cost, including fee shares.
pub fn deduced_cost(amounts: &Amounts) -> Option<Valuation> {
    let value = amounts.deduced.as_ref()?;
    Some(Valuation::new(value.nanos, value.pending_days > 0, false))
}

/// Fee disclosures belong to the served USD total, not to a sum of row fees.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FeeDiagnostics {
    pub unspread_nanos: Option<i64>,
    pub non_usd_plans: Option<u64>,
    pub conflict_plans: Option<u64>,
}

pub fn usd_fee_diagnostics(report: &Report) -> Option<FeeDiagnostics> {
    let total = report
        .totals
        .iter()
        .find(|total| total.currency.as_deref() == Some("USD"))?;
    Some(FeeDiagnostics {
        unspread_nanos: total.deduced_unspread_nanos,
        non_usd_plans: total.deduced_non_usd_plans,
        conflict_plans: total.deduced_conflict_plans,
    })
}

fn add_valuation(sum: &mut Option<Valuation>, part: Option<Valuation>) {
    if let Some(part) = part {
        *sum = Some(sum.map_or(part, |sum| sum.add(part)));
    }
}

/// One population's figures, added up from Astrocyte's amounts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Figures {
    pub tokens: u64,
    /// Some measurement's token count is unknown, so `tokens` is at least.
    pub tokens_bound: bool,
    pub calls: u64,
    /// Money charged, by currency, in billionths. Calls in no currency are
    /// not free; they are counted in `unpriced`.
    pub paid: BTreeMap<String, i64>,
    pub unpriced: u64,
    pub list_value: Option<Valuation>,
    pub deduced_cost: Option<Valuation>,
}

impl Figures {
    pub fn add(&mut self, amounts: &Amounts) {
        self.tokens += token_total(&amounts.tokens).unwrap_or(0);
        self.tokens_bound |= amounts
            .unknown_quantities
            .as_ref()
            .is_some_and(|unknown| unknown.values().any(|count| *count > 0));
        self.calls += amounts.events_total;
        if let Some(currency) = &amounts.currency {
            *self.paid.entry(currency.clone()).or_default() += amounts.total_nanos;
        }
        self.unpriced += amounts.events_unpriced;
        add_valuation(&mut self.list_value, list_value(amounts));
        add_valuation(&mut self.deduced_cost, deduced_cost(amounts));
    }

    /// Adds what is already added up, keeping what each part still lacks.
    pub fn merge(&mut self, part: &Figures) {
        self.tokens += part.tokens;
        self.tokens_bound |= part.tokens_bound;
        self.calls += part.calls;
        for (currency, nanos) in &part.paid {
            *self.paid.entry(currency.clone()).or_default() += nanos;
        }
        self.unpriced += part.unpriced;
        add_valuation(&mut self.list_value, part.list_value);
        add_valuation(&mut self.deduced_cost, part.deduced_cost);
    }

    /// The figure `metric` counts; recorded money in `currency`, valued
    /// money in dollars. None when Astrocyte hasn't valued it yet, or sent
    /// no valuation for this work: never a zero standing in for unknown.
    pub fn amount(&self, metric: Metric, currency: &str) -> Option<f64> {
        match metric {
            Metric::Tokens => Some(self.tokens as f64),
            Metric::Calls => Some(self.calls as f64),
            Metric::Paid => Some(self.paid.get(currency).copied().unwrap_or(0) as f64 / 1e9),
            Metric::ListValue => self.list_value?.for_drawing(),
            Metric::Deduced => self.deduced_cost?.for_drawing(),
            // What a plan saved can't be told while its fee for some days is
            // still to be spread: the deduced cost would only grow.
            Metric::Saved => match (self.list_value?, self.deduced_cost?) {
                (
                    Valuation::Computed { nanos: list, .. },
                    Valuation::Computed {
                        nanos: deduced,
                        lower_bound: false,
                    },
                ) => Some((list - deduced) as f64 / 1e9),
                _ => None,
            },
        }
    }

    /// [`Self::amount`] as a number to draw, where a figure not valued yet
    /// draws nothing. A plan that cost more than its work at list price has
    /// a negative saving: charts can't stack a negative bar, so it draws as
    /// zero. Only heights, widths and shading may use this: words and sums
    /// come from `amount`, which keeps the minus and what isn't known.
    pub fn value(&self, metric: Metric, currency: &str) -> f64 {
        self.amount(metric, currency).unwrap_or(0.).max(0.)
    }

    /// Whether the figure is a lower bound: unknown token counts for
    /// tokens, calls not priced yet for money, and for valued money, calls
    /// with no published rate or hours not valued yet.
    pub fn bound(&self, metric: Metric) -> bool {
        let short = |valuation: Option<Valuation>| {
            matches!(
                valuation,
                Some(Valuation::Computed {
                    lower_bound: true,
                    ..
                })
            )
        };
        match metric {
            Metric::Tokens => self.tokens_bound,
            Metric::Calls => false,
            Metric::Paid => self.unpriced > 0,
            Metric::ListValue | Metric::Saved => short(self.list_value),
            Metric::Deduced => short(self.deduced_cost),
        }
    }
}

/// The figures for a single row or served currency total.
pub fn figures(amounts: &Amounts) -> Figures {
    let mut figures = Figures::default();
    figures.add(amounts);
    figures
}

/// A report's served totals, added across currencies.
pub fn totals(report: &Report) -> Figures {
    let mut figures = Figures::default();
    for total in &report.totals {
        figures.add(total);
    }
    figures
}

/// The currency money is drawn in: dollars when any call was paid in them,
/// else the currency with the most charged.
pub fn currency(report: &Report) -> String {
    let paid = totals(report).paid;
    if paid.contains_key("USD") {
        return "USD".into();
    }
    paid.into_iter()
        .max_by_key(|(_, nanos)| *nanos)
        .map_or_else(|| "USD".into(), |(currency, _)| currency)
}

/// A series in a split: a group key, the calls whose key Astrocyte doesn't
/// know, or every key past the ones drawn on their own.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Key {
    Named(String),
    Unknown,
    Other,
}

impl Key {
    fn of(value: Option<&Option<String>>) -> Key {
        match value {
            Some(Some(name)) => Key::Named(name.clone()),
            _ => Key::Unknown,
        }
    }

    pub fn label(&self) -> &str {
        match self {
            Key::Named(name) => name,
            Key::Unknown => "Not known",
            Key::Other => "Other",
        }
    }
}

/// Each group's figures over the whole report, largest first by `metric`.
pub fn ranked(
    report: &Report,
    grouping: Grouping,
    metric: Metric,
    currency: &str,
) -> Vec<(Key, Figures)> {
    let mut by: HashMap<Key, Figures> = HashMap::new();
    for row in &report.rows {
        by.entry(Key::of(row.groups.get(&grouping)))
            .or_default()
            .add(&row.amounts);
    }
    let mut ranked: Vec<(Key, Figures)> = by.into_iter().collect();
    ranked.sort_by(|(ka, a), (kb, b)| {
        b.value(metric, currency)
            .total_cmp(&a.value(metric, currency))
            .then_with(|| ka.cmp(kb))
    });
    ranked
}

/// The stacked bars: a bar per bucket, a segment per series.
#[derive(Clone, Debug, PartialEq)]
pub struct Stack {
    /// Largest first, then "Not known" where it is not among them, then
    /// "Other".
    pub keys: Vec<Key>,
    pub bars: Vec<Bar>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Bar {
    pub start_ms: i64,
    pub end_ms: i64,
    /// One value per key, in the stack's order.
    pub values: Vec<f64>,
    /// Exact figures in the same series order, including valuation status.
    pub figures: Vec<Figures>,
    pub bound: bool,
}

/// `report`'s rows as stacked bars by `grouping`: the `top` largest series
/// on their own, the rest as "Other". "Not known" always keeps its own
/// series, so calls no one can place stay visible.
pub fn stack(
    report: &Report,
    grouping: Grouping,
    metric: Metric,
    currency: &str,
    top: usize,
) -> Stack {
    let ranked = ranked(report, grouping, metric, currency);
    let mut keys: Vec<Key> = ranked
        .iter()
        .map(|(key, _)| key.clone())
        .filter(|key| *key != Key::Unknown)
        .take(top)
        .collect();
    let others = ranked
        .iter()
        .any(|(key, _)| *key != Key::Unknown && !keys.contains(key));
    if ranked.iter().any(|(key, _)| *key == Key::Unknown) {
        keys.push(Key::Unknown);
    }
    if others {
        keys.push(Key::Other);
    }
    let mut bars: BTreeMap<(i64, i64), Vec<Figures>> = BTreeMap::new();
    for row in &report.rows {
        let key = Key::of(row.groups.get(&grouping));
        let index = keys
            .iter()
            .position(|k| *k == key)
            .unwrap_or(keys.len().saturating_sub(1));
        let figures = bars
            .entry((row.bucket_start_ms, row.bucket_end_ms))
            .or_insert_with(|| vec![Figures::default(); keys.len()]);
        figures[index].add(&row.amounts);
    }
    Stack {
        keys,
        bars: bars
            .into_iter()
            .map(|((start_ms, end_ms), figures)| Bar {
                start_ms,
                end_ms,
                values: figures.iter().map(|f| f.value(metric, currency)).collect(),
                bound: figures.iter().any(|f| f.bound(metric)),
                figures,
            })
            .collect(),
    }
}

/// An ungrouped report added up per bucket, for the period before's line.
pub fn series(report: &Report) -> Vec<(i64, i64, Figures)> {
    let mut by: BTreeMap<(i64, i64), Figures> = BTreeMap::new();
    for row in &report.rows {
        by.entry((row.bucket_start_ms, row.bucket_end_ms))
            .or_default()
            .add(&row.amounts);
    }
    by.into_iter()
        .map(|((start, end), figures)| (start, end, figures))
        .collect()
}

/// `at_ms` moved `days` later on `zone`'s calendar, keeping its time of day
/// across a clock change. An hour the clock shows twice that day is its
/// first; one it skips, as midnight is in some places, is the next there is.
pub fn later<Tz: TimeZone>(zone: &Tz, at_ms: i64, days: u64) -> Option<i64> {
    let at = zone.timestamp_millis_opt(at_ms).single()?.naive_local();
    super::range::first_instant(zone, at.checked_add_days(Days::new(days))?)
        .map(|at| at.timestamp_millis())
}

/// The buckets that are over, on both sides of a comparison. The one under
/// way (today, or this hour when a single day is read by the hour) is left
/// out with the one that would land on it, so a half-finished day never
/// reads as a drop.
struct Whole<Tz: TimeZone> {
    zone: Tz,
    days: u64,
    /// The span ended before today, so every bucket of both periods is over.
    closed: bool,
    start: i64,
    end: i64,
}

impl<Tz: TimeZone> Whole<Tz> {
    fn of(span: Span, at: &DateTime<Tz>, by_day: bool) -> Self {
        let dates = span.dates(at.date_naive());
        let days = dates.day_count();
        let closed = dates.last != at.date_naive();
        let (start, end) = span.bounds(at.clone());
        let (today, _) = Span::Today.bounds(at.clone());
        let hour = 60 * 60 * 1000;
        let end = if closed {
            end
        } else if days == 1 && !by_day {
            today + (at.timestamp_millis() - today).max(0) / hour * hour
        } else {
            today
        };
        Self {
            zone: at.timezone(),
            days,
            closed,
            start,
            end,
        }
    }

    /// Whether any bucket is over: none is in the first hour of a day, or in
    /// a day in progress that is read as one bucket.
    fn any(&self) -> bool {
        self.start < self.end
    }

    fn now(&self, bucket_start_ms: i64) -> bool {
        bucket_start_ms < self.end
    }

    fn before(&self, bucket_start_ms: i64) -> bool {
        if self.closed {
            bucket_start_ms < self.start
        } else {
            later(&self.zone, bucket_start_ms, self.days).is_some_and(|at| at < self.end)
        }
    }
}

/// The figures a percentage is worked out from: the span's and the period
/// before's, over the buckets that are over. None while there are none.
fn compared<Tz: TimeZone>(
    span: Span,
    now: &Report,
    before: &Report,
    at: DateTime<Tz>,
    by_day: bool,
) -> Option<(Figures, Figures)> {
    let whole = Whole::of(span, &at, by_day);
    if !whole.any() {
        return None;
    }
    if whole.closed {
        return Some((totals(now), totals(before)));
    }
    let sum = |report: &Report, counts: &dyn Fn(i64) -> bool| {
        let mut figures = Figures::default();
        for row in &report.rows {
            if counts(row.bucket_start_ms) {
                figures.add(&row.amounts);
            }
        }
        figures
    };
    Some((
        sum(now, &|start| whole.now(start)),
        sum(before, &|start| whole.before(start)),
    ))
}

/// Explore's table: one dimension down, another across.
#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    pub rows: Vec<Key>,
    pub columns: Vec<Key>,
    /// `cells[row][column]`, None where the two have no work in common.
    pub cells: Vec<Vec<Option<Figures>>>,
    pub row_totals: Vec<Figures>,
    pub column_totals: Vec<Figures>,
    pub total: Figures,
}

/// A two-dimension report as a table of the `rows` largest row keys by the
/// `columns` largest column keys, each with an "Other" for the rest.
pub fn table(
    report: &Report,
    down: Grouping,
    across: Grouping,
    metric: Metric,
    currency: &str,
    (rows, columns): (usize, usize),
) -> Table {
    let pick = |grouping: Grouping, limit: usize| {
        let ranked = ranked(report, grouping, metric, currency);
        let mut keys: Vec<Key> = ranked.iter().take(limit).map(|(k, _)| k.clone()).collect();
        if ranked.len() > limit {
            keys.push(Key::Other);
        }
        keys
    };
    let rows = pick(down, rows);
    let columns = pick(across, columns);
    let place = |keys: &[Key], key: Key| {
        keys.iter()
            .position(|k| *k == key)
            .unwrap_or(keys.len().saturating_sub(1))
    };
    let mut cells: Vec<Vec<Option<Figures>>> = vec![vec![None; columns.len()]; rows.len()];
    let mut row_totals = vec![Figures::default(); rows.len()];
    let mut column_totals = vec![Figures::default(); columns.len()];
    let mut total = Figures::default();
    for row in &report.rows {
        let r = place(&rows, Key::of(row.groups.get(&down)));
        let c = place(&columns, Key::of(row.groups.get(&across)));
        cells[r][c]
            .get_or_insert_with(Figures::default)
            .add(&row.amounts);
        row_totals[r].add(&row.amounts);
        column_totals[c].add(&row.amounts);
        total.add(&row.amounts);
    }
    Table {
        rows,
        columns,
        cells,
        row_totals,
        column_totals,
        total,
    }
}

/// When the ledger last heard from every producer: the earliest of their
/// last successful reads, or None when Astrocyte can't say.
pub fn current_as_of(freshness: &IngestFreshness) -> Option<i64> {
    let times: Vec<Option<i64>> = freshness
        .producers
        .iter()
        .map(|producer| producer.last_success_ms)
        .collect();
    if times.is_empty() || times.iter().any(Option::is_none) {
        return None;
    }
    times.into_iter().flatten().min()
}

/// What the readers of a report need from its rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RowUse {
    /// At least one reader uses the individual time buckets.
    Buckets,
    /// All readers only sum figures by group over the span.
    Totals,
    /// Explore's companion range, grouped only by project so a checkout
    /// used by more than one group or bucket is counted once.
    WorkerCheckouts,
}

/// A report's exact scope, origin, span, groups, filters, and kind of rows.
/// A filter value of `None` selects the unnamed group.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ReportKey {
    pub computers: Computers,
    pub origin: Option<Origin>,
    pub span: Span,
    pub groups: Vec<Grouping>,
    pub previous: bool,
    pub filters: Vec<(Grouping, Option<String>)>,
    pub row_use: RowUse,
    pub worker_folders: bool,
}

impl ReportKey {
    /// Uses the table's key so a reply can only annotate the matching table.
    pub fn worker_checkout_key(&self) -> Option<Self> {
        (self.worker_folders && self.groups.contains(&Grouping::Project)).then(|| Self {
            row_use: RowUse::WorkerCheckouts,
            ..self.clone()
        })
    }
}

/// A report read going out.
#[derive(Clone, Debug, PartialEq)]
pub struct ReportAsk {
    pub key: ReportKey,
    pub request: Request,
    ticket: ReadTicket,
    tab: Tab,
}

/// Together with ReportKey, these identify a retained query. The rolling
/// end of an unfinished day and the connection epoch do not change it.
struct Calendar {
    start_day: NaiveDate,
    asked_day: NaiveDate,
    grain: Grain,
    zone: String,
    long: bool,
    ends_today: bool,
    finished_day: bool,
}

impl Calendar {
    fn matches(&self, start_day: NaiveDate, grain: Grain, zone: &str) -> bool {
        self.start_day == start_day && self.grain == grain && self.zone == zone
    }

    fn open_day_changed(&self, today: NaiveDate) -> bool {
        self.ends_today && self.asked_day != today
    }
}

/// Why a report its reader wants by the hour came by the day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ByDay {
    /// The reply by the hour was too large.
    TooLarge,
    /// Astrocyte counts hours only in zones that are whole hours from UTC,
    /// which India's and Newfoundland's, for example, aren't.
    Zone,
}

impl ByDay {
    /// The reason a refusal gives, if it is one that days get round.
    fn of(failure: &Failure) -> Option<Self> {
        if reply_too_large(failure).is_some() {
            return Some(Self::TooLarge);
        }
        matches!(failure, Failure::Refused { code, .. } if code == "hour_timezone_unsupported")
            .then_some(Self::Zone)
    }

    /// Why the chart shows days in place of hours.
    fn note(self) -> &'static str {
        match self {
            Self::TooLarge => "Shown by the day because this span is too detailed by the hour.",
            Self::Zone => {
                "Shown by the day: this computer’s time zone can’t be counted by the hour."
            }
        }
    }

    /// Why the day in progress can't be compared: against a whole day it
    /// would always read as a drop, and its hours aren't known.
    fn why_not(self) -> &'static str {
        match self {
            Self::TooLarge => {
                "Compare needs figures by the hour, and this day is too detailed for that."
            }
            Self::Zone => {
                "Compare needs figures by the hour, which this computer’s time zone doesn’t allow."
            }
        }
    }
}

/// Why `span` can't be compared with the period before, when its figures came
/// by the day for the reason `by_day`. Only the day in progress can't: a day
/// that has ended is a whole one, as the day before it is.
fn why_not(span: Span, today: NaiveDate, by_day: Option<ByDay>) -> Option<&'static str> {
    by_day
        .filter(|_| span.dates(today).first == today)
        .map(ByDay::why_not)
}

struct Answer {
    result: Result<Report, String>,
    coverage: Option<Coverage<ComputerReport>>,
    by_day: Option<ByDay>,
    /// All computers were asked for, but only this one could be read: the
    /// list of the others couldn't be.
    alone: bool,
    bytes: usize,
}

struct ReportError {
    failure: Failure,
    words: String,
}

#[derive(Default)]
struct Entry {
    answer: Option<Arc<Answer>>,
    error: Option<Arc<ReportError>>,
    calendar: Option<Calendar>,
    pending: PendingRead<ReadTicket>,
    too_large: bool,
    by_day: Option<ByDay>,
    /// The same read asked another way, after a refusal that has one.
    retry: Option<Request>,
    asked: Option<Instant>,
    answered: Option<Instant>,
    last_used: u64,
    revisited: bool,
}

/// The reports read, by what they were read for.
#[derive(Default)]
pub struct Reports {
    by: HashMap<ReportKey, Entry>,
    epoch: Option<u64>,
    visible_tab: Option<Tab>,
    wanted: Vec<ReportKey>,
    pinned: Vec<ReportKey>,
    visit: u64,
    // Issued numbers outlive evicted entries: returning to the same groups
    // and filters must not let an older read match a new one.
    issue: u64,
    last_visible_read: Option<std::time::Duration>,
}

impl Reports {
    pub(super) fn last_visible_read(&self) -> Option<std::time::Duration> {
        self.last_visible_read
    }

    pub(super) fn in_flight(&self, ask: &ReportAsk) -> bool {
        self.by
            .get(&ask.key)
            .is_some_and(|entry| entry.pending.ticket() == Some(ask.ticket))
    }
    /// Keep the exact answers that were shown even if a refresh replaces a key
    /// or the clock moves its request to another day. Rows are shared with the cache.
    pub(super) fn drawn(&self, keys: &[ReportKey]) -> Self {
        Self {
            by: keys
                .iter()
                .filter_map(|key| {
                    let entry = self.by.get(key)?;
                    Some((
                        key.clone(),
                        Entry {
                            answer: entry.answer.clone(),
                            error: entry.error.clone(),
                            ..Entry::default()
                        },
                    ))
                })
                .collect(),
            ..Self::default()
        }
    }

    pub(super) fn same_answers(&self, keys: &[ReportKey], drawn: &Self) -> bool {
        fn same<T>(a: Option<&Arc<T>>, b: Option<&Arc<T>>) -> bool {
            match (a, b) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            }
        }
        keys.iter().all(|key| {
            let a = self.by.get(key);
            let b = drawn.by.get(key);
            same(
                a.and_then(|e| e.answer.as_ref()),
                b.and_then(|e| e.answer.as_ref()),
            ) && same(
                a.and_then(|e| e.error.as_ref()),
                b.and_then(|e| e.error.as_ref()),
            )
        })
    }

    pub(super) fn replacing(&self, keys: &[ReportKey]) -> bool {
        keys.iter().any(|key| {
            self.by
                .get(key)
                .is_some_and(|entry| entry.pending.ticket().is_some() || entry.retry.is_some())
        })
    }
    /// A report row identifies its groups by name, not position. Reuse an
    /// existing query in either order without changing its ticket or filters.
    pub(super) fn pair_key(&self, mut key: ReportKey) -> ReportKey {
        if !self.by.contains_key(&key) {
            key.groups.reverse();
            if !self.by.contains_key(&key) {
                key.groups.reverse();
            }
        }
        key
    }

    /// The last good read for `key`, or why there has been none.
    pub fn get(&self, key: &ReportKey) -> Option<&Result<Report, String>> {
        Some(&self.by.get(key)?.answer.as_ref()?.result)
    }

    /// Why the latest read for `key` failed, when an earlier one stands.
    pub fn failed(&self, key: &ReportKey) -> Option<&str> {
        let entry = self.by.get(key)?;
        entry.answer.as_ref()?.result.as_ref().ok()?;
        let error = entry.error.as_ref()?;
        error.failure.damage().is_none().then_some(&error.words)
    }

    /// The latest error for this query, with or without a last good read.
    pub fn latest_error(&self, key: &ReportKey) -> Option<&Failure> {
        Some(&self.by.get(key)?.error.as_ref()?.failure)
    }

    /// The computers described by this entry's last good read.
    pub fn coverage(&self, key: &ReportKey) -> Option<&Coverage<ComputerReport>> {
        self.by.get(key)?.answer.as_ref()?.coverage.as_ref()
    }

    fn worker_checkout_counts(&self, table: &ReportKey) -> BTreeMap<&str, Option<u64>> {
        let mut counts = BTreeMap::new();
        if let Some(key) = table.worker_checkout_key()
            && self.latest_error(&key).is_none()
            && self.comparable(table.computers, table, &key)
            && let Some(Ok(report)) = self.get(&key)
            && let Some(first) = report.rows.first()
        {
            for row in &report.rows {
                // Counts are distinct only within one bucket, never across buckets.
                if (row.bucket_start_ms, row.bucket_end_ms)
                    != (first.bucket_start_ms, first.bucket_end_ms)
                {
                    return BTreeMap::new();
                }
                if let Some(Some(project)) = row.groups.get(&Grouping::Project)
                    && project != UNKNOWN_WORKER_REPOSITORY
                {
                    counts
                        .entry(project.as_str())
                        .and_modify(|count| *count = None)
                        .or_insert(row.worker_checkouts.filter(|&count| count > 0));
                }
            }
        }
        counts
    }

    /// A local read has no computer list. A combined comparison needs
    /// two lists: absence never means every computer answered.
    pub(super) fn comparable(
        &self,
        scope: Computers,
        current: &ReportKey,
        previous: &ReportKey,
    ) -> bool {
        match (scope, self.coverage(current), self.coverage(previous)) {
            (Computers::This, None, None) => true,
            (Computers::All, Some(now), Some(before)) => {
                super::coverage::same_contributors(now, before)
            }
            // Both are this computer's, because the others couldn't be listed.
            (Computers::All, None, None) => self.alone(current) && self.alone(previous),
            _ => false,
        }
    }

    /// Whether the figures are this computer's though all were asked for.
    fn alone(&self, key: &ReportKey) -> bool {
        self.by
            .get(key)
            .and_then(|entry| entry.answer.as_ref())
            .is_some_and(|answer| answer.alone)
    }

    /// Which computers this entry's last good read covers, where that needs saying.
    fn scope_line(
        &self,
        key: &ReportKey,
        computers: &Machines<'_>,
    ) -> Option<super::coverage::Line> {
        if self.alone(key) {
            return Some(super::coverage::only_this());
        }
        self.coverage(key)
            .and_then(|coverage| super::coverage::line(coverage, computers))
    }

    fn stale(&self, key: &ReportKey) -> Option<String> {
        self.failed(key)
            .map(|reason| format!("Showing the last read. The latest failed: {reason}"))
    }

    fn computer_line(
        &self,
        key: &ReportKey,
        computers: &Machines<'_>,
    ) -> Option<super::coverage::Line> {
        let line = self.scope_line(key, computers);
        if let Some(mut words) = self.stale(key) {
            if let Some(line) = line {
                words.push(' ');
                words.push_str(&line.words);
            }
            return Some(super::coverage::Line {
                words,
                warning: true,
            });
        }
        line
    }

    /// The main figures already name their computers. Repeat the notice
    /// beside another block only when its answer tells a different story.
    fn difference(
        &self,
        main: &ReportKey,
        key: &ReportKey,
        computers: &Machines<'_>,
    ) -> Option<super::coverage::Line> {
        self.difference_using(main, key, |entry| self.computer_line(entry, computers))
    }

    fn difference_using(
        &self,
        main: &ReportKey,
        key: &ReportKey,
        notice: impl Fn(&ReportKey) -> Option<super::coverage::Line>,
    ) -> Option<super::coverage::Line> {
        if main == key {
            return None;
        }
        let line = notice(key);
        if let Some((now, other)) = self.coverage(main).zip(self.coverage(key))
            && !super::coverage::same_contributors(now, other)
        {
            return line.or_else(|| {
                Some(super::coverage::Line {
                    words: "Includes only this computer.".into(),
                    warning: true,
                })
            });
        }
        line.filter(|line| notice(main).as_ref() != Some(line))
    }

    pub(super) fn on_epoch(&mut self, epoch: u64) {
        if self
            .epoch
            .replace(epoch)
            .is_some_and(|prior| prior != epoch)
        {
            self.tracker_restarted();
        }
    }

    /// Retire in-flight reads and the old refresh deadlines. Keep the last
    /// figures with their coverage until the visible reports answer again.
    pub fn tracker_restarted(&mut self) {
        for entry in self.by.values_mut() {
            entry.restart();
        }
        self.trim();
    }

    pub(super) fn clear(&mut self) {
        self.by.clear();
    }

    pub(super) fn clear_scope(&mut self, computers: Computers) {
        self.by.retain(|key, _| key.computers != computers);
    }

    /// Whether `key` should be read now: never read, failed more than
    /// [`RETRY_AFTER`] ago, or a short report stood for [`REREAD`], unless it
    /// is on its way or its reply was too large.
    pub fn due(&self, key: &ReportKey) -> bool {
        self.wait(key, Instant::now()) == Some(std::time::Duration::ZERO)
    }

    pub(super) fn wait(&self, key: &ReportKey, clock: Instant) -> Option<std::time::Duration> {
        let Some(entry) = self.by.get(key) else {
            return Some(std::time::Duration::ZERO);
        };
        // Astrocyte builds the whole reply before it checks the frame limit.
        // Repeating an oversized read would do that work again for a refusal.
        if !matches!(entry.pending, PendingRead::Idle) || entry.too_large {
            return None;
        }
        let failed = entry.error.is_some();
        if !failed
            && entry.asked.is_some()
            && entry
                .calendar
                .as_ref()
                .is_some_and(|c| c.long || c.finished_day)
        {
            return None;
        }
        Some(entry.asked.map_or(std::time::Duration::ZERO, |at| {
            let interval = if failed { RETRY_AFTER } else { REREAD };
            interval.saturating_sub(clock.saturating_duration_since(at))
        }))
    }

    /// Starts reading `key`, ending at `now` in the computer's time zone
    /// `zone`, when it is due.
    pub fn begin<Tz: TimeZone>(
        &mut self,
        key: &ReportKey,
        now: DateTime<Tz>,
        zone: &str,
    ) -> Option<ReportAsk> {
        self.begin_at(key, now, zone, Instant::now())
    }

    fn begin_at<Tz: TimeZone>(
        &mut self,
        key: &ReportKey,
        now: DateTime<Tz>,
        zone: &str,
        clock: Instant,
    ) -> Option<ReportAsk> {
        self.begin_on(key, now, zone, clock, None).0
    }

    pub(super) fn begin_on<Tz: TimeZone>(
        &mut self,
        key: &ReportKey,
        now: DateTime<Tz>,
        zone: &str,
        clock: Instant,
        epoch: Option<u64>,
    ) -> (Option<ReportAsk>, bool) {
        let period = period(key, now);
        let mut cleared = false;
        if let Some(entry) = self.by.get_mut(key)
            && let Some(old) = &entry.calendar
        {
            if !old.matches(period.start_day, period.grain, zone) {
                cleared = entry.answer.is_some();
                *entry = Entry::default();
            } else if (old.long && old.ends_today && period.complete)
                || (old.open_day_changed(period.today) && entry.pending.ticket().is_some())
            {
                // Take a fresh read when midnight completes a long range or
                // overtakes an outstanding read. Keep any part-day figures meanwhile.
                entry.restart();
            }
            entry.refresh_on_return(clock);
        }
        let discarded = self
            .by
            .get(key)
            .is_some_and(|entry| matches!(entry.pending, PendingRead::Discarded));
        if !discarded && self.wait(key, clock) != Some(std::time::Duration::ZERO) {
            return (None, cleared);
        }
        let entry = self.by.entry(key.clone()).or_default();
        entry.last_used = self.visit;
        entry.calendar = Some(Calendar {
            start_day: period.start_day,
            asked_day: period.today,
            grain: period.grain,
            zone: zone.into(),
            long: period.long,
            ends_today: period.ends_today,
            finished_day: period.complete && key.span.days(period.today) == 1,
        });
        self.issue = self.issue.checked_add(1).expect("report issues exhausted");
        let ticket = ReadTicket {
            session: ReadSession {
                epoch,
                ..ReadSession::default()
            },
            issue: self.issue,
        };
        entry.pending = PendingRead::InFlight(ticket);
        entry.asked = Some(clock);
        let request = entry.retry.take().unwrap_or_else(|| {
            let planned = request_in(key, period.range, period.grain, zone);
            if entry.by_day.is_some() {
                planned.by_day()
            } else {
                planned
            }
        });
        let ask = ReportAsk {
            key: key.clone(),
            request,
            ticket,
            tab: self.visible_tab.unwrap_or(Tab::Overview),
        };
        (Some(ask), cleared)
    }

    pub(super) fn apply_scoped<Tz: TimeZone>(
        &mut self,
        ask: &ReportAsk,
        result: Result<ScopedReport, Failure>,
        epoch: u64,
        now: DateTime<Tz>,
        zone: &str,
        received: Instant,
    ) -> Option<bool> {
        let visible = self.is_visible(&ask.key);
        let entry = self.by.get_mut(&ask.key)?;
        if ask.ticket.session.epoch != Some(epoch) || entry.pending.ticket() != Some(ask.ticket) {
            return None;
        }
        let period = period(&ask.key, now);
        let calendar = entry.calendar.as_ref()?;
        // A visible long range can use its part-day answer until the poll
        // reads the completed range. Don't cache a late part-day answer for a return.
        let completing_visible_range = visible && calendar.long && period.complete;
        if !calendar.matches(period.start_day, period.grain, zone)
            || (calendar.open_day_changed(period.today) && !completing_visible_range)
        {
            entry.pending = PendingRead::Discarded;
            self.trim();
            return None;
        }
        if let Some(asked) = entry.asked {
            let elapsed = received.saturating_duration_since(asked);
            retention::log_slow(ask, elapsed);
            if visible {
                self.last_visible_read = Some(elapsed);
            }
        }
        if result.is_ok() {
            entry.answered = Some(received);
        }
        let changed = entry.apply(ask, result.map(ScopedReport::into_parts), true);
        self.trim();
        Some(changed)
    }

    #[cfg(test)]
    fn apply_with_day_fallback(&mut self, ask: &ReportAsk, result: Result<Report, Failure>) {
        if let Some(entry) = self.by.get_mut(&ask.key)
            && entry.pending.ticket() == Some(ask.ticket)
        {
            entry.apply(ask, result.map(|report| (report, None)), true);
        }
    }

    /// Why the figures held for `key` are by the day, when hours were wanted.
    pub(super) fn by_day(&self, key: &ReportKey) -> Option<ByDay> {
        self.by.get(key)?.answer.as_ref()?.by_day
    }

    /// Feeds recorded answers to a scene without a connection. Live replies
    /// go through [`Analytics::apply_report_at`] to check the issue first.
    pub fn apply(&mut self, ask: &ReportAsk, result: Result<Report, Failure>) {
        if ask.ticket.session.epoch.is_some() {
            return;
        }
        let entry = self.by.entry(ask.key.clone()).or_default();
        // A scene can show its recording against a different date. Only a
        // reply from a real calendar-bound request belongs to that calendar.
        entry.calendar = None;
        entry.apply(ask, result.map(|report| (report, None)), false);
    }
}

impl Entry {
    fn restart(&mut self) {
        self.pending = PendingRead::Idle;
        self.asked = None;
        self.too_large = false;
        self.by_day = None;
        self.retry = None;
    }

    /// Another way to ask for the same figures after `failure`, if there is
    /// one: by the day where hours can't be had, and for this computer alone
    /// where the others can't be listed. Figures of every computer read
    /// earlier are worth more than this one's, so they stay instead.
    fn another_way(&mut self, asked: &Request, failure: &Failure) -> Option<Request> {
        if asked.grain() == Grain::Hour
            && let Some(by_day) = ByDay::of(failure)
        {
            self.by_day = Some(by_day);
            return Some(asked.clone().by_day());
        }
        let every_computer_held = self
            .answer
            .as_ref()
            .is_some_and(|answer| answer.result.is_ok() && !answer.alone);
        (asked.scope() == Computers::All
            && super::coverage::unlisted(failure)
            && !every_computer_held)
            .then(|| asked.clone().computers(Computers::This))
    }

    fn apply(
        &mut self,
        ask: &ReportAsk,
        result: Result<(Report, Option<Coverage<ComputerReport>>), Failure>,
        fallback: bool,
    ) -> bool {
        self.pending = PendingRead::Idle;
        if fallback
            && let Err(failure) = &result
            && let Some(request) = self.another_way(&ask.request, failure)
        {
            self.retry = Some(request);
            self.asked = None;
            return false;
        }
        match result {
            Ok((report, coverage)) => {
                let by_day = self.by_day.filter(|_| ask.request.grain() == Grain::Day);
                let alone =
                    ask.request.scope() == Computers::This && ask.key.computers == Computers::All;
                let changed = self.error.is_some()
                    || !self.answer.as_ref().is_some_and(|prior| {
                        prior.by_day == by_day
                            && prior.alone == alone
                            && prior.result.as_ref().ok() == Some(&report)
                            && prior.coverage == coverage
                    });
                if changed {
                    self.answer = Some(Arc::new(Answer {
                        bytes: retention::report_bytes(&report),
                        result: Ok(report),
                        coverage,
                        by_day,
                        alone,
                    }));
                }
                self.error = None;
                changed
            }
            Err(failure) => {
                self.too_large = reply_too_large(&failure).is_some();
                let words = failure_words(&failure);
                log_line!("analytics: spend report: {words}");
                let changed = self
                    .error
                    .as_ref()
                    .is_none_or(|prior| prior.failure != failure);
                if changed
                    && self
                        .answer
                        .as_ref()
                        .is_none_or(|answer| answer.result.is_err())
                {
                    self.answer = Some(Arc::new(Answer {
                        bytes: words.len(),
                        result: Err(words.clone()),
                        coverage: None,
                        by_day: None,
                        alone: false,
                    }));
                }
                if changed {
                    self.error = Some(Arc::new(ReportError { failure, words }));
                }
                changed
            }
        }
    }
}

/// The request for `key`: the span ending `now`, or the same length just
/// before it, held to the key's filters. Readers that only sum by group ask
/// for one row per group. Other readers ask for buckets by the hour for Today
/// and by the day otherwise. The period before's line is read by the hour where
/// Astrocyte allows it: a range is widened to whole buckets, and whole days
/// would stretch its part-day end to midnight and compare more time than
/// the span has had. The period before split by a dimension, for the
/// biggest changes, is read by the day: [`changes`] compares whole days
/// only, so the stretched day is left out, and hours split by a dimension
/// over a month would be a large read.
pub fn request<Tz: TimeZone>(key: &ReportKey, now: DateTime<Tz>, zone: &str) -> Request {
    let period = period(key, now);
    request_in(key, period.range, period.grain, zone)
}

pub(super) const TIMER_MAX_DAYS: u64 = 90;

struct Period {
    range: Range,
    today: NaiveDate,
    grain: Grain,
    start_day: NaiveDate,
    long: bool,
    ends_today: bool,
    complete: bool,
}

fn period<Tz: TimeZone>(key: &ReportKey, now: DateTime<Tz>) -> Period {
    let today = now.date_naive();
    let dates = key.span.dates(today);
    let ends_today = dates.last == today;
    let report_dates = if key.previous {
        dates.previous()
    } else {
        dates
    };
    let days = dates.day_count();
    let grain = if key.row_use != RowUse::Buckets {
        Grain::Range
    } else if days == 1 || (key.previous && key.groups.is_empty() && days <= 30 && ends_today) {
        Grain::Hour
    } else {
        Grain::Day
    };
    let (from_ms, to_ms) = if key.previous {
        key.span.previous_bounds(now)
    } else {
        key.span.bounds(now)
    };
    Period {
        range: Range { from_ms, to_ms },
        today,
        grain,
        start_day: report_dates.first,
        long: report_dates.day_count() > TIMER_MAX_DAYS,
        ends_today,
        complete: dates.last < today,
    }
}

fn request_in(key: &ReportKey, range: Range, grain: Grain, zone: &str) -> Request {
    let mut request = Request::new(grain, zone)
        .range(range)
        .computers(key.computers)
        .with_worker_folders(key.worker_folders);
    if let Some(origin) = key.origin {
        request = request.origin(origin);
    }
    for (dimension, value) in &key.filters {
        request = request.filter(*dimension, vec![value.clone()]);
    }
    let groups = if key.row_use == RowUse::WorkerCheckouts {
        &[Grouping::Project]
    } else {
        key.groups.as_slice()
    };
    match groups {
        [] => request,
        [first, rest @ ..] => request.group_by(*first, rest.first().copied()),
    }
}

/// One group's figure in the span and in the period before, over the same
/// stretch of whole buckets.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub key: Key,
    pub now: f64,
    pub before: f64,
}

/// The biggest changes, and whether a group is left out because its figure
/// isn't in yet for one of the two periods.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Moves {
    pub rows: Vec<Change>,
    pub unvalued: bool,
}

/// The groups whose figure moved most against the period before, largest
/// move first, leaving out groups that didn't move. Only whole buckets are
/// compared. A group whose figure isn't valued yet, or still
/// lacks a plan's fee, can't be said to have moved.
pub fn changes<Tz: TimeZone>(
    span: Span,
    now: &Report,
    before: &Report,
    grouping: Grouping,
    metric: Metric,
    currency: &str,
    at: DateTime<Tz>,
) -> Moves {
    changes_with_grain(span, now, before, grouping, metric, currency, at, false)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn changes_with_grain<Tz: TimeZone>(
    span: Span,
    now: &Report,
    before: &Report,
    grouping: Grouping,
    metric: Metric,
    currency: &str,
    at: DateTime<Tz>,
    by_day: bool,
) -> Moves {
    let whole = Whole::of(span, &at, by_day);
    let mut by: BTreeMap<Key, (Option<Figures>, Option<Figures>)> = BTreeMap::new();
    for row in &now.rows {
        if whole.now(row.bucket_start_ms) {
            by.entry(Key::of(row.groups.get(&grouping)))
                .or_default()
                .0
                .get_or_insert_with(Figures::default)
                .add(&row.amounts);
        }
    }
    for row in &before.rows {
        if whole.before(row.bucket_start_ms) {
            by.entry(Key::of(row.groups.get(&grouping)))
                .or_default()
                .1
                .get_or_insert_with(Figures::default)
                .add(&row.amounts);
        }
    }
    let known = |figures: Option<Figures>| match figures {
        // No work in the period is a figure: nothing.
        None => Some(0.),
        Some(figures) => figures
            .amount(metric, currency)
            .filter(|_| metric != Metric::Deduced || !figures.bound(metric)),
    };
    let mut moves = Moves::default();
    for (key, (now, before)) in by {
        match (known(now), known(before)) {
            (Some(now), Some(before)) if now != before => {
                moves.rows.push(Change { key, now, before });
            }
            (Some(_), Some(_)) => {}
            _ => moves.unvalued = true,
        }
    }
    moves.rows.sort_by(|a, b| {
        (b.now - b.before)
            .abs()
            .total_cmp(&(a.now - a.before).abs())
            .then_with(|| a.key.cmp(&b.key))
    });
    moves.rows.truncate(CHANGE_ROWS);
    moves
}

/// The computer's time zone by its IANA name, which day buckets start in.
/// UTC when the system won't say, and the place then says its dates are UTC's.
pub fn zone() -> String {
    iana_time_zone::get_timezone().unwrap_or_else(|_| "UTC".into())
}

#[cfg(test)]
mod open_day_tests;
#[cfg(test)]
mod worker_folders_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::analytics::report::report;

    #[test]
    fn an_older_tracker_has_no_usage_label_and_never_takes_over_an_outside_selection() {
        use crate::analytics::Shortcut;
        let at = chrono::Utc
            .with_ymd_and_hms(2026, 12, 21, 12, 0, 0)
            .unwrap();
        let clock = Instant::now();
        let mut held = Analytics::this_computer();
        held.apply_shortcut(Shortcut::Tab(Tab::Explore));
        let older = held.begin_reads_on(at, "UTC", clock, 1);
        assert!(older.reports[0].request.params().get("where").is_none());
        assert!(!held.can_switch_usage());
        held.apply_shortcut(Shortcut::Origin);
        assert!(!held.unmanaged());
        held.set_separates_usage(true);
        held.apply_shortcut(Shortcut::Origin);
        let outside = held.begin_reads_on(at, "UTC", clock, 1);
        assert_eq!(outside.reports.len(), 1);
        held.set_separates_usage(false);
        assert!(held.unmanaged());
        let lost = held.begin_reads_with_picker(at, "UTC", clock, 2, true);
        assert!(lost.first_recorded.is_none() && lost.reports.is_empty());
        assert_eq!(held.read_wait(clock), None);
        assert!(!held.apply_report_at(
            &outside.reports[0],
            Err(Failure::Transport("old".into())),
            1,
            at,
            "UTC"
        ));
        held.apply_shortcut(Shortcut::Origin);
        assert_eq!(held.begin_reads_on(at, "UTC", clock, 2).reports.len(), 1);
    }

    #[test]
    fn unmanaged_usage_and_its_calendar_never_inherit_a_cortexkit_answer() {
        use crate::analytics::Shortcut;
        let at = chrono::Utc
            .with_ymd_and_hms(2026, 12, 21, 12, 0, 0)
            .unwrap();
        let clock = Instant::now();
        let mut held = Analytics::this_computer();
        held.set_separates_usage(true);
        held.apply_shortcut(Shortcut::Tab(Tab::Explore));
        held.request_first_recorded();
        let managed = held.begin_reads_with_picker(at, "UTC", clock, 1, true);
        let first = managed.first_recorded.unwrap();
        let prior = &managed.reports[0];
        assert_eq!(
            prior.request.params()["where"]["origin"],
            serde_json::json!(["cortexkit"])
        );
        held.apply_shortcut(Shortcut::Origin);
        let outside = held.begin_reads_with_picker(at, "UTC", clock, 1, true);
        let second = outside.first_recorded.unwrap();
        let request = &outside.reports[0];
        assert_eq!(
            request.request.params()["where"]["origin"],
            serde_json::json!(["unmanaged"])
        );
        assert_eq!(second.request.origin, Origin::Unmanaged);
        assert!(
            !held.apply_first_recorded_on(
                &first,
                first
                    .request
                    .decode(br#"{"result":{"first_recorded_ms":70}}"#),
                1,
                "UTC"
            )
        );
        assert!(!held.apply_report_at(prior, Err(Failure::Transport("old".into())), 1, at, "UTC"));
        assert!(
            held.apply_first_recorded_on(
                &second,
                second
                    .request
                    .decode(br#"{"result":{"first_recorded_ms":35}}"#),
                1,
                "UTC"
            )
        );
        assert_eq!(held.first_recorded_ms(), Some(35));
        let refused = Failure::Refused {
            code: "invalid_grouping".into(),
            message: "unknown grouping dimension 'origin'".into(),
            detail: None,
        };
        assert!(held.apply_report_at(request, Err(refused), 1, at, "UTC"));
        assert!(
            held.reports
                .get(&request.key)
                .unwrap()
                .as_ref()
                .unwrap_err()
                .contains("Check for updates")
        );
        assert!(held.begin_reads_on(at, "UTC", clock, 1).reports.is_empty());
        for ask in held.begin_reads_on(at, "UTC", clock + REREAD, 1).reports {
            assert_eq!(
                ask.request.params()["where"]["origin"],
                serde_json::json!(["unmanaged"])
            );
        }
        held.open(&target(Place::Column(Key::Unknown), Grouping::Runner, &Key::Unknown).unwrap());
        assert!(held.unmanaged());
        let key = held.explore_key();
        let params = super::request(&key, at, "UTC").params();
        assert_eq!(
            params["where"],
            serde_json::json!({"origin":["unmanaged"],"runner":[null]})
        );
        held.apply_shortcut(Shortcut::Tab(Tab::Overview));
        assert_eq!(held.first_recorded_ms(), None);
        assert!(
            held.wanted()
                .iter()
                .all(|key| key.origin == Some(Origin::CortexKit))
        );
    }

    #[test]
    fn report_dates_are_kept_separately_for_each_usage_filter_and_computer_choice() {
        use crate::analytics::Shortcut;
        let mut held = Analytics::this_computer();
        held.set_separates_usage(true);
        held.apply_shortcut(Shortcut::Tab(Tab::Explore));
        held.note_report_floor(Computers::This, Some(70), false);
        held.apply_shortcut(Shortcut::Origin);
        assert_eq!(held.first_recorded_ms(), None);
        held.note_report_floor(Computers::This, Some(35), false);
        assert_eq!(held.first_recorded_ms(), Some(35));
        held.set_computers(Computers::All);
        assert_eq!(held.first_recorded_ms(), None);
        held.set_computers(Computers::This);
        assert_eq!(held.first_recorded_ms(), Some(35));
        held.apply_shortcut(Shortcut::Origin);
        assert_eq!(held.first_recorded_ms(), Some(70));
    }

    #[test]
    fn late_local_report_after_reattachment_is_not_applied() {
        let at = chrono::Utc
            .with_ymd_and_hms(2026, 11, 28, 12, 0, 0)
            .unwrap();
        let clock = Instant::now();
        let mut held = Analytics {
            tab: Tab::Explore,
            ..Analytics::default()
        };
        held.set_computers(Computers::This);
        let reads = held.begin_reads_on(at, "UTC", clock, 8);
        let ask = &reads.reports[0];
        held.reports
            .apply(ask, Err(Failure::Transport("sample reply".into())));
        assert!(
            held.reports.get(&ask.key).is_none(),
            "a live issue cannot take a sample reply"
        );
        let result = crate::wire::analytics::report::report_scoped(
            include_bytes!(
                "../../../../fixtures/analytics-reads-v4/attribution-alfonso-model.json"
            ),
            Computers::This,
        );
        assert!(result.is_ok());
        assert!(
            !held.apply_report_at(ask, result, 9, at, "UTC"),
            "a local report sent before reattachment must not be published"
        );
        assert!(held.reports.get(&ask.key).is_none());
    }
    use serde_json::{Value, json};

    fn sample(name: &str) -> Report {
        let bytes = match name {
            "two-groupings" => fixture_bytes!("analytics-reads-v4/two-groupings.json").to_vec(),
            "one-grouping" => fixture_bytes!("analytics-reads-v4/one-grouping.json").to_vec(),
            "plan" => fixture_bytes!("analytics-reads-v4/plan.json").to_vec(),
            "plan-account" => fixture_bytes!("analytics-reads-v4/plan-account.json").to_vec(),
            "where-plan" => fixture_bytes!("analytics-reads-v4/where-plan.json").to_vec(),
            "pending" => fixture_bytes!("analytics-reads-v4/pending.json").to_vec(),
            "no-usd-fees" => fixture_bytes!("analytics-reads-v4/no-usd-fees.json").to_vec(),
            _ => unreachable!(),
        };
        report(&bytes).unwrap()
    }

    #[test]
    fn the_line_on_calls_that_name_nobody_stands_only_where_there_are_some() {
        use crate::wire::analytics::report::AttributionCoverage;

        let mut report = sample("two-groupings");
        let mut line = |attributed_calls, unattributed_calls| {
            report.attribution_coverage = Some(AttributionCoverage {
                attributed_calls,
                unattributed_calls,
            });
            coverage(&report)
        };
        assert_eq!(line(0, 0), None);
        assert_eq!(line(2, 0), None);
        let mut says = |named, unnamed| line(named, unnamed).unwrap();
        assert_eq!(
            says(1, 2),
            "2 of 3 calls don\u{2019}t say which Fonso or project they were for."
        );
        assert_eq!(
            says(2, 1),
            "1 of 3 calls doesn\u{2019}t say which Fonso or project it was for."
        );
        assert_eq!(
            says(0, 1),
            "The one call doesn\u{2019}t say which Fonso or project it was for."
        );
    }

    /// The biggest changes compare whole days only: today, half over, is
    /// left out, and so is the period before's day that would land on it.
    /// Groups that held still aren't listed.
    #[test]
    fn biggest_changes_compare_whole_days_and_leave_out_groups_that_held_still() {
        use chrono::{TimeZone as _, Utc};
        let at = Utc.with_ymd_and_hms(2026, 11, 20, 12, 0, 0).unwrap();
        let day = 86_400_000;
        let (today, _) = Span::Today.bounds(at);
        let base = sample("two-groupings");
        let on = |start: i64| {
            let mut report = base.clone();
            for row in &mut report.rows {
                row.bucket_start_ms = start;
                row.bucket_end_ms = start + day;
            }
            report
        };
        let alpha = |row: &crate::wire::analytics::report::Row| {
            Key::of(row.groups.get(&Grouping::Model)) == Key::Named("alpha".into())
        };
        let yesterday = on(today - day);
        let mut now = yesterday.clone();
        now.rows.extend(on(today).rows);
        let mut before = on(today - 8 * day);
        before.rows.retain(|row| !alpha(row));
        before.rows.extend(on(today - 7 * day).rows);
        let calls: f64 = yesterday
            .rows
            .iter()
            .filter(|row| alpha(row))
            .map(|row| row.amounts.events_total as f64)
            .sum();
        assert!(calls > 0.);
        assert_eq!(
            changes(
                Span::Week,
                &now,
                &before,
                Grouping::Model,
                Metric::Calls,
                "USD",
                at
            )
            .rows,
            vec![Change {
                key: Key::Named("alpha".into()),
                now: calls,
                before: 0.,
            }]
        );
    }

    #[test]
    fn closed_spans_compare_every_bucket_on_both_sides() {
        let at = chrono::Utc
            .with_ymd_and_hms(2026, 11, 20, 12, 0, 0)
            .unwrap();
        let mut current = sample("two-groupings");
        current.rows.truncate(1);
        current.rows[0].bucket_start_ms = Span::Yesterday.bounds(at).1 - 3_600_000;
        current.rows[0].amounts.events_total = 4;
        let mut before = current.clone();
        before.rows[0].bucket_start_ms -= 86_400_000;
        before.rows[0].amounts.events_total = 2;
        let changes = changes(
            Span::Yesterday,
            &current,
            &before,
            Grouping::Model,
            Metric::Calls,
            "USD",
            at,
        )
        .rows;
        assert_eq!(changes.len(), 1);
        assert_eq!((changes[0].now, changes[0].before), (4., 2.));
    }

    #[test]
    fn legacy_quick_spans_keep_the_exact_report_requests() {
        let at = chrono::Utc
            .with_ymd_and_hms(2026, 11, 28, 11, 30, 0)
            .unwrap();
        let day = 86_400_000;
        let end = at.timestamp_millis();
        let midnight = end.div_euclid(day) * day;
        for (span, days) in [
            (Span::Today, 1),
            (Span::Week, 7),
            (Span::Month, 30),
            (Span::Quarter, 90),
        ] {
            for previous in [false, true] {
                for groups in [
                    vec![],
                    vec![Grouping::Model],
                    vec![Grouping::Model, Grouping::Harness],
                ] {
                    for row_use in [RowUse::Totals, RowUse::Buckets] {
                        let key = ReportKey {
                            computers: Computers::This,
                            span,
                            previous,
                            groups: groups.clone(),
                            origin: Some(Origin::CortexKit),
                            filters: vec![(Grouping::Alfonso, Some("agent_1".into()))],
                            row_use,
                            worker_folders: false,
                        };
                        let old_grain = match (row_use, span, previous, groups.is_empty()) {
                            (RowUse::Totals, _, _, _) => Grain::Range,
                            (_, Span::Today, _, _) | (_, Span::Week | Span::Month, true, true) => {
                                Grain::Hour
                            }
                            _ => Grain::Day,
                        };
                        let shift = if previous { days * day } else { 0 };
                        let mut old = Request::new(old_grain, "UTC")
                            .origin(Origin::CortexKit)
                            .range(Range {
                                from_ms: midnight - (days - 1) * day - shift,
                                to_ms: end - shift,
                            })
                            .filter(Grouping::Alfonso, vec![Some("agent_1".into())]);
                        if let [first, rest @ ..] = groups.as_slice() {
                            old = old.group_by(*first, rest.first().copied());
                        }
                        let bytes =
                            |request: Request| serde_json::to_vec(&request.params()).unwrap();
                        let current = bytes(request(&key, at, "UTC"));
                        assert_eq!(current, bytes(old));
                        let fixed = ReportKey {
                            span: span.dates(at.date_naive()).span(),
                            ..key
                        };
                        assert_eq!(current, bytes(request(&fixed, at, "UTC")));
                    }
                }
            }
        }
    }

    #[test]
    fn only_one_daily_retry_follows_an_oversized_hourly_reply() {
        let at = chrono::Utc
            .with_ymd_and_hms(2026, 11, 28, 11, 30, 0)
            .unwrap();
        let clock = Instant::now();
        let key = ReportKey {
            computers: Computers::This,
            span: Span::Today,
            previous: false,
            groups: vec![Grouping::Model],
            origin: Some(Origin::CortexKit),
            filters: vec![],
            row_use: RowUse::Buckets,
            worker_folders: false,
        };
        let refusal = || Failure::Refused {
            code: "reply_too_large".into(),
            detail: None,
            message: "Too large".into(),
        };
        let mut reports = Reports::default();
        let hourly = reports.begin_at(&key, at, "UTC", clock).unwrap();
        assert_eq!(hourly.request.grain(), Grain::Hour);
        reports.apply_with_day_fallback(&hourly, Err(refusal()));
        let daily = reports
            .begin_at(&key, at + chrono::TimeDelta::minutes(1), "UTC", clock)
            .unwrap();
        assert_eq!(daily.request, hourly.request.by_day());
        reports.apply_with_day_fallback(&daily, Err(refusal()));
        assert!(reports.begin_at(&key, at, "UTC", clock + REREAD).is_none());
    }

    /// Every report keeps to the steps down as `where` filters, one value
    /// each, the group with no value named as null; the period before split
    /// by a dimension comes by the day.
    #[test]
    fn a_report_keeps_to_the_steps_down() {
        use chrono::{TimeZone as _, Utc};
        let at = Utc.with_ymd_and_hms(2026, 11, 20, 12, 0, 0).unwrap();
        let key = ReportKey {
            computers: Computers::This,
            span: Span::Week,
            groups: vec![Grouping::Workload],
            previous: true,
            row_use: RowUse::Buckets,
            worker_folders: false,
            origin: Some(Origin::CortexKit),
            filters: vec![
                (Grouping::Alfonso, Some("agent_1".into())),
                (Grouping::Model, None),
            ],
        };
        let params = request(&key, at, "UTC").params();
        assert_eq!(
            params["where"],
            json!({"alfonso": ["agent_1"], "model": [null], "origin":["cortexkit"]})
        );
        assert_eq!(params["grain"], json!("day"));
        let line = ReportKey {
            groups: Vec::new(),
            ..key
        };
        assert_eq!(request(&line, at, "UTC").params()["grain"], json!("hour"));
    }

    #[test]
    fn report_grain_follows_what_the_reader_needs() {
        let at = chrono::Utc
            .with_ymd_and_hms(2026, 11, 20, 12, 0, 0)
            .unwrap();
        for (span, bucket_grain) in [(Span::Today, "hour"), (Span::Quarter, "day")] {
            let buckets = ReportKey {
                computers: Computers::This,
                span,
                groups: vec![Grouping::Model],
                previous: false,
                origin: Some(Origin::CortexKit),
                filters: vec![],
                row_use: RowUse::Buckets,
                worker_folders: false,
            };
            let totals = ReportKey {
                row_use: RowUse::Totals,
                ..buckets.clone()
            };
            let mut reports = Reports::default();
            let clock = Instant::now();
            for (key, grain) in [(&buckets, bucket_grain), (&totals, "range")] {
                let ask = reports.begin_at(key, at, "UTC", clock).unwrap();
                assert_eq!(ask.request.params()["grain"], json!(grain));
            }
        }
    }

    #[test]
    fn list_value_and_deduced_cost_use_served_amounts_not_recorded_zero() {
        let computed = |nanos| {
            Some(Valuation::Computed {
                nanos,
                lower_bound: false,
            })
        };
        for name in ["plan", "plan-account", "where-plan"] {
            let report = sample(name);
            let total = totals(&report);
            assert_eq!(total.paid.get("USD"), Some(&0));
            assert_eq!(total.list_value, computed(600_000));
            assert_eq!(total.deduced_cost, computed(645_161_290));
            for row in &report.rows {
                let row_figures = figures(&row.amounts);
                assert_eq!(row_figures.list_value, list_value(&row.amounts));
                assert_eq!(row_figures.deduced_cost, deduced_cost(&row.amounts));
            }
        }
        let report = sample("plan");
        assert_eq!(list_value(&report.rows[0].amounts), computed(600_000));
        assert_eq!(deduced_cost(&report.rows[0].amounts), computed(645_161_290));
        assert_eq!(
            list_value(&report.rows[0].amounts).unwrap().for_drawing(),
            Some(0.0006)
        );
        assert_eq!(
            usd_fee_diagnostics(&report),
            Some(FeeDiagnostics {
                unspread_nanos: Some(0),
                non_usd_plans: Some(0),
                conflict_plans: Some(0),
            })
        );
    }

    #[test]
    fn not_yet_valued_is_pending_never_computed_zero() {
        let report = sample("pending");
        let pending = &report.rows[0];
        assert_eq!(pending.groups[&Grouping::Plan].as_deref(), Some("pending"));
        assert_eq!(pending.amounts.tokens.input, Some(100));
        assert_eq!(pending.amounts.events_total, 1);
        assert_eq!(
            pending
                .amounts
                .list_value
                .as_ref()
                .unwrap()
                .not_yet_valued_hours,
            1
        );
        assert_eq!(pending.amounts.deduced.as_ref().unwrap().pending_days, 1);
        assert_eq!(list_value(&pending.amounts), Some(Valuation::Pending));
        assert_eq!(deduced_cost(&pending.amounts), Some(Valuation::Pending));
        assert_eq!(list_value(&pending.amounts).unwrap().for_drawing(), None);
        assert_eq!(
            totals(&report).list_value,
            Some(Valuation::Computed {
                nanos: 200_000,
                lower_bound: true,
            })
        );
        assert_eq!(totals(&report).deduced_cost, Some(Valuation::Pending));
        assert!(
            ranked(&report, Grouping::Plan, Metric::Tokens, "USD")
                .iter()
                .any(|(key, figures)| *key == Key::Named("pending".into())
                    && figures.list_value == Some(Valuation::Pending))
        );

        let mut zero = pending.amounts.clone();
        zero.list_value.as_mut().unwrap().not_yet_valued_hours = 0;
        zero.deduced.as_mut().unwrap().pending_days = 0;
        assert_eq!(
            list_value(&zero),
            Some(Valuation::Computed {
                nanos: 0,
                lower_bound: false
            })
        );
        assert_eq!(
            deduced_cost(&zero),
            Some(Valuation::Computed {
                nanos: 0,
                lower_bound: false
            })
        );
        zero.list_value = None;
        zero.deduced = None;
        assert_eq!(list_value(&zero), None);
        assert_eq!(deduced_cost(&zero), None);
    }

    #[test]
    fn no_usd_fees_never_synthesizes_a_usd_total_or_deduced_cost() {
        let report = sample("no-usd-fees");
        assert_eq!(report.totals.len(), 1);
        assert_eq!(report.totals[0].currency, None);
        assert_eq!(usd_fee_diagnostics(&report), None);
        let figures = totals(&report);
        assert!(!figures.paid.contains_key("USD"));
        assert_eq!(figures.deduced_cost, None);
        assert_eq!(figures.list_value, Some(Valuation::Pending));
    }

    #[test]
    fn fee_diagnostics_preserve_unspread_absence_and_nonzero_plan_counts() {
        let mut report = sample("plan");
        report.totals[0].deduced_unspread_nanos = Some(700_000);
        report.totals[0].deduced_non_usd_plans = Some(3);
        report.totals[0].deduced_conflict_plans = Some(2);
        assert_eq!(
            usd_fee_diagnostics(&report),
            Some(FeeDiagnostics {
                unspread_nanos: Some(700_000),
                non_usd_plans: Some(3),
                conflict_plans: Some(2),
            })
        );
        report.totals[0].deduced_unspread_nanos = None;
        assert_eq!(usd_fee_diagnostics(&report).unwrap().unspread_nanos, None);
    }

    #[test]
    fn overview_names_plan_fees_with_no_work_under_the_plan_account() {
        let mut report = sample("plan");
        for absent in [Some(0), None] {
            report.totals[0].deduced_unspread_nanos = absent;
            assert!(valuation_notes(&report, &totals(&report)).is_empty());
        }
        report.totals[0].deduced_unspread_nanos = Some(12_340_000_000);
        assert_eq!(
            valuation_notes(&report, &totals(&report)),
            ["Plan fees with no work recorded under the plan’s account: $12.34"]
        );
    }

    #[test]
    fn valuation_status_survives_totals_ranked_and_stack_sums() {
        for pending_first in [true, false] {
            let mut report = sample("pending");
            // Both rows share a series, so the chart must combine their status.
            for row in &mut report.rows {
                row.groups.insert(Grouping::Plan, Some("provider".into()));
            }
            report.rows[1].amounts.deduced.as_mut().unwrap().nanos = 400_000;
            report.rows[1]
                .amounts
                .deduced
                .as_mut()
                .unwrap()
                .pending_days = 0;
            if !pending_first {
                report.rows.reverse();
            }
            // Exercise the same addition over served currency-total parts.
            report.totals = report.rows.iter().map(|row| row.amounts.clone()).collect();
            let expected_list = Some(Valuation::Computed {
                nanos: 200_000,
                lower_bound: true,
            });
            let expected_cost = Some(Valuation::Computed {
                nanos: 400_000,
                lower_bound: true,
            });
            let total = totals(&report);
            assert_eq!(total.list_value, expected_list);
            assert_eq!(total.deduced_cost, expected_cost);
            let ranked = ranked(&report, Grouping::Plan, Metric::Tokens, "USD");
            assert_eq!(ranked.len(), 1);
            assert_eq!(ranked[0].1.list_value, expected_list);
            assert_eq!(ranked[0].1.deduced_cost, expected_cost);
            let stack = stack(&report, Grouping::Plan, Metric::Tokens, "USD", 1);
            assert_eq!(stack.bars.len(), 1);
            assert_eq!(stack.bars[0].figures[0].list_value, expected_list);
            assert_eq!(stack.bars[0].figures[0].deduced_cost, expected_cost);
        }

        let mut pending = sample("pending");
        pending.rows[1].amounts = pending.rows[0].amounts.clone();
        pending.totals = pending.rows.iter().map(|row| row.amounts.clone()).collect();
        assert_eq!(totals(&pending).list_value, Some(Valuation::Pending));
        for (_, figures) in ranked(&pending, Grouping::Model, Metric::Tokens, "USD") {
            assert_eq!(figures.list_value, Some(Valuation::Pending));
            assert_eq!(figures.deduced_cost, Some(Valuation::Pending));
        }
        let stack = stack(&pending, Grouping::Model, Metric::Tokens, "USD", 1);
        assert_eq!(
            stack.bars[0].figures[0].list_value,
            Some(Valuation::Pending)
        );
        assert_eq!(
            stack.bars[0].figures[0].deduced_cost,
            Some(Valuation::Pending)
        );
    }

    #[test]
    fn unvalued_measurements_and_untested_tiers_keep_every_sum_a_lower_bound() {
        for untested_tier in [false, true] {
            let mut report = sample("where-plan");
            let value = report.rows[0].amounts.list_value.as_mut().unwrap();
            if untested_tier {
                value.base_rate_tier_untested_tokens = 50;
            } else {
                value.unvalued.measurements = 1;
            }
            report.rows[0]
                .groups
                .insert(Grouping::Model, Some("same".into()));
            report.rows[1]
                .groups
                .insert(Grouping::Model, Some("same".into()));
            report.totals = report.rows.iter().map(|row| row.amounts.clone()).collect();
            let expected = Some(Valuation::Computed {
                nanos: 600_000,
                lower_bound: true,
            });
            assert_eq!(totals(&report).list_value, expected);
            assert_eq!(
                ranked(&report, Grouping::Model, Metric::Tokens, "USD")[0]
                    .1
                    .list_value,
                expected
            );
            assert_eq!(
                stack(&report, Grouping::Model, Metric::Tokens, "USD", 1).bars[0].figures[0]
                    .list_value,
                expected
            );
        }
    }

    #[test]
    fn output_already_holds_reasoning_and_reasoning_counts_alone_only_without_it() {
        let tokens = |value: Value| serde_json::from_value::<Tokens>(value).unwrap();
        let full = tokens(json!({"input": 100, "output": 42, "reasoning": 12, "cache_write": 8}));
        assert_eq!(token_total(&full), Some(150));
        let reasoning_only = tokens(json!({"reasoning": 12}));
        assert_eq!(token_total(&reasoning_only), Some(12));
        assert_eq!(token_total(&tokens(json!({}))), None);
    }

    #[test]
    fn served_totals_add_across_currencies_and_unknown_tokens_make_a_lower_bound() {
        let report = sample("one-grouping");
        let figures = totals(&report);
        // input 300 + cache_write 24 + output 126 (reasoning is inside output).
        assert_eq!(figures.tokens, 450);
        assert!(
            figures.tokens_bound,
            "one input measurement has no quantity"
        );
        assert_eq!(figures.calls, 4);
        assert!(figures.bound(Metric::Paid), "every call is still unpriced");
    }

    #[test]
    fn a_stack_keeps_unknown_keys_apart_and_folds_the_rest_into_other() {
        let report = sample("two-groupings");
        let stack = stack(&report, Grouping::Model, Metric::Tokens, "USD", 1);
        assert_eq!(stack.keys.first(), Some(&Key::Named("alpha".into())));
        // The sample has a row with no model: it stays "Not known".
        assert!(stack.keys.contains(&Key::Unknown));
        let drawn: f64 = stack.bars.iter().flat_map(|bar| bar.values.iter()).sum();
        let total: f64 = report
            .rows
            .iter()
            .map(|row| token_total(&row.amounts.tokens).unwrap_or(0) as f64)
            .sum();
        assert_eq!(drawn, total, "every row lands in some series");
    }

    #[test]
    fn a_report_is_read_again_when_stale_and_not_while_on_its_way() {
        let mut reports = Reports::default();
        // The period before's line, which compares with the span to the
        // same time of day.
        let key = ReportKey {
            computers: Computers::This,
            span: Span::Week,
            groups: Vec::new(),
            previous: true,
            origin: Some(Origin::CortexKit),
            filters: Vec::new(),
            row_use: RowUse::Buckets,
            worker_folders: false,
        };
        let now = DateTime::parse_from_rfc3339("2026-11-15T11:30:00+01:00").unwrap();
        let ask = reports
            .begin(&key, now, "Europe/Berlin")
            .expect("never read");
        let params = ask.request.params();
        // By the hour, so its part-day end isn't widened to midnight.
        assert_eq!(params["grain"], json!("hour"));
        assert_eq!(params["timezone"], json!("Europe/Berlin"));
        // The period before: the seven days before, to the same time of day.
        let at = |t: &str| DateTime::parse_from_rfc3339(t).unwrap().timestamp_millis();
        assert_eq!(params["from_ms"], json!(at("2026-11-02T00:00:00+01:00")));
        assert_eq!(params["to_ms"], json!(at("2026-11-08T11:30:00+01:00")));
        assert!(reports.begin(&key, now, "Europe/Berlin").is_none());
        reports.apply(&ask, Err(Failure::Transport("time out".into())));
        assert!(matches!(reports.get(&key), Some(Err(_))));
        assert!(!reports.due(&key), "a failure waits before trying again");
    }

    #[test]
    fn an_oversized_reply_is_not_due_again_but_a_transport_failure_is() {
        let mut reports = Reports::default();
        let now = chrono::Utc
            .with_ymd_and_hms(2026, 11, 20, 12, 0, 0)
            .unwrap();
        let clock = Instant::now();
        let words = "This is too much to read at once. Choose a shorter period.";
        for (span, last_good) in [(Span::Week, false), (Span::Quarter, true)] {
            let key = ReportKey {
                computers: Computers::This,
                span,
                groups: vec![Grouping::Model, Grouping::Alfonso],
                previous: false,
                origin: Some(Origin::CortexKit),
                filters: vec![],
                row_use: RowUse::Totals,
                worker_folders: false,
            };
            let mut asked_at = clock;
            let mut ask = reports.begin_at(&key, now, "UTC", asked_at).unwrap();
            if last_good {
                reports.apply(&ask, Ok(sample("two-groupings")));
                asked_at += REREAD;
                ask = reports.begin_at(&key, now, "UTC", asked_at).unwrap();
            }
            reports.apply(
                &ask,
                report(fixture_bytes!("analytics-reads-v5/reply-too-large.json")),
            );
            if last_good {
                assert!(matches!(reports.get(&key), Some(Ok(_))));
                assert_eq!(reports.failed(&key), Some(words));
            } else {
                assert!(matches!(reports.get(&key), Some(Err(reason)) if reason == words));
            }
            assert!(
                reports
                    .begin_at(&key, now, "UTC", asked_at + RETRY_AFTER)
                    .is_none()
            );
            assert!(
                reports
                    .begin_at(&key, now, "UTC", asked_at + REREAD)
                    .is_none()
            );
        }

        let key = ReportKey {
            computers: Computers::This,
            span: Span::Today,
            groups: vec![Grouping::Model],
            previous: false,
            origin: Some(Origin::CortexKit),
            filters: vec![],
            row_use: RowUse::Buckets,
            worker_folders: false,
        };
        let ask = reports.begin_at(&key, now, "UTC", clock).unwrap();
        reports.apply(&ask, Err(Failure::Transport("time out".into())));
        assert!(reports.begin_at(&key, now, "UTC", clock).is_none());
        assert!(
            reports
                .begin_at(&key, now, "UTC", clock + RETRY_AFTER)
                .is_some()
        );
    }
}

#[cfg(test)]
mod pane_names_tests {
    use super::*;

    /// A call no runner ran is from the person's own sessions, which is not
    /// the same as not knowing; programs and runners read by their names.
    #[test]
    fn runners_and_programs_read_by_name_and_no_runner_is_not_unknown() {
        let names = Names::default();
        assert_eq!(
            display(Grouping::Runner, &Key::Unknown, &names),
            "Outside a runner"
        );
        assert_eq!(
            display(Grouping::Runner, &Key::Named("thalamus".into()), &names),
            "Third-Party Harnesses"
        );
        assert_eq!(
            display(Grouping::Harness, &Key::Named("claude-code".into()), &names),
            "Claude Code"
        );
        assert_eq!(
            display(Grouping::Harness, &Key::Unknown, &names),
            "Not known"
        );
    }

    /// Attribution keys are ids: the fleet's names stand in for them, an id
    /// it doesn't list stays itself, and a null key says nothing is named,
    /// which isn't the same as a key Astrocyte lost.
    #[test]
    fn attribution_keys_read_by_the_fleets_names() {
        let mut names = Names::default();
        names.alfonsos.insert("agent_1".into(), "Alma".into());
        names
            .projects
            .insert("project_1".into(), "Prefrontal".into());
        names.workspaces.insert("ws_1".into(), "Bakehouse".into());
        let named = |grouping, key: &str| display(grouping, &Key::Named(key.into()), &names);
        assert_eq!(named(Grouping::Alfonso, "agent_1"), "Alma");
        assert_eq!(named(Grouping::ParentAlfonso, "agent_1"), "Alma");
        assert_eq!(named(Grouping::Alfonso, "agent_gone"), "agent_gone");
        assert_eq!(named(Grouping::ProjectId, "project_1"), "Prefrontal");
        assert_eq!(named(Grouping::Workspace, "ws_1"), "Bakehouse");
        assert_eq!(
            named(Grouping::Workload, "athena_consult"),
            "Athena consult"
        );
        for (grouping, words) in [
            (Grouping::Alfonso, "No Fonso named"),
            (Grouping::ParentAlfonso, "No delegating Fonso named"),
            (Grouping::Workload, "No workload named"),
            (Grouping::ProjectId, "No project named"),
            (Grouping::Workspace, "No workspace named"),
        ] {
            assert_eq!(display(grouping, &Key::Unknown, &names), words);
        }
        assert_eq!(
            display(Grouping::Project, &Key::Unknown, &names),
            "Not known"
        );
    }
}

#[cfg(test)]
mod pane_tests {
    use super::*;
    use crate::wire::analytics::report::report;

    #[test]
    fn a_computer_switch_retires_the_row_that_return_would_open() {
        let mut analytics = Analytics::default();
        analytics.set_computers(Computers::This);
        let target = target(Place::Legend, Grouping::Model, &Key::Named("old".into())).unwrap();
        analytics.step_pick(std::slice::from_ref(&target), 1);
        assert_eq!(analytics.picked.as_ref(), Some(&target));
        assert!(!analytics.set_computers(Computers::This));
        assert_eq!(analytics.picked.as_ref(), Some(&target));
        assert!(analytics.set_computers(Computers::All));
        analytics.open_picked();
        assert!(
            analytics.filters().is_empty(),
            "Return opened a row from the old report"
        );
        assert!(!analytics.reveal && analytics.picked.is_none());
    }

    #[test]
    fn comparisons_require_the_same_computers_for_each_pair_of_reports() {
        use serde_json::json;
        let now = Zone::Utc.with_ymd_and_hms(2026, 12, 16, 12, 0, 0).unwrap();
        let mut analytics = Analytics {
            split: Some(Grouping::Plan),
            compare: true,
            span: Span::Week,
            ..Analytics::default()
        };
        analytics.set_computers(Computers::All);
        let served = report(include_bytes!(
            "../../../../fixtures/analytics-reads-v4/plan.json"
        ))
        .unwrap();
        let main = analytics.key(vec![Grouping::Plan], false, RowUse::Buckets);
        let previous = analytics.key(Vec::new(), true, RowUse::Buckets);
        let prior_split = analytics.key(vec![Grouping::Plan], true, RowUse::Buckets);
        let put = |held: &mut Analytics, key: &ReportKey, present: bool| {
            let mut rows = vec![
                json!({"computer":"0".repeat(32),"name":"Studio","included":true,"totals":[],"ingest_freshness":{}}),
            ];
            rows.push(if present {
                json!({"computer":"1".repeat(32),"name":"Shed","included":true,"totals":[],"ingest_freshness":{}})
            } else {
                json!({"computer":"1".repeat(32),"name":"Shed","included":false,"reason":"offline"})
            });
            let coverage = Coverage::decode_report(Computers::All, Some(rows.into()), |_, _| {
                Some(ComputerReport {
                    totals: served.totals.clone(),
                    ingest_freshness: served.ingest_freshness.clone(),
                })
            })
            .unwrap();
            held.reports.by.entry(key.clone()).or_default().answer = Some(Arc::new(Answer {
                bytes: 0,
                result: Ok(served.clone()),
                coverage,
                by_day: None,
                alone: false,
            }));
        };
        put(&mut analytics, &main, true);
        put(&mut analytics, &previous, false);
        put(&mut analytics, &prior_split, true);
        let names = Names::default();
        let view = overview(&analytics, &names, &Machines::default(), false, now).unwrap();
        assert!(
            view.cards.iter().all(|card| card.comparison.is_none()),
            "the previous period omits Shed"
        );
        assert!(view.chart.previous.is_empty() && view.chart.previous_legend.is_none());
        assert!(
            analytics.changes(now).is_some(),
            "the split still includes Shed"
        );
        put(&mut analytics, &previous, true);
        put(&mut analytics, &prior_split, false);
        let view = overview(&analytics, &names, &Machines::default(), false, now).unwrap();
        assert!(view.cards.iter().any(|card| card.comparison.is_some()));
        assert!(view.chart.previous_legend.is_some());
        assert!(
            analytics.changes(now).is_none(),
            "the earlier split now omits Shed"
        );
        assert!(matches!(view.changes.body, Err(Notice::Failed(_))));
        assert!(
            analytics
                .targets(now)
                .iter()
                .all(|t| t.place != Place::Changes)
        );
    }

    #[test]
    fn overview_preserves_valued_cards_after_a_failed_refresh() {
        let now = chrono::Local::now().with_timezone(&Zone::Local);
        let mut analytics = Analytics {
            split: Some(Grouping::Plan),
            ..Analytics::default()
        };
        let names = Names::default();
        assert_eq!(
            overview(&analytics, &names, &Machines::default(), false, now)
                .err()
                .unwrap()
                .words(),
            "Reading…"
        );
        let key = analytics.key(vec![Grouping::Plan], false, RowUse::Buckets);
        let ask = analytics.reports.begin(&key, now, "UTC").unwrap();
        analytics.reports.apply(
            &ask,
            Err(Failure::Refused {
                code: "dimension_unavailable".into(),
                message: "dimension is not available".into(),
                detail: None,
            }),
        );
        assert_eq!(
            overview(&analytics, &names, &Machines::default(), false, now)
                .err()
                .unwrap()
                .words(),
            "Spending Tracker can’t split by that yet."
        );
        let served = report(include_bytes!(
            "../../../../fixtures/analytics-reads-v4/plan.json"
        ))
        .unwrap();
        analytics.reports.apply(&ask, Ok(served));
        analytics.reports.apply(
            &ask,
            Err(Failure::Transport(
                "Spending Tracker can't be reached right now".into(),
            )),
        );
        let view = overview(&analytics, &names, &Machines::default(), false, now)
            .ok()
            .unwrap();
        assert_eq!(view.cards[0].label, "Deduced cost: about $0.65");
        assert_eq!(view.cards[1].label, "At API list price: <$0.01");
        assert_eq!(view.cards[3].label, "Saved by plans: about −$0.64");
        assert_eq!(
            view.stale.as_deref(),
            Some(
                "Showing the last read. The latest failed: Spending Tracker can't be reached right now"
            )
        );
    }

    #[test]
    fn explore_swap_drops_a_pick_that_folds_into_other() {
        let mut analytics = Analytics {
            tab: Tab::Explore,
            explore: Some((Grouping::Alfonso, Grouping::Model)),
            metric: Metric::Tokens,
            ..Analytics::default()
        };
        let mut reply = report(fixture_bytes!(
            "analytics-reads-v4/attribution-alfonso-model.json"
        ))
        .unwrap();
        let row = reply.rows[0].clone();
        let column_limit = EXPLORE_SIZE.1;
        reply.rows = (0..=column_limit)
            .map(|i| {
                let mut row = row.clone();
                row.groups
                    .insert(Grouping::Alfonso, Some(format!("agent-{i}")));
                row
            })
            .collect();
        let key = analytics.explore_key();
        let at = chrono::Utc.with_ymd_and_hms(1970, 1, 2, 0, 0, 4).unwrap();
        let ask = analytics.reports.begin(&key, at, "UTC").unwrap();
        analytics.reports.apply(&ask, Ok(reply));
        let before = explore(&analytics, &Names::default(), &Machines::default(), false)
            .table
            .unwrap();
        let last = &before.rows[column_limit];
        analytics.pick(last.cells[0].pick.as_ref().unwrap().target.clone());
        analytics.swap_dimensions();
        let after = explore(&analytics, &Names::default(), &Machines::default(), false)
            .table
            .unwrap();
        assert_eq!(before.total, after.total);
        assert_eq!(after.columns.len(), column_limit + 1);
        assert!(after.columns.last().unwrap().pick.is_none());
        assert!(after.columns.iter().all(|c| c.name != last.heading.name));
        assert!(analytics.picked.is_none());
        assert!(after.path.steps.is_empty());
        analytics.open_picked();
        assert_eq!(analytics.tab, Tab::Explore);
        assert!(analytics.filters().is_empty());
    }

    #[test]
    fn explore_builds_its_two_way_table_from_a_range_reply() {
        let now = chrono::Utc.with_ymd_and_hms(1970, 1, 2, 0, 0, 4).unwrap();
        let mut analytics = Analytics {
            tab: Tab::Explore,
            span: Span::Quarter,
            explore: Some((Grouping::Workload, Grouping::ParentAlfonso)),
            metric: Metric::Tokens,
            ..Analytics::default()
        };
        let reads = analytics.begin_reads(now, "UTC", Instant::now());
        let [ask] = reads.reports.as_slice() else {
            panic!("Explore should read one report");
        };
        assert_eq!(ask.request.params()["grain"], "range");
        analytics.reports.apply(
            ask,
            report(fixture_bytes!(
                "analytics-reads-v5/range-attribution-where.json"
            )),
        );
        let model = explore(&analytics, &Names::default(), &Machines::default(), false);
        let table = model.table.unwrap();
        let [row] = table.rows.as_slice() else {
            panic!("expected one workload");
        };
        assert_eq!(row.heading.name, "Summary");
        let [column] = table.columns.as_slice() else {
            panic!("expected one delegating Fonso");
        };
        assert_eq!(column.name, "agent_fixture");
        let [cell] = row.cells.as_slice() else {
            panic!("expected one table cell");
        };
        assert_eq!(cell.value.words, "150");
        assert_eq!(row.total.words, "150");
        assert_eq!(table.column_totals[0].words, "150");
        assert_eq!(table.total, "150");
    }

    /// Work that a subscription covered records no money, so its row has no
    /// currency, yet the row carries its share of the plan's fee. The
    /// Overview's card shows the served total and Explore's table adds up
    /// rows, so the two agree only when that share is counted. Before
    /// Astrocyte's `analytics-reads-v6` such a row carried no share, and the
    /// table's total fell short of the card for the same period.
    #[test]
    fn a_row_without_a_currency_counts_its_fee_share_in_the_tables_total() {
        let sample = || {
            report(fixture_bytes!(
                "analytics-reads-v7/null-currency-deduced.json"
            ))
            .unwrap()
        };
        let served = sample();
        assert_eq!(served.rows[0].amounts.currency, None);
        assert_eq!(
            served.rows[0]
                .amounts
                .deduced
                .as_ref()
                .map(|share| share.nanos),
            Some(645_161_290)
        );

        // The card, from the served total.
        let now = chrono::Local::now().with_timezone(&Zone::Local);
        let mut analytics = Analytics {
            split: Some(Grouping::Plan),
            ..Analytics::default()
        };
        let key = analytics.key(vec![Grouping::Plan], false, RowUse::Buckets);
        let ask = analytics.reports.begin(&key, now, "UTC").unwrap();
        analytics.reports.apply(&ask, Ok(served));
        let view = overview(
            &analytics,
            &Names::default(),
            &Machines::default(),
            false,
            now,
        )
        .ok()
        .unwrap();
        assert_eq!(view.cards[0].label, "Deduced cost: about $0.65");

        // The table's total, from its rows.
        let table_total = |reply| {
            let at = chrono::Utc.with_ymd_and_hms(1970, 1, 2, 0, 0, 4).unwrap();
            let mut analytics = Analytics {
                tab: Tab::Explore,
                span: Span::Quarter,
                explore: Some((Grouping::Workload, Grouping::ParentAlfonso)),
                metric: Metric::Deduced,
                ..Analytics::default()
            };
            let reads = analytics.begin_reads(at, "UTC", Instant::now());
            let [ask] = reads.reports.as_slice() else {
                panic!("Explore should read one report");
            };
            analytics.reports.apply(ask, Ok(reply));
            explore(&analytics, &Names::default(), &Machines::default(), false)
                .table
                .unwrap()
                .total
        };
        let total = table_total(sample());
        assert!(total.contains("$0.65"), "{total}");

        // The same reply as Astrocyte served it before: the row has no share.
        let mut before = sample();
        before.rows[0].amounts.deduced = None;
        let short = table_total(before);
        assert!(!short.contains("$0.65"), "{short}");
    }
}
