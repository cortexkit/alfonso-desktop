//! The Analytics place's rules: which span of time it shows, when its reads
//! of Astrocyte's history are due, and how quota readings become charts.
//!
//! Astrocyte keeps every call's cost and every quota reading; this module
//! only decides what to ask for and how to group what comes back. The reads
//! themselves are in [`crate::wire::analytics`].

pub mod coverage;
pub mod credit;
mod display;
pub mod plans;
pub mod range;
pub mod runs;
pub mod scores;
pub mod spend;

pub use crate::provider_names::provider_name;
pub use display::{Selection, Waiting};
pub use range::Span;

use std::{
    collections::HashSet,
    sync::Arc,
    time::{Duration, Instant},
};

use crate::clock::Zone;
use crate::computer_labels::Machines;
use chrono::{DateTime, Local, NaiveDate, TimeZone};
use serde::{Deserialize, Serialize};

use crate::wire::analytics::{
    Failure, Grain, History, ScopedHistory, Window,
    computers::Computers,
    first_recorded::{self, Origin},
    report::{Grouping, ScopedReport},
};

/// How long a read stands before it is read again while the place shows it.
/// Quota readings arrive every few minutes, so a shorter wait reads the same.
pub const REREAD: Duration = Duration::from_secs(5 * 60);

/// After a failed read, how long until it is tried again.
pub const RETRY_AFTER: Duration = Duration::from_secs(30);

/// The place's tabs, in the order the number keys reach them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tab {
    #[default]
    Overview,
    Explore,
    /// One row per execution (a job with its runs, or one run on its own),
    /// from the Spending Tracker's Runs reads over the span shown.
    Runs,
    Plans,
    Scores,
    /// Spending limits with today's and this month's paid usage, from the
    /// Spending Tracker's status rather than the history the other tabs read.
    Budgets,
}

impl Tab {
    pub const ALL: [Tab; 6] = [
        Tab::Overview,
        Tab::Explore,
        Tab::Runs,
        Tab::Plans,
        Tab::Scores,
        Tab::Budgets,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Tab::Overview => "Overview",
            Tab::Explore => "Explore",
            Tab::Runs => "Runs",
            Tab::Plans => "Plans and quota",
            Tab::Scores => "Scores",
            Tab::Budgets => "Budgets",
        }
    }

    /// Whether the tab shows a span of history: the date button, its arrows
    /// and the note on which clock the dates are in. Budgets always shows
    /// the Spending Tracker's current day and month, so it has none.
    pub fn has_span(self) -> bool {
        self != Tab::Budgets
    }

    /// The tab by the name its saved choice is written under.
    fn named(name: &str) -> Option<Tab> {
        Tab::ALL.into_iter().find(|tab| tab.saved_name() == name)
    }

    fn saved_name(self) -> &'static str {
        match self {
            Tab::Overview => "overview",
            Tab::Explore => "explore",
            Tab::Runs => "runs",
            Tab::Plans => "plans",
            Tab::Scores => "scores",
            Tab::Budgets => "budgets",
        }
    }
}

/// The title of the Analytics place.
pub const TITLE: &str = "Analytics";

/// The choices and time note shown above every Analytics tab.
pub struct Frame {
    /// Every span in order, each with whether it is the one shown.
    pub spans: [(Span, bool); 4],
    /// In screen order, with the shortcut printed beside each tab.
    pub tabs: [(Tab, &'static str, bool); 6],
    /// Which clock the dates and hours are in, such as "Times in UTC+1".
    pub time_note: String,
    /// Plans, scores and budgets cover the whole fleet, independent of the
    /// spend drill trail. Runs keeps filters of its own and shows no trail.
    pub show_trail: bool,
    /// The date button and the time note show: not on Budgets
    /// ([`Tab::has_span`]), whose day and month are the Spending Tracker's.
    pub show_span: bool,
}

/// The clock label shared by the Analytics header and individual timestamps.
/// The offset is in seconds east of UTC, at the time being shown.
pub fn zone_name(offset: i32) -> String {
    let sign = if offset < 0 { '-' } else { '+' };
    let minutes = offset.unsigned_abs() / 60;
    match (minutes / 60, minutes % 60) {
        (0, 0) => "UTC".to_string(),
        (hours, 0) => format!("UTC{sign}{hours}"),
        (hours, minutes) => format!("UTC{sign}{hours}:{minutes:02}"),
    }
}

/// The frame's shared choices, in drawing order, and the clock the charts use.
pub fn frame(analytics: &Analytics, offset: i32) -> Frame {
    let zone = zone_name(offset);
    Frame {
        spans: Span::ALL.map(|span| (span, span == analytics.span)),
        tabs: std::array::from_fn(|i| {
            let (tab, key) = TAB_KEYS[i];
            (tab, key, tab == analytics.tab)
        }),
        time_note: format!("Times in {zone}"),
        show_trail: !matches!(
            analytics.tab,
            Tab::Runs | Tab::Plans | Tab::Scores | Tab::Budgets
        ),
        show_span: analytics.tab.has_span(),
    }
}

const TAB_KEYS: [(Tab, &str); 6] = [
    (Tab::Overview, "1"),
    (Tab::Explore, "2"),
    (Tab::Runs, "3"),
    (Tab::Plans, "4"),
    (Tab::Scores, "5"),
    (Tab::Budgets, "6"),
];

/// A choice reached by a letter or digit while the pane has the keyboard.
#[derive(Clone, Copy)]
pub enum Shortcut {
    Tab(Tab),
    Origin,
    Metric,
    Split,
    Compare,
    Rows,
    Columns,
    Effort,
}

/// Resolves the pane's letter and digit shortcuts, independent of focus handling.
pub fn shortcut(key: &str) -> Option<Shortcut> {
    Some(match key {
        "u" => Shortcut::Origin,
        "m" => Shortcut::Metric,
        "s" => Shortcut::Split,
        "c" => Shortcut::Compare,
        "y" => Shortcut::Rows,
        "x" => Shortcut::Columns,
        "e" => Shortcut::Effort,
        key => Shortcut::Tab(TAB_KEYS.iter().find(|(_, hint)| *hint == key)?.0),
    })
}

/// A line in place of Analytics data. Empty means that a read did answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice<'a> {
    Disconnected(&'static str),
    /// Carries a context-specific loading label.
    Unread(&'static str),
    Failed(&'a str),
    Empty(&'static str),
}

impl Notice<'_> {
    /// The shared first-read wording, or the reason no data can be drawn.
    pub fn words(&self) -> &str {
        match self {
            Self::Unread(_) => "Reading…",
            Self::Disconnected(words) | Self::Empty(words) => words,
            Self::Failed(words) => words,
        }
    }
}

fn read_or_notice<'a, T>(
    read: Option<&'a Result<T, String>>,
    unlinked: bool,
    disconnected: &'static str,
    unread: &'static str,
) -> Result<&'a T, Notice<'a>> {
    match read {
        None if unlinked => Err(Notice::Disconnected(disconnected)),
        None => Err(Notice::Unread(unread)),
        Some(Err(reason)) => Err(Notice::Failed(reason)),
        Some(Ok(read)) => Ok(read),
    }
}

/// A failed call in the words the Analytics pane uses for Astrocyte.
pub fn describe(error: &subc_client_rs::CallError) -> String {
    failure_words(&call_failure(error))
}

/// Keep module refusals typed so an oversized spend reply can stop future reads
/// of that key. Other call errors use the pane's existing connection wording.
pub fn call_failure(error: &subc_client_rs::CallError) -> Failure {
    Failure::from_call(error)
}

/// A refused or undecodable Analytics reply in words for the person.
pub fn failure_words(failure: &Failure) -> String {
    match failure {
        Failure::Damaged(damage) => damage.words(),
        Failure::Refused { code, .. } if code == "fleet_unavailable" => {
            coverage::LIST_FAILED.into()
        }
        Failure::Refused { code, .. } if code == "range_too_large" => concat!(
            crate::module_name!(ASTROCYTE),
            " reads at most 31 days of hours, or 400 days, at once."
        )
        .into(),
        Failure::Refused { code, .. } if code == "reply_too_large" => {
            "This is too much to read at once. Choose a shorter period.".into()
        }
        Failure::Refused { code, .. } if code == "hour_timezone_unsupported" => concat!(
            crate::module_name!(ASTROCYTE),
            " can’t count hours in this computer’s time zone."
        )
        .into(),
        Failure::Refused { code, .. } if code == "dimension_unavailable" => {
            concat!(crate::module_name!(ASTROCYTE), " can’t split by that yet.").into()
        }
        Failure::Refused { code, .. } if code == "invalid_grouping" => {
            "Spending Tracker can’t show this selection. Check for updates.".into()
        }
        Failure::Refused { code, .. } if code == "combination_unavailable" => {
            crate::wire::analytics::report::combination_reason(failure).unwrap_or_else(|| {
                concat!(
                    crate::module_name!(ASTROCYTE),
                    " can’t split by those two together."
                )
                .into()
            })
        }
        Failure::Refused { code, message, .. } => {
            crate::wire::read_refusal("astrocyte", "the usage figures", code, message, false, None)
        }
        Failure::Unreadable(error) => {
            log_line!("analytics: unreadable answer: {error}");
            concat!(
                crate::module_name!(ASTROCYTE),
                " sent an answer this app can’t read."
            )
            .into()
        }
        Failure::Transport(error) => error.clone(),
    }
}

/// An account as the Usage place names it: insula's email or organisation
/// for it while insula reads it, else the account itself, a long id cut to
/// its first eight characters. Readings taken with a key name no account.
fn account_label(
    window: &Window,
    names: &std::collections::HashMap<(String, String), String>,
) -> String {
    if let Some(account) = window.account.as_deref() {
        if let Some(name) = names.get(&(window.quota_provider.clone(), account.to_string())) {
            return name.clone();
        }
        let uuid =
            account.len() == 36 && account.chars().all(|c| c.is_ascii_hexdigit() || c == '-');
        return if uuid {
            account.chars().take(8).collect()
        } else {
            account.to_string()
        };
    }
    match window.credential.as_deref() {
        Some(credential) if credential.starts_with("apikey:") => "API key".into(),
        Some(credential) => credential.to_string(),
        None => "Unnamed account".into(),
    }
}

/// The plan fee table above the quota plots, with its headings and explanation.
pub struct PlanTable {
    pub title: &'static str,
    pub scope_note: Option<&'static str>,
    /// The stretch the fees cover, said beside the title.
    pub period: &'static str,
    pub columns: [&'static str; 5],
    pub rows: Vec<PlanRow>,
    /// What the two multiples mean, in a line under the table.
    pub explanation: &'static str,
}

/// One line of the plan table, including what a screen reader says for it.
/// A plan whose one limit counts every call is one line with its fee and
/// its figures. Any other plan is a line with its name and fee, then a line
/// for each of its limits with that limit's figures.
pub struct PlanRow {
    /// The plan's name, or on a limit's line what the limit counts.
    pub title: String,
    /// On a limit's line that counts some of its models and names the
    /// rest as a number: the same words with every model named, to show
    /// when the pointer rests on the line's title.
    pub title_whole: Option<String>,
    /// The line is one limit of the plan named on the line above.
    pub limit: bool,
    /// The plan's fee over the table's period, as money, or a dash when it
    /// isn't known. Empty on a limit's line: the fee is the plan's, said once.
    pub fee: String,
    /// Whether the line has figures. A plan with lines for its limits has
    /// none of its own, because limits can't be added.
    pub figures: bool,
    /// The multiple, such as "3.2×", or a dash when it is not established.
    pub fee_multiple: String,
    /// The multiple, such as "3.2×", or "Not established".
    pub quota_multiple: String,
    /// Whether the quota multiple is a figure, and not the words for a
    /// missing one.
    pub quota_known: bool,
    /// "low resolution" for a plan whose figures the report marks so.
    pub mark: Option<&'static str>,
    /// Why the quota multiple is not established.
    pub tooltip: Option<String>,
    /// Unbroken stretches of the fee trend, in fractions across and down its box.
    pub trend: Vec<Vec<(f32, f32)>>,
    /// The whole row as a screen reader says it.
    pub label: String,
}

fn sparkline(values: &[Option<f64>]) -> Vec<Vec<(f32, f32)>> {
    let top = values.iter().flatten().fold(0_f64, |a, b| a.max(*b));
    if top <= 0. {
        return Vec::new();
    }
    let count = values.len().max(2) as f32 - 1.;
    let mut lines = Vec::new();
    let mut line = Vec::new();
    for (i, value) in values.iter().enumerate() {
        if let Some(value) = value {
            line.push((i as f32 / count, 1. - (*value / top) as f32));
        } else {
            if line.len() > 1 {
                lines.push(std::mem::take(&mut line));
            }
            line.clear();
        }
    }
    if line.len() > 1 {
        lines.push(line);
    }
    lines
}

/// The catalog ids of the models the held plans' limits name, for reading
/// their display names. Empty until a plans report is held.
pub fn plan_models(analytics: &Analytics) -> Vec<String> {
    let state = if analytics.plan_range.newest {
        &analytics.plan_range.short
    } else {
        &analytics.plans
    };
    match &state.result {
        Some(Ok(read)) => plans::limit_models(&read.report),
        _ => Vec::new(),
    }
}

/// The fee table for the last successful read, or a line in its place.
/// `names` holds the catalog's display names for the models a limit names.
pub fn plan_table<'a>(
    analytics: &'a Analytics,
    unlinked: bool,
    names: &crate::wire::model_names::Names,
) -> Result<PlanTable, Notice<'a>> {
    let drawn = analytics.drawn_plans();
    let state = drawn.map_or_else(|| analytics.plan_read(), |body| &body.plans);
    if drawn.map_or_else(|| analytics.plan_refused(), |body| body.refused)
        && !state.result.as_ref().is_some_and(Result::is_ok)
    {
        return Err(Notice::Failed(PLAN_TOO_LARGE));
    }
    let read = read_or_notice(
        state.result.as_ref(),
        unlinked,
        "Plans appear once the app reaches CortexKit.",
        "Reading the plans…",
    )?;
    let multiple = |value: Option<f64>| value.map(|v| format!("{v:.1}×"));
    // A line with one limit's figures. `said` starts what a screen reader
    // says for it: the plan and its fee, or the plan and the limit.
    let figures = |title: String,
                   title_whole: Option<String>,
                   fee: String,
                   limit: &plans::Limit,
                   said: String,
                   under: bool| {
        let quota = multiple(limit.quota_multiple).unwrap_or_else(|| "Not established".into());
        let why = (!limit.reasons.is_empty()).then(|| limit.reasons.join(". ") + ".");
        let label = format!(
            "{said}, fee multiple {}, quota multiple {}{}",
            multiple(limit.fee_multiple).unwrap_or_else(|| "not established".into()),
            quota.to_lowercase(),
            why.as_ref().map(|w| format!(". {w}")).unwrap_or_default(),
        );
        PlanRow {
            title,
            title_whole,
            limit: under,
            fee,
            figures: true,
            fee_multiple: multiple(limit.fee_multiple).unwrap_or_else(|| "—".into()),
            quota_multiple: quota,
            quota_known: limit.quota_multiple.is_some(),
            mark: limit.low_resolution.then_some("low resolution"),
            tooltip: why,
            trend: sparkline(&limit.trend),
            label,
        }
    };
    let mut rows = Vec::new();
    for plan in plans::plans(&read.report) {
        let (fee, said) = match plan.fee_nanos {
            Some(nanos) => {
                let fee = crate::model::money("USD", nanos);
                let said = format!("{}: fee {fee} for 7 days", plan.title);
                (fee, said)
            }
            None => ("—".into(), format!("{}: fee not known", plan.title)),
        };
        if let Some(whole) = plan.whole() {
            rows.push(figures(plan.title.clone(), None, fee, whole, said, false));
            continue;
        }
        rows.push(PlanRow {
            title: plan.title.clone(),
            title_whole: None,
            limit: false,
            fee,
            figures: false,
            fee_multiple: String::new(),
            quota_multiple: String::new(),
            quota_known: true,
            mark: None,
            tooltip: None,
            trend: Vec::new(),
            label: format!(
                "{said}, {}",
                match plan.limits.len() {
                    1 => "1 limit".to_string(),
                    count => format!("{count} limits"),
                }
            ),
        });
        for limit in &plan.limits {
            let words = plans::limit_words(limit, names);
            let whole = plans::limit_words_whole(limit, names);
            // A screen reader gets every model: it has no hover to ask with.
            let said = format!("{}, {whole}", plan.title);
            let whole = (whole != words).then_some(whole);
            rows.push(figures(words, whole, String::new(), limit, said, true));
        }
    }
    Ok(PlanTable {
        title: "What each plan’s fee bought",
        scope_note: (analytics.drawn_selection().computers == Computers::This)
            .then_some("Plan multiples use calls from all computers."),
        period: "last 7 days",
        columns: [
            "Plan",
            "Fee",
            "Fee multiple",
            "Quota multiple",
            "Fee multiple by day",
        ],
        rows,
        explanation: concat!(
            "Fee multiple: what the work would have cost at API list prices, over the plan’s fee. Quota multiple: the same for the quota the work used, once ",
            crate::module_name!(ASTROCYTE),
            " can measure it. Hover a quota multiple for why it isn’t established. A plan with more than one limit has a line for each, counting only the work that limit covers. One call can count against several limits, so the lines are not added."
        ),
    })
}

/// One account's unbroken quota readings and its legend text.
pub struct QuotaPlotLine {
    /// The account's name in the plot's legend.
    pub account: String,
    /// The account's latest reading as a percentage, for the legend.
    pub last: Option<String>,
    /// Points across and up the plot, from zero to one on both axes.
    pub runs: Vec<Vec<(f32, f32)>>,
}

/// One provider and quota window's plot, drawn with a line per account.
pub struct QuotaPlot {
    pub title: String,
    /// How many accounts the plot has, such as "3 accounts".
    pub accounts: String,
    /// The plot's title and its accounts as a screen reader says them.
    pub label: String,
    /// Labels at the top and bottom of the plot.
    pub scale: [String; 2],
    /// Labels at the beginning and end of the time axis.
    pub axis: [String; 2],
    /// Grid lines as fractions up the plot.
    pub grid: [f32; 3],
    /// Account line index and fraction across the plot where its limit reset.
    pub resets: Vec<(usize, f32)>,
    pub lines: Vec<QuotaPlotLine>,
}

/// The quota section beneath the plan fee table.
pub struct QuotaPlots {
    pub title: &'static str,
    /// Why the readings shown are old, when the latest read of them failed.
    pub stale: Option<String>,
    /// When Astrocyte first recorded a quota reading, if known.
    pub since: Option<String>,
    pub plots: Vec<QuotaPlot>,
}

/// The space between quota plot cards, included when deciding what fits.
pub const QUOTA_CARD_GAP: f32 = 12.;

/// The width of each quota plot card: fit as many 340-point cards as possible,
/// then share the available width evenly between them.
pub fn quota_card_width(inner: f32) -> f32 {
    let min = 340.;
    let gap = QUOTA_CARD_GAP;
    let inner = inner.max(min);
    let columns = ((inner + gap) / (min + gap)).floor().max(1.) as usize;
    (inner - gap * (columns - 1) as f32) / columns as f32
}

/// Even an empty history can be missing a computer's readings.
pub fn quota_computers(analytics: &Analytics, computers: &Machines<'_>) -> Option<coverage::Line> {
    let quota = analytics
        .drawn_plans()
        .map_or(&analytics.quota, |body| &body.quota);
    let read = quota.result.as_ref()?.as_ref().ok()?;
    let history = read.scoped_history()?;
    if history.computers() != analytics.drawn_selection().computers {
        return Some(coverage::only_this());
    }
    coverage::line(history.coverage()?, computers)
}

/// The quota plots in provider and window order, or the reason there are none.
pub fn quota_plots<'a>(
    analytics: &'a Analytics,
    unlinked: bool,
    names: &std::collections::HashMap<(String, String), String>,
    computers: &Machines<'_>,
    zone: Zone,
) -> Result<QuotaPlots, Notice<'a>> {
    let quota = analytics
        .drawn_plans()
        .map_or(&analytics.quota, |body| &body.quota);
    let read = read_or_notice(
        quota.result.as_ref(),
        unlinked,
        "Quota history appears once the app reaches CortexKit.",
        "Reading quota history…",
    )?;
    let charts = read.charts(names, computers);
    if charts.is_empty() {
        return Err(Notice::Empty(concat!(
            crate::module_name!(ASTROCYTE),
            " has no quota readings in this span."
        )));
    }
    let from = read
        .earliest_sample_ms()
        .filter(|&at| (read.from_ms..read.to_ms).contains(&at))
        .unwrap_or(read.from_ms);
    let to = read.to_ms;
    let span = (to - from).max(1) as f32;
    let axis = [
        spend::bucket_words(
            from,
            if from > read.from_ms {
                Span::Week
            } else {
                read.span
            },
            zone,
        ),
        spend::bucket_words(to, read.span, zone),
    ];
    let plots = charts
        .into_iter()
        .map(|chart| {
            let top = chart.top as f32;
            let resets = chart
                .lines
                .iter()
                .enumerate()
                .flat_map(|(i, line)| {
                    line.resets
                        .iter()
                        .filter(|at| (from..=to).contains(*at))
                        .map(move |at| (i, (*at - from) as f32 / span))
                })
                .collect();
            let lines: Vec<_> = chart
                .lines
                .into_iter()
                .map(|line| QuotaPlotLine {
                    account: line.account,
                    last: line.last.map(|last| crate::model::percent(last / 100.)),
                    runs: line
                        .runs
                        .into_iter()
                        .map(|run| {
                            run.into_iter()
                                .map(|(at, used)| {
                                    (
                                        ((at - from) as f32 / span).clamp(0., 1.),
                                        (used as f32 / top).clamp(0., 1.),
                                    )
                                })
                                .collect()
                        })
                        .collect(),
                })
                .collect();
            let n = lines.len();
            let accounts = if n == 1 {
                "1 account".into()
            } else {
                format!("{n} accounts")
            };
            QuotaPlot {
                label: format!("{}: {accounts}", chart.title),
                title: chart.title,
                accounts,
                scale: [format!("{}%", chart.top.round()), "0%".into()],
                axis: axis.clone(),
                grid: [0., 0.5, 1.].map(|share| (share * 100. / top).min(1.)),
                resets,
                lines,
            }
        })
        .collect();
    Ok(QuotaPlots {
        title: "Quota used over time",
        stale: quota
            .failed
            .as_ref()
            .map(|reason| format!("Showing the last reading. The latest read failed: {reason}")),
        since: read.earliest_sample_ms().map(|at| {
            format!(
                concat!(
                    crate::module_name!(ASTROCYTE),
                    " has recorded quota readings since {}."
                ),
                spend::bucket_words(at, Span::Week, zone)
            )
        }),
        plots,
    })
}

/// One read of quota history, for the span and bounds it was asked for.
#[derive(Clone, Debug, PartialEq)]
pub struct QuotaRead {
    pub span: Span,
    pub from_ms: i64,
    pub to_ms: i64,
    pub grain: Grain,
    history: Arc<QuotaHistory>,
}

#[derive(Clone, Debug, PartialEq)]
enum QuotaHistory {
    Sample(History),
    Scoped(ScopedHistory),
}

impl QuotaRead {
    fn new(ask: SpanAsk, history: QuotaHistory) -> Self {
        Self {
            span: ask.span,
            from_ms: ask.from_ms,
            to_ms: ask.to_ms,
            grain: ask.grain,
            history: Arc::new(history),
        }
    }

    /// The live windows and their coverage, with an owner on each All window.
    pub fn scoped_history(&self) -> Option<&ScopedHistory> {
        match self.history.as_ref() {
            QuotaHistory::Scoped(history) => Some(history),
            QuotaHistory::Sample(_) => None,
        }
    }

    fn earliest_sample_ms(&self) -> Option<i64> {
        match self.history.as_ref() {
            QuotaHistory::Scoped(history) => history.earliest_sample_ms(),
            QuotaHistory::Sample(history) => history.earliest_sample_ms,
        }
    }

    fn charts(
        &self,
        names: &std::collections::HashMap<(String, String), String>,
        computers: &Machines<'_>,
    ) -> Vec<QuotaChart> {
        let name = |window: &Window| account_label(window, names);
        match self.history.as_ref() {
            QuotaHistory::Scoped(history) => {
                let owners = history
                    .coverage()
                    .filter(|c| c.entries().len() > 1)
                    .map(|c| coverage::names(c, computers));
                quota_window_charts(
                    history.windows().iter().map(|series| {
                        let mut label = name(&series.window);
                        if let (Some(owners), Some(id)) = (&owners, &series.computer) {
                            label = format!("{} · {label}", owners[id]);
                        }
                        (&series.window, label)
                    }),
                    self.grain,
                )
            }
            QuotaHistory::Sample(history) => quota_charts(history, self.grain, name),
        }
    }
}

/// One read of the plans' multiples, for the span it was asked for.
#[derive(Clone, Debug, PartialEq)]
pub struct PlansRead {
    pub span: Span,
    pub report: Arc<crate::wire::analytics::multiplier::Table>,
}

/// A read of the span shown going out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpanAsk {
    pub span: Span,
    pub from_ms: i64,
    pub to_ms: i64,
    pub grain: Grain,
    /// Only a narrowed plan report sets this; quota still asks for the whole span.
    pub newest: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct ReadSession {
    scope_visit: u64,
    /// Scenes and tests that supply their own answers have no connection epoch.
    epoch: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ReadTicket {
    session: ReadSession,
    issue: u64,
}

#[derive(Default)]
enum PendingRead<T> {
    #[default]
    Idle,
    InFlight(T),
    /// The reply arrived after its local date or zone changed. The next visible
    /// plan can replace it; the reply neither publishes nor sets a wake.
    Discarded,
}

impl<T: Copy> PendingRead<T> {
    fn ticket(&self) -> Option<T> {
        match *self {
            Self::InFlight(ticket) => Some(ticket),
            Self::Idle | Self::Discarded => None,
        }
    }
}

/// A live quota request, including the identity checked before applying its answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QuotaAsk {
    pub bounds: SpanAsk,
    pub computers: Computers,
    ticket: ReadTicket,
}

/// Moving the end of today's range or reattaching does not replace the query.
#[derive(PartialEq, Eq)]
struct QuotaKey {
    scope_visit: u64,
    computers: Computers,
    span: Span,
    start_day: NaiveDate,
    zone: String,
    grain: Grain,
}

#[derive(Default)]
struct QuotaLive {
    key: Option<QuotaKey>,
    epoch: Option<u64>,
    // Keep counting when an old query is dropped, even if it is later repeated.
    issue: u64,
    pending: PendingRead<QuotaAsk>,
    error: Option<Failure>,
    /// The next read is this computer's alone: the others couldn't be listed.
    alone: bool,
}

/// One of the place's reads that follows the span shown: its last answer,
/// why the latest failed, and when it went out.
#[derive(Clone)]
pub struct SpanRead<T> {
    /// The last answer, or why none could be read. A failed read after a
    /// good one keeps the good one and says why in `failed`.
    pub result: Option<Result<T, String>>,
    pub failed: Option<String>,
    damage: Option<crate::wire::DamagedRead>,
    reading: bool,
    asked: Option<(Span, Instant)>,
}

impl<T> Default for SpanRead<T> {
    fn default() -> Self {
        SpanRead {
            result: None,
            failed: None,
            damage: None,
            reading: false,
            asked: None,
        }
    }
}

impl<T> SpanRead<T> {
    /// Whether to read `span` now: nothing is on its way, and the last read
    /// was for another span, failed more than [`RETRY_AFTER`] ago, or stood
    /// for [`REREAD`].
    pub fn due(&self, span: Span) -> bool {
        self.wait(span, Instant::now()) == Some(Duration::ZERO)
    }

    fn wait(&self, span: Span, clock: Instant) -> Option<Duration> {
        if self.reading {
            return None;
        }
        let Some((_, at)) = self.asked.filter(|(asked, _)| *asked == span) else {
            return Some(Duration::ZERO);
        };
        let failed = self.failed.is_some() || matches!(self.result, Some(Err(_)));
        let interval = if failed { RETRY_AFTER } else { REREAD };
        Some(interval.saturating_sub(clock.saturating_duration_since(at)))
    }

    /// Marks a read of `span` as going out, when one is due.
    fn begin(&mut self, span: Span, clock: Instant) -> bool {
        if self.wait(span, clock) != Some(Duration::ZERO) {
            return false;
        }
        self.reading = true;
        self.asked = Some((span, clock));
        true
    }

    /// Stores the answer. The tab waits for the rest of the reads it needs
    /// before publishing what it draws.
    fn apply(&mut self, what: &str, result: Result<T, String>) {
        self.reading = false;
        self.damage = None;
        match result {
            Ok(value) => {
                self.result = Some(Ok(value));
                self.failed = None;
            }
            Err(reason) => {
                log_line!("analytics: {what}: {reason}");
                if matches!(self.result, Some(Ok(_))) {
                    self.failed = Some(reason);
                } else {
                    self.result = Some(Err(reason));
                }
            }
        }
    }
}

/// The person's choices in the place, kept across launches. A file saved
/// before a choice existed starts that choice at its default.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "SavedChoices", into = "SavedChoices")]
pub struct Choices {
    pub span: Span,
    pub tab: Tab,
    pub metric: spend::Metric,
    pub split: Option<Grouping>,
    pub compare: bool,
    pub explore: Option<(Grouping, Grouping)>,
    pub split_score_effort: bool,
    pub score_difficulty: scores::Difficulty,
    /// Whose figures the place shows: every computer's until the person
    /// picks this one.
    pub computers: Computers,
}

impl Default for Choices {
    fn default() -> Self {
        Self {
            span: Span::default(),
            tab: Tab::default(),
            metric: spend::Metric::default(),
            split: None,
            compare: false,
            explore: None,
            split_score_effort: false,
            score_difficulty: scores::Difficulty::default(),
            computers: Computers::All,
        }
    }
}

#[derive(Serialize, Deserialize)]
struct SavedChoices {
    // Older builds default a missing `span` and ignore `range`, but reject
    // unknown variants in `span` and lose all the other choices with it.
    #[serde(skip_serializing_if = "Option::is_none")]
    span: Option<Span>,
    #[serde(skip_serializing_if = "Option::is_none")]
    range: Option<Span>,
    // The same holds for `tab`: a build from before Runs rejects the name
    // `runs` there and loses every choice with it. So Runs is written under
    // `later_tab`, which those builds ignore, and `tab` is left out, which
    // they read as the first tab. Every other tab is written under `tab`
    // alone. A name this build doesn't know is read as the first tab and
    // costs no other choice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tab: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    later_tab: Option<String>,
    #[serde(default)]
    metric: spend::Metric,
    split: Option<Grouping>,
    #[serde(default)]
    compare: bool,
    explore: Option<(Grouping, Grouping)>,
    #[serde(default)]
    split_score_effort: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    score_difficulty: Option<[u8; 2]>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    this_computer: bool,
}

impl From<SavedChoices> for Choices {
    fn from(saved: SavedChoices) -> Self {
        let span = saved.range.or(saved.span).filter(|span| match span {
            Span::Custom { first, last } => first <= last && span.days(*last) <= range::MAX_DAYS,
            _ => true,
        });
        // A tab written under `tab` wins, even one this build doesn't
        // know; only a file without `tab` looks at `later_tab`.
        let tab = match &saved.tab {
            Some(name) => Tab::named(name),
            None => saved.later_tab.as_deref().and_then(Tab::named),
        };
        Self {
            span: span.unwrap_or_default(),
            tab: tab.unwrap_or_default(),
            metric: saved.metric,
            split: saved.split,
            compare: saved.compare,
            explore: saved.explore,
            split_score_effort: saved.split_score_effort,
            score_difficulty: saved
                .score_difficulty
                .and_then(|[low, high]| scores::Difficulty::new(low, high))
                .unwrap_or_default(),
            computers: if saved.this_computer {
                Computers::This
            } else {
                Computers::All
            },
        }
    }
}

impl From<Choices> for SavedChoices {
    fn from(choices: Choices) -> Self {
        let legacy = Span::ALL.contains(&choices.span);
        let later = choices.tab == Tab::Runs;
        let tab = Some(choices.tab.saved_name().to_owned());
        Self {
            span: legacy.then_some(choices.span),
            range: (!legacy).then_some(choices.span),
            tab: if later { None } else { tab.clone() },
            later_tab: if later { tab } else { None },
            metric: choices.metric,
            split: choices.split,
            compare: choices.compare,
            explore: choices.explore,
            split_score_effort: choices.split_score_effort,
            score_difficulty: choices
                .score_difficulty
                .narrowed()
                .then_some(choices.score_difficulty.bounds()),
            this_computer: choices.computers == Computers::This,
        }
    }
}

/// The selected tab's reads that are due, with each request ready to send.
#[derive(Default)]
pub struct Reads {
    pub reports: Vec<spend::ReportAsk>,
    /// Planning cleared a published report before its replacement could arrive.
    pub reports_cleared: bool,
    /// Only present for callers supplying their own quota answers without a connection.
    pub quota: Option<SpanAsk>,
    pub quota_scoped: Option<QuotaAsk>,
    /// Planning cleared a published quota answer before its replacement could arrive.
    pub quota_cleared: bool,
    pub plans: Option<SpanAsk>,
    pub scores: Option<scores::Ask>,
    pub first_recorded: Option<FirstRecordedAsk>,
    /// Planning cleared a lower bound before its replacement could arrive.
    pub first_recorded_cleared: bool,
}

/// The opening of the picker, not the normal read timer, requests this fact.
#[derive(Default)]
pub enum FirstRecorded {
    #[default]
    Unknown,
    Requested,
    Reading,
    Known(Option<i64>),
}

/// A date-picker read, including the identity checked before applying its answer.
#[derive(Debug, PartialEq, Eq)]
pub struct FirstRecordedAsk {
    pub request: first_recorded::Request,
    ticket: ReadTicket,
}

impl FirstRecordedAsk {
    #[cfg(test)]
    fn params(&self) -> serde_json::Value {
        self.request.params()
    }
}

struct FirstRecordedKey {
    origin: Origin,
    scope_visit: u64,
    epoch: Option<u64>,
    computers: Computers,
    zone: String,
}

#[derive(Clone, Copy)]
enum LedgerFloor {
    Known(i64),
    Partial,
}

#[derive(Default)]
struct LedgerFloors {
    epoch: Option<u64>,
    floors: std::collections::HashMap<(Computers, Origin), LedgerFloor>,
}

impl LedgerFloors {
    fn on_epoch(&mut self, epoch: Option<u64>) {
        if self.epoch != epoch {
            *self = Self {
                epoch,
                ..Self::default()
            };
        }
    }

    fn get(&self, computers: Computers, origin: Origin) -> Option<LedgerFloor> {
        self.floors.get(&(computers, origin)).copied()
    }

    fn note(&mut self, computers: Computers, origin: Origin, first_ms: Option<i64>, partial: bool) {
        let scope = (computers, origin);
        if partial {
            // A missing computer could be older. It cannot disprove a day
            // learned earlier from a complete report.
            self.floors.entry(scope).or_insert(LedgerFloor::Partial);
        } else if let Some(first_ms) = first_ms {
            self.floors.insert(scope, LedgerFloor::Known(first_ms));
        } else if matches!(self.floors.get(&scope), Some(LedgerFloor::Partial)) {
            self.floors.remove(&scope);
        }
    }
}

#[derive(Default)]
struct FirstRecordedRead {
    key: Option<FirstRecordedKey>,
    pending: PendingRead<ReadTicket>,
    issue: u64,
    replace_if_open: bool,
    ledger: LedgerFloors,
}

/// The plan report's size limit does not change the quota request.
#[derive(Default)]
pub struct PlanRange {
    refused: HashSet<(Span, bool)>,
    /// A preset such as “This month” names different dates after midnight.
    /// A reconnected service may also be able to return a smaller report.
    context: Option<(NaiveDate, Option<u64>, String)>,
    newest: bool,
    short: SpanRead<PlansRead>,
    issued: [Option<SpanAsk>; 2],
}

pub const PLAN_TOO_LARGE: &str =
    "The plan comparison is too large to load at once. Choose a shorter date range.";
pub const PLAN_SHOW_NEWEST: &str = "Show the newest 30 days";
pub const PLAN_SHOW_WHOLE: &str = "Show the whole span";

/// Settings file for Analytics choices.
pub const CHOICES_FILE: &str = "analytics.json";

/// What the place shows and what it has read.
pub struct Analytics {
    computers: Computers,
    scope_visit: u64,
    pub span: Span,
    pub tab: Tab,
    /// Quota use over the span, and each plan's multiples.
    pub quota: SpanRead<QuotaRead>,
    quota_live: QuotaLive,
    pub plans: SpanRead<PlansRead>,
    pub plan_range: PlanRange,
    pub scores: scores::Read,
    pub split_score_effort: bool,
    score_difficulty: scores::Difficulty,
    pub first_recorded: FirstRecorded,
    first_recorded_read: FirstRecordedRead,
    /// Explore's selection lasts for this visit to the app. It must not
    /// change the population of Overview, Plans or the budget editor.
    explore_origin: Origin,
    separates_usage: bool,
    shared_credit_history: bool,
    shared_credit_visit: u64,
    worker_folders: bool,
    /// What the Overview counts and splits its chart by, and whether it
    /// draws the period before beside it.
    pub metric: spend::Metric,
    pub split: Option<crate::wire::analytics::report::Grouping>,
    pub compare: bool,
    /// Explore's dimensions: down its table, then across.
    pub explore: Option<(
        crate::wire::analytics::report::Grouping,
        crate::wire::analytics::report::Grouping,
    )>,
    pub reports: spend::Reports,
    display: display::Display,
    /// The steps down into the work, oldest first: each holds a dimension
    /// to one value, and every report the Overview and Explore read keeps
    /// to all of them. They last until the app quits.
    pub drills: Vec<Drill>,
    /// What the arrow keys reached, which Enter looks closer at.
    pub picked: Option<Target>,
    /// Set when the arrow keys move the pick, until the view has scrolled
    /// it into sight; a scroll by the person then leaves it where it is.
    pub reveal: bool,
}

impl Default for Analytics {
    fn default() -> Self {
        Self {
            computers: Choices::default().computers,
            scope_visit: 0,
            span: Span::default(),
            tab: Tab::default(),
            quota: SpanRead::default(),
            quota_live: QuotaLive::default(),
            plans: SpanRead::default(),
            plan_range: PlanRange::default(),
            scores: scores::Read::default(),
            split_score_effort: false,
            score_difficulty: scores::Difficulty::default(),
            first_recorded: FirstRecorded::default(),
            first_recorded_read: FirstRecordedRead::default(),
            explore_origin: Origin::CortexKit,
            separates_usage: false,
            shared_credit_history: false,
            shared_credit_visit: 0,
            worker_folders: false,
            metric: spend::Metric::default(),
            split: None,
            compare: false,
            explore: None,
            reports: spend::Reports::default(),
            display: display::Display::default(),
            drills: Vec::new(),
            picked: None,
            reveal: false,
        }
    }
}

/// One step down into the work: `grouping` held to `value`, where `None`
/// is the group with no value named for it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Drill {
    pub grouping: crate::wire::analytics::report::Grouping,
    pub value: Option<String>,
    /// What the chart split by before this step, which Back restores.
    split_before: crate::wire::analytics::report::Grouping,
    /// A repository chosen in Explore also includes its worker checkouts.
    folded_project: bool,
}

fn fold_worker_folders(
    tab: Tab,
    supported: bool,
    groups: &[crate::wire::analytics::report::Grouping],
    drills: &[Drill],
) -> bool {
    use crate::wire::analytics::report::Grouping::Project;
    supported
        && (drills.iter().any(|drill| drill.folded_project)
            || (tab == Tab::Explore && groups.contains(&Project)))
}

/// What a step down shows: the whole fleet's work, one Alfonso's (its own
/// and what it delegated), or one model's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Page {
    Fleet,
    Alfonso(Option<String>),
    Model(Option<String>),
}

/// Where on the screen a pickable row sits, so the same group shown twice
/// (in the legend and in a list) is two places the arrow keys step through.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    Legend,
    List(crate::wire::analytics::report::Grouping),
    Changes,
    /// Explore's table: a row's name, or with a column, one of its cells.
    Cell {
        row: spend::Key,
        column: Option<spend::Key>,
    },
    /// Explore's column names.
    Column(spend::Key),
}

/// A row or cell the person can look closer at, and the steps down it
/// takes: one for a row, two for one of Explore's cells.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub place: Place,
    pub steps: Vec<(crate::wire::analytics::report::Grouping, spend::Key)>,
}

fn page_of(drills: &[Drill]) -> Page {
    let held = |grouping| {
        drills
            .iter()
            .find(|drill| drill.grouping == grouping)
            .map(|drill| drill.value.clone())
    };
    if let Some(alfonso) = held(Grouping::Alfonso) {
        Page::Alfonso(alfonso)
    } else if let Some(model) = held(Grouping::Model) {
        Page::Model(model)
    } else {
        Page::Fleet
    }
}

fn lists_of(drills: &[Drill]) -> Vec<Grouping> {
    let lists: &[Grouping] = match page_of(drills) {
        Page::Fleet => &spend::LISTS,
        Page::Alfonso(_) => &[
            Grouping::Workload,
            Grouping::Model,
            Grouping::Provider,
            Grouping::ProjectId,
        ],
        Page::Model(_) => &[
            Grouping::Alfonso,
            Grouping::Workload,
            Grouping::ProjectId,
            Grouping::Harness,
        ],
    };
    lists
        .iter()
        .copied()
        .filter(|grouping| !drills.iter().any(|drill| drill.grouping == *grouping))
        .collect()
}

fn explore_metric(metric: spend::Metric, unmanaged: bool) -> spend::Metric {
    use spend::Metric;
    match metric {
        Metric::Calls | Metric::Tokens => metric,
        _ if unmanaged => Metric::ListValue,
        _ => metric,
    }
}

impl Analytics {
    pub fn computers(&self) -> Computers {
        self.computers
    }

    /// Counts changes to the shared choice, even when it returns to the same
    /// value. A Runs listing can have several visits within one scope visit.
    pub fn scope_visit(&self) -> u64 {
        self.scope_visit
    }

    pub fn set_computers(&mut self, computers: Computers) -> bool {
        if self.computers == computers {
            return false;
        }
        let had_floor = self.ledger_floor().is_some();
        self.scope_visit = self
            .scope_visit
            .checked_add(1)
            .expect("scope visits exhausted");
        self.computers = computers;
        // The current drill is a filter, but a highlighted row belongs
        // to the old report. Return must not open it while the new one loads.
        self.picked = None;
        self.reveal = false;
        self.report_selection_changed();
        self.clear_quota();
        self.retire_first_recorded();
        self.first_recorded_read.replace_if_open |= had_floor && self.ledger_floor().is_none();
        true
    }

    /// The place showing `choices`, with nothing read yet.
    pub fn with(choices: Choices) -> Self {
        use crate::wire::analytics::report::Grouping;
        // Programs were read by what recorded each call until Astrocyte
        // named the program itself; a choice kept from then meant programs.
        let program = |grouping| match grouping {
            Grouping::Producer => Grouping::Harness,
            other => other,
        };
        Analytics {
            computers: choices.computers,
            span: choices.span,
            tab: choices.tab,
            metric: choices.metric,
            split: choices.split.map(program),
            compare: choices.compare,
            split_score_effort: choices.split_score_effort,
            score_difficulty: choices.score_difficulty,
            explore: choices
                .explore
                .map(|(rows, columns)| (program(rows), program(columns))),
            ..Analytics::default()
        }
    }

    /// The place as it opens for somebody who picked This computer, with
    /// nothing read yet. Replies recorded on one computer belong in it.
    pub fn this_computer() -> Self {
        Self::with(Choices {
            computers: Computers::This,
            ..Choices::default()
        })
    }

    /// The choices to keep across launches. Steps down last only while the
    /// app runs, so the split kept is the one chosen for the whole fleet.
    pub fn choices(&self) -> Choices {
        Choices {
            span: self.span,
            tab: self.tab,
            metric: self.metric,
            split: self
                .drills
                .first()
                .map_or(self.split, |drill| Some(drill.split_before)),
            compare: self.compare,
            explore: self.explore,
            split_score_effort: self.split_score_effort,
            score_difficulty: self.score_difficulty,
            computers: self.computers,
        }
    }

    pub fn score_difficulty(&self) -> scores::Difficulty {
        self.score_difficulty
    }

    pub fn set_score_difficulty(&mut self, difficulty: scores::Difficulty) {
        if self.score_difficulty != difficulty {
            self.score_difficulty = difficulty;
            // Drop the in-flight answer even if it arrives before the next read starts.
            self.scores.hide();
        }
    }

    pub fn score_view<Tz: TimeZone>(&self, now: DateTime<Tz>) -> scores::View<'_> {
        self.drawn_scores().unwrap_or_else(|| {
            self.scores.view(
                self.span,
                self.split_score_effort,
                self.score_difficulty,
                now,
            )
        })
    }

    /// Whether a step down holds `grouping` to one value.
    pub fn drilled(&self, grouping: crate::wire::analytics::report::Grouping) -> bool {
        self.drills.iter().any(|drill| drill.grouping == grouping)
    }

    /// The filters every report keeps to.
    pub fn filters(&self) -> Vec<(crate::wire::analytics::report::Grouping, Option<String>)> {
        self.drills
            .iter()
            .map(|drill| (drill.grouping, drill.value.clone()))
            .collect()
    }

    /// The page the steps down show: an Alfonso's once one is held, else a
    /// model's once one is, else the whole fleet's.
    pub fn page(&self) -> Page {
        page_of(&self.drills)
    }

    /// The Overview's ranked lists for the page shown, leaving out the
    /// dimensions a step down already holds to one value.
    pub fn lists(&self) -> Vec<crate::wire::analytics::report::Grouping> {
        lists_of(&self.drills)
    }

    /// The first of `choices` no step down holds yet, else the model.
    fn first_open(
        &self,
        choices: &[crate::wire::analytics::report::Grouping],
    ) -> crate::wire::analytics::report::Grouping {
        use crate::wire::analytics::report::Grouping;
        choices
            .iter()
            .chain(spend::DRILL_PATH.iter())
            .copied()
            .find(|grouping| !self.drilled(*grouping))
            .unwrap_or(Grouping::Provider)
    }

    /// Looks closer at `key` of `grouping`: holds the dimension to that
    /// value in every report, and splits the chart by the level below. An
    /// Alfonso's step splits by workload, showing its own work beside what
    /// it delegated; a model's splits by Alfonso; a step on the dimension
    /// the chart splits by moves the split down the drill path. "Other"
    /// gathers many groups and a dimension already held can't be held
    /// again, so neither steps down. Says whether it did.
    pub fn drill(
        &mut self,
        grouping: crate::wire::analytics::report::Grouping,
        key: &spend::Key,
    ) -> bool {
        let stepped = self.drill_step(grouping, key);
        if stepped {
            self.report_selection_changed();
        }
        stepped
    }

    fn drill_step(
        &mut self,
        grouping: crate::wire::analytics::report::Grouping,
        key: &spend::Key,
    ) -> bool {
        use crate::wire::analytics::report::Grouping;
        let value = match key {
            spend::Key::Named(name) => Some(name.clone()),
            spend::Key::Unknown => None,
            spend::Key::Other => return false,
        };
        if self.drilled(grouping) {
            return false;
        }
        let split_before = self.split();
        self.drills.push(Drill {
            grouping,
            value,
            split_before,
            folded_project: grouping == Grouping::Project
                && self.tab == Tab::Explore
                && self.worker_folders,
        });
        let split = match grouping {
            Grouping::Alfonso => self.first_open(&[Grouping::Workload, Grouping::Model]),
            Grouping::Model => self.first_open(&[Grouping::Alfonso, Grouping::Workload]),
            _ if grouping == split_before => {
                let below = spend::DRILL_PATH
                    .iter()
                    .position(|g| *g == grouping)
                    .map_or(&spend::DRILL_PATH[..], |at| &spend::DRILL_PATH[at + 1..]);
                self.first_open(below)
            }
            _ if self.drilled(split_before) => self.first_open(&[]),
            _ => split_before,
        };
        self.split = Some(split);
        self.picked = None;
        true
    }

    /// Goes back up one step: drops the last step down and splits the chart
    /// as it did before it. Says whether there was a step to undo.
    pub fn back(&mut self) -> bool {
        let Some(drill) = self.drills.pop() else {
            return false;
        };
        self.split = Some(drill.split_before);
        self.picked = None;
        self.report_selection_changed();
        true
    }

    /// Drops the step down at `index` alone, keeping the others. The chart
    /// splits as before that step only when it was the last one; a step
    /// further down chose the split since.
    pub fn remove(&mut self, index: usize) {
        if index + 1 == self.drills.len() {
            self.back();
        } else if index < self.drills.len() {
            self.drills.remove(index);
            self.picked = None;
            self.report_selection_changed();
        }
    }

    /// Back to the whole fleet's work, split as it was before the first
    /// step down.
    pub fn clear(&mut self) {
        if let Some(first) = self.drills.first() {
            self.split = Some(first.split_before);
        }
        self.drills.clear();
        self.picked = None;
        self.report_selection_changed();
    }

    /// Overview counts only CortexKit work. A closer look at outside usage
    /// must stay in Explore or the selected figures would change scope.
    pub fn open(&mut self, target: &Target) {
        let mut stepped = false;
        for (grouping, key) in &target.steps {
            stepped |= self.drill_step(*grouping, key);
        }
        if stepped && !self.unmanaged() {
            self.tab = Tab::Overview;
        }
        if stepped {
            self.report_selection_changed();
        }
    }

    /// Moves the pick `by` places through `targets`, in drawing order, or to
    /// an end for `isize::MIN` and `isize::MAX`. With no pick yet, forward
    /// starts at the first and back at the last.
    pub fn step_pick(&mut self, targets: &[Target], by: isize) {
        if targets.is_empty() {
            return;
        }
        let last = targets.len() as isize - 1;
        let at = self
            .picked
            .as_ref()
            .and_then(|picked| targets.iter().position(|t| t == picked));
        let next = match (by, at) {
            (isize::MIN, _) => 0,
            (isize::MAX, _) => last,
            (by, None) if by > 0 => 0,
            (_, None) => last,
            (by, Some(at)) => (at as isize + by).clamp(0, last),
        };
        self.picked = Some(targets[next as usize].clone());
        self.reveal = true;
    }

    /// The Overview chart's split: by model until the person picks another.
    pub fn split(&self) -> crate::wire::analytics::report::Grouping {
        self.split
            .unwrap_or(crate::wire::analytics::report::Grouping::Model)
    }

    /// Explore's dimensions: models by program until the person picks.
    pub fn explore(
        &self,
    ) -> (
        crate::wire::analytics::report::Grouping,
        crate::wire::analytics::report::Grouping,
    ) {
        use crate::wire::analytics::report::Grouping;
        self.explore.unwrap_or((Grouping::Model, Grouping::Harness))
    }

    /// Includes the computer scope, every drill filter, and whether the reader
    /// needs time buckets or just totals by group.
    pub fn key(
        &self,
        groups: Vec<crate::wire::analytics::report::Grouping>,
        previous: bool,
        row_use: spend::RowUse,
    ) -> spend::ReportKey {
        spend::ReportKey {
            computers: self.computers,
            span: self.span,
            origin: self.separates_usage.then(|| self.origin()),
            worker_folders: fold_worker_folders(
                self.tab,
                self.worker_folders,
                &groups,
                &self.drills,
            ),
            groups,
            previous,
            filters: self.filters(),
            row_use,
        }
    }

    fn list_key(&self, grouping: crate::wire::analytics::report::Grouping) -> spend::ReportKey {
        let row_use = if grouping == self.split() {
            spend::RowUse::Buckets
        } else {
            spend::RowUse::Totals
        };
        self.key(vec![grouping], false, row_use)
    }

    /// Older reports can include outside usage. Neither their amounts nor
    /// their date bounds can stand in for the new, narrower reports.
    pub fn set_separates_usage(&mut self, offered: bool) -> bool {
        if self.separates_usage == offered {
            return false;
        }
        self.separates_usage = offered;
        self.reports.clear();
        self.picked = None;
        self.reveal = false;
        self.first_recorded_read.ledger = LedgerFloors::default();
        self.retire_first_recorded();
        self.first_recorded = FirstRecorded::Unknown;
        self.first_recorded_read.replace_if_open = true;
        true
    }

    pub fn can_switch_usage(&self) -> bool {
        self.tab == Tab::Explore && (self.separates_usage || self.unmanaged())
    }

    fn shared_credit_history(&self) -> bool {
        self.computers == Computers::All && self.shared_credit_history
    }

    /// Old reports may use a different credit calculation, so their figures
    /// and warnings cannot stand in for the new read.
    pub fn set_shared_credit_history(&mut self, supported: bool) -> bool {
        if self.shared_credit_history == supported {
            return false;
        }
        self.shared_credit_history = supported;
        self.reports.clear_scope(Computers::All);
        if self.computers == Computers::All {
            self.shared_credit_visit = self
                .shared_credit_visit
                .checked_add(1)
                .expect("credit history visits exhausted");
            self.picked = None;
            self.reveal = false;
            return true;
        }
        false
    }

    pub fn set_worker_folders(&mut self, supported: bool) -> bool {
        if self.worker_folders == supported {
            return false;
        }
        let before = self.wanted();
        self.worker_folders = supported;
        if before != self.wanted() {
            self.picked = None;
            self.reveal = false;
            self.report_selection_changed();
        }
        true
    }

    fn outside_unavailable(&self) -> bool {
        self.unmanaged() && !self.separates_usage
    }

    pub fn unmanaged(&self) -> bool {
        self.tab == Tab::Explore && self.explore_origin == Origin::Unmanaged
    }

    fn origin(&self) -> Origin {
        if self.unmanaged() {
            Origin::Unmanaged
        } else {
            Origin::CortexKit
        }
    }

    fn explore_metric(&self) -> spend::Metric {
        explore_metric(self.metric, self.unmanaged())
    }

    fn explore_key(&self) -> spend::ReportKey {
        let (down, across) = self.explore();
        let key = self.key(vec![down, across], false, spend::RowUse::Totals);
        self.reports.pair_key(key)
    }

    /// The reports used by the opening body, including a comparison when
    /// the person has asked to see one. A failed report has also answered.
    pub fn opening_reports_answered(&self) -> bool {
        let wanted = self.wanted();
        // Without the main report, the rest cannot be drawn. Its failure
        // stands on its own rather than waiting for its comparisons.
        wanted.first().is_some_and(|key| {
            matches!(self.reports.get(key), Some(Err(_)))
                || (self.reports.get(key).is_none() && self.reports.latest_error(key).is_some())
        }) || wanted
            .iter()
            .all(|key| self.reports.get(key).is_some() || self.reports.latest_error(key).is_some())
    }

    /// The reports the tab shown draws, for the span shown.
    pub fn wanted(&self) -> Vec<spend::ReportKey> {
        use spend::RowUse::Buckets;
        match self.tab {
            Tab::Overview => {
                // The split's report also carries the span's totals, so only
                // the period before needs a read of its own: once alone for
                // the cards and the dashed line, once by the split for the
                // biggest changes.
                let split = self.split();
                let mut keys = vec![self.key(vec![split], false, Buckets)];
                if self.compare {
                    keys.push(self.key(Vec::new(), true, Buckets));
                }
                keys.push(self.key(vec![split], true, Buckets));
                for list in self.lists() {
                    if list != split {
                        keys.push(self.list_key(list));
                    }
                }
                keys
            }
            Tab::Explore if self.outside_unavailable() => Vec::new(),
            Tab::Explore => vec![self.explore_key()],
            // Runs reads the Spending Tracker's executions, not these reports.
            Tab::Runs | Tab::Plans | Tab::Scores | Tab::Budgets => Vec::new(),
        }
    }

    /// Optional figures travel with the table but do not hold its display back.
    fn report_reads(&self, mut wanted: Vec<spend::ReportKey>) -> Vec<spend::ReportKey> {
        if self.tab == Tab::Explore
            && let Some(key) = wanted
                .first()
                .and_then(spend::ReportKey::worker_checkout_key)
        {
            wanted.push(key);
        }
        wanted
    }

    fn report_selection_changed(&mut self) {
        let wanted = self.report_reads(self.wanted());
        self.reports.selection_changed(self.tab, &wanted);
    }

    /// A ranked list's report: the main one when the list is of the split.
    pub fn list_report(
        &self,
        grouping: crate::wire::analytics::report::Grouping,
    ) -> Option<&Result<crate::wire::analytics::report::Report, String>> {
        self.reports.get(&self.list_key(grouping))
    }

    /// The biggest changes by the split, once both periods are read.
    pub fn changes<Tz: TimeZone>(&self, at: DateTime<Tz>) -> Option<spend::Moves> {
        self.spend_view().changes(at)
    }

    /// The rows and cells the arrow keys step through on the tab shown, in
    /// drawing order: on the Overview the chart's legend, each ranked list's
    /// rows, then the biggest changes; on Explore each row's name and cells.
    /// Groups gathered as "Other" are left out: there is nothing single to
    /// look closer at.
    pub fn targets<Tz: TimeZone>(&self, at: DateTime<Tz>) -> Vec<Target> {
        let single = |grouping, key: &spend::Key| {
            (*key != spend::Key::Other).then(|| vec![(grouping, key.clone())])
        };
        let mut targets = Vec::new();
        match self.tab {
            Tab::Overview => {
                let split = self.split();
                let main = self
                    .reports
                    .get(&self.key(vec![split], false, spend::RowUse::Buckets));
                if let Some(Ok(main)) = main {
                    let currency = spend::currency(main);
                    let stack = spend::stack(main, split, self.metric, &currency, spend::TOP);
                    targets.extend(stack.keys.iter().filter_map(|key| {
                        Some(Target {
                            place: Place::Legend,
                            steps: single(split, key)?,
                        })
                    }));
                }
                for grouping in self.lists() {
                    let Some(Ok(report)) = self.list_report(grouping) else {
                        continue;
                    };
                    let currency = spend::currency(report);
                    let ranked = spend::ranked(report, grouping, self.metric, &currency);
                    targets.extend(ranked.iter().take(spend::LIST_ROWS).filter_map(|(key, _)| {
                        Some(Target {
                            place: Place::List(grouping),
                            steps: single(grouping, key)?,
                        })
                    }));
                }
                for change in self.changes(at).unwrap_or_default().rows {
                    if let Some(steps) = single(split, &change.key) {
                        targets.push(Target {
                            place: Place::Changes,
                            steps,
                        });
                    }
                }
            }
            Tab::Explore => {
                let (down, across) = self.explore();
                let Some(Ok(report)) = self.reports.get(&self.explore_key()) else {
                    return targets;
                };
                let currency = spend::currency(report);
                let table = spend::table(
                    report,
                    down,
                    across,
                    self.explore_metric(),
                    &currency,
                    spend::EXPLORE_SIZE,
                );
                for row in &table.rows {
                    let Some(row_steps) = single(down, row) else {
                        continue;
                    };
                    targets.push(Target {
                        place: Place::Cell {
                            row: row.clone(),
                            column: None,
                        },
                        steps: row_steps.clone(),
                    });
                    for column in &table.columns {
                        if let Some(column_steps) = single(across, column) {
                            targets.push(Target {
                                place: Place::Cell {
                                    row: row.clone(),
                                    column: Some(column.clone()),
                                },
                                steps: [row_steps.clone(), column_steps].concat(),
                            });
                        }
                    }
                }
            }
            Tab::Runs | Tab::Plans | Tab::Scores | Tab::Budgets => {}
        }
        targets
    }

    /// Explore's arrows: up and down keep the column, left and right keep
    /// the row. `targets` are [`Self::targets`] for Explore.
    pub fn step_explore(&mut self, targets: &[Target], down: isize, across: isize) {
        let cell = |target: &Target| match &target.place {
            Place::Cell { row, column } => Some((row.clone(), column.clone())),
            _ => None,
        };
        let Some((row, column)) = self.picked.as_ref().and_then(cell) else {
            return self.step_pick(targets, if down + across >= 0 { 1 } else { -1 });
        };
        let mut rows: Vec<spend::Key> = Vec::new();
        let mut columns: Vec<Option<spend::Key>> = Vec::new();
        for target in targets {
            if let Some((r, c)) = cell(target) {
                if !rows.contains(&r) {
                    rows.push(r);
                }
                if !columns.contains(&c) {
                    columns.push(c);
                }
            }
        }
        let moved = |at: Option<usize>, by: isize, len: usize| {
            at.map(|at| (at as isize + by).clamp(0, len as isize - 1) as usize)
        };
        let (Some(r), Some(c)) = (
            moved(rows.iter().position(|k| *k == row), down, rows.len()),
            moved(
                columns.iter().position(|k| *k == column),
                across,
                columns.len(),
            ),
        ) else {
            return;
        };
        let place = Place::Cell {
            row: rows[r].clone(),
            column: columns[c].clone(),
        };
        if let Some(target) = targets.iter().find(|t| t.place == place) {
            self.picked = Some(target.clone());
            self.reveal = true;
        }
    }

    /// Moves the keyboard pick by one of the pane's arrows, or to an end.
    pub fn step<Tz: TimeZone>(&mut self, at: DateTime<Tz>, by: isize, vertical: bool) {
        let targets = self.targets(at);
        let ends = by == isize::MIN || by == isize::MAX;
        match (self.tab, vertical) {
            (Tab::Explore, true) if !ends => self.step_explore(&targets, by.signum(), 0),
            (Tab::Explore, false) if !ends => self.step_explore(&targets, 0, by.signum()),
            _ => self.step_pick(&targets, by),
        }
    }

    /// Looks closer at what the keyboard reached, if anything.
    pub fn open_picked(&mut self) {
        if let Some(picked) = self.picked.clone() {
            self.open(&picked);
        }
    }

    /// Picks a row without opening its page. The pointer is already on it.
    pub fn pick(&mut self, target: Target) {
        self.picked = Some(target);
        self.reveal = false;
    }

    /// Applies one of the pane's letter or digit shortcuts.
    pub fn apply_shortcut(&mut self, choice: Shortcut) {
        match choice {
            Shortcut::Tab(tab) => {
                let had_floor = self.ledger_floor().is_some();
                self.tab = tab;
                if tab.has_span() && !self.first_recorded_matches_scope() {
                    self.retire_first_recorded();
                }
                self.first_recorded_read.replace_if_open |=
                    had_floor && self.ledger_floor().is_none();
            }
            Shortcut::Origin => {
                if !self.can_switch_usage() {
                    return;
                }
                self.explore_origin = if self.unmanaged() {
                    Origin::CortexKit
                } else {
                    Origin::Unmanaged
                };
                self.picked = None;
                self.reveal = false;
                self.retire_first_recorded();
                self.first_recorded = FirstRecorded::Unknown;
                self.first_recorded_read.replace_if_open = true;
            }
            Shortcut::Metric if self.unmanaged() => {
                use spend::Metric;
                self.metric = match self.explore_metric() {
                    Metric::ListValue => Metric::Tokens,
                    Metric::Tokens => Metric::Calls,
                    _ => Metric::ListValue,
                };
            }
            Shortcut::Metric => self.metric = self.metric.next(),
            Shortcut::Split => self.split = Some(spend::next_split(self.split())),
            Shortcut::Compare => self.compare = !self.compare,
            Shortcut::Effort if self.tab == Tab::Scores => {
                self.split_score_effort = !self.split_score_effort;
            }
            Shortcut::Effort => {}
            Shortcut::Rows | Shortcut::Columns => {
                let (down, across) = self.explore();
                // Rows and columns cannot show the same dimension.
                let step = |g, other| {
                    let next = spend::next_split(g);
                    if next == other {
                        spend::next_split(next)
                    } else {
                        next
                    }
                };
                self.explore = Some(match choice {
                    Shortcut::Rows => (step(down, across), across),
                    _ => (down, step(across, down)),
                });
            }
        }
        if matches!(
            choice,
            Shortcut::Tab(_)
                | Shortcut::Origin
                | Shortcut::Split
                | Shortcut::Compare
                | Shortcut::Rows
                | Shortcut::Columns
        ) {
            self.report_selection_changed();
        }
    }

    /// Swap both dimensions together. The report still groups by the same
    /// pair, so even a read in flight belongs to the transposed table.
    pub fn swap_dimensions(&mut self) {
        if self.tab != Tab::Explore {
            return;
        }
        let (down, across) = self.explore();
        self.explore = Some((across, down));
        self.picked = self.picked.take().and_then(|pick| {
            let report = self.reports.get(&self.explore_key())?.as_ref().ok()?;
            let table = spend::table(
                report,
                across,
                down,
                self.explore_metric(),
                &spend::currency(report),
                spend::EXPLORE_SIZE,
            );
            // Fewer names fit across than down. If the selection is now
            // inside Other, Return must not open an invisible group.
            match pick.steps.as_slice() {
                [(group, row)] if *group == down && table.columns.contains(row) => {
                    spend::target(Place::Column(row.clone()), down, row)
                }
                [(group, column)] if *group == across && table.rows.contains(column) => {
                    spend::target(
                        Place::Cell {
                            row: column.clone(),
                            column: None,
                        },
                        across,
                        column,
                    )
                }
                [(a, row), (b, column)]
                    if (*a, *b) == (down, across)
                        && table.rows.contains(column)
                        && table.columns.contains(row) =>
                {
                    spend::cell_target(across, column, down, row)
                }
                _ => None,
            }
        });
        self.reveal = false;
    }

    /// Sets one dimension of Explore, leaving the other in place.
    pub fn set_dimension(&mut self, rows: bool, grouping: Grouping) {
        let (down, across) = self.explore();
        self.explore = Some(if rows {
            (grouping, across)
        } else {
            (down, grouping)
        });
        self.report_selection_changed();
    }

    /// Shows `span`. Quota does not keep a read for the span it just left.
    pub fn set_span(&mut self, span: Span) {
        if self.span != span {
            self.plan_range.newest = false;
            if self.quota_live.key.is_some() {
                self.clear_quota();
            }
            self.span = span;
            self.report_selection_changed();
        }
    }

    pub fn can_show_newest(&self, today: NaiveDate) -> bool {
        !self.plan_range.newest
            && self.span.days(today) > 30
            && self.plan_range.refused.contains(&(self.span, false))
    }

    pub fn show_newest(&mut self, today: NaiveDate) {
        if self.can_show_newest(today) {
            self.plan_range.newest = true;
        }
    }

    pub fn show_whole(&mut self) {
        self.plan_range.newest = false;
    }

    pub fn plan_range_note(&self, today: NaiveDate) -> Option<String> {
        self.plan_range.newest.then(|| {
            format!(
                "{} · the newest 30 days of the span",
                self.span.dates(today).newest(30).words(true)
            )
        })
    }

    pub fn request_first_recorded(&mut self) {
        if self.ledger_floor().is_some() {
            return;
        }
        if matches!(self.first_recorded, FirstRecorded::Unknown)
            || (matches!(self.first_recorded, FirstRecorded::Known(_))
                && !self.first_recorded_matches_scope())
        {
            self.first_recorded = FirstRecorded::Requested;
        }
    }

    pub fn first_recorded_day<Tz: TimeZone>(&self, zone: &Tz) -> Option<NaiveDate> {
        zone.timestamp_millis_opt(self.first_recorded_ms()?)
            .single()
            .map(|at| at.date_naive())
    }

    fn first_recorded_ms(&self) -> Option<i64> {
        if !self.tab.has_span() {
            return None;
        }
        match self.ledger_floor() {
            Some(LedgerFloor::Known(at)) => Some(at),
            // A partial report cannot disprove a complete date lookup.
            _ if self.first_recorded_matches_scope() => match self.first_recorded {
                FirstRecorded::Known(at) => at,
                _ => None,
            },
            _ => None,
        }
    }

    fn ledger_floor(&self) -> Option<LedgerFloor> {
        self.first_recorded_read
            .ledger
            .get(self.first_recorded_computers(), self.origin())
    }

    fn note_report_floor(
        &mut self,
        computers: Computers,
        first_ms: Option<i64>,
        partial: bool,
    ) -> bool {
        let before = self.first_recorded_ms();
        let was_held = matches!(self.ledger_floor(), Some(LedgerFloor::Partial));
        let origin = self.origin();
        self.first_recorded_read
            .ledger
            .note(computers, origin, first_ms, partial);
        if computers == self.first_recorded_computers() {
            if self.ledger_floor().is_some() {
                self.first_recorded_read.replace_if_open = false;
                if matches!(self.first_recorded, FirstRecorded::Requested) {
                    self.first_recorded = FirstRecorded::Unknown;
                }
            } else if was_held {
                self.first_recorded_read.replace_if_open =
                    !matches!(self.first_recorded, FirstRecorded::Known(_));
            }
        }
        before != self.first_recorded_ms()
    }

    fn first_recorded_computers(&self) -> Computers {
        if self.tab == Tab::Scores {
            Computers::This
        } else {
            self.computers
        }
    }

    fn first_recorded_matches_scope(&self) -> bool {
        self.first_recorded_read.key.as_ref().map_or_else(
            || self.first_recorded_computers() == Computers::This && !self.unmanaged(),
            |key| {
                key.scope_visit == self.scope_visit
                    && key.origin == self.origin()
                    && (!self.tab.has_span() || key.computers == self.first_recorded_computers())
            },
        )
    }

    fn retire_first_recorded(&mut self) {
        self.first_recorded_read.pending = PendingRead::Idle;
        if matches!(self.first_recorded, FirstRecorded::Reading) {
            self.first_recorded = FirstRecorded::Requested;
        }
    }

    fn begin_first_recorded(
        &mut self,
        zone: &str,
        epoch: Option<u64>,
        picker_open: bool,
    ) -> (Option<FirstRecordedAsk>, bool) {
        let prior_floor = self.ledger_floor();
        self.first_recorded_read.ledger.on_epoch(epoch);
        if self.ledger_floor().is_some() {
            self.first_recorded_read.replace_if_open = false;
            return (None, false);
        }
        if prior_floor.is_some() && !matches!(self.first_recorded, FirstRecorded::Known(_)) {
            self.first_recorded_read.replace_if_open = true;
        }
        let matches_key = self.first_recorded_matches_scope()
            && self
                .first_recorded_read
                .key
                .as_ref()
                .is_none_or(|key| key.zone == zone && key.epoch == epoch);
        if !matches_key
            || self
                .first_recorded_read
                .pending
                .ticket()
                .is_some_and(|ticket| ticket.session.epoch != epoch)
        {
            self.retire_first_recorded();
        }
        let cleared = matches!(prior_floor, Some(LedgerFloor::Known(_)))
            || (!matches_key && matches!(self.first_recorded, FirstRecorded::Known(Some(_))));
        if !matches_key && matches!(self.first_recorded, FirstRecorded::Known(_)) {
            self.first_recorded = FirstRecorded::Unknown;
            // A picker hidden with its window can still need the replacement on return.
            self.first_recorded_read.replace_if_open = true;
        }
        if picker_open && self.first_recorded_read.replace_if_open {
            self.first_recorded = FirstRecorded::Requested;
        }

        let ask = matches!(self.first_recorded, FirstRecorded::Requested).then(|| {
            let computers = self.first_recorded_computers();
            let origin = self.origin();
            let scope_visit = self.scope_visit;
            let read = &mut self.first_recorded_read;
            read.issue = read
                .issue
                .checked_add(1)
                .expect("first recorded issues exhausted");
            let ticket = ReadTicket {
                session: ReadSession { scope_visit, epoch },
                issue: read.issue,
            };
            read.key = Some(FirstRecordedKey {
                origin,
                scope_visit,
                epoch,
                computers,
                zone: zone.into(),
            });
            read.pending = PendingRead::InFlight(ticket);
            read.replace_if_open = false;
            self.first_recorded = FirstRecorded::Reading;
            FirstRecordedAsk {
                request: first_recorded::Request { computers, origin },
                ticket,
            }
        });
        (ask, cleared)
    }

    /// Takes only the exact pending issue from the current connection and zone.
    pub fn apply_first_recorded_on(
        &mut self,
        ask: &FirstRecordedAsk,
        result: Result<first_recorded::Date, Failure>,
        epoch: u64,
        zone: &str,
    ) -> bool {
        if self.first_recorded_read.pending.ticket() != Some(ask.ticket)
            || ask.ticket.session.epoch != Some(epoch)
            || !self.first_recorded_matches_scope()
            || result
                .as_ref()
                .is_ok_and(|date| date.request != ask.request)
        {
            return false;
        }
        let Some(key) = &self.first_recorded_read.key else {
            return false;
        };
        if key.zone != zone {
            self.retire_first_recorded();
            self.first_recorded_read.pending = PendingRead::Discarded;
            return false;
        }
        self.first_recorded_read.pending = PendingRead::Idle;
        self.first_recorded = match result {
            // An excluded computer might have an earlier date. Do not lock
            // the person out of those days or widen the read to all history.
            Ok(date) if date.coverage.as_ref().is_some_and(|c| c.partial()) => {
                FirstRecorded::Unknown
            }
            Ok(date) => FirstRecorded::Known(date.at_ms),
            Err(error) => {
                log_line!("analytics: first recorded day: {}", failure_words(&error));
                FirstRecorded::Unknown
            }
        };
        true
    }

    /// Starts a read of the span shown, ending at `now`, for `read` when one
    /// is due, and says what to ask for.
    fn begin_span<T, Tz: TimeZone>(
        span: Span,
        read: &mut SpanRead<T>,
        now: DateTime<Tz>,
        clock: Instant,
    ) -> Option<SpanAsk> {
        if !read.begin(span, clock) {
            return None;
        }
        let grain = span.grain(now.date_naive());
        let (from_ms, to_ms) = span.bounds(now);
        Some(SpanAsk {
            span,
            from_ms,
            to_ms,
            grain,
            newest: false,
        })
    }

    /// Takes the current tab's due reads and marks each as in flight. `clock`
    /// measures elapsed time, while `now` supplies bounds on the calendar.
    pub fn begin_reads<Tz: TimeZone>(
        &mut self,
        now: DateTime<Tz>,
        zone: &str,
        clock: Instant,
    ) -> Reads {
        self.plan_reads(now, zone, clock, None, false)
    }

    /// Record the epoch with each scoped read so a reattachment on the same
    /// connection handle retires its outstanding replies.
    pub fn begin_reads_on<Tz: TimeZone>(
        &mut self,
        now: DateTime<Tz>,
        zone: &str,
        clock: Instant,
        epoch: u64,
    ) -> Reads {
        self.begin_reads_with_picker(now, zone, clock, epoch, false)
    }

    /// An open picker still needs its lower bound if the cached one no longer
    /// matches the request. A closed picker waits for a new open instead.
    pub fn begin_reads_with_picker<Tz: TimeZone>(
        &mut self,
        now: DateTime<Tz>,
        zone: &str,
        clock: Instant,
        epoch: u64,
        picker_open: bool,
    ) -> Reads {
        self.plan_reads(now, zone, clock, Some(epoch), picker_open)
    }

    /// There is no Analytics pane in sight in any window.
    pub fn hide_reads(&mut self) {
        self.reports.hide();
        self.scores.hide();
        self.pause_neighbours();
    }

    fn plan_reads<Tz: TimeZone>(
        &mut self,
        now: DateTime<Tz>,
        zone: &str,
        clock: Instant,
        epoch: Option<u64>,
        picker_open: bool,
    ) -> Reads {
        let wanted = self.report_reads(self.wanted());
        self.reports.show(self.tab, &wanted);
        if let Some(epoch) = epoch {
            self.reports.on_epoch(epoch);
        }
        self.reports.discard_other_calendars(now.clone(), zone);
        // Budgets reads the Spending Tracker's status, not this history: it
        // asks for no report, quota, plan or score, and the earliest-day
        // fact the date picker asked for waits for a tab with a date.
        if self.tab == Tab::Budgets || self.outside_unavailable() {
            self.scores.hide();
            return Reads::default();
        }
        let (first_recorded, first_recorded_cleared) =
            self.begin_first_recorded(zone, epoch, picker_open);
        if self.tab == Tab::Scores {
            self.scores.on_epoch(epoch);
            return Reads {
                scores: self.scores.begin(
                    self.span,
                    self.split_score_effort,
                    self.score_difficulty,
                    now,
                    clock,
                ),
                first_recorded,
                first_recorded_cleared,
                ..Reads::default()
            };
        }
        self.scores.hide();
        if self.tab == Tab::Plans {
            self.refresh_plan_range(now.date_naive(), epoch, zone);
            let (mut quota, mut quota_scoped, mut quota_cleared) = (None, None, false);
            if let Some(epoch) = epoch {
                (quota_scoped, quota_cleared) =
                    self.begin_live_quota(now.clone(), zone, clock, epoch);
            } else {
                quota = self.begin_sample_quota(now.clone(), clock);
            }
            return Reads {
                quota,
                quota_scoped,
                quota_cleared,
                plans: self.begin_plan_range(now, clock),
                first_recorded,
                first_recorded_cleared,
                ..Reads::default()
            };
        }
        let shared_credit_history = self.shared_credit_history();
        let mut reports_cleared = false;
        let reports = wanted
            .iter()
            .filter_map(|key| {
                let (ask, cleared) = self.reports.begin_on(key, now.clone(), zone, clock, epoch);
                reports_cleared |= cleared;
                ask.map(|mut ask| {
                    ask.request = ask
                        .request
                        .with_shared_credit_history(shared_credit_history);
                    ask
                })
            })
            .collect();
        Reads {
            first_recorded,
            first_recorded_cleared,
            reports,
            reports_cleared,
            ..Reads::default()
        }
    }

    /// Applies a spend report only if that exact request is still in flight on
    /// the same connection and calendar. `now` and `epoch` are from when the
    /// window takes the reply.
    pub fn apply_report_at<Tz: TimeZone>(
        &mut self,
        ask: &spend::ReportAsk,
        result: Result<ScopedReport, Failure>,
        epoch: u64,
        now: DateTime<Tz>,
        zone: &str,
    ) -> bool {
        self.apply_report_received(ask, result, epoch, now, zone, Instant::now())
    }

    /// Like [`Self::apply_report_at`], using the monotonic time the report arrived.
    pub fn apply_report_received<Tz: TimeZone>(
        &mut self,
        ask: &spend::ReportAsk,
        result: Result<ScopedReport, Failure>,
        epoch: u64,
        now: DateTime<Tz>,
        zone: &str,
        received: Instant,
    ) -> bool {
        // A read of this computer alone can stand in for one of them all, so
        // the reply is checked against what was asked, not what is shown.
        if result
            .as_ref()
            .is_ok_and(|report| report.computers() != ask.request.scope())
        {
            return false;
        }
        self.report_selection_changed();
        let visible = self.reports.is_visible(&ask.key);
        let floor = result
            .as_ref()
            .ok()
            .filter(|_| ask.key.row_use != spend::RowUse::WorkerCheckouts)
            .map(|report| {
                let partial = report.computers() != ask.key.computers
                    || report.coverage().is_some_and(|coverage| coverage.partial());
                (report.report().first_recorded_ms, partial)
            });
        let Some(changed) = self
            .reports
            .apply_scoped(ask, result, epoch, now, zone, received)
        else {
            return false;
        };
        // An answer for another table must not publish a change to this one or its picker.
        if !visible {
            return false;
        }
        let floor_changed = floor.is_some_and(|(first_ms, partial)| {
            self.note_report_floor(self.computers, first_ms, partial)
        });
        changed || floor_changed
    }

    /// Wait until a read of the selected tab is due. An in-flight read will
    /// wake the app when its answer arrives; no poll is needed for it yet.
    pub fn read_wait(&self, clock: Instant) -> Option<Duration> {
        if self.tab == Tab::Budgets || self.outside_unavailable() {
            return None;
        }
        if matches!(self.first_recorded, FirstRecorded::Requested)
            && self.ledger_floor().is_none()
            && !matches!(self.first_recorded_read.pending, PendingRead::Discarded)
        {
            return Some(Duration::ZERO);
        }
        if self.tab == Tab::Plans {
            let quota = match self.quota_live.pending {
                PendingRead::Discarded => None,
                _ => self.quota.wait(self.span, clock),
            };
            return [quota, self.plan_wait(clock)].into_iter().flatten().min();
        }
        if self.tab == Tab::Scores {
            return self.scores.wait(clock);
        }
        self.report_reads(self.wanted())
            .iter()
            .filter_map(|key| self.reports.wait(key, clock))
            .min()
    }

    /// A reporting tab may need an updated date range before its next
    /// refresh, even if a read is in flight or the previous query was too large.
    pub fn read_wait_at<Tz: TimeZone>(
        &self,
        clock: Instant,
        now: DateTime<Tz>,
    ) -> Option<Duration> {
        let today = now.date_naive();
        let report_tab = matches!(self.tab, Tab::Overview | Tab::Explore | Tab::Plans);
        let fixed_end_today = self.span.dates(today).last == today;
        // A long fixed range reads its final day once more at midnight, even
        // without the short reports' regular refresh timer.
        let completes_long_report = matches!(self.tab, Tab::Overview | Tab::Explore)
            && self.span.days(today) > spend::TIMER_MAX_DAYS;
        let follows_day = !matches!(self.span, Span::Custom { .. })
            || (fixed_end_today
                && (completes_long_report || (self.tab == Tab::Overview && self.compare)));
        let midnight = if report_tab && follows_day {
            today
                .succ_opt()
                .and_then(|tomorrow| range::midnight(&now.timezone(), tomorrow))
                .and_then(|at| now.timezone().timestamp_millis_opt(at).single())
                .and_then(|at| at.signed_duration_since(now).to_std().ok())
        } else {
            None
        };
        self.read_wait(clock).into_iter().chain(midnight).min()
    }

    /// Starts a quota read for a scene supplying a local recording, without a connection.
    /// Live quota reads are planned with [`Self::begin_reads_on`].
    pub fn begin_quota<Tz: TimeZone>(&mut self, now: DateTime<Tz>) -> Option<SpanAsk> {
        self.begin_sample_quota(now, Instant::now())
    }

    fn begin_sample_quota<Tz: TimeZone>(
        &mut self,
        now: DateTime<Tz>,
        clock: Instant,
    ) -> Option<SpanAsk> {
        if self.quota_live.key.is_some() || self.computers != Computers::This {
            return None;
        }
        Self::begin_span(self.span, &mut self.quota, now, clock)
    }

    /// Supplies a local recording without a connection. A live answer must
    /// come through [`Self::apply_quota_at`] with its own ticket.
    pub fn apply_quota(&mut self, ask: SpanAsk, result: Result<History, String>) {
        if self.quota_live.key.is_some() || self.computers != Computers::This {
            return;
        }
        let result = result.map(|history| QuotaRead::new(ask, QuotaHistory::Sample(history)));
        self.quota.apply("quota history", result);
    }

    fn quota_key(&self, today: NaiveDate, zone: &str) -> QuotaKey {
        QuotaKey {
            scope_visit: self.scope_visit,
            computers: self.computers,
            span: self.span,
            start_day: self.span.dates(today).first,
            zone: zone.into(),
            grain: self.span.grain(today),
        }
    }

    fn clear_quota(&mut self) -> bool {
        let cleared = self.quota.result.is_some();
        self.quota = SpanRead::default();
        self.quota_live.key = None;
        self.quota_live.pending = PendingRead::Idle;
        self.quota_live.error = None;
        self.quota_live.alone = false;
        cleared
    }

    fn begin_live_quota<Tz: TimeZone>(
        &mut self,
        now: DateTime<Tz>,
        zone: &str,
        clock: Instant,
        epoch: u64,
    ) -> (Option<QuotaAsk>, bool) {
        let key = self.quota_key(now.date_naive(), zone);
        let mut cleared = false;
        if self.quota_live.key.as_ref() != Some(&key) {
            cleared = self.clear_quota();
            self.quota_live.key = Some(key);
        }
        if self.quota_live.epoch.replace(epoch) != Some(epoch)
            || matches!(self.quota_live.pending, PendingRead::Discarded)
        {
            self.quota_live.pending = PendingRead::Idle;
            self.quota_live.alone = false;
            self.quota.reading = false;
            self.quota.asked = None;
        }
        let ask = Self::begin_span(self.span, &mut self.quota, now, clock).map(|bounds| {
            // After a read of all computers was refused, this one is asked
            // once. The read after that asks for all of them again.
            let computers = if std::mem::take(&mut self.quota_live.alone) {
                Computers::This
            } else {
                self.computers
            };
            self.quota_live.issue = self
                .quota_live
                .issue
                .checked_add(1)
                .expect("quota issues exhausted");
            let ask = QuotaAsk {
                bounds,
                computers,
                ticket: ReadTicket {
                    session: ReadSession {
                        scope_visit: self.scope_visit,
                        epoch: Some(epoch),
                    },
                    issue: self.quota_live.issue,
                },
            };
            self.quota_live.pending = PendingRead::InFlight(ask);
            ask
        });
        (ask, cleared)
    }

    /// The latest live quota error, even when the last good figures still stand.
    pub fn quota_latest_error(&self) -> Option<&Failure> {
        self.quota_live.error.as_ref()
    }

    /// Either read of this tab can fail independently of the other.
    pub fn plans_damage(&self) -> Option<(&crate::wire::DamagedRead, bool)> {
        let drawn = self.drawn_plans();
        let plans = drawn.map_or_else(|| self.plan_read(), |body| &body.plans);
        let quota = drawn.map_or(&self.quota, |body| &body.quota);
        let error = drawn.map_or_else(
            || self.quota_latest_error(),
            |body| body.quota_error.as_ref(),
        );
        let damage = plans.damage.as_ref().or_else(|| error?.damage())?;
        Some((
            damage,
            plans.result.as_ref().is_some_and(Result::is_ok)
                || quota.result.as_ref().is_some_and(Result::is_ok),
        ))
    }

    fn plan_read(&self) -> &SpanRead<PlansRead> {
        if self.plan_range.newest {
            &self.plan_range.short
        } else {
            &self.plans
        }
    }

    fn plan_refused(&self) -> bool {
        self.plan_range
            .refused
            .contains(&(self.span, self.plan_range.newest))
    }

    pub fn plan_refresh_failure(&self) -> Option<String> {
        let plans = self
            .drawn_plans()
            .map_or_else(|| self.plan_read(), |body| &body.plans);
        plans
            .failed
            .as_ref()
            .filter(|_| plans.damage.is_none())
            .map(|reason| format!("Showing the last read. The latest failed: {reason}"))
    }

    /// Applies a live quota answer only to its own issue and retained query.
    pub fn apply_quota_at<Tz: TimeZone>(
        &mut self,
        ask: QuotaAsk,
        result: Result<ScopedHistory, Failure>,
        epoch: u64,
        now: DateTime<Tz>,
        zone: &str,
    ) -> bool {
        let session = ReadSession {
            scope_visit: self.scope_visit,
            epoch: Some(epoch),
        };
        if ask.ticket.session != session
            || self.quota_live.pending.ticket() != Some(ask)
            || result
                .as_ref()
                .is_ok_and(|history| history.computers() != ask.computers)
        {
            return false;
        }
        let Some(key) = &self.quota_live.key else {
            return false;
        };
        let current = self.quota_key(now.date_naive(), zone);
        if key.scope_visit != current.scope_visit
            || key.computers != current.computers
            || key.span != current.span
        {
            return false;
        }
        if key != &current {
            self.quota_live.pending = PendingRead::Discarded;
            self.quota.reading = false;
            return false;
        }
        self.quota_live.pending = PendingRead::Idle;
        // Readings of every computer read earlier are worth more than this
        // one's, so they stay, with the reason the latest read failed.
        let every_computer_held = matches!(&self.quota.result, Some(Ok(read))
            if read.scoped_history().is_some_and(|held| held.computers() == Computers::All));
        if ask.computers == Computers::All
            && !every_computer_held
            && matches!(&result, Err(failure) if coverage::unlisted(failure))
        {
            self.quota_live.alone = true;
            self.quota.reading = false;
            self.quota.asked = None;
            return false;
        }
        match result {
            Ok(history) => {
                let read = QuotaRead::new(ask.bounds, QuotaHistory::Scoped(history));
                let changed = self.quota_live.error.take().is_some()
                    || self
                        .quota
                        .result
                        .as_ref()
                        .is_none_or(|prior| prior.as_ref() != Ok(&read));
                self.quota.apply("quota history", Ok(read));
                changed
            }
            Err(error) => {
                let changed = self.quota_live.error.as_ref() != Some(&error);
                self.quota
                    .apply("quota history", Err(failure_words(&error)));
                self.quota_live.error = Some(error);
                changed
            }
        }
    }

    fn refresh_plan_range(&mut self, today: NaiveDate, epoch: Option<u64>, zone: &str) {
        let range = &mut self.plan_range;
        if range
            .context
            .as_ref()
            .is_some_and(|(_, link, _)| *link != epoch)
        {
            for read in [&mut self.plans, &mut range.short] {
                read.reading = false;
                read.asked = None;
            }
        }
        // Let either outstanding reply arrive before clearing the refusals.
        // Otherwise an old reply could block the new date range as it arrives.
        if self.plans.reading
            || range.short.reading
            || range
                .context
                .as_ref()
                .is_some_and(|(day, link, place)| (*day, *link) == (today, epoch) && place == zone)
        {
            return;
        }
        range.context = Some((today, epoch, zone.to_owned()));
        if !range.refused.is_empty() {
            for (read, newest) in [(&mut self.plans, false), (&mut range.short, true)] {
                if read
                    .asked
                    .is_some_and(|(span, _)| range.refused.contains(&(span, newest)))
                {
                    read.asked = None;
                }
            }
            range.refused.clear();
            if self.span.days(today) <= 30 {
                range.newest = false;
            }
        }
    }

    fn plan_wait(&self, clock: Instant) -> Option<Duration> {
        let newest = self.plan_range.newest;
        if self.plan_range.refused.contains(&(self.span, newest)) {
            None
        } else if newest {
            self.plan_range.short.wait(self.span, clock)
        } else {
            self.plans.wait(self.span, clock)
        }
    }

    fn begin_plan_range<Tz: TimeZone>(
        &mut self,
        now: DateTime<Tz>,
        clock: Instant,
    ) -> Option<SpanAsk> {
        let newest = self.plan_range.newest;
        let index = usize::from(newest);
        let dates = self.span.dates(now.date_naive());
        let range = if newest {
            dates.newest(30).span()
        } else {
            self.span
        };
        let (from_ms, to_ms) = range.bounds(now.clone());
        if self.plan_range.issued[index]
            .is_some_and(|old| old.span != self.span || old.from_ms != from_ms)
        {
            if newest {
                self.plan_range.short = SpanRead::default();
            } else {
                self.plans = SpanRead::default();
            }
        }
        if self.plan_wait(clock) != Some(Duration::ZERO) {
            return None;
        }
        let mut ask = if newest {
            Self::begin_span(self.span, &mut self.plan_range.short, now, clock)?
        } else {
            Self::begin_span(self.span, &mut self.plans, now, clock)?
        };
        (ask.from_ms, ask.to_ms, ask.newest) = (from_ms, to_ms, newest);
        self.plan_range.issued[index] = Some(ask);
        Some(ask)
    }

    pub fn apply_plan_response(
        &mut self,
        ask: SpanAsk,
        result: Result<crate::wire::analytics::multiplier::Table, Failure>,
    ) {
        if self.plan_range.issued[usize::from(ask.newest)].is_some_and(|issued| issued != ask) {
            return;
        }
        if matches!(&result, Err(failure) if crate::wire::analytics::report::reply_too_large(failure).is_some())
        {
            self.plan_range.refused.insert((ask.span, ask.newest));
        }
        let damage = result.as_ref().err().and_then(Failure::damage).cloned();
        let result = result.map_err(|failure| failure_words(&failure));
        if ask.newest {
            self.plan_range.short.apply(
                "plans",
                result.map(|report| PlansRead {
                    span: ask.span,
                    report: Arc::new(report),
                }),
            );
            self.plan_range.short.damage = damage;
        } else {
            self.apply_plans(ask, result);
            self.plans.damage = damage;
        }
    }

    /// Starts a read of the plans' multiples, when one is due.
    pub fn begin_plans<Tz: TimeZone>(&mut self, now: DateTime<Tz>) -> Option<SpanAsk> {
        Self::begin_span(self.span, &mut self.plans, now, Instant::now())
    }

    pub fn apply_plans(
        &mut self,
        ask: SpanAsk,
        result: Result<crate::wire::analytics::multiplier::Table, String>,
    ) {
        let result = result.map(|report| PlansRead {
            span: ask.span,
            report: Arc::new(report),
        });
        self.plans.apply("plan multiples", result);
    }
}

/// One chart of quota use: one provider's windows of one kind, a line per
/// account.
#[derive(Clone, Debug, PartialEq)]
pub struct QuotaChart {
    /// "Claude · weekly", "Antigravity · gemini · 5-hour".
    pub title: String,
    pub lines: Vec<QuotaLine>,
    /// The top of the chart's scale: 100, or more when a reading went over,
    /// since raw readings can pass 100%.
    pub top: f64,
}

/// One account's readings in a chart.
#[derive(Clone, Debug, PartialEq)]
pub struct QuotaLine {
    pub account: String,
    /// Runs of readings with no missing bucket between them, each point the
    /// bucket's start and its highest reading. A missing bucket is a gap,
    /// never zero use.
    pub runs: Vec<Vec<(i64, f64)>>,
    /// The latest reading, for the legend.
    pub last: Option<f64>,
    /// When the window started over: its reset time moved forward, as
    /// Astrocyte decides, not merely a drop in the reading.
    pub resets: Vec<i64>,
}

/// Groups `history`'s windows into charts, one per provider and kind of
/// window, in Astrocyte's order. `name` names an account for the person,
/// as the Usage place does; it gets the account id or, for readings taken
/// with a key rather than an account, none.
pub fn quota_charts(
    history: &History,
    grain: Grain,
    name: impl Fn(&Window) -> String,
) -> Vec<QuotaChart> {
    quota_window_charts(
        history.windows.iter().map(|window| (window, name(window))),
        grain,
    )
}

fn quota_window_charts<'a>(
    windows: impl IntoIterator<Item = (&'a Window, String)>,
    grain: Grain,
) -> Vec<QuotaChart> {
    let step = match grain {
        Grain::Hour => 60 * 60 * 1000,
        Grain::Day => 24 * 60 * 60 * 1000,
    };
    let mut charts: Vec<QuotaChart> = Vec::new();
    for (window, account) in windows {
        let title = chart_title(window);
        let mut runs: Vec<Vec<(i64, f64)>> = Vec::new();
        let mut previous: Option<i64> = None;
        let mut buckets: Vec<_> = window.buckets.iter().collect();
        buckets.sort_by_key(|bucket| bucket.start_ms);
        for bucket in buckets {
            let point = (bucket.start_ms, bucket.used_percent_max);
            match (previous, runs.last_mut()) {
                (Some(before), Some(run)) if bucket.start_ms - before <= step => run.push(point),
                _ => runs.push(vec![point]),
            }
            previous = Some(bucket.start_ms);
        }
        let last = runs.last().and_then(|run| run.last()).map(|(_, v)| *v);
        let highest = runs
            .iter()
            .flatten()
            .map(|(_, v)| *v)
            .fold(100.0_f64, f64::max);
        let line = QuotaLine {
            account,
            runs,
            last,
            resets: window.resets.iter().map(|reset| reset.at_ms).collect(),
        };
        match charts.iter_mut().find(|chart| chart.title == title) {
            Some(chart) => {
                chart.top = chart.top.max(highest);
                chart.lines.push(line);
            }
            None => charts.push(QuotaChart {
                title,
                lines: vec![line],
                top: highest,
            }),
        }
    }
    charts
}

/// "Claude · weekly", or with a named pool, "Claude · Fable · weekly".
/// Astrocyte names a provider's extra pools `extra:<n>:<name>`; the plain
/// `primary`, `secondary` and `tertiary` pools are told apart by their
/// window's length alone.
fn chart_title(window: &Window) -> String {
    let mut parts = vec![provider_name(&window.quota_provider)];
    let pool = window.pool.as_str();
    if !matches!(pool, "primary" | "secondary" | "tertiary") {
        // "extra:13:gemini-weekly" is the Gemini pool; its length is said
        // once, from the window, so a suffix repeating it is dropped.
        let named = pool.rsplit(':').next().unwrap_or(pool);
        let named = ["-weekly", "-monthly", "-daily", "-hourly", "-5h"]
            .iter()
            .find_map(|suffix| named.strip_suffix(suffix))
            .unwrap_or(named);
        if !named.is_empty() {
            parts.push(provider_name(named));
        }
    }
    if let Some(minutes) = window.window_minutes {
        parts.push(window_words(minutes));
    }
    parts.join(" \u{b7} ")
}

/// "5-hour", "weekly", "monthly", or the length in days or hours.
pub fn window_words(minutes: u64) -> String {
    match minutes {
        10_080 => "weekly".into(),
        43_200 | 44_640 => "monthly".into(),
        1_440 => "daily".into(),
        m if m % 1_440 == 0 => format!("{}-day", m / 1_440),
        m if m % 60 == 0 => format!("{}-hour", m / 60),
        m => format!("{m}-minute"),
    }
}

/// The local time zone's `now`, for callers outside tests.
pub fn now() -> DateTime<Local> {
    Local::now()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::analytics::Bucket;
    use chrono::FixedOffset;

    fn at(text: &str) -> DateTime<FixedOffset> {
        DateTime::parse_from_rfc3339(text).unwrap()
    }

    #[test]
    fn opening_does_not_wait_for_comparisons_after_the_main_report_fails() {
        let mut held = Analytics::this_computer();
        held.compare = true;
        let key = held.key(vec![held.split()], false, spend::RowUse::Buckets);
        assert!(!held.opening_reports_answered());

        let now = at("2026-11-15T11:30:00+00:00");
        let ask = held.reports.begin(&key, now, "UTC").unwrap();
        held.reports.apply(
            &ask,
            Err(crate::wire::analytics::Failure::Transport("refused".into())),
        );
        assert!(held.opening_reports_answered());
    }

    #[test]
    fn a_span_starts_at_the_persons_midnight_and_ends_now() {
        let now = at("2026-11-15T11:30:00+01:00");
        let (from, to) = Span::Week.bounds(now);
        assert_eq!(from, at("2026-11-09T00:00:00+01:00").timestamp_millis());
        assert_eq!(to, now.timestamp_millis());
        let (from, _) = Span::Today.bounds(now);
        assert_eq!(from, at("2026-11-15T00:00:00+01:00").timestamp_millis());
        assert_eq!(Span::Quarter.grain(now.date_naive()), Grain::Day);
        assert_eq!(Span::Month.grain(now.date_naive()), Grain::Hour);
    }

    fn window(
        provider: &str,
        account: &str,
        pool: &str,
        minutes: u64,
        at: &[(i64, f64)],
    ) -> Window {
        Window {
            quota_provider: provider.into(),
            account: Some(account.into()),
            credential: None,
            pool: pool.into(),
            window_minutes: Some(minutes),
            buckets: at
                .iter()
                .map(|&(start_ms, used_percent_max)| Bucket {
                    start_ms,
                    used_percent_max,
                    samples: 1,
                })
                .collect(),
            resets: Vec::new(),
        }
    }

    #[test]
    fn windows_of_one_kind_share_a_chart_and_a_missing_hour_is_a_gap() {
        const H: i64 = 60 * 60 * 1000;
        let history = History {
            windows: vec![
                window(
                    "claude",
                    "a",
                    "secondary",
                    10_080,
                    &[(0, 10.), (H, 12.), (3 * H, 20.)],
                ),
                window("claude", "b", "secondary", 10_080, &[(0, 50.), (H, 130.)]),
                window("claude", "a", "extra:5:Fable", 10_080, &[(0, 31.)]),
                window("codex", "c", "primary", 300, &[(0, 5.)]),
                window(
                    "antigravity",
                    "d",
                    "extra:13:gemini-weekly",
                    10_080,
                    &[(0, 2.)],
                ),
            ],
            earliest_sample_ms: Some(0),
        };
        let charts = quota_charts(&history, Grain::Hour, |w| w.account.clone().unwrap());
        let titles: Vec<&str> = charts.iter().map(|c| c.title.as_str()).collect();
        assert_eq!(
            titles,
            [
                "Claude \u{b7} weekly",
                "Claude \u{b7} Fable \u{b7} weekly",
                "Codex \u{b7} 5-hour",
                "Antigravity \u{b7} Gemini \u{b7} weekly",
            ]
        );
        let weekly = &charts[0];
        assert_eq!(weekly.lines.len(), 2);
        // Hour 2 has no reading: the line breaks there rather than falling to zero.
        assert_eq!(
            weekly.lines[0].runs,
            vec![vec![(0, 10.), (H, 12.)], vec![(3 * H, 20.)]]
        );
        assert_eq!(weekly.lines[0].last, Some(20.));
        // A raw reading over 100 raises the chart's top instead of being cut.
        assert_eq!(weekly.top, 130.);
        assert_eq!(charts[2].top, 100.);
    }

    #[test]
    fn a_line_keeps_the_resets_astrocyte_marks() {
        let served = crate::wire::analytics::history(fixture_bytes!(
            "analytics-quota-history-v2/history-hour.json"
        ))
        .unwrap();
        let charts = quota_charts(&served, Grain::Hour, |w| w.pool.clone());
        let five_hour = charts
            .iter()
            .find(|c| c.title == "Claude \u{b7} 5-hour")
            .unwrap();
        assert_eq!(five_hour.lines[0].resets, vec![0]);
        let weekly = charts
            .iter()
            .find(|c| c.title == "Claude \u{b7} weekly")
            .unwrap();
        assert!(weekly.lines[0].resets.is_empty());
    }

    /// A step down holds a dimension in every report and splits the chart
    /// by the level below: down the path for a step on the split, by
    /// workload on an Alfonso's page, by Alfonso on a model's. Back undoes
    /// one step and the split with it; \"Other\" and a dimension already
    /// held don't step down.
    #[test]
    fn steps_down_follow_the_drill_path_and_back_undoes_them() {
        use crate::wire::analytics::report::Grouping;
        use spend::Key;
        let named = |name: &str| Key::Named(name.into());
        let mut analytics = Analytics::with(Choices {
            split: Some(Grouping::Workspace),
            ..Choices::default()
        });
        assert!(analytics.drill(Grouping::Workspace, &named("ws")));
        assert_eq!(analytics.split(), Grouping::ProjectId);
        assert!(analytics.drill(Grouping::ProjectId, &named("p")));
        assert_eq!(analytics.split(), Grouping::Alfonso);
        assert_eq!(analytics.page(), Page::Fleet);
        assert!(analytics.drill(Grouping::Alfonso, &named("a")));
        assert_eq!(analytics.page(), Page::Alfonso(Some("a".into())));
        assert_eq!(analytics.split(), Grouping::Workload);
        assert!(!analytics.lists().contains(&Grouping::Alfonso));
        assert!(!analytics.drill(Grouping::Alfonso, &named("b")));
        assert!(!analytics.drill(Grouping::Model, &Key::Other));
        assert_eq!(
            analytics.filters(),
            vec![
                (Grouping::Workspace, Some("ws".into())),
                (Grouping::ProjectId, Some("p".into())),
                (Grouping::Alfonso, Some("a".into())),
            ]
        );
        assert_eq!(
            analytics
                .key(vec![Grouping::Model], false, spend::RowUse::Buckets)
                .filters,
            analytics.filters()
        );
        // The choices kept across launches split as the fleet did.
        assert_eq!(analytics.choices().split, Some(Grouping::Workspace));
        assert!(analytics.back());
        assert_eq!(analytics.split(), Grouping::Alfonso);
        analytics.clear();
        assert!(analytics.drills.is_empty());
        assert_eq!(analytics.split(), Grouping::Workspace);
        assert!(!analytics.back());

        // A model's page splits by Alfonso; the group no model is named for
        // is a step too, held as null.
        assert!(analytics.drill(Grouping::Model, &Key::Unknown));
        assert_eq!(analytics.page(), Page::Model(None));
        assert_eq!(analytics.split(), Grouping::Alfonso);
        assert_eq!(analytics.filters(), vec![(Grouping::Model, None)]);
    }

    /// Explore's arrows move within its table: up and down keep the column,
    /// left and right keep the row, and the row's name is the leftmost
    /// place. Enter on a cell takes both steps and shows the Overview.
    #[test]
    fn explore_arrows_move_in_the_table_and_a_cell_takes_both_steps() {
        use crate::wire::analytics::report::Grouping;
        use spend::Key;
        let named = |name: &str| Key::Named(name.into());
        let cell = |row: &str, column: Option<&str>| Target {
            place: Place::Cell {
                row: named(row),
                column: column.map(named),
            },
            steps: [
                vec![(Grouping::Model, named(row))],
                column
                    .map(|c| vec![(Grouping::Harness, named(c))])
                    .unwrap_or_default(),
            ]
            .concat(),
        };
        let targets = vec![
            cell("m1", None),
            cell("m1", Some("h1")),
            cell("m1", Some("h2")),
            cell("m2", None),
            cell("m2", Some("h1")),
            cell("m2", Some("h2")),
        ];
        let mut analytics = Analytics {
            tab: Tab::Explore,
            ..Analytics::default()
        };
        analytics.step_explore(&targets, 1, 0);
        assert_eq!(analytics.picked, Some(cell("m1", None)));
        analytics.step_explore(&targets, 0, 2);
        assert_eq!(analytics.picked, Some(cell("m1", Some("h2"))));
        analytics.step_explore(&targets, 1, 0);
        assert_eq!(analytics.picked, Some(cell("m2", Some("h2"))));
        analytics.step_explore(&targets, 0, -5);
        assert_eq!(analytics.picked, Some(cell("m2", None)));
        analytics.step_explore(&targets, 0, 1);
        let picked = analytics.picked.clone().unwrap();
        analytics.open(&picked);
        assert_eq!(analytics.tab, Tab::Overview);
        assert_eq!(
            analytics.filters(),
            vec![
                (Grouping::Model, Some("m2".into())),
                (Grouping::Harness, Some("h1".into())),
            ]
        );
    }

    #[test]
    fn a_read_for_another_span_or_a_stale_one_is_due_and_one_on_its_way_is_not() {
        let mut analytics = Analytics::this_computer();
        let now = at("2026-11-15T11:30:00+01:00");
        let ask = analytics.begin_quota(now).expect("never read");
        assert_eq!(ask.span, Span::Week);
        assert!(analytics.begin_quota(now).is_none(), "one is on its way");
        analytics.apply_quota(
            ask,
            Ok(History {
                windows: Vec::new(),
                earliest_sample_ms: None,
            }),
        );
        assert!(!analytics.quota.due(analytics.span), "just read");
        analytics.set_span(Span::Month);
        assert!(analytics.quota.due(analytics.span), "another span");
        let ask = analytics.begin_quota(now).unwrap();
        analytics.apply_quota(ask, Err("Spending Tracker isn't running right now.".into()));
        // The week's good read stays drawn and the failure is said beside it.
        assert!(matches!(analytics.quota.result, Some(Ok(ref read)) if read.span == Span::Week));
        assert!(analytics.quota.failed.is_some());
    }

    #[test]
    fn key_six_shows_budgets_without_touching_another_tabs_span_or_steps() {
        use crate::wire::analytics::report::Grouping;
        assert!(matches!(shortcut("6"), Some(Shortcut::Tab(Tab::Budgets))));
        // Every number names its own tab, and no letter took one.
        let keys: Vec<&str> = TAB_KEYS.iter().map(|(_, key)| *key).collect();
        assert_eq!(keys, ["1", "2", "3", "4", "5", "6"]);
        for (tab, key) in TAB_KEYS {
            assert!(matches!(shortcut(key), Some(Shortcut::Tab(found)) if found == tab));
        }
        for letter in ["m", "s", "c", "y", "x", "e"] {
            assert!(
                !matches!(shortcut(letter), Some(Shortcut::Tab(_))),
                "{letter}"
            );
        }

        let now = at("2026-11-15T11:30:00+01:00");
        let mut analytics = Analytics::default();
        analytics.set_span(Span::Month);
        analytics.apply_shortcut(Shortcut::Compare);
        assert!(analytics.drill(Grouping::Model, &spend::Key::Named("m1".into())));
        analytics.request_first_recorded();
        let before = (
            analytics.span,
            analytics.filters(),
            analytics.split(),
            analytics.explore(),
            analytics.compare,
        );

        analytics.apply_shortcut(Shortcut::Tab(Tab::Budgets));
        assert_eq!(analytics.tab, Tab::Budgets);
        let model = frame(&analytics, 3600);
        assert!(!model.show_span && !model.show_trail);
        assert_eq!(model.tabs[5], (Tab::Budgets, "6", true));
        assert!(model.tabs[..5].iter().all(|(_, _, selected)| !selected));
        // Budgets reads none of the history the other tabs do, however long
        // it stays in sight.
        let clock = Instant::now();
        for later in [Duration::ZERO, REREAD, 2 * REREAD] {
            let reads = analytics.begin_reads(now, "Europe/Berlin", clock + later);
            assert!(reads.reports.is_empty() && reads.quota.is_none());
            assert!(reads.plans.is_none() && reads.scores.is_none());
            assert!(reads.first_recorded.is_none());
            assert_eq!(analytics.read_wait(clock + later), None);
        }
        assert!(analytics.targets(now).is_empty());

        analytics.apply_shortcut(Shortcut::Tab(Tab::Overview));
        let after = (
            analytics.span,
            analytics.filters(),
            analytics.split(),
            analytics.explore(),
            analytics.compare,
        );
        assert_eq!(after, before);
        let model = frame(&analytics, 3600);
        assert!(model.show_span && model.show_trail);
        assert_eq!(model.time_note, "Times in UTC+1");
        let reads = analytics.begin_reads(now, "Europe/Berlin", clock);
        assert!(!reads.reports.is_empty() && reads.first_recorded.is_some());
    }

    #[test]
    fn analytics_and_run_details_share_the_same_clock_labels() {
        for (offset, expected) in [
            (0, "UTC"),
            (3600, "UTC+1"),
            (-1800, "UTC-0:30"),
            (-12600, "UTC-3:30"),
            (20700, "UTC+5:45"),
        ] {
            assert_eq!(zone_name(offset), expected);
            assert_eq!(
                frame(&Analytics::default(), offset).time_note,
                format!("Times in {expected}")
            );
        }
    }

    #[test]
    fn budgets_is_saved_in_the_tab_choice_as_every_other_tab_is() {
        use crate::wire::analytics::report::Grouping;
        let budgets = Choices {
            span: Span::Month,
            tab: Tab::Budgets,
            metric: spend::Metric::default().next(),
            split: Some(Grouping::Alfonso),
            compare: true,
            explore: Some((Grouping::Alfonso, Grouping::Harness)),
            split_score_effort: true,
            score_difficulty: scores::Difficulty::new(20, 80).expect("a narrowed range"),
            computers: Computers::This,
        };
        let text = serde_json::to_string(&budgets).unwrap();
        let saved: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(saved["tab"], "budgets");
        let restored: Choices = serde_json::from_str(&text).unwrap();
        assert_eq!(restored, budgets);
        assert_eq!(Analytics::with(restored).choices(), budgets);

        // Every tab an earlier build saved reads as that tab, and a file
        // saved before tabs were kept opens on the first.
        for (word, tab) in [
            ("overview", Tab::Overview),
            ("explore", Tab::Explore),
            ("plans", Tab::Plans),
            ("scores", Tab::Scores),
        ] {
            let old: Choices =
                serde_json::from_str(&format!(r#"{{"tab":"{word}","span":"month"}}"#)).unwrap();
            assert_eq!((old.tab, old.span), (tab, Span::Month), "{word}");
        }
        let none: Choices = serde_json::from_str(r#"{"span":"month"}"#).unwrap();
        assert_eq!((none.tab, none.span), (Tab::Overview, Span::Month));
    }

    #[test]
    fn runs_comes_third_and_its_digit_follows_that_order() {
        assert_eq!(
            Tab::ALL.map(Tab::label),
            [
                "Overview",
                "Explore",
                "Runs",
                "Plans and quota",
                "Scores",
                "Budgets"
            ]
        );
        let mut analytics = Analytics::default();
        analytics.apply_shortcut(shortcut("3").expect("a tab's digit"));
        assert_eq!(analytics.tab, Tab::Runs);
        let model = frame(&analytics, 0);
        // The hint beside each tab is its own digit, in screen order.
        assert_eq!(
            model.tabs.map(|(tab, key, _)| (tab, key)),
            [
                (Tab::Overview, "1"),
                (Tab::Explore, "2"),
                (Tab::Runs, "3"),
                (Tab::Plans, "4"),
                (Tab::Scores, "5"),
                (Tab::Budgets, "6"),
            ]
        );
        assert_eq!(model.tabs[2], (Tab::Runs, "3", true));
        // Runs has the dates but no trail of steps down, and reads none of
        // the history reports.
        assert!(model.show_span && !model.show_trail);
        let now = at("2026-11-15T11:30:00+01:00");
        let reads = analytics.begin_reads(now, "Europe/Berlin", Instant::now());
        assert!(reads.reports.is_empty() && reads.quota.is_none());
        assert!(reads.plans.is_none() && reads.scores.is_none());
        assert!(analytics.targets(now).is_empty());
    }

    /// The choices as a build from before Runs reads and writes them, with
    /// the Budgets tab and the score choices it already had.
    mod before_runs {
        use serde::{Deserialize, Serialize};

        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub(super) enum Tab {
            #[default]
            Overview,
            Explore,
            Plans,
            Scores,
            Budgets,
        }

        #[derive(Debug, PartialEq, Serialize, Deserialize)]
        pub(super) struct Choices {
            #[serde(skip_serializing_if = "Option::is_none")]
            pub(super) span: Option<crate::analytics::Span>,
            #[serde(skip_serializing_if = "Option::is_none")]
            pub(super) range: Option<crate::analytics::Span>,
            #[serde(default)]
            pub(super) tab: Tab,
            #[serde(default)]
            pub(super) metric: crate::analytics::spend::Metric,
            pub(super) split: Option<crate::wire::analytics::report::Grouping>,
            #[serde(default)]
            pub(super) compare: bool,
            pub(super) explore: Option<(
                crate::wire::analytics::report::Grouping,
                crate::wire::analytics::report::Grouping,
            )>,
            #[serde(default)]
            pub(super) split_score_effort: bool,
            #[serde(skip_serializing_if = "Option::is_none")]
            pub(super) score_difficulty: Option<[u8; 2]>,
        }
    }

    fn every_choice(tab: Tab) -> Choices {
        use crate::wire::analytics::report::Grouping;
        Choices {
            span: Span::Month,
            tab,
            metric: spend::Metric::default().next(),
            split: Some(Grouping::Alfonso),
            compare: true,
            explore: Some((Grouping::Alfonso, Grouping::Harness)),
            split_score_effort: true,
            score_difficulty: scores::Difficulty::new(20, 80).expect("a narrowed range"),
            computers: Computers::All,
        }
    }

    /// The place opens on every computer's figures, also from a file saved
    /// before the choice was kept. This computer, once picked, is kept.
    #[test]
    fn all_computers_until_the_person_picks_this_one_and_then_that_is_kept() {
        assert_eq!(Analytics::default().computers(), Computers::All);
        let before: Choices = serde_json::from_str(r#"{"tab":"explore"}"#).unwrap();
        let mut analytics = Analytics::with(before);
        assert_eq!(analytics.computers(), Computers::All);
        assert!(analytics.set_computers(Computers::This));
        let text = serde_json::to_string(&analytics.choices()).unwrap();
        let kept: Choices = serde_json::from_str(&text).unwrap();
        assert_eq!(Analytics::with(kept).computers(), Computers::This);
        assert!(analytics.set_computers(Computers::All));
        let text = serde_json::to_string(&analytics.choices()).unwrap();
        let kept: Choices = serde_json::from_str(&text).unwrap();
        assert_eq!(Analytics::with(kept).computers(), Computers::All);
    }

    #[test]
    fn only_runs_is_written_as_a_later_tab_and_an_older_build_keeps_every_other_choice() {
        use crate::wire::analytics::report::Grouping;
        let runs = every_choice(Tab::Runs);
        let text = serde_json::to_string(&runs).unwrap();
        let saved: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(saved["later_tab"], "runs");
        assert!(saved.get("tab").is_none(), "{saved}");
        let restored: Choices = serde_json::from_str(&text).unwrap();
        assert_eq!(restored, runs);
        assert_eq!(Analytics::with(restored).choices(), runs);

        // A build from before Runs opens the first tab and keeps the rest,
        // the Budgets-era choices included.
        let old: before_runs::Choices =
            serde_json::from_str(&text).expect("an older build reads it");
        assert_eq!(old.tab, before_runs::Tab::Overview);
        assert_eq!(old.span, Some(Span::Month));
        assert_eq!(old.metric, spend::Metric::default().next());
        assert_eq!(old.split, Some(Grouping::Alfonso));
        assert!(old.compare && old.split_score_effort);
        assert_eq!(old.explore, Some((Grouping::Alfonso, Grouping::Harness)));
        assert_eq!(old.score_difficulty, Some([20, 80]));

        // Every other tab is written under `tab` alone, as before.
        for tab in Tab::ALL.into_iter().filter(|tab| *tab != Tab::Runs) {
            let text = serde_json::to_string(&every_choice(tab)).unwrap();
            let saved: serde_json::Value = serde_json::from_str(&text).unwrap();
            assert!(saved.get("later_tab").is_none(), "{saved}");
            let old: before_runs::Choices = serde_json::from_str(&text).unwrap();
            assert_eq!(
                serde_json::to_value(old.tab).unwrap(),
                saved["tab"],
                "{tab:?}"
            );
        }

        // A file an older build wrote, Budgets-era choices and all, reads
        // whole in this one.
        let written = before_runs::Choices {
            span: Some(Span::Month),
            range: None,
            tab: before_runs::Tab::Budgets,
            metric: spend::Metric::default().next(),
            split: Some(Grouping::Alfonso),
            compare: true,
            explore: Some((Grouping::Alfonso, Grouping::Harness)),
            split_score_effort: true,
            score_difficulty: Some([20, 80]),
        };
        let text = serde_json::to_string(&written).unwrap();
        let read: Choices = serde_json::from_str(&text).unwrap();
        assert_eq!(read, every_choice(Tab::Budgets));
    }

    #[test]
    fn a_tab_named_under_tab_wins_and_an_unknown_one_defaults_only_the_tab() {
        let read = |text: &str| -> Choices {
            serde_json::from_str(text).unwrap_or_else(|error| panic!("{text}: {error}"))
        };
        // A tab this build knows, written under `tab`, wins over
        // `later_tab`.
        let both = read(r#"{"tab":"scores","later_tab":"runs","span":"month"}"#);
        assert_eq!((both.tab, both.span), (Tab::Scores, Span::Month));
        // Without `tab`, a known `later_tab` is the tab.
        let later = read(r#"{"later_tab":"runs","span":"month"}"#);
        assert_eq!((later.tab, later.span), (Tab::Runs, Span::Month));
        // A name this build doesn't know opens the first tab and keeps the
        // other choices.
        let unknown =
            read(r#"{"tab":"forecasts","later_tab":"runs","span":"month","compare":true}"#);
        assert_eq!(unknown.tab, Tab::Overview);
        assert!(unknown.compare && unknown.span == Span::Month);
        let unknown_later = read(r#"{"later_tab":"forecasts","compare":true}"#);
        assert_eq!(unknown_later.tab, Tab::Overview);
        assert!(unknown_later.compare);
        // Other malformed choices are not quietly replaced by defaults: the
        // file can't be read.
        assert!(serde_json::from_str::<Choices>(r#"{"tab":"runs","compare":"yes"}"#).is_err());
        assert!(serde_json::from_str::<Choices>(r#"{"tab":3}"#).is_err());
    }
}

#[cfg(test)]
mod pane_failure_tests {
    use super::*;
    use crate::wire::analytics::report::report;

    /// Explore asks Astrocyte for any two dimensions. A pair it can't split
    /// together is named in words, and a refusal of that kind whose message
    /// names no pair still says the two can't be split together.
    #[test]
    fn a_pair_astrocyte_cant_split_together_says_which() {
        let refused = report(include_bytes!(
            "../../../fixtures/analytics-reads-v4/attribution-combination-legacy-project.json"
        ))
        .unwrap_err();
        assert_eq!(
            failure_words(&refused),
            "Spending Tracker can’t split by Fonso and project folder together."
        );
        assert_eq!(
            failure_words(&Failure::Refused {
                code: "combination_unavailable".into(),
                message: "a future wording".into(),
                detail: None,
            }),
            "Spending Tracker can’t split by those two together."
        );
    }
}
