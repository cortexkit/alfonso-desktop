//! Local calendar spans and the date picker's draft, independent of the window.

use chrono::{
    DateTime, Datelike, Days, LocalResult, Months, NaiveDate, NaiveDateTime, TimeDelta, TimeZone,
};

use crate::wire::analytics::Grain;

pub const MAX_DAYS: u64 = 366;

/// A moving quick span or an inclusive pair of fixed local dates.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Span {
    Today,
    #[default]
    Week,
    Month,
    Quarter,
    Yesterday,
    ThisMonth,
    LastMonth,
    Custom {
        #[serde(with = "saved_day")]
        first: NaiveDate,
        #[serde(with = "saved_day")]
        last: NaiveDate,
    },
}

mod saved_day {
    use chrono::NaiveDate;
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    pub(super) fn serialize<S: Serializer>(day: &NaiveDate, out: S) -> Result<S::Ok, S::Error> {
        out.collect_str(day)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(input: D) -> Result<NaiveDate, D::Error> {
        String::deserialize(input)?
            .parse()
            .map_err(D::Error::custom)
    }
}

impl Span {
    /// Four time spans for a compact range control.
    pub const ALL: [Self; 4] = [Self::Today, Self::Week, Self::Month, Self::Quarter];
    pub const QUICK: [Self; 7] = [
        Self::Today,
        Self::Yesterday,
        Self::Week,
        Self::Month,
        Self::Quarter,
        Self::ThisMonth,
        Self::LastMonth,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Week => "7 days",
            Self::Month => "30 days",
            Self::Quarter => "90 days",
            other => other.quick_name().unwrap_or_default(),
        }
    }

    pub fn quick_name(self) -> Option<&'static str> {
        Some(match self {
            Self::Today => "Today",
            Self::Yesterday => "Yesterday",
            Self::Week => "Last 7 days",
            Self::Month => "Last 30 days",
            Self::Quarter => "Last 90 days",
            Self::ThisMonth => "This month",
            Self::LastMonth => "Last month",
            Self::Custom { .. } => return None,
        })
    }

    pub fn dates(self, today: NaiveDate) -> Dates {
        let back = |count| {
            today
                .checked_sub_days(Days::new(count))
                .unwrap_or(NaiveDate::MIN)
        };
        let (first, last) = match self {
            Self::Today => (today, today),
            Self::Yesterday => (back(1), back(1)),
            Self::Week => (back(6), today),
            Self::Month => (back(29), today),
            Self::Quarter => (back(89), today),
            Self::ThisMonth => (month(today), today),
            Self::LastMonth => {
                let last = month(today).pred_opt().unwrap_or(NaiveDate::MIN);
                (month(last), last)
            }
            Self::Custom { first, last } => (first, last),
        };
        Dates::ordered(first, last)
    }

    pub fn days(self, today: NaiveDate) -> u64 {
        self.dates(today).day_count()
    }

    /// Quota buckets are widened to UTC hours by Astrocyte. Even a 30-day
    /// window with a clock change fits inside the 744-hour cap after widening.
    pub fn grain(self, today: NaiveDate) -> Grain {
        if self.days(today) <= 30 {
            Grain::Hour
        } else {
            Grain::Day
        }
    }

    /// Bounds include the start and exclude the end: the midnight following
    /// the last day, or the current instant when the last day is today.
    pub fn bounds<Tz: TimeZone>(self, now: DateTime<Tz>) -> (i64, i64) {
        let dates = self.dates(now.date_naive());
        let zone = now.timezone();
        let start = midnight(&zone, dates.first).unwrap_or(now.timestamp_millis());
        let end = if dates.last == now.date_naive() {
            now.timestamp_millis()
        } else {
            dates
                .last
                .succ_opt()
                .and_then(|day| midnight(&zone, day))
                .unwrap_or(now.timestamp_millis())
        };
        (start, end)
    }

    /// Same number of local days immediately before the span, through the
    /// same local time on its last day if today is still in progress.
    pub fn previous_bounds<Tz: TimeZone>(self, now: DateTime<Tz>) -> (i64, i64) {
        let dates = self.dates(now.date_naive());
        let previous = dates.previous();
        let zone = now.timezone();
        let start = midnight(&zone, previous.first).unwrap_or(now.timestamp_millis());
        let end = if dates.last == now.date_naive() {
            first_instant(&zone, previous.last.and_time(now.time())).map(|at| at.timestamp_millis())
        } else {
            midnight(&zone, dates.first)
        };
        (start, end.unwrap_or(now.timestamp_millis()))
    }

    pub fn button_dates(self, today: NaiveDate) -> String {
        let dates = self.dates(today);
        dates.words(
            matches!(self, Self::Custom { .. })
                || dates.first.year() != today.year()
                || dates.last.year() != today.year(),
        )
    }

    /// What the date button says for the span: its quick name, if it has
    /// one, before its dates.
    pub fn button_words(self, today: NaiveDate) -> String {
        let dates = self.button_dates(today);
        match self.quick_name() {
            Some(name) => format!("{name} {dates}"),
            None => dates,
        }
    }

    /// The span one of the arrows beside the date button moves to: as many
    /// days as this one, just before or just after it. A calendar month
    /// moves by a whole month instead. None when it may not move that way:
    /// later once it ends today, earlier once it starts on the first
    /// recorded day. A move later that would pass today ends today and
    /// keeps its length; a move earlier that would pass the first recorded
    /// day starts on it.
    ///
    /// The span moved to is named as the picker names it: dates that are
    /// today's, yesterday's, the last 7, 30 or 90 days', this month's or
    /// last month's become that quick span, which then moves with the clock
    /// as one picked from the list does.
    pub fn stepped(self, step: Step, limits: Limits) -> Option<Span> {
        let today = limits.today;
        let dates = self.dates(today);
        // Only a first recorded day that is known holds the span back, as
        // it holds back the picker's days.
        let floor = limits.earliest.map(|_| limits.minimum());
        match step {
            Step::Later if dates.last >= today => return None,
            Step::Earlier if floor.is_some_and(|floor| dates.first <= floor) => return None,
            _ => {}
        }
        if let Some(first) = self.month_start(today) {
            // A month keeps whole months, apart from this one, which ends
            // today. One before the first recorded day stays whole too: its
            // earlier days are only empty.
            let first = shift_month_checked(first, step == Step::Later)?;
            let last = shift_month_checked(first, true)?.pred_opt()?.min(today);
            return Some(named(Dates { first, last }, today, true));
        }
        let count = dates.day_count();
        let (length, rest) = (Days::new(count), Days::new(count - 1));
        let moved = match step {
            Step::Later => {
                let last = dates.last.checked_add_days(length)?.min(today);
                Dates {
                    first: last.checked_sub_days(rest)?,
                    last,
                }
            }
            Step::Earlier => {
                let first = dates.first.checked_sub_days(length)?;
                let first = floor.map_or(first, |floor| first.max(floor));
                Dates {
                    first,
                    last: first.checked_add_days(rest)?,
                }
            }
        };
        Some(named(moved, today, false))
    }

    /// The first day of the calendar month this span is, when it moves a
    /// month at a time: this month (though it has not ended), last month,
    /// and picked dates that are exactly one whole month. The last 30 days
    /// move by 30 days even on a day they happen to be a whole month.
    fn month_start(self, today: NaiveDate) -> Option<NaiveDate> {
        let dates = self.dates(today);
        match self {
            Self::ThisMonth | Self::LastMonth => Some(dates.first),
            Self::Custom { .. } => (dates.first.day() == 1
                && shift_month_checked(dates.first, true).and_then(|next| next.pred_opt())
                    == Some(dates.last))
            .then_some(dates.first),
            _ => None,
        }
    }
}

/// Which way an arrow beside the date button moves the span.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Earlier,
    Later,
}

impl Step {
    /// The way the arrow on the date button's left moves the span; the
    /// arrow on its right moves it the other way. Later is on the left, as
    /// in a list with its newest day first. Set it to `Earlier` to put the
    /// earlier days on the left, as a calendar does.
    pub const LEFT: Self = Self::Later;

    pub fn other(self) -> Self {
        match self {
            Self::Earlier => Self::Later,
            Self::Later => Self::Earlier,
        }
    }

    /// The arrow's name, as a screen reader says it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Earlier => "Earlier",
            Self::Later => "Later",
        }
    }
}

/// The span the picker shows for `dates`: the quick span whose dates they
/// are, or the dates themselves. Some days two quick spans share their
/// dates (on the 7th, this month is also the last 7 days); then a step of
/// a month keeps a month's name, and a step of days takes the one the
/// picker lists first.
fn named(dates: Dates, today: NaiveDate, by_month: bool) -> Span {
    let months: &[Span] = if by_month {
        &[Span::ThisMonth, Span::LastMonth]
    } else {
        &[]
    };
    months
        .iter()
        .chain(&Span::QUICK)
        .copied()
        .find(|span| span.dates(today) == dates)
        .unwrap_or_else(|| dates.span())
}

/// A skipped midnight starts at the first time that exists; a repeated
/// midnight starts at its earlier instant. Most dates resolve on the first try.
pub(super) fn midnight<Tz: TimeZone>(zone: &Tz, day: NaiveDate) -> Option<i64> {
    first_instant(zone, day.and_hms_opt(0, 0, 0)?).map(|at| at.timestamp_millis())
}

/// The instant the clock shows `local`, by the same rule as [`midnight`].
pub(super) fn first_instant<Tz: TimeZone>(zone: &Tz, local: NaiveDateTime) -> Option<DateTime<Tz>> {
    let resolve = |local| zone.from_local_datetime(&local);
    if let result @ (LocalResult::Single(_) | LocalResult::Ambiguous(_, _)) = resolve(local) {
        return result.earliest();
    }
    // Find the transition to the first valid second, even if the clock
    // skipped the entire local day.
    let mut gone = 0;
    for minute in 1..=24 * 60 + 1 {
        let mut valid = minute * 60;
        if resolve(local.checked_add_signed(TimeDelta::seconds(valid))?)
            .earliest()
            .is_some()
        {
            while valid - gone > 1 {
                let probe = (gone + valid) / 2;
                if resolve(local.checked_add_signed(TimeDelta::seconds(probe))?)
                    .earliest()
                    .is_some()
                {
                    valid = probe;
                } else {
                    gone = probe;
                }
            }
            return resolve(local.checked_add_signed(TimeDelta::seconds(valid))?).earliest();
        }
        gone = valid;
    }
    None
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dates {
    pub first: NaiveDate,
    pub last: NaiveDate,
}

impl Dates {
    pub fn ordered(a: NaiveDate, b: NaiveDate) -> Self {
        Self {
            first: a.min(b),
            last: a.max(b),
        }
    }

    pub fn day_count(self) -> u64 {
        (self.last - self.first).num_days().unsigned_abs() + 1
    }

    pub(super) fn previous(self) -> Self {
        let back = Days::new(self.day_count());
        let shift = |day: NaiveDate| day.checked_sub_days(back).unwrap_or(NaiveDate::MIN);
        Self {
            first: shift(self.first),
            last: shift(self.last),
        }
    }

    pub fn newest(self, count: u64) -> Self {
        let first = self
            .last
            .checked_sub_days(Days::new(count.saturating_sub(1)))
            .unwrap_or(NaiveDate::MIN);
        Self {
            first: self.first.max(first),
            last: self.last,
        }
    }

    pub fn span(self) -> Span {
        Span::Custom {
            first: self.first,
            last: self.last,
        }
    }

    pub fn words(self, year: bool) -> String {
        let Self { first, last } = self;
        if first == last {
            return date_words(last, year);
        }
        let first = if first.year() != last.year() {
            date_words(first, true)
        } else if first.month() != last.month() {
            date_words(first, false)
        } else {
            first.day().to_string()
        };
        format!("{first} – {}", date_words(last, year))
    }
}

fn date_words(day: NaiveDate, year: bool) -> String {
    day.format(if year { "%-d %b %Y" } else { "%-d %b" })
        .to_string()
}

fn month(day: NaiveDate) -> NaiveDate {
    day.with_day(1).unwrap_or(day)
}

fn shift_month(day: NaiveDate, forward: bool) -> NaiveDate {
    shift_month_checked(day, forward).unwrap_or(day)
}

fn shift_month_checked(day: NaiveDate, forward: bool) -> Option<NaiveDate> {
    if forward {
        day.checked_add_months(Months::new(1))
    } else {
        day.checked_sub_months(Months::new(1))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    Left,
    Right,
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
}

impl Motion {
    fn step(self, day: NaiveDate) -> NaiveDate {
        let weekday = i64::from(day.weekday().num_days_from_monday());
        let by = match self {
            Self::Left => -1,
            Self::Right => 1,
            Self::Up => -7,
            Self::Down => 7,
            Self::PageUp => return shift_month(day, false),
            Self::PageDown => return shift_month(day, true),
            Self::Home => -weekday,
            Self::End => 6 - weekday,
        };
        day.checked_add_signed(TimeDelta::days(by)).unwrap_or(day)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DayMark {
    Only,
    First,
    Last,
    Inside,
    Outside,
}

impl DayMark {
    pub fn of(band: Dates, day: NaiveDate) -> Self {
        match day {
            day if day == band.first && day == band.last => Self::Only,
            day if day == band.first => Self::First,
            day if day == band.last => Self::Last,
            day if day > band.first && day < band.last => Self::Inside,
            _ => Self::Outside,
        }
    }

    pub fn spoken(self, day: NaiveDate) -> String {
        let date = day.format("%A, %-d %B %Y");
        let mark = match self {
            Self::Only => ", first day and last day",
            Self::First => ", first day",
            Self::Last => ", last day",
            Self::Inside => ", in the span",
            Self::Outside => "",
        };
        format!("{date}{mark}")
    }
}

pub const WEEKDAYS: [&str; 7] = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"];
pub const EARLIER: &str = "Earlier month";
pub const LATER: &str = "Later month";
pub const ESC_CLOSES: &str = "Esc closes";
pub const PRESS_LAST_DAY: &str = "Press the last day";

/// Dates occupy their Monday-first column; empty cells are not other months' days.
pub fn month_cells(first: NaiveDate) -> Vec<[Option<NaiveDate>; 7]> {
    let blank = first.weekday().num_days_from_monday();
    let count = (shift_month(first, true) - first).num_days() as u32;
    (0..(blank + count).div_ceil(7))
        .map(|week| {
            std::array::from_fn(|col| {
                let index = (week * 7 + col as u32).checked_sub(blank)?;
                (index < count)
                    .then(|| first.checked_add_days(Days::new(u64::from(index))))
                    .flatten()
            })
        })
        .collect()
}

pub fn month_words(first: NaiveDate) -> String {
    format!("{} {}", month_name(first), first.format("%Y"))
}

pub(super) fn month_name(first: NaiveDate) -> impl std::fmt::Display {
    first.format("%B")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Limit {
    Future,
    BeforeHistory(NaiveDate),
    TooLong,
}

impl Limit {
    pub fn words(self) -> String {
        match self {
            Self::Future => "Days after today can’t be picked.".into(),
            Self::BeforeHistory(day) => {
                format!("Nothing is recorded before {}.", date_words(day, true))
            }
            Self::TooLong => "A span is at most 366 days.".into(),
        }
    }
}

#[derive(Clone, Copy)]
pub struct Limits {
    pub today: NaiveDate,
    pub earliest: Option<NaiveDate>,
}

impl Limits {
    fn minimum(self) -> NaiveDate {
        self.earliest.unwrap_or(NaiveDate::MIN).min(self.today)
    }

    pub fn unavailable(self, day: NaiveDate) -> Option<Limit> {
        if day > self.today {
            Some(Limit::Future)
        } else if day < self.minimum() {
            Some(Limit::BeforeHistory(self.minimum()))
        } else {
            None
        }
    }

    fn reachable(self, day: NaiveDate, anchor: Option<NaiveDate>) -> (NaiveDate, Option<Limit>) {
        let mut reached = day.clamp(self.minimum(), self.today);
        let mut limit = self.unavailable(day);
        if let Some(anchor) = anchor {
            let offset = Days::new(MAX_DAYS - 1);
            let first = anchor.checked_sub_days(offset).unwrap_or(NaiveDate::MIN);
            let last = anchor.checked_add_days(offset).unwrap_or(NaiveDate::MAX);
            if !(first..=last).contains(&reached) {
                reached = reached.clamp(first, last);
                limit = Some(Limit::TooLong);
            }
        }
        (reached, limit)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    Quick,
    Calendar,
}

/// Nothing changes the applied span until the second valid day is picked.
#[derive(Clone, Copy, Debug)]
pub struct Calendar {
    pub focus: Focus,
    pub quick: usize,
    pub cursor: NaiveDate,
    pub anchor: Option<NaiveDate>,
    hovered: Option<NaiveDate>,
    limit: Option<Limit>,
    right: NaiveDate,
}

impl Calendar {
    pub fn open(span: Span, limits: Limits) -> Self {
        let cursor = limits.reachable(span.dates(limits.today).last, None).0;
        Self {
            focus: Focus::Quick,
            quick: Span::QUICK
                .iter()
                .position(|&quick| quick == span)
                .unwrap_or(0),
            cursor,
            anchor: None,
            hovered: None,
            limit: None,
            right: month(cursor),
        }
    }

    pub fn tab(&mut self) {
        self.focus = match self.focus {
            Focus::Quick => Focus::Calendar,
            Focus::Calendar => Focus::Quick,
        };
        self.hovered = None;
        self.limit = None;
    }

    pub fn step_quick(&mut self, down: bool) {
        let len = Span::QUICK.len();
        self.quick = (self.quick + if down { 1 } else { len - 1 }) % len;
    }

    pub fn months(self, narrow: bool) -> impl Iterator<Item = NaiveDate> {
        (!narrow)
            .then(|| shift_month(self.right, false))
            .into_iter()
            .chain([self.right])
    }

    pub fn can_turn(self, forward: bool, limits: Limits, narrow: bool) -> bool {
        if forward {
            self.right < month(limits.today)
        } else {
            self.months(narrow)
                .next()
                .is_some_and(|first| first > month(limits.minimum()))
        }
    }

    pub fn turn(&mut self, forward: bool, limits: Limits, narrow: bool) {
        if self.can_turn(forward, limits, narrow) {
            self.right = shift_month(self.right, forward);
            let old_cursor = shift_month(self.cursor, forward);
            self.cursor = limits.reachable(old_cursor, self.valid_anchor(limits)).0;
            self.hovered = None;
            self.limit = None;
        }
    }

    fn valid_anchor(self, limits: Limits) -> Option<NaiveDate> {
        self.anchor.filter(|&day| limits.unavailable(day).is_none())
    }

    pub fn hover(&mut self, day: Option<NaiveDate>) {
        self.hovered = day;
        self.limit = None;
    }

    pub fn move_cursor(&mut self, motion: Motion, stretch: bool, limits: Limits, narrow: bool) {
        self.focus = Focus::Calendar;
        self.hovered = None;
        let cursor = limits.reachable(self.cursor, None).0;
        if stretch && self.valid_anchor(limits).is_none() {
            self.anchor = Some(cursor);
        }
        (self.cursor, self.limit) =
            limits.reachable(motion.step(cursor), self.valid_anchor(limits));
        if !self.months(narrow).any(|shown| shown == month(self.cursor)) {
            self.right = month(self.cursor);
        }
    }

    pub fn pick(&mut self, day: NaiveDate, limits: Limits) -> Option<Span> {
        self.hovered = None;
        self.focus = Focus::Calendar;
        if let Some(limit) = limits.unavailable(day) {
            self.limit = Some(limit);
            return None;
        }
        let anchor = self.valid_anchor(limits);
        (self.cursor, self.limit) = limits.reachable(day, anchor);
        if let Some(anchor) = anchor {
            return Some(Dates::ordered(anchor, self.cursor).span());
        }
        self.anchor = Some(day);
        None
    }

    pub fn band(self, applied: Span, limits: Limits) -> Dates {
        let Some(anchor) = self.valid_anchor(limits) else {
            return applied.dates(limits.today);
        };
        let reach = self.hovered.unwrap_or(self.cursor);
        Dates::ordered(anchor, limits.reachable(reach, Some(anchor)).0)
    }

    pub fn footer(self, applied: Span, limits: Limits, narrow: bool) -> (String, bool) {
        let anchor = self.valid_anchor(limits);
        let hovered = self.hovered.and_then(|day| limits.reachable(day, anchor).1);
        let visible_start = limits
            .earliest
            .filter(|&day| self.months(narrow).any(|shown| shown == month(day)));
        if let Some(limit) = hovered
            .or(self.limit)
            .or(visible_start.map(Limit::BeforeHistory))
        {
            return (limit.words(), true);
        }
        let band = self.band(applied, limits);
        let days = band.day_count();
        (
            format!(
                "{} · {days} {}",
                band.words(true),
                if days == 1 { "day" } else { "days" }
            ),
            false,
        )
    }

    pub fn hint(self, limits: Limits) -> &'static str {
        if self.valid_anchor(limits).is_some() {
            PRESS_LAST_DAY
        } else {
            ESC_CLOSES
        }
    }
}

#[cfg(test)]
mod tests;
