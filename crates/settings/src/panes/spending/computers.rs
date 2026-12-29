//! The By computer section of Budgets: which computers the Spending
//! Tracker's totals count, what each reported for the day and the month,
//! and where those reports don't account for a total.
//!
//! The overall totals and `reached` are the service's and are never added
//! up again from the computers' reports. The reports' sums are used only to
//! notice that a breakdown doesn't account for its total. Rows come only
//! from the reply's list of computers, keyed by each computer's id as sent;
//! a name only labels a row and never identifies one.

use std::collections::BTreeMap;

use super::{Gap, Span};
use crate::clock::Zone;
use crate::computer_labels::{Called, Machines};
use crate::wire::spend_limits::{
    self as wire, ByComputer, Computer, Difference, Report, Sent, Stamp, Status,
};

/// The subtitle on the All paid usage row once another computer counts.
pub const ACROSS_COMPUTERS: &str = "Across computers";

/// This computer's row.
pub const THIS_COMPUTER: &str = "This computer";

/// Another computer's row when the reply gives it no name.
pub const ANOTHER_COMPUTER: &str = "Another computer";

/// A computer that is listed but hasn't sent a report, which the totals
/// are known to leave out.
pub const NO_REPORT_YET: &str = "No report yet";

/// The By computer section's heading.
pub const BY_COMPUTER: &str = "By computer";

/// The control that shows a computer's report in parts, and the parts.
pub const DETAILS: &str = "Details";
pub const CHARGED: &str = "Charged";
pub const HELD: &str = "Held";
pub const ESTIMATED: &str = "Estimated";
/// Under a computer's parts: what the two that aren't charged yet mean.
pub const DETAILS_NOTE: &str =
    "Held covers running jobs. Estimated covers finished jobs without a final price.";

/// A computer's report that the Spending Tracker marks as old.
pub const OUT_OF_DATE: &str = "Out of date";

/// Under a computer whose whole spending record can't be read, mostly because
/// one of the two has an older CortexKit.
pub const SPENDING_UNREAD: &str =
    "Its spending can\u{2019}t be read. Update CortexKit on both computers.";

/// A computer's own amount for a period that couldn't be read, on its row.
pub const AMOUNT_UNREAD: &str = "This amount couldn\u{2019}t be read.";

/// A computer listed more than once, beside its one row.
pub const LISTED_TWICE: &str = "This computer appears more than once in the report.";

/// A computer whose entry gives no id that can be read, beside its row.
pub const NOT_IDENTIFIED: &str = "The report didn\u{2019}t identify this computer.";

/// What one computer reported for one period, as its row shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Amount {
    /// Its report: the cell shows the three parts added up, and Details
    /// shows each part.
    Reported(Report),
    /// A readable breakdown has no report from it: a dash.
    Missing,
    /// The period's whole breakdown or the computer's own entry couldn't be
    /// read: a dash, which is not a zero.
    Unknown,
    /// Its own report in a readable breakdown couldn't be read: a dash, and
    /// [`AMOUNT_UNREAD`] on its row.
    Unreadable,
    /// The period has ended and its new total hasn't come: a dash.
    Waiting,
}

impl Amount {
    /// The report the cell and Details show, none for a dash.
    pub fn report(&self) -> Option<&Report> {
        match self {
            Self::Reported(report) => Some(report),
            Self::Missing | Self::Unknown | Self::Unreadable | Self::Waiting => None,
        }
    }
}

/// When a computer last reported, as far as the page claims.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reported {
    /// Nothing is claimed: no time was sent or it couldn't be read, the
    /// computer is listed more than once or its entry couldn't be read, or
    /// it hasn't reported but the totals aren't known to leave it out.
    Unknown,
    /// Its last report was written at this time, in milliseconds since the
    /// epoch, as sent.
    At(i64),
    /// It hasn't reported yet, and the totals are known to leave it out:
    /// [`NO_REPORT_YET`], with the sentence of [`Machine::excluded_words`].
    NotYet,
}

/// Why a computer's row claims no report time, stale mark or match fact. A
/// data-gap notice sits on that row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowGap {
    /// Its id is listed more than once, so neither entry can be trusted
    /// for those facts. Its amounts still show.
    Duplicate,
    /// Its entry couldn't be read, so nothing keys its amounts either.
    Unreadable,
}

/// One computer's row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Machine {
    /// Its stable id as sent, to key it by; never shown. None for an entry
    /// whose id couldn't be read.
    pub id: Option<String>,
    /// The row's label: [`THIS_COMPUTER`], the name sent, or
    /// [`ANOTHER_COMPUTER`]. Names need not be unique and are shown as sent.
    pub name: String,
    /// Whether the row is this computer's, labelled as such.
    pub this: bool,
    pub day: Amount,
    pub month: Amount,
    pub reported: Reported,
    /// The Spending Tracker's own mark for an old report.
    pub stale: Option<bool>,
    /// Whether its report gave the same limits as this computer's.
    pub limits_match: Option<bool>,
    /// What is known to be set differently there.
    pub differs: Vec<Difference>,
    pub gap: Option<RowGap>,
    /// It reported nothing for today but still counts this month: a dash
    /// for the day, and the sentence of [`Machine::month_only_words`].
    pub month_only: bool,
    /// The totals are known to leave it out until it reports.
    pub excluded: bool,
    /// Its spending record can't be read (see [`unread`]).
    pub unread: bool,
}

impl Machine {
    /// The time zone its day follows where that isn't this computer's.
    pub fn time_zone(&self) -> Option<&str> {
        self.differs.iter().find_map(|difference| match difference {
            Difference::TimeZone(zone) => Some(zone.as_str()),
            _ => None,
        })
    }

    /// Whether the row has a Details control: only when a period has a
    /// report to break down.
    pub fn details(&self) -> bool {
        self.day.report().is_some() || self.month.report().is_some()
    }

    /// The sentence under the section for a computer the totals leave out.
    pub fn excluded_words(&self) -> Option<String> {
        self.excluded
            .then(|| format!("The total does not include {}.", self.name))
    }

    /// The sentence under the section for a computer that counts this
    /// month but not today. "Yesterday\u{2019}s" only when its report was
    /// written yesterday on the viewer's calendar.
    pub fn month_only_words(&self, now: i64, zone: Zone) -> Option<String> {
        if !self.month_only {
            return None;
        }
        let yesterday = match self.reported {
            Reported::At(ms) => zone
                .at(ms)
                .zip(zone.at(now))
                .is_some_and(|(at, today)| today.date_naive().pred_opt() == Some(at.date_naive())),
            Reported::Unknown | Reported::NotYet => false,
        };
        let report = if yesterday {
            "Yesterday\u{2019}s report"
        } else {
            "The report"
        };
        Some(format!(
            "{report} from {} still counts this month, but not today.",
            self.name
        ))
    }

    /// The warning for another computer whose report gave different limits.
    /// `limits_match` is false for other differences too, so it decides only
    /// where nothing more exact is known.
    pub fn limits_differ_words(&self) -> Option<String> {
        let differ = if self.differs.is_empty() {
            self.limits_match == Some(false)
        } else {
            self.differs.contains(&Difference::Limits)
        };
        (!self.this && differ).then(|| format!("Limits differ on {}.", self.name))
    }

    /// The quiet sentences for what else is set differently on another
    /// computer, with whether each speaks of the hour its day starts at. The
    /// amounts are the same there, so none of them warns. `own_zone` says that
    /// its settings are known to hold a time zone of its own, which counts
    /// there before the one that all computers share.
    pub fn set_differently(&self, own_zone: bool) -> Vec<(String, bool)> {
        if self.this {
            return Vec::new();
        }
        let name = &self.name;
        self.differs
            .iter()
            .filter_map(|difference| {
                let day = matches!(difference, Difference::TimeZone(_));
                let words = match difference {
                    Difference::Limits => return None,
                    Difference::StopsAtLimit => {
                        format!("At a limit, {name} stops paid work. This computer asks you first.")
                    }
                    Difference::AsksAtLimit => {
                        format!("At a limit, {name} asks you first. This computer stops paid work.")
                    }
                    Difference::StopsUnreachable => format!(
                        "If spending can\u{2019}t be checked, {name} stops paid work. \
                         This computer goes on."
                    ),
                    Difference::GoesOnUnreachable => format!(
                        "If spending can\u{2019}t be checked, {name} goes on. \
                         This computer stops paid work."
                    ),
                    Difference::TimeZone(zone) if own_zone => format!(
                        "{name} has its own time zone, {zone}, so its day starts at another \
                         hour. Change it there, in Budgets \u{2192} This computer."
                    ),
                    Difference::TimeZone(zone) => format!(
                        "A day on {name} starts at another hour. It uses the time zone {zone}."
                    ),
                };
                Some((words, day))
            })
            .collect()
    }

    /// The line under the row's name: when another computer last reported,
    /// and whether the Spending Tracker marks that report as old, in the
    /// viewer's calendar. None for this computer, whose own report time may
    /// be empty, and where nothing is claimed.
    pub fn report_words(&self, now: i64, zone: Zone) -> Option<String> {
        if self.this {
            return None;
        }
        // Its time only says when the record arrived here.
        if self.unread {
            return Some(SPENDING_UNREAD.into());
        }
        let when = |ms| crate::times::taken_at(ms, now, zone);
        match (self.reported, self.stale) {
            (Reported::NotYet, _) => Some(NO_REPORT_YET.into()),
            (Reported::At(ms), Some(true)) => {
                Some(format!("{OUT_OF_DATE} \u{b7} Last report {}", when(ms)))
            }
            (Reported::At(ms), _) => Some(format!("Reported {}", when(ms))),
            (Reported::Unknown, Some(true)) => Some(OUT_OF_DATE.into()),
            (Reported::Unknown, _) => None,
        }
    }

    /// The data-gap notes beside the row, each once: why its facts aren't
    /// claimed, then an amount of its own that couldn't be read.
    pub fn notes(&self) -> Vec<&'static str> {
        let gap = self.gap.map(|gap| match gap {
            RowGap::Duplicate => LISTED_TWICE,
            RowGap::Unreadable => NOT_IDENTIFIED,
        });
        let unread = [&self.day, &self.month]
            .into_iter()
            .any(|amount| *amount == Amount::Unreadable);
        gap.into_iter()
            .chain(unread.then_some(AMOUNT_UNREAD))
            .collect()
    }
}

/// The By computer section, and whether the All paid usage row says
/// [`ACROSS_COMPUTERS`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Computers {
    /// Whether this computer can be told apart: exactly one entry says it
    /// is this computer, and its id is listed once.
    pub known: bool,
    /// Whether another computer is listed once under its own non-blank id,
    /// as not this computer, while this computer can be told apart. The
    /// sync rule and the Across computers subtitle need one.
    pub second: bool,
    /// Whether the By computer section shows.
    pub section: bool,
    /// Whether the All paid usage row says Across computers.
    pub across: bool,
    /// This computer first when it can be told apart, then the others in
    /// the reply's order. Empty when the section doesn't show.
    pub rows: Vec<Machine>,
}

impl Computers {
    /// A computer can have a recent report and still not count for one or
    /// both periods, for example while its day starts at another midnight.
    /// A reported zero counts. A missing entry in a readable breakdown does not.
    pub fn coverage(&self) -> Option<&'static str> {
        if !self.across {
            return None;
        }
        let day = self.rows.iter().any(|row| row.day == Amount::Missing);
        let month = self.rows.iter().any(|row| row.month == Amount::Missing);
        Some(match (day, month) {
            (true, true) => "Not all computers are included",
            (true, false) => "Not all computers are included today",
            (false, true) => "Not all computers are included this month",
            (false, false) => ACROSS_COMPUTERS,
        })
    }

    /// The quiet line beside a total over all computers that some computer's
    /// spending is missing from. What it spent is unknown, so the total can be
    /// too low.
    pub fn without_words(&self) -> Option<String> {
        let whose = match self.rows.iter().filter(|row| row.unread).count() {
            0 => return None,
            1 => "1 computer".to_owned(),
            several => format!("{several} computers"),
        };
        Some(format!(
            "Without {whose} whose spending can\u{2019}t be read."
        ))
    }
}

/// One period's totals and breakdown, as the checks read them.
struct Column<'s> {
    total: Option<&'s wire::Period>,
    map: &'s Sent<ByComputer>,
    waiting: bool,
}

impl Column<'_> {
    /// Check once per column, not once for every computer without a report.
    /// A waiting or unreadable total already has a notice of its own.
    fn accounted(
        &self,
        span: Span,
        counts: &BTreeMap<&str, usize>,
        section: bool,
        gaps: &mut Vec<Gap>,
    ) -> bool {
        let (false, Some(total)) = (self.waiting, self.total) else {
            return false;
        };
        let Sent::Read(map) = self.map else {
            if section || matches!(self.map, Sent::Unreadable) {
                gaps.push(Gap::UnreadableBreakdown(span));
            }
            return false;
        };
        if map
            .reports
            .keys()
            .chain(&map.malformed)
            .any(|id| !counts.contains_key(id.as_str()))
        {
            gaps.push(Gap::UnlistedComputer(span));
            return false;
        }
        // A listed computer's own report that couldn't be read is said on
        // its row; only with no rows shown is it said by the total.
        if !map.malformed.is_empty() {
            if !section {
                gaps.push(Gap::UnreadableBreakdown(span));
            }
            return false;
        }
        // Compare the exact wire amounts. Two sums that saturate at the
        // same display limit need not agree, even to the nearest dollar.
        let nanos = |priced: u64, held: u64, estimated: u64| {
            u128::from(priced) + u128::from(held) + u128::from(estimated)
        };
        let sum: u128 = map
            .reports
            .values()
            .map(|r| nanos(r.priced_nanos, r.held_nanos, r.estimated_nanos))
            .sum();
        if sum != nanos(total.priced_nanos, total.held_nanos, total.estimated_nanos) {
            gaps.push(Gap::Breakdown(span));
            return false;
        }
        true
    }

    fn amount(&self, id: Option<&str>) -> Amount {
        if self.waiting {
            return Amount::Waiting;
        }
        let (Sent::Read(map), Some(id)) = (self.map, id) else {
            return Amount::Unknown;
        };
        match map.reports.get(id) {
            Some(report) => Amount::Reported(report.clone()),
            None if map.malformed.contains(id) => Amount::Unreadable,
            None => Amount::Missing,
        }
    }

    /// Whether the readable breakdown has nothing at all from `id`.
    fn without(&self, id: &str) -> bool {
        matches!(self.map, Sent::Read(map)
            if !map.reports.contains_key(id) && !map.malformed.contains(id))
    }

    fn reports(&self, id: &str) -> bool {
        matches!(self.map, Sent::Read(map) if map.reports.contains_key(id))
    }
}

/// Whether the Spending Tracker lists `entry`, another computer under `id`,
/// without being able to read its spending record: then the entry has nothing
/// that comes from the record, and no total counts it. `here` is this
/// computer's entry.
///
/// An old report alone isn't one: its last amounts still count, and its entry
/// has the time zone it was counted in. A Spending Tracker from before that
/// member names no computer's zone, so one left out says nothing there.
fn unread(entry: &Computer, id: &str, here: &Computer, periods: [&Column<'_>; 2]) -> bool {
    here.time_zone.is_some()
        && entry.stale == Some(true)
        && entry.time_zone.is_none()
        && entry.name.is_none()
        && entry.differs.is_none()
        && periods.into_iter().all(|period| period.without(id))
}

/// The entries of the list that share one id, or one entry whose id
/// couldn't be read.
struct Group<'s> {
    id: Option<&'s str>,
    entries: Vec<&'s Computer>,
}

/// The By computer section of `status`, adding to `gaps` each breakdown
/// that doesn't account for its total and the note that this computer
/// can't be told apart. `waiting` says, for the day and the month, whether
/// the period has ended and its new total hasn't come.
pub(super) fn computers(
    status: &Status,
    called: &Machines<'_>,
    waiting: (bool, bool),
    gaps: &mut Vec<Gap>,
) -> Computers {
    let fleet = &status.fleet;
    let (listed, entries) = match &fleet.computers {
        Sent::Read(entries) => (true, entries.as_slice()),
        Sent::Absent | Sent::Unreadable => (false, &[][..]),
    };
    let mut groups: Vec<Group<'_>> = Vec::new();
    let mut positions = BTreeMap::<&str, usize>::new();
    for entry in entries {
        let id = entry.id.as_deref().filter(|id| !id.trim().is_empty());
        if let Some(id) = id {
            let at = *positions.entry(id).or_insert(groups.len());
            if let Some(group) = groups.get_mut(at) {
                group.entries.push(entry);
                continue;
            }
        }
        groups.push(Group {
            id,
            entries: vec![entry],
        });
    }
    let counts: BTreeMap<&str, usize> = groups
        .iter()
        .filter_map(|group| Some((group.id?, group.entries.len())))
        .collect();
    // Zero or several entries saying they are this computer, or this
    // computer's id listed again, leave this computer unknown.
    let local = match entries
        .iter()
        .filter(|entry| entry.this == Some(true))
        .collect::<Vec<_>>()
        .as_slice()
    {
        [only] => only.id.as_deref().filter(|id| counts.get(id) == Some(&1)),
        _ => None,
    };
    let remote = |entry: &Computer| {
        local.is_some()
            && entry.this == Some(false)
            && entry.id.as_deref().is_some_and(|id| {
                !id.trim().is_empty() && counts.get(id) == Some(&1) && Some(id) != local
            })
    };
    let known = local.is_some();
    let here = entries
        .iter()
        .find(|entry| known && entry.id.as_deref() == local);
    let second = entries.iter().any(&remote);
    if let Some(at) = groups
        .iter()
        .position(|group| group.id.is_some() && group.id == local)
    {
        let this = groups.remove(at);
        groups.insert(0, this);
    }
    let day = Column {
        total: status.overall.day.as_ref(),
        map: &fleet.day,
        waiting: waiting.0,
    };
    let month = Column {
        total: status.overall.month.as_ref(),
        map: &fleet.month,
        waiting: waiting.1,
    };
    let section = listed
        && if known {
            groups.len() > 1
        } else {
            counts.keys().any(|id| day.reports(id) || month.reports(id))
        };
    let day_ok = day.accounted(Span::Day, &counts, section, gaps);
    let month_ok = month.accounted(Span::Month, &counts, section, gaps);
    if listed && !known && section {
        gaps.push(Gap::Unclassified);
    }
    let sent = |group: &Group<'_>| {
        let mut entries = group.entries.iter();
        entries.find_map(|entry| entry.name.clone())
    };
    let sent: Vec<_> = groups
        .iter()
        .filter_map(|group| Some((group.id?, sent(group))))
        .collect();
    let labels = called.list(sent.iter().map(|(id, name)| (*id, name.as_deref())));
    let rows = if section {
        groups
            .iter()
            .map(|group| {
                let label = group.id.and_then(|id| labels.get(id)).map(Called::label);
                machine(
                    group,
                    label,
                    here,
                    &remote,
                    (&day, day_ok),
                    (&month, month_ok),
                )
            })
            .collect()
    } else {
        Vec::new()
    };
    Computers {
        known,
        second,
        section,
        across: known && second,
        rows,
    }
}

fn machine(
    group: &Group<'_>,
    label: Option<&str>,
    here: Option<&Computer>,
    remote: &dyn Fn(&Computer) -> bool,
    (day, day_ok): (&Column<'_>, bool),
    (month, month_ok): (&Column<'_>, bool),
) -> Machine {
    let this = group.id.is_some() && group.id == here.and_then(|here| here.id.as_deref());
    let name = if this {
        THIS_COMPUTER
    } else {
        label.unwrap_or(ANOTHER_COMPUTER)
    };
    // Only an entry listed once, under an id, is trusted for its facts.
    let single = match (group.id, group.entries.as_slice()) {
        (Some(id), [entry]) => Some((id, *entry)),
        _ => None,
    };
    let gap = match (group.id, single) {
        (None, _) => Some(RowGap::Unreadable),
        (Some(_), None) => Some(RowGap::Duplicate),
        (Some(_), Some(_)) => None,
    };
    let other = single.filter(|(_, entry)| remote(entry));
    // The waiting state: it hasn't reported, neither breakdown has
    // anything from it, and both account for their totals without it.
    let excluded = other.is_some_and(|(id, entry)| {
        entry.written_at_ms == Stamp::Never
            && day.without(id)
            && month.without(id)
            && day_ok
            && month_ok
    });
    let unread = other
        .zip(here)
        .is_some_and(|((id, entry), here)| unread(entry, id, here, [day, month]));
    let month_only = other
        .is_some_and(|(id, _)| day.without(id) && day_ok && !month.waiting && month.reports(id));
    let reported = match single {
        _ if excluded => Reported::NotYet,
        Some((_, entry)) => match entry.written_at_ms {
            Stamp::At(ms) => Reported::At(ms),
            Stamp::Absent | Stamp::Never | Stamp::Unreadable => Reported::Unknown,
        },
        None => Reported::Unknown,
    };
    Machine {
        id: group.id.map(str::to_owned),
        name: name.to_owned(),
        this,
        day: day.amount(group.id),
        month: month.amount(group.id),
        reported,
        stale: single.and_then(|(_, entry)| entry.stale),
        limits_match: single.and_then(|(_, entry)| entry.limits_match),
        differs: single
            .and_then(|(_, entry)| entry.differs.clone())
            .unwrap_or_default(),
        gap,
        month_only,
        excluded,
        unread,
    }
}
