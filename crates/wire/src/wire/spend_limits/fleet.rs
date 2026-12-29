//! The members `spend.limits.status` gains when this computer's Spending
//! Tracker counts spend from other computers too: which computers it knows,
//! what each reported for the day and the month, and how this computer
//! keeps in step with them. An older Spending Tracker sends none of them.
//!
//! Each member is read on its own, so one this app can't read leaves only
//! itself unknown. `in_period` and `mirror_lag_ms` are not read: the
//! totals already count each computer in the periods it reported for.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value};

/// A member as the reply carried it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sent<T> {
    /// Not in the reply, as from a Spending Tracker that doesn't send it.
    Absent,
    /// In the reply, but not in a shape this app can read: a gap in what
    /// is known, never an empty list or a zero.
    Unreadable,
    Read(T),
}

/// A time the reply may leave out, send as null, or give.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stamp {
    /// Not in the reply: unknown.
    Absent,
    /// Sent as null: it hasn't happened yet.
    Never,
    /// Milliseconds since the epoch, as sent, even when in the future.
    At(i64),
    /// Sent, but not as a whole number of milliseconds: unknown.
    Unreadable,
}

/// One computer whose spend the totals may count.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Computer {
    /// Its stable id, the reply's `computer`, to compare exactly as sent.
    /// Absent when not sent as text.
    pub id: Option<String>,
    /// Whether it is this computer. Absent when not sent as true or false.
    pub this: Option<bool>,
    /// The name it was given, when one was sent and isn't blank. Names can
    /// change and need not be unique, so a name never identifies one.
    pub name: Option<String>,
    /// The zone this computer uses for its spending periods. Older reports
    /// omit it, and so does the entry of a computer whose record can't be
    /// read; the viewer's time zone does not stand in for it.
    pub time_zone: Option<String>,
    /// When its last report was written: null for one that hasn't written
    /// one yet, which this computer's own entry may be.
    pub written_at_ms: Stamp,
    /// The Spending Tracker's own mark for a report that is old.
    pub stale: Option<bool>,
    /// Whether its report gave the same limits as this computer's.
    pub limits_match: Option<bool>,
    /// What is set differently there, without what this build doesn't know.
    /// Absent when its Spending Tracker is too old to say.
    pub differs: Option<Vec<Difference>>,
}

/// One thing that is set differently on another computer. Each names what
/// that computer does; this one does the opposite.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Difference {
    /// The amounts. Several can differ at once, so the reply names none.
    Limits,
    /// It refuses paid work at a limit instead of asking first.
    StopsAtLimit,
    /// It asks first at a limit instead of refusing paid work.
    AsksAtLimit,
    /// It stops paid work while spending can't be checked.
    StopsUnreachable,
    /// It goes on with paid work while spending can't be checked.
    GoesOnUnreachable,
    /// Its spending day follows this time zone.
    TimeZone(String),
}

impl Difference {
    /// None for a difference or a value this build doesn't know.
    fn of(entry: &Value) -> Option<Self> {
        let text = |name: &str| entry.get(name).and_then(Value::as_str);
        Some(match (text("what")?, text("here"), text("there")) {
            ("limits", _, _) => Self::Limits,
            ("at_limit", Some("card"), Some("refuse")) => Self::StopsAtLimit,
            ("at_limit", Some("refuse"), Some("card")) => Self::AsksAtLimit,
            ("when_unreachable", Some("keep_going"), Some("stop")) => Self::StopsUnreachable,
            ("when_unreachable", Some("stop"), Some("keep_going")) => Self::GoesOnUnreachable,
            ("time_zone", _, Some(zone)) if !zone.trim().is_empty() => {
                Self::TimeZone(zone.to_owned())
            }
            _ => return None,
        })
    }
}

/// What one computer reported spending in one period.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    /// Part of the priced amount, separate from the fallback for unpriced jobs.
    pub paid_extras: Option<crate::wire::paid_extras::PaidExtras>,
    pub priced_nanos: u64,
    pub held_nanos: u64,
    pub estimated_nanos: u64,
}

impl Report {
    /// The amount it counts: priced, held and estimated.
    pub fn counted_nanos(&self) -> u64 {
        self.priced_nanos
            .saturating_add(self.held_nanos)
            .saturating_add(self.estimated_nanos)
    }
}

/// One period's reports, by computer id. A computer with no report here
/// reported nothing for the period, which is not a report of zero.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ByComputer {
    pub reports: BTreeMap<String, Report>,
    /// Computers whose report this app can't read: unknown, not zero.
    pub malformed: BTreeSet<String>,
}

/// What happens to paid work under a limit while this computer can't sync
/// with the others.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WhenUnreachable {
    /// It goes on, counted against the totals last known.
    KeepGoing,
    /// It stops until this computer syncs.
    Stop,
    /// A word this build doesn't know, kept as sent.
    Other(String),
}

impl WhenUnreachable {
    fn of(word: &str) -> Self {
        match word {
            "keep_going" => Self::KeepGoing,
            "stop" => Self::Stop,
            other => Self::Other(other.to_owned()),
        }
    }
}

/// The fleet members of one status reply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fleet {
    pub computers: Sent<Vec<Computer>>,
    /// `overall.day.by_computer`, read apart from the day's totals.
    pub day: Sent<ByComputer>,
    /// `overall.month.by_computer`, read apart from the month's totals.
    pub month: Sent<ByComputer>,
    /// When this computer last synced with the others: null when it hasn't
    /// yet.
    pub synced_at_ms: Stamp,
    /// The saved choice, as sent.
    pub when_unreachable: Sent<WhenUnreachable>,
}

/// Reads the fleet members of a status reply, adding a line to
/// `unreadable` for each one this app can't read.
pub(super) fn read(reply: &Map<String, Value>, unreadable: &mut Vec<String>) -> Fleet {
    let overall = reply.get("overall");
    Fleet {
        computers: computers(reply.get("computers"), unreadable),
        day: by_computer(overall, "day", unreadable),
        month: by_computer(overall, "month", unreadable),
        synced_at_ms: stamp(reply.get("synced_at_ms"), "synced_at_ms", unreadable),
        when_unreachable: match reply.get("when_unreachable") {
            None => Sent::Absent,
            Some(Value::String(word)) => Sent::Read(WhenUnreachable::of(word)),
            Some(_) => {
                unreadable.push("cannot read when_unreachable".to_owned());
                Sent::Unreadable
            }
        },
    }
}

fn stamp(value: Option<&Value>, what: &str, unreadable: &mut Vec<String>) -> Stamp {
    match value {
        None => Stamp::Absent,
        Some(Value::Null) => Stamp::Never,
        Some(value) => value.as_i64().map_or_else(
            || {
                unreadable.push(format!("cannot read {what}"));
                Stamp::Unreadable
            },
            Stamp::At,
        ),
    }
}

fn computers(value: Option<&Value>, unreadable: &mut Vec<String>) -> Sent<Vec<Computer>> {
    match value {
        None => Sent::Absent,
        Some(Value::Array(entries)) => Sent::Read(
            entries
                .iter()
                .enumerate()
                .map(|(at, entry)| computer(at, entry, unreadable))
                .collect(),
        ),
        Some(_) => {
            unreadable.push("cannot read computers".to_owned());
            Sent::Unreadable
        }
    }
}

/// Reads one entry of `computers` member by member. An entry that isn't an
/// object still holds its place in the list, with nothing known about it.
fn computer(at: usize, entry: &Value, unreadable: &mut Vec<String>) -> Computer {
    let Some(members) = entry.as_object() else {
        unreadable.push(format!("cannot read computer {at}"));
        return Computer {
            id: None,
            this: None,
            name: None,
            time_zone: None,
            written_at_ms: Stamp::Unreadable,
            stale: None,
            limits_match: None,
            differs: None,
        };
    };
    let mut bad = |name: &str| {
        unreadable.push(format!("cannot read computer {at}'s {name}"));
    };
    let mut text = |name: &str| match members.get(name) {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) => Some(text.clone()),
        Some(_) => {
            bad(name);
            None
        }
    };
    let id = text("computer");
    let name = text("name").filter(|name| !name.trim().is_empty());
    let time_zone = text("time_zone").filter(|zone| !zone.trim().is_empty());
    let mut flag = |name: &str| match members.get(name) {
        None => None,
        Some(Value::Bool(flag)) => Some(*flag),
        Some(_) => {
            bad(name);
            None
        }
    };
    let this = flag("this");
    let stale = flag("stale");
    let limits_match = flag("limits_match");
    let differs = match members.get("differs") {
        None => None,
        Some(Value::Array(entries)) => Some(entries.iter().filter_map(Difference::of).collect()),
        Some(_) => {
            bad("differs");
            None
        }
    };
    Computer {
        id,
        this,
        name,
        time_zone,
        written_at_ms: stamp(
            members.get("written_at_ms"),
            &format!("computer {at}'s written_at_ms"),
            unreadable,
        ),
        stale,
        limits_match,
        differs,
    }
}

/// Reads one period's `by_computer`, apart from that period's totals. When
/// the period itself isn't an object, whether it carried a map is unknown,
/// which is a gap rather than a reply with no fleet.
fn by_computer(
    overall: Option<&Value>,
    period: &str,
    unreadable: &mut Vec<String>,
) -> Sent<ByComputer> {
    let Some(members) = overall
        .and_then(|overall| overall.get(period))
        .and_then(Value::as_object)
    else {
        return Sent::Unreadable;
    };
    let cells = match members.get("by_computer") {
        None => return Sent::Absent,
        Some(Value::Object(cells)) => cells,
        Some(_) => {
            unreadable.push(format!("cannot read overall {period} by_computer"));
            return Sent::Unreadable;
        }
    };
    let mut read = ByComputer {
        reports: BTreeMap::new(),
        malformed: BTreeSet::new(),
    };
    for (at, (id, cell)) in cells.iter().enumerate() {
        match report(cell) {
            Some(report) => {
                read.reports.insert(id.clone(), report);
            }
            None => {
                unreadable.push(format!("cannot read overall {period} report {at}"));
                read.malformed.insert(id.clone());
            }
        }
    }
    Sent::Read(read)
}

/// One computer's report, when all three amounts are sent as whole
/// numbers: one left out is never taken as zero.
fn report(cell: &Value) -> Option<Report> {
    let amount = |name: &str| cell.get(name)?.as_u64();
    Some(Report {
        priced_nanos: amount("priced_nanos")?,
        paid_extras: crate::wire::paid_extras::from_period(cell),
        held_nanos: amount("held_nanos")?,
        estimated_nanos: amount("estimated_nanos")?,
    })
}
