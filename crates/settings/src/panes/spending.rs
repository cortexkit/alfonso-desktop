//! The Spending page in Settings: dollar limits on money that is really
//! charged, and what was spent against each one today and this month. The
//! Spending Tracker (Astrocyte) decides; the page shows its numbers
//! (`spend.limits.status` and `spend.limits.events`) and writes its
//! settings under `/spend_limits` through the daemon's settings plan.
//!
//! An unlisted Alfonso, project or pay-per-use sign-in spent nothing this
//! month. An Alfonso can still inherit a limit. A row that failed to decode
//! is not an unlisted row: its spend and limits remain unknown.

use std::collections::{BTreeMap, BTreeSet};

use crate::clock::Zone;
use crate::computer_labels::Machines;
use crate::wire::settings::{Edit, EditAction};
use crate::wire::spend_limits::{self as wire, AtLimit, Event, Status, Unread};

pub mod base;
#[cfg(test)]
mod budgets_tests;
pub mod computers;
pub mod day_start;
#[cfg(test)]
mod day_start_tests;
pub mod draft;
#[cfg(test)]
mod draft_tests;
pub mod editors;
pub mod foot;
pub mod media;
pub mod named_maps;
#[cfg(test)]
mod named_maps_tests;
pub mod review;
pub mod settings;
pub mod shared;
pub mod sync;
#[cfg(test)]
mod tests;
pub mod uncounted;
pub use alfonso_wire::money;
pub use alfonso_wire::spend_pause as pause;

use base::Base;
use computers::Computers;

/// The page's name in Settings' list and its heading.
pub const TITLE: &str = "Spending";

/// What counts, under the heading.
pub const WHAT_COUNTS: &str = "Limits on money that is really charged: API keys, gateways, \
     prepaid credit, paid media and paid searches. A call on a subscription counts as $0, \
     because the plan\u{2019}s fee is fixed.";

/// When a day and a month end.
pub const PERIODS: &str =
    "A day ends at 00:00 and a month on its last day, by this computer\u{2019}s clock.";

/// Budgets' line before any limit is set, where each row's Edit budget
/// sets one.
pub const BUDGETS_NONE_SET: &str =
    "No limits are set, so nothing is refused for its cost. To set one, choose Edit budget.";

/// The page when the Spending Tracker can't be reached.
pub const NOT_RUNNING: &str = "Spending Tracker isn\u{2019}t running right now, so this page \
     can\u{2019}t show what was spent. Limits you set earlier are not enforced until it runs again.";

/// The page on a CortexKit whose Spending Tracker has no spend limits.
pub const TOO_OLD: &str = "This computer\u{2019}s Spending Tracker can\u{2019}t limit spending \
     yet. Update CortexKit to set limits.";

/// The one line on the Usage page that points to the spending limits, in the
/// same quiet look as the line beside them that points there.
pub const FROM_USAGE: &str = "Money charged per use isn\u{2019}t listed. Its spending limits are in \
     Analytics, under Budgets.";

/// The two choices of what happens at a limit, and the line under them.
pub const REFUSE: &str = "Refuse";
pub const REFUSE_DETAIL: &str = "Paid work over a limit is refused. A running job pauses, and \
     goes on when you raise the limit or the day or month ends.";
pub const ASK_FIRST: &str = "Ask me first";
pub const ASK_FIRST_DETAIL: &str = "You get an approval card that says how much more the job \
     may spend. You allow that much, or you don\u{2019}t.";
pub const ASK_FIRST_NOTE: &str =
    "A call or a dictation can\u{2019}t wait for a card. At a limit it ends, and says so.";
pub const AT_LIMIT_LINE: &str = "Your safety level sets this: Locked asks first, the other \
     levels refuse. You can change it here.";

/// The bar when this computer's Spending Tracker doesn't take its settings
/// from here, so a typed limit can't be saved.
pub const CANNOT_SAVE: &str =
    "This computer\u{2019}s Spending Tracker can\u{2019}t take limits from here yet.";

/// The sections' names, and the two columns'.
pub const OVERALL: &str = "Overall";
pub const ALFONSOS: &str = "Fonsos";
pub const PROJECTS: &str = "Projects";
pub const SIGN_INS: &str = "Sign-ins that charge per use";
pub const AT_A_LIMIT: &str = "At a limit";
pub const LIMITS_REACHED: &str = "Limits reached";
pub const TODAY: &str = "Today";
pub const THIS_MONTH: &str = "This month";

/// A row's marks.
pub const AT_ITS_LIMIT: &str = "At its limit";
pub const ASKS_FIRST: &str = "Asks you first";
pub const CHANGED: &str = "Changed";

/// An open row's fields and buttons.
pub const DAILY_LIMIT: &str = "Daily limit";
pub const MONTHLY_LIMIT: &str = "Monthly limit";
pub const NO_LIMIT_FIELD: &str = "No limit";
pub const USE_DEFAULT: &str = "Use the default";
pub const DONE: &str = "Done";
pub const OPEN_CARD: &str = "Open the card";

/// A period that has ended, in place of its amount and bar, until the
/// Spending Tracker sends the new period's total.
pub const WAITING: &str = "Waiting for the new total";
pub const WAITING_TOTALS: &str = "Waiting for the new totals.";

/// Budgets' line over its sections: what counts toward a limit.
pub const BUDGETS_INTRO: &str = "Paid calls, media and searches count toward your limits. Fixed \
     subscription fees don\u{2019}t.";

/// Budgets' pointer to the Usage page under the sign-ins: the words before
/// the link, the link, and the words after it.
pub const SUBSCRIPTIONS_SEE: [&str; 3] = ["For subscription limits, see ", "Usage", "."];

/// Budgets' row descriptions, worded apart from the Settings page's.
pub const EVERY_ALFONSO_ABOUT: &str = "Default for those without their own budget";
pub const OWN_BUDGET: &str = "Its own budget";
pub const USES_DEFAULT: &str = "Uses the default";

/// Why typed text can't be held as a limit, in words for the person.
pub fn not_amount(why: money::NotAmount) -> String {
    match why {
        money::NotAmount::Unreadable => {
            "Type an amount in dollars, such as 12.50, or leave it empty for no limit.".into()
        }
        money::NotAmount::DecimalComma(pointed) => crate::typed_number::write_with_point(&pointed),
        money::NotAmount::TooLarge => format!(
            "A limit can be at most {}.",
            money::dollars(money::MAX_CENTS)
        ),
    }
}

/// Which limited thing a row is.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Scope {
    /// All paid usage together.
    Overall,
    /// The limit for an Alfonso with none of its own.
    EveryAlfonso,
    Alfonso(String),
    Project(String),
    SignIn(String),
}

/// A day or a month.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Span {
    Day,
    Month,
}

/// How full a limit's bar is drawn: green, amber from four fifths, red once
/// the current total reaches it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Room,
    Near,
    Reached,
}

/// A limit's bar: how full, and its colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bar {
    pub part: f32,
    pub tone: Tone,
}

/// A default is a rule, not a reading. Neither a rule nor a failed reading
/// says that the amount spent was zero.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spent {
    Cents(u64),
    LimitOnly,
    Unavailable,
}

/// One period of one row.
#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    pub spent: Spent,
    /// Part of the price before adjustments, not another charge against the limit.
    pub paid_extras: Option<crate::wire::paid_extras::PaidExtras>,
    /// The limit in cents, none for no limit.
    pub limit: Option<u64>,
    /// Whether the current total fills the limit, not a past refusal.
    pub reached: bool,
    pub bar: Option<Bar>,
    /// The period has ended and its new total hasn't come: no amount, bar
    /// or reached claim, but the limit still shows. Only on Budgets.
    pub waiting: bool,
}

impl Cell {
    /// A cell of a period that has ended, keeping its limit.
    fn waiting(limit: Option<u64>) -> Self {
        Self {
            spent: Spent::Unavailable,
            paid_extras: None,
            limit,
            reached: false,
            bar: None,
            waiting: true,
        }
    }

    /// The cell's words as one line, also read aloud: "$4.10 of $5.00",
    /// "$48.30 no limit", "Limit $5.00" or "No limit".
    pub fn words(&self) -> String {
        if self.waiting {
            return WAITING.into();
        }
        match (self.spent, self.limit) {
            (Spent::Cents(spent), Some(limit)) => {
                format!("{} of {}", money::dollars(spent), money::dollars(limit))
            }
            (Spent::Cents(spent), None) => format!("{} no limit", money::dollars(spent)),
            (Spent::LimitOnly, Some(limit)) => format!("Limit {}", money::dollars(limit)),
            (Spent::LimitOnly, None) => NO_LIMIT_FIELD.into(),
            (Spent::Unavailable, _) => "Amount unavailable".into(),
        }
    }
}

/// The mark beside a row's name while it is at its limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    /// Paid work over it is refused.
    AtItsLimit,
    /// The person chose to be asked first.
    AsksFirst,
}

/// One row of the page.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub scope: Scope,
    pub name: String,
    pub about: Option<String>,
    /// What the row's two totals are known to leave out, said once for both.
    pub without: Option<String>,
    pub day: Cell,
    pub month: Cell,
    pub mark: Option<Mark>,
    /// The limits as saved, before any change the person holds: the day's
    /// and the month's, in cents. For an Alfonso, its own limits only: a
    /// period it leaves to the limit for every Alfonso is none here. On
    /// Budgets they come from the accepted settings, never the status, and
    /// are empty while those aren't read, when editing is off
    /// ([`Budget::editing`]); the same holds for `fields` and `inherits`.
    pub saved: (Option<u64>, Option<u64>),
    /// What the row's two fields hold, with the person's change: for an
    /// Alfonso its own limits only, a period it leaves to the default empty.
    pub fields: (Option<u64>, Option<u64>),
    /// For an Alfonso, the limit each period takes while its field is
    /// empty: the limit for every Alfonso, with the person's change, none
    /// where that has no limit either. None on every other row.
    pub inherits: Option<(Option<u64>, Option<u64>)>,
    /// An Alfonso with a limit of its own in either period, with the
    /// person's change, which can go back to the default.
    pub own: bool,
    /// Whether an Alfonso has a limit of its own as saved.
    pub saved_own: bool,
    /// Whether the person holds a change to it not saved yet.
    pub changed: bool,
    /// A provider's id for its mark, on a sign-in's row.
    pub provider: Option<String>,
}

impl Row {
    /// The default row already explains inheritance. A screen reader still
    /// needs `about` to distinguish an inherited budget on its own row.
    pub fn visible_about(&self) -> Option<&str> {
        self.about.as_deref().filter(|words| *words != USES_DEFAULT)
    }

    /// Editing replaces the two limits together. A partial report cannot
    /// supply the other half of that edit.
    pub fn complete(&self) -> bool {
        self.day.spent != Spent::Unavailable && self.month.spent != Spent::Unavailable
    }

    /// The limits the row shows, the day's and the month's, in cents: on
    /// Settings with the person's change, on Budgets the ones the status
    /// says are in force.
    pub fn limits(&self) -> (Option<u64>, Option<u64>) {
        (self.day.limit, self.month.limit)
    }

    /// Whether the row shows limits only, as the default for every Alfonso,
    /// which spends nothing itself.
    pub fn limits_only(&self) -> bool {
        self.scope == Scope::EveryAlfonso
    }
}

/// A thing the page names: an Alfonso, a project or a sign-in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    pub id: String,
    pub name: String,
    /// The line under the name: a project's workspace, a sign-in's kind.
    pub about: Option<String>,
    /// A sign-in's provider, for its mark.
    pub provider: Option<String>,
}

/// One time a limit turned work away, as the page says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Crossing {
    pub what: String,
    pub when: String,
    /// The approval card still waiting on the person, which the row opens.
    pub card: Option<String>,
}

/// What the page shows once the Spending Tracker has answered.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    /// The status confirms no limits are saved, regardless of pending edits.
    pub none_set: bool,
    pub held: Option<String>,
    pub unpriced: Option<String>,
    pub overall: Vec<Row>,
    pub alfonsos: Vec<Row>,
    pub projects: Vec<Row>,
    pub sign_ins: Vec<Row>,
    /// Whether work at a limit waits for the person's card, with the
    /// person's change; none for a mode this app doesn't know. On Budgets
    /// the saved choice is the accepted settings', none while they aren't
    /// read.
    pub ask_first: Option<bool>,
    /// Whether the person holds a change to it.
    pub at_limit_changed: bool,
    /// Newest first; empty when no limit turned work away.
    pub reached: Vec<Crossing>,
    /// What only Budgets adds; none on the Settings page.
    pub budget: Option<Budget>,
}

/// A named section of rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Alfonsos,
    Projects,
    SignIns,
}

/// A data gap Budgets names once, where its notice sits. A gap is never a
/// zero or an empty list: what it covers is unknown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gap {
    /// The period's total couldn't be read, so it shows no amount, bar or
    /// reached claim. By that total.
    Total(Span),
    /// The listed computers' reports don't add up to this period's total.
    Breakdown(Span),
    /// An amount has no matching entry in the list of computers.
    UnlistedComputer(Span),
    /// A computer's amount or the whole breakdown couldn't be read.
    UnreadableBreakdown(Span),
    /// This computer can't be told apart from the others. At the head of the
    /// By computer section.
    Unclassified,
    /// Rows the section's map holds that couldn't be read, which are left
    /// out. At the start of that section.
    Skipped(Section, usize),
    /// The section's whole map couldn't be read, which is not a map with
    /// nothing in it. At the start of that section.
    Unreadable(Section),
}

/// Where a gap's notice sits on Budgets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GapPlace {
    /// Directly below the Overall card, by the totals.
    Totals,
    /// At the head of the By computer section.
    Computers,
    /// At the start of a named section.
    Section(Section),
}

/// The gaps' notices, said once each where [`GapPlace`] puts them. A
/// notice by the totals is led by the period it covers.
pub const TOTAL_UNREAD: &str = "This total couldn\u{2019}t be read.";
pub const BREAKDOWN_SUM: &str = "The amounts by computer don\u{2019}t add up to this total.";
pub const UNLISTED_AMOUNT: &str = "An amount couldn\u{2019}t be matched to a computer.";
pub const BREAKDOWN_UNREAD: &str = "The breakdown by computer couldn\u{2019}t be read.";
pub const UNCLASSIFIED: &str = "The report doesn\u{2019}t identify this computer.";
pub const LIST_UNREAD: &str = "This list couldn\u{2019}t be read.";
pub const ONE_SKIPPED: &str = "One entry couldn\u{2019}t be read.";
/// The lead of a notice by the totals that both periods share.
pub const BOTH_PERIODS: &str = "Today and this month";

impl Span {
    /// The column's name over the period: [`TODAY`] or [`THIS_MONTH`].
    pub fn column(self) -> &'static str {
        match self {
            Span::Day => TODAY,
            Span::Month => THIS_MONTH,
        }
    }

    fn other(self) -> Self {
        match self {
            Span::Day => Span::Month,
            Span::Month => Span::Day,
        }
    }
}

impl Gap {
    /// Where the gap's notice sits.
    pub fn place(self) -> GapPlace {
        match self {
            Gap::Total(_)
            | Gap::Breakdown(_)
            | Gap::UnlistedComputer(_)
            | Gap::UnreadableBreakdown(_) => GapPlace::Totals,
            Gap::Unclassified => GapPlace::Computers,
            Gap::Skipped(section, _) | Gap::Unreadable(section) => GapPlace::Section(section),
        }
    }

    /// The period a notice by the totals covers.
    fn period(self) -> Option<Span> {
        match self {
            Gap::Total(span)
            | Gap::Breakdown(span)
            | Gap::UnlistedComputer(span)
            | Gap::UnreadableBreakdown(span) => Some(span),
            Gap::Unclassified | Gap::Skipped(..) | Gap::Unreadable(_) => None,
        }
    }

    /// The same gap in `span`, for a gap by the totals.
    fn in_period(self, span: Span) -> Self {
        match self {
            Gap::Total(_) => Gap::Total(span),
            Gap::Breakdown(_) => Gap::Breakdown(span),
            Gap::UnlistedComputer(_) => Gap::UnlistedComputer(span),
            Gap::UnreadableBreakdown(_) => Gap::UnreadableBreakdown(span),
            other => other,
        }
    }

    /// The notice's words, without the period it covers.
    pub fn words(self) -> String {
        match self {
            Gap::Total(_) => TOTAL_UNREAD.into(),
            Gap::Breakdown(_) => BREAKDOWN_SUM.into(),
            Gap::UnlistedComputer(_) => UNLISTED_AMOUNT.into(),
            Gap::UnreadableBreakdown(_) => BREAKDOWN_UNREAD.into(),
            Gap::Unclassified => UNCLASSIFIED.into(),
            Gap::Skipped(_, 1) => ONE_SKIPPED.into(),
            Gap::Skipped(_, n) => format!("{n} entries couldn\u{2019}t be read."),
            Gap::Unreadable(_) => LIST_UNREAD.into(),
        }
    }
}

/// The two rules' saved choices, as the accepted settings hold them: each
/// word as written even when this app doesn't know it, none when none is
/// in effect.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rules {
    pub at_limit: Option<String>,
    pub when_unreachable: Option<String>,
}

/// What Budgets adds to the page.
#[derive(Clone, Debug, PartialEq)]
pub struct Budget {
    /// The day's and the month's: whether the period has ended and its new
    /// total hasn't come. Its whole column then waits: Overall and every
    /// named row show [`WAITING`], the computers' cells a dash, and it has
    /// no gap notice.
    pub waiting: (bool, bool),
    pub computers: Computers,
    /// In the order the page meets them: by the totals, at the head of By
    /// computer, then by section.
    pub gaps: Vec<Gap>,
    pub sync: Option<sync::Sync>,
    /// When the tracker's day resets, in the page's title.
    pub reset: Option<String>,
    /// The next time the page's words change with the clock alone: a
    /// period's reset or the sync notice's minute running out.
    pub changes_at: Option<i64>,
    /// Whether an edit can start, or why not, in words for the person.
    pub editing: Result<(), &'static str>,
    /// None while the accepted settings aren't read.
    pub rules: Option<Rules>,
}

impl Budget {
    /// The notices that sit at `place`, in the page's order, each gap once.
    /// A gap by the totals is led by its period's column name, and one both
    /// periods share is said once for both.
    pub fn notices(&self, place: GapPlace) -> Vec<String> {
        let mut said: Vec<Gap> = Vec::new();
        let mut notices = Vec::new();
        for &gap in &self.gaps {
            if gap.place() != place || said.contains(&gap) {
                continue;
            }
            said.push(gap);
            let words = gap.words();
            notices.push(match gap.period() {
                None => words,
                Some(span) => {
                    let other = gap.in_period(span.other());
                    let lead = if self.gaps.contains(&other) {
                        said.push(other);
                        BOTH_PERIODS
                    } else {
                        span.column()
                    };
                    format!("{lead} \u{b7} {words}")
                }
            });
        }
        notices
    }
}

impl Shown {
    pub fn waiting_for_totals(&self) -> bool {
        self.rows().any(|row| row.day.waiting || row.month.waiting)
            || self.budget.as_ref().is_some_and(|budget| {
                budget.computers.section
                    && budget.computers.rows.iter().any(|machine| {
                        matches!(machine.day, computers::Amount::Waiting)
                            || matches!(machine.month, computers::Amount::Waiting)
                    })
            })
    }

    /// Every row, in the order the page draws them: one list the keyboard
    /// moves through.
    pub fn rows(&self) -> impl Iterator<Item = &Row> {
        self.overall
            .iter()
            .chain(&self.alfonsos)
            .chain(&self.projects)
            .chain(&self.sign_ins)
    }
}

/// What the page is.
#[derive(Clone, Debug, PartialEq)]
pub enum Page {
    /// The Spending Tracker hasn't answered yet: no list is shown before
    /// it has.
    Reading,
    /// It can't be reached, or has no spend limits, or refused.
    Unread(Unread),
    Shown(Box<Shown>),
}

impl Page {
    /// The sentence the page shows in place of its rows, when it can't
    /// show them.
    pub fn notice(&self) -> Option<&str> {
        match self {
            Self::Unread(Unread::NotRunning) => Some(NOT_RUNNING),
            Self::Unread(Unread::TooOld) => Some(TOO_OLD),
            Self::Unread(Unread::Refused(why)) => Some(why),
            Self::Unread(Unread::Damaged(_)) => Some("The data of Spending Tracker is damaged."),
            Self::Reading | Self::Shown(_) => None,
        }
    }
}

/// What the page is made from.
pub struct Inputs<'a> {
    pub read: Option<&'a Result<wire::Read, Unread>>,
    /// Every event read so far, oldest first.
    pub events: &'a [Event],
    /// The fleet on this computer, in the rail's order.
    pub agents: &'a [Named],
    /// Every Fonso, also the archived and those on another computer, to name
    /// one the status lists: it lists whoever spent this month, anywhere.
    pub every_agent: &'a [Named],
    pub projects: &'a [Named],
    /// The vault's sign-ins that charge per use.
    pub sign_ins: &'a [Named],
    /// Every sign-in the vault has, to name one the status lists.
    pub every_sign_in: &'a [Named],
    /// The changes the person holds and hasn't saved, to the Spending
    /// Tracker's user settings.
    pub held: &'a [Edit],
    /// The approval cards waiting on the person, by id.
    pub open_cards: &'a dyn Fn(&str) -> bool,
    pub now: i64,
    pub zone: Zone,
}

/// The limits a held change gives a row, if the person holds one.
fn held_limits(held: &[Edit], scope: &Scope) -> Option<Option<(Option<u64>, Option<u64>)>> {
    let path = settings::object(scope);
    let edit = held
        .iter()
        .rev()
        .find(|edit| edit.module_id == settings::MODULE && edit.path == path)?;
    Some(match &edit.action {
        EditAction::Set(value) => Some(settings::limits_of(value)),
        EditAction::Remove => None,
    })
}

/// Whether the person holds a change to a row, or inside it.
fn changed(held: &[Edit], scope: &Scope) -> bool {
    let path = settings::object(scope);
    held.iter().any(|edit| {
        edit.module_id == settings::MODULE
            && (edit.path == path || edit.path.starts_with(&format!("{path}/")))
    })
}

fn limit_cents(nanos: Option<u64>) -> Option<u64> {
    nanos.map(money::cents)
}

fn cell(period: Option<&wire::Period>, limit: Option<u64>) -> Cell {
    let spent = period.map_or(0, |period| money::cents(period.counted_nanos()));
    // The service's `reached` stays true after an earlier refusal, even if
    // the money set aside at that time is now available. Use the same total
    // as the bar, before rounding, and only for the limit still in force.
    let reached = period.is_some_and(|p| {
        p.limit_nanos
            .is_some_and(|cap| Some(money::cents(cap)) == limit && p.counted_nanos() >= cap)
    });
    Cell {
        paid_extras: period.and_then(|period| period.paid_extras),
        ..counted(spent, limit, reached)
    }
}

fn counted(spent: u64, limit: Option<u64>, reached: bool) -> Cell {
    let bar = limit.map(|limit| {
        let part = if limit == 0 {
            1.
        } else {
            (spent as f32 / limit as f32).min(1.)
        };
        let tone = if reached {
            Tone::Reached
        } else if part >= 0.8 {
            Tone::Near
        } else {
            Tone::Room
        };
        Bar { part, tone }
    });
    Cell {
        spent: Spent::Cents(spent),
        paid_extras: None,
        limit,
        reached,
        bar,
        waiting: false,
    }
}

fn mark(day: &Cell, month: &Cell, ask_first: bool) -> Option<Mark> {
    (day.reached || month.reached).then_some(if ask_first {
        Mark::AsksFirst
    } else {
        Mark::AtItsLimit
    })
}

/// Which page the rows are for.
#[derive(Clone, Copy)]
enum Mode<'a> {
    /// The Spending page in Settings: an open row starts from the limits
    /// the status reports, and a row shows the person's held change as its
    /// limits.
    Settings,
    /// Budgets in Analytics: an open row starts from the accepted settings,
    /// and a row shows the limits, bars and marks the status says are in
    /// force, whatever change the person holds.
    Budgets {
        base: Base<'a>,
        /// The day's and the month's: whether the period has ended and its
        /// new total hasn't come.
        waiting: (bool, bool),
    },
}

struct Build<'a> {
    held: &'a [Edit],
    mode: Mode<'a>,
    ask_first: bool,
    /// The default for every Alfonso an open row starts from, with the
    /// person's change.
    default: (Option<u64>, Option<u64>),
    /// The default for every Alfonso the status says is in force.
    status_default: (Option<u64>, Option<u64>),
    any_set: bool,
}

impl Build<'_> {
    /// The limits an open row starts from, before the person's change:
    /// `listed`, the status's, on Settings; the accepted settings' on
    /// Budgets, which are empty while they aren't read.
    fn saved(
        &self,
        scope: &Scope,
        listed: (Option<u64>, Option<u64>),
    ) -> (Option<u64>, Option<u64>) {
        match self.mode {
            Mode::Settings => listed,
            Mode::Budgets { base, .. } => base.limits(scope).unwrap_or_default(),
        }
    }

    fn waiting(&self) -> (bool, bool) {
        match self.mode {
            Mode::Settings => (false, false),
            Mode::Budgets { waiting, .. } => waiting,
        }
    }

    /// `listed` holds the limits the status reports for the row.
    fn row(
        &self,
        scope: Scope,
        named: &Named,
        periods: [Option<&wire::Period>; 2],
        listed: (Option<u64>, Option<u64>),
    ) -> Row {
        let saved = self.saved(&scope, listed);
        let fields = match held_limits(self.held, &scope) {
            Some(Some(limits)) => limits,
            Some(None) => (None, None),
            None => saved,
        };
        let limits = match self.mode {
            Mode::Settings => fields,
            Mode::Budgets { .. } => listed,
        };
        let period_cell = |period, limit, waiting| match (&scope, period) {
            (Scope::EveryAlfonso, _) => Cell {
                spent: Spent::LimitOnly,
                paid_extras: None,
                limit,
                reached: false,
                bar: None,
                waiting: false,
            },
            _ if waiting => Cell::waiting(limit),
            (Scope::Overall, None) => Cell {
                spent: Spent::Unavailable,
                paid_extras: None,
                limit: None,
                reached: false,
                bar: None,
                waiting: false,
            },
            _ => cell(period, limit),
        };
        let waiting = self.waiting();
        let day = period_cell(periods[0], limits.0, waiting.0);
        let month = period_cell(periods[1], limits.1, waiting.1);
        Row {
            mark: mark(&day, &month, self.ask_first),
            day,
            month,
            changed: changed(self.held, &scope),
            saved,
            fields,
            inherits: None,
            own: false,
            saved_own: false,
            name: named.name.clone(),
            about: named.about.clone(),
            without: None,
            provider: named.provider.clone(),
            scope,
        }
    }

    /// An Alfonso's row. Each period is its own limit where it has one
    /// (the Spending Tracker's `override`, even when it equals the default)
    /// and otherwise the limit for every Alfonso, so a period left to the
    /// default follows a change to the default whatever the other period
    /// holds.
    fn alfonso(&self, named: &Named, listed: Option<&wire::Row>) -> Row {
        let scope = Scope::Alfonso(named.id.clone());
        let own_of = |period: &wire::Period| {
            if period.source.as_deref() == Some("override") {
                limit_cents(period.limit_nanos)
            } else {
                None
            }
        };
        let reported = listed.map_or((None, None), |row| (own_of(&row.day), own_of(&row.month)));
        let saved = self.saved(&scope, reported);
        let fields = match held_limits(self.held, &scope) {
            Some(Some(limits)) => limits,
            Some(None) => (None, None),
            None => saved,
        };
        let limits = match self.mode {
            Mode::Settings => (fields.0.or(self.default.0), fields.1.or(self.default.1)),
            // An Alfonso the status doesn't list takes the default in force.
            Mode::Budgets { .. } => listed.map_or(self.status_default, |row| {
                (
                    limit_cents(row.day.limit_nanos),
                    limit_cents(row.month.limit_nanos),
                )
            }),
        };
        let own = fields.0.is_some() || fields.1.is_some();
        let about = self.any_set.then(|| {
            match (self.mode, own) {
                (Mode::Settings, true) => "Its own limits",
                (Mode::Settings, false) => "Uses the limit for every Fonso",
                (Mode::Budgets { .. }, true) => OWN_BUDGET,
                (Mode::Budgets { .. }, false) => USES_DEFAULT,
            }
            .to_owned()
        });
        let period_cell = |period, limit, waiting| {
            if waiting {
                Cell::waiting(limit)
            } else {
                cell(period, limit)
            }
        };
        let waiting = self.waiting();
        let day = period_cell(listed.map(|row| &row.day), limits.0, waiting.0);
        let month = period_cell(listed.map(|row| &row.month), limits.1, waiting.1);
        Row {
            mark: mark(&day, &month, self.ask_first),
            day,
            month,
            changed: changed(self.held, &scope),
            saved,
            fields,
            inherits: Some(self.default),
            own,
            saved_own: saved.0.is_some() || saved.1.is_some(),
            name: named.name.clone(),
            about,
            without: None,
            provider: None,
            scope,
        }
    }
}

fn periods(listed: Option<&wire::Row>) -> [Option<&wire::Period>; 2] {
    [listed.map(|row| &row.day), listed.map(|row| &row.month)]
}

fn listed_limits([day, month]: [Option<&wire::Period>; 2]) -> (Option<u64>, Option<u64>) {
    let limit = |p: &wire::Period| limit_cents(p.limit_nanos);
    (day.and_then(limit), month.and_then(limit))
}

/// Whether any limit is set anywhere, as saved.
fn any_set(status: &Status) -> bool {
    let set = |row: &wire::Row| row.day.limit_nanos.is_some() || row.month.limit_nanos.is_some();
    [&status.overall.day, &status.overall.month]
        .into_iter()
        .flatten()
        .any(|period| period.limit_nanos.is_some())
        || status.alfonso_default.day_nanos.is_some()
        || status.alfonso_default.month_nanos.is_some()
        || [&status.alfonso, &status.project, &status.sign_in]
            .into_iter()
            .flatten()
            .flat_map(BTreeMap::values)
            .any(set)
}

/// The rows for things the page names, then any the status lists that the
/// page can't name, so no limit or spend goes unshown.
fn named_rows(
    named: &[Named],
    listed: Option<&BTreeMap<String, wire::Row>>,
    skipped: &BTreeSet<String>,
    also: &[Named],
    unnamed: &str,
    mut row: impl FnMut(&Named, Option<&wire::Row>) -> Row,
) -> Vec<Row> {
    // Only a readable map can establish that a name was not listed.
    let Some(listed) = listed else {
        return Vec::new();
    };
    let mut rows: Vec<Row> = named
        .iter()
        .filter(|named| !skipped.contains(&named.id))
        .map(|named| row(named, listed.get(&named.id)))
        .collect();
    for (id, data) in listed {
        if named.iter().any(|named| named.id == *id) {
            continue;
        }
        let shown = also
            .iter()
            .find(|named| named.id == *id)
            .cloned()
            .unwrap_or_else(|| Named {
                id: id.clone(),
                name: unnamed.into(),
                about: None,
                provider: None,
            });
        rows.push(row(&shown, Some(data)));
    }
    rows
}

fn held_line(status: &Status) -> Option<String> {
    let held = money::cents(status.overall.day.as_ref()?.held_nanos);
    (held > 0).then(|| {
        format!(
            "{} of today\u{2019}s amount is held back for work that is running or just ended. \
             It is counted until the real cost is known.",
            money::dollars(held)
        )
    })
}

fn unpriced_line(status: &Status) -> Option<String> {
    // This local count covers all keys, not just paid credit. It can overlap
    // the count for a shared budget, but the two are never additive.
    let calls = match status.unpriced_calls {
        0 => return None,
        1 => "1 call has".to_owned(),
        n => format!("{n} calls have"),
    };
    Some(format!(
        "On this computer this month, {calls} no reserved amount and no full cost in USD. Actual spending may be higher."
    ))
}

/// One crossing in words: who reached which limit, when, and what came of
/// it.
fn crossing(inputs: &Inputs<'_>, event: &Event) -> Crossing {
    let limit = &event.limit;
    let period = match limit.period.as_str() {
        "day" => Some("daily"),
        "month" => Some("monthly"),
        _ => None,
    };
    let name_in = |list: &[Named]| {
        limit
            .id
            .as_deref()
            .and_then(|id| list.iter().find(|named| named.id == id))
            .map(|named| named.name.clone())
    };
    let amount = money::of_nanos(limit.limit_nanos);
    let what = match (limit.scope.as_str(), period) {
        ("overall", Some(period)) if limit.spent_nanos < limit.limit_nanos => {
            format!(
                "A request would have exceeded the {period} limit of {amount} for all paid usage."
            )
        }
        ("overall", Some(period)) => {
            format!("All paid usage reached the {period} limit of {amount}.")
        }
        (scope, Some(period)) => {
            let who = match scope {
                "alfonso" => name_in(inputs.every_agent).unwrap_or_else(|| "A Fonso".into()),
                "project" => name_in(inputs.projects).unwrap_or_else(|| "A project".into()),
                "sign_in" => name_in(inputs.every_sign_in).unwrap_or_else(|| "A sign-in".into()),
                _ => String::new(),
            };
            if who.is_empty() {
                "A spending limit was reached.".into()
            } else if limit.spent_nanos < limit.limit_nanos {
                format!("{who} would have exceeded its {period} limit of {amount}.")
            } else {
                format!("{who} reached its {period} limit of {amount}.")
            }
        }
        _ => "A spending limit was reached.".into(),
    };
    let open = event
        .card_id
        .as_deref()
        .filter(|id| event.decision == "pending" && (inputs.open_cards)(id));
    let outcome = match (event.decision.as_str(), open) {
        ("pending", Some(_)) => "Waiting for your answer",
        ("pending", None) => "You were asked first",
        _ => "Refused",
    };
    Crossing {
        what,
        when: format!(
            "{} \u{b7} {outcome}",
            crate::times::when(event.at_ms, inputs.now, inputs.zone)
        ),
        card: open.map(str::to_owned),
    }
}

/// What only Budgets adds to the page's inputs.
#[derive(Clone, Copy, Debug)]
pub struct BudgetInputs<'a> {
    /// This computer's accepted Spending Tracker settings, which an edit
    /// starts from.
    pub base: Base<'a>,
    /// The viewer's time zone, such as `Europe/Madrid`, as returned by
    /// `analytics::spend::zone()`. Only a matching zone can show local resets.
    pub viewer_zone: &'a str,
    /// What each computer is called, by its machine id.
    pub computers: &'a Machines<'a>,
}

/// The Spending page in Settings, from what the Spending Tracker said and
/// the person holds.
pub fn page(inputs: &Inputs<'_>) -> Page {
    build(inputs, None)
}

/// Budgets in Analytics: the same rows, with the limits the status says
/// are in force beside live spend, an open row starting from the accepted
/// settings, and what the computers reported.
pub fn budgets(inputs: &Inputs<'_>, budget: &BudgetInputs<'_>) -> Page {
    build(inputs, Some(budget))
}

fn ask_of(word: &str) -> Option<bool> {
    match word {
        "refuse" => Some(false),
        "card" => Some(true),
        _ => None,
    }
}

/// When a period ends: the overall total's reset, or where that can't be
/// read, the earliest one a named row gives. The whole column follows it.
fn resets_at(status: &Status, span: Span) -> Option<i64> {
    let pick = |row: &wire::Row| match span {
        Span::Day => row.day.resets_at_ms,
        Span::Month => row.month.resets_at_ms,
    };
    let overall = match span {
        Span::Day => status.overall.day.as_ref(),
        Span::Month => status.overall.month.as_ref(),
    };
    overall.and_then(|period| period.resets_at_ms).or_else(|| {
        [&status.alfonso, &status.project, &status.sign_in]
            .into_iter()
            .flatten()
            .flat_map(BTreeMap::values)
            .filter_map(pick)
            .min()
    })
}

/// The day and month resets of the media allowances the status reports,
/// passed or not. A one-off amount never resets.
fn media_resets(status: &Status) -> impl Iterator<Item = i64> + '_ {
    let rules = match &status.media {
        wire::Sent::Read(listed) => listed.items.as_slice(),
        wire::Sent::Absent | wire::Sent::Unreadable => &[],
    };
    rules.iter().filter_map(|rule| match &rule.mode {
        wire::RuleMode::Limit(allowance) => allowance.resets_at_ms,
        wire::RuleMode::Ask => None,
    })
}

/// The latest day or month reset in `status` that has passed at `now`:
/// that period's total has ended, and the next reply should start a new
/// one. A media allowance's reset counts too. None while every period is
/// current, or no reset is known.
pub fn ended_reset(status: &Status, now: i64) -> Option<i64> {
    [Span::Day, Span::Month]
        .into_iter()
        .filter_map(|span| resets_at(status, span))
        .chain(media_resets(status))
        .filter(|&ms| ms <= now)
        .max()
}

/// The next time Budgets' words change with the clock alone, as
/// [`Budget::changes_at`] says, without building the page: a period's
/// reset, a media allowance's reset, or the sync notice's minute running
/// out.
pub fn changes_at(status: &Status, base: Base<'_>, now: i64) -> Option<i64> {
    let (_, sync_changes) = sync::sync(&status.fleet, base, now);
    [Span::Day, Span::Month]
        .into_iter()
        .filter_map(|span| resets_at(status, span))
        .chain(media_resets(status))
        .filter(|&ms| ms > now)
        .chain(sync_changes)
        .min()
}
fn build(inputs: &Inputs<'_>, budget: Option<&BudgetInputs<'_>>) -> Page {
    let read = match inputs.read {
        None => return Page::Reading,
        Some(Err(why)) => return Page::Unread(why.clone()),
        Some(Ok(read)) => read,
    };
    let status = &read.status;
    let mode = match budget {
        None => Mode::Settings,
        Some(budget) => Mode::Budgets {
            base: budget.base,
            waiting: (
                resets_at(status, Span::Day).is_some_and(|ms| ms <= inputs.now),
                resets_at(status, Span::Month).is_some_and(|ms| ms <= inputs.now),
            ),
        },
    };
    let saved_ask = match &status.at_limit {
        AtLimit::Refuse => Some(false),
        AtLimit::Card => Some(true),
        AtLimit::Other(_) => None,
    };
    let at_limit_edit = inputs
        .held
        .iter()
        .rev()
        .find(|edit| edit.module_id == settings::MODULE && edit.path == settings::AT_LIMIT);
    let ask_first = match at_limit_edit.map(|edit| &edit.action) {
        Some(EditAction::Set(value)) => Some(value.as_str() == Some("card")),
        Some(EditAction::Remove) => Some(false),
        None => match mode {
            Mode::Settings => saved_ask,
            Mode::Budgets { base, .. } => base.word(settings::AT_LIMIT).flatten().and_then(ask_of),
        },
    };
    let saved_default = (
        limit_cents(status.alfonso_default.day_nanos),
        limit_cents(status.alfonso_default.month_nanos),
    );
    let default = match held_limits(inputs.held, &Scope::EveryAlfonso) {
        Some(Some(limits)) => limits,
        Some(None) => (None, None),
        None => match mode {
            Mode::Settings => saved_default,
            Mode::Budgets { base, .. } => base.limits(&Scope::EveryAlfonso).unwrap_or_default(),
        },
    };
    let any = any_set(status);
    let build = Build {
        held: inputs.held,
        mode,
        ask_first: saved_ask == Some(true),
        default,
        status_default: saved_default,
        any_set: any,
    };
    let totals = [status.overall.day.as_ref(), status.overall.month.as_ref()];
    let overall = build.row(
        Scope::Overall,
        &Named {
            id: String::new(),
            name: "All paid usage".into(),
            about: Some("Every Fonso, project and sign-in together".into()),
            provider: None,
        },
        totals,
        listed_limits(totals),
    );
    let every = build.row(
        Scope::EveryAlfonso,
        &Named {
            id: String::new(),
            name: "Every Fonso".into(),
            about: Some("For a Fonso with no limit of its own".into()),
            provider: None,
        },
        [None, None],
        saved_default,
    );
    let mut alfonsos = vec![every];
    alfonsos.extend(named_rows(
        inputs.agents,
        status.alfonso.as_ref(),
        &status.skipped.alfonso,
        inputs.every_agent,
        "Another Fonso",
        |named, listed| build.alfonso(named, listed),
    ));
    let projects = named_rows(
        inputs.projects,
        status.project.as_ref(),
        &status.skipped.project,
        &[],
        "Another project",
        |named, listed| {
            let pair = periods(listed);
            build.row(
                Scope::Project(named.id.clone()),
                named,
                pair,
                listed_limits(pair),
            )
        },
    );
    let sign_ins = named_rows(
        inputs.sign_ins,
        status.sign_in.as_ref(),
        &status.skipped.sign_in,
        inputs.every_sign_in,
        "Another sign-in",
        |named, listed| {
            let pair = periods(listed);
            build.row(
                Scope::SignIn(named.id.clone()),
                named,
                pair,
                listed_limits(pair),
            )
        },
    );
    let reached = if any {
        inputs
            .events
            .iter()
            .rev()
            .map(|event| crossing(inputs, event))
            .collect()
    } else {
        Vec::new()
    };
    let waiting = build.waiting();
    let budget = budget.map(|budget| extras(status, budget, waiting, inputs.now));
    let mut overall = overall;
    if let Some(budget) = &budget {
        overall.about = budget.computers.coverage().map(str::to_owned);
        // Without a total there is nothing it could be missing from.
        overall.without = totals
            .iter()
            .any(Option::is_some)
            .then(|| budget.computers.without_words())
            .flatten();
        alfonsos[0].about = Some(EVERY_ALFONSO_ABOUT.to_owned());
    }
    Page::Shown(Box::new(Shown {
        none_set: !any
            && status.skipped.is_empty()
            && status.overall.day.is_some()
            && status.overall.month.is_some()
            && status.alfonso.is_some()
            && status.project.is_some()
            && status.sign_in.is_some(),
        // An ended day's held money is no longer today's.
        held: held_line(status).filter(|_| !waiting.0),
        unpriced: unpriced_line(status),
        overall: vec![overall],
        alfonsos,
        projects,
        sign_ins,
        at_limit_changed: at_limit_edit.is_some(),
        ask_first,
        reached,
        budget,
    }))
}

/// What Budgets adds once the rows are built.
fn extras(status: &Status, budget: &BudgetInputs<'_>, waiting: (bool, bool), now: i64) -> Budget {
    let mut gaps = Vec::new();
    for (span, total, waiting) in [
        (Span::Day, &status.overall.day, waiting.0),
        (Span::Month, &status.overall.month, waiting.1),
    ] {
        if total.is_none() && !waiting {
            gaps.push(Gap::Total(span));
        }
    }
    let computers = computers::computers(status, budget.computers, waiting, &mut gaps);
    for (section, map, skipped) in [
        (Section::Alfonsos, &status.alfonso, &status.skipped.alfonso),
        (Section::Projects, &status.project, &status.skipped.project),
        (Section::SignIns, &status.sign_in, &status.skipped.sign_in),
    ] {
        if map.is_none() {
            gaps.push(Gap::Unreadable(section));
        } else if !skipped.is_empty() {
            gaps.push(Gap::Skipped(section, skipped.len()));
        }
    }
    let (sync, _) = sync::sync(&status.fleet, budget.base, now);
    let base = budget.base;
    Budget {
        waiting,
        computers,
        gaps,
        sync,
        reset: sync::reset_note(status, budget.viewer_zone),
        changes_at: changes_at(status, base, now),
        editing: base.editing(),
        rules: base.word(settings::AT_LIMIT).map(|at_limit| Rules {
            at_limit: at_limit.map(str::to_owned),
            when_unreachable: base
                .word(settings::WHEN_UNREACHABLE)
                .flatten()
                .map(str::to_owned),
        }),
    }
}

/// What a row's change becomes in the settings once the person closes it
/// with `typed` limits: `None` when it keeps the limits as saved, so any
/// change held for the row is dropped. Only the amounts typed are written:
/// for an Alfonso an empty field leaves that period to the default, and
/// both empty take the row's object out, so both follow the default.
pub fn row_change(row: &Row, typed: (Option<u64>, Option<u64>)) -> Option<EditAction> {
    (typed != row.saved).then(|| settings::action(typed.0, typed.1))
}

/// A limit field's spoken name: the period's label and, on an Alfonso's
/// row, what the period takes while the field is empty.
pub fn field_label(label: &str, inherits: Option<Option<u64>>) -> String {
    match inherits {
        None => label.to_owned(),
        Some(limit) => format!(
            "{label}. Empty uses the limit for every Fonso: {}.",
            limit.map_or_else(|| "no limit".to_owned(), money::dollars)
        ),
    }
}

/// Both the budget picker and an open allowance check exclude Alfonsos
/// last reported as archived or living on another computer.
pub fn can_budget_here(agent: &crate::model::Agent) -> bool {
    !agent
        .place
        .as_ref()
        .is_some_and(|place| matches!(place.status.as_str(), "held_elsewhere" | "archived"))
}

/// Every project as the page names it, with its workspace under the name.
pub fn projects(listing: &crate::wire::projects::Listing) -> Vec<Named> {
    let workspaces = listing.workspaces.as_deref().unwrap_or_default();
    listing
        .projects
        .as_deref()
        .unwrap_or_default()
        .iter()
        .filter_map(|project| {
            let id = project.id()?;
            let workspace = project.workspace_id.as_deref().and_then(|id| {
                workspaces
                    .iter()
                    .find(|workspace| workspace.workspace_id.as_deref() == Some(id))
            });
            Some(Named {
                id: id.to_owned(),
                name: project.name.clone(),
                about: workspace.map(|workspace| workspace.name.clone()),
                provider: None,
            })
        })
        .collect()
}

/// The vault's sign-ins as the page names them: those that charge per use
/// (keys and gateways), and every one, to name one the Spending Tracker
/// lists.
pub fn sign_ins(list: &[crate::wire::connectors::Connector]) -> (Vec<Named>, Vec<Named>) {
    use crate::wire::connectors::Kind;
    let named = |row: &crate::wire::connectors::Connector| {
        let kind = match (row.kind, &row.gateway) {
            (Kind::ApiKey, Some(_)) => Some("AI gateway"),
            (Kind::ApiKey, None) => Some("API key"),
            (Kind::Account, _) => Some("Sign-in"),
            (Kind::Unknown, _) => None,
        };
        let label = row
            .label
            .as_deref()
            .map(str::trim)
            .filter(|label| !label.is_empty());
        let about = match (kind, label) {
            (Some(kind), Some(label)) => Some(format!("{kind} \u{b7} {label}")),
            (Some(kind), None) => Some(kind.to_owned()),
            (None, label) => label.map(str::to_owned),
        };
        Named {
            id: row.id.clone(),
            name: row
                .gateway
                .as_ref()
                .map_or_else(|| row.name.clone(), |gateway| gateway.name.clone()),
            about,
            provider: row
                .fusiform_provider_id
                .clone()
                .or_else(|| row.provider.clone()),
        }
    };
    let every: Vec<Named> = list.iter().map(named).collect();
    let paid = list
        .iter()
        .filter(|row| row.kind == Kind::ApiKey)
        .map(named)
        .collect();
    (paid, every)
}

/// Whether `error`, from approving a settings change, says the person
/// didn't confirm this computer's check.
pub fn declined(error: &subc_client_rs::CallError) -> bool {
    matches!(
        error,
        subc_client_rs::CallError::Module(refusal) if matches!(
            refusal.code.as_str(),
            "approval_declined"
                | "operator_declined"
                | "operator_confirmation_declined"
                | "confirmation_declined"
        )
    )
}
