//! What the Backup & Restore place shows, from Backup and Restore's (engram's)
//! app operations: the line saying how backups stand, the storage card with
//! its split and forecast, the account's computers, recent runs, the restore
//! points grouped by computer, a restore point opened, and the restore
//! dialog's words. A restore or export running is in `jobs`; deleting
//! restore points is in `delete`, the box that exports one in `export`,
//! changing the storage limit in `limit`, the Recovery card in `recovery`,
//! and turning on backup in `setup`, whose calls and lost answers are in
//! `attempt`.
//!
//! The words are the ones the person approved in the place's design
//! pictures. Where engram leaves a member
//! out, the place says nothing about it, or shows a dash where a figure
//! stands: absent is never zero.

pub mod attempt;
#[cfg(test)]
mod attempt_tests;
pub mod delete;
pub mod export;
pub mod jobs;
pub mod limit;
pub mod recovery;
#[cfg(test)]
mod recovery_tests;
pub mod removal;
pub mod setup;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod writes_tests;

use chrono::{Datelike, Timelike};

use crate::clock::Zone;
use crate::computer_labels::{Called, Machines};
pub use crate::sizes::size;
use crate::sizes::{tenths, unit_of};
use crate::times::{day_words, days_from, local};
pub use crate::times::{duration, taken_at, when};
use crate::wire::backup::{
    ChildKind, Computer, Entry, EntryKind, Outcome, Overview, PointKind, PointState, RestorePoint,
    Run, Running, State, Trigger, Usage,
};

/// The place's name, in the rail and over the page.
pub const TITLE: &str = "Backup & Restore";

/// What the Restore points card says after the count: engram keeps each
/// restore point a week, then two more days in which it can still be
/// restored. This is engram's rule, not a value on the wire.
const KEPT_RULE: &str = "each kept 7 days, then 2 more days restorable";

/// What the restore dialog says under the folder.
pub const DIALOG_SAYS: &str = concat!(
    "The files go into this folder. Nothing outside it changes, and CortexKit goes on with the \
     data it has. Restore asks you to ",
    crate::panes::computer_check::verify_its_you!(mid),
    " first."
);

/// What the restore dialog says while engram waits for the computer's check
/// before it answers the start.
pub const WAITING_FOR_CHECK: &str = crate::panes::computer_check::WAITING;

/// Beside the buttons of a box whose write engram asks this computer's
/// check for: a deletion always, and an export.
pub const ASKS_CHECK: &str = "This computer asks you to verify it\u{2019}s you.";

/// The folder, under the person's home, that restores go into by default.
pub const RESTORED: &str = "Restored";

/// The colour a state is drawn in. The front end maps each to its palette.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Ok,
    Warn,
    Danger,
    Quiet,
}

// ---- Sizes and counts ----

/// A size in another size's unit, to one decimal: "0.7 GB" beside "38.4 GB".
fn size_in(bytes: u64, (unit, name): (f64, &str)) -> String {
    format!("{} {name}", tenths(bytes as f64 / unit))
}

/// "2.5 of 6.1 GB": how much of a total is done, in the total's unit.
pub fn of(done: u64, total: u64) -> String {
    let unit = unit_of(total);
    format!("{} of {}", tenths(done as f64 / unit.0), size(total))
}

/// A count with its thousands marked: "2,930".
pub fn count(n: u64) -> String {
    let digits = n.to_string();
    let mut words = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            words.push(',');
        }
        words.push(digit);
    }
    words
}

/// "1 item", "14 items".
pub fn items(n: u64) -> String {
    plural(n, "item", "items")
}

fn plural(n: u64, one: &str, many: &str) -> String {
    format!("{} {}", count(n), if n == 1 { one } else { many })
}

// ---- Times ----

/// The last backup within a sentence: "today at 03:12", "yesterday at
/// 03:05", "2 days ago".
pub fn last_backup(ms: i64, now: i64, zone: Zone) -> String {
    let (Some(at), Some(today)) = (local(ms, zone), local(now, zone)) else {
        return String::new();
    };
    let clock = at.format("%H:%M");
    match days_from(at.date_naive(), today.date_naive()) {
        ..=0 => format!("today at {clock}"),
        1 => format!("yesterday at {clock}"),
        days => format!("{days} days ago"),
    }
}

/// The next backup within a sentence: "tonight at 03:00" for the coming
/// night (from 18:00 today to 06:00 tomorrow), "today at 15:00", "tomorrow
/// at 09:00", or "Sat 5 Dec at 03:00".
pub fn next_backup(ms: i64, now: i64, zone: Zone) -> String {
    let (Some(at), Some(today)) = (local(ms, zone), local(now, zone)) else {
        return String::new();
    };
    let clock = at.format("%H:%M");
    match days_from(today.date_naive(), at.date_naive()) {
        0 if at.hour() >= 18 => format!("tonight at {clock}"),
        1 if at.hour() < 6 => format!("tonight at {clock}"),
        ..=0 => format!("today at {clock}"),
        1 => format!("tomorrow at {clock}"),
        _ => format!("{} at {clock}", day_words(&at, today.date_naive())),
    }
}

/// A date: "3 Dec", with the year when it isn't this year's.
pub fn date(ms: i64, now: i64, zone: Zone) -> String {
    let (Some(at), Some(today)) = (local(ms, zone), local(now, zone)) else {
        return String::new();
    };
    if at.year() == today.year() {
        at.format("%-d %b").to_string()
    } else {
        at.format("%-d %b %Y").to_string()
    }
}

/// A word's first letter in lower case, to put "Today 03:12" inside a
/// sentence.
fn lower_first(words: &str) -> String {
    let mut chars = words.chars();
    match chars.next() {
        Some(first) if words.starts_with("Today") || words.starts_with("Yesterday") => {
            first.to_lowercase().chain(chars).collect()
        }
        _ => words.into(),
    }
}

// ---- The head ----

/// The page's head: one line on how backups stand, its dot, whether backups
/// are paused (so the button resumes them), and engram's own sentence shown
/// under it while paused or failing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Head {
    pub line: String,
    pub tone: Tone,
    pub paused: bool,
    pub notice: Option<String>,
    /// Under the notice: the pause hasn't stopped the backup that runs yet.
    pub stopping: Option<&'static str>,
}

/// Engram calls backups `failing` also when they run and only leave a module
/// or a project out. It gives this code only when nothing worse is wrong.
fn only_partly(overview: &Overview) -> bool {
    overview.code.as_deref() == Some("backup_health_degraded") && overview.last_backup_at.is_some()
}

/// Engram also says `failing` while a computer was removed and the backup
/// keys haven't changed since. Backups go on, and its sentence says whether
/// that ends by itself or which computer to remove once more.
fn key_change_owed(overview: &Overview) -> bool {
    overview.code.as_deref() == Some("key_change_owed")
}

/// Whether this computer's backups are gone with the account they were in.
/// The card that offers to turn backup on is a new computer's and says nothing
/// of it, so Engram's sentence stands above that card.
pub fn account_gone(overview: &Overview) -> bool {
    overview.code.as_deref() == Some("account_gone")
}

/// Whether backup is on for this computer, so that there is something to pause
/// and a limit to change. An engram that says nothing of turning it on leaves
/// both, as does a state this app doesn't know.
pub fn is_on(overview: &Overview) -> bool {
    use setup::State::{On, Unknown};
    overview
        .setup
        .as_ref()
        .is_none_or(|setup| matches!(setup.state, On | Unknown))
}

pub fn head(overview: &Overview, now: i64, zone: Zone) -> Head {
    let last = overview.last_backup_at.map_or_else(
        || "no backup yet".to_owned(),
        |at| format!("last backup {}", last_backup(at, now, zone)),
    );
    let (state, tone) = match overview.state {
        State::UpToDate => ("Up to date", Tone::Ok),
        State::BackingUp => ("Backing up now", Tone::Ok),
        State::Paused => ("Paused", Tone::Warn),
        State::Behind => ("Behind", Tone::Warn),
        State::Failing if only_partly(overview) => ("Backed up, but not everything", Tone::Warn),
        State::Failing if key_change_owed(overview) => ("Backups go on", Tone::Warn),
        State::Failing => ("Not backing up", Tone::Danger),
        // Nothing uploads until credit is added, as when backups fail;
        // engram's sentence under the line says what happens next.
        State::OutOfCredit => ("Not backing up", Tone::Danger),
        State::Unknown => ("", Tone::Quiet),
    };
    let line = match overview.state {
        State::Unknown => overview.sentence.clone().unwrap_or_else(|| {
            let mut last = last.clone();
            if let Some(first) = last.get_mut(0..1) {
                first.make_ascii_uppercase();
            }
            last
        }),
        State::UpToDate => match overview.next_backup_at {
            Some(next) => format!("{state} · {last} · next {}", next_backup(next, now, zone)),
            None => format!("{state} · {last}"),
        },
        _ => format!("{state} · {last}"),
    };
    let paused = overview.paused.is_some() || overview.state == State::Paused;
    let notice = match overview.state {
        State::Paused | State::Failing | State::OutOfCredit => overview.sentence.clone(),
        State::Unknown => None,
        _ if paused => overview.sentence.clone(),
        _ => None,
    };
    // A backup somebody starts during a pause goes on; its state is
    // `BackingUp`. Beside the state `Paused`, the running one comes to its end.
    let stopping = overview
        .running
        .filter(|_| overview.state == State::Paused)
        .map(|running| match running {
            Running::Uploading => "Stopping the upload…",
            Running::Other => "Stopping the backup…",
        });
    Head {
        line,
        tone,
        paused,
        notice,
        stopping,
    }
}

// ---- Storage ----

/// One part of the storage split, in the bar's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Current,
    Older,
    Freed,
    Recovery,
}

impl Part {
    pub const ALL: [Self; 4] = [Self::Current, Self::Older, Self::Freed, Self::Recovery];

    pub fn name(self) -> &'static str {
        match self {
            Self::Current => "Current backups",
            Self::Older => "Older restore points",
            Self::Freed => "Freed within 2 days",
            Self::Recovery => "Recovery copy",
        }
    }

    /// The field of `backup.usage` this part shows.
    fn bytes(self, usage: &Usage) -> Option<u64> {
        match self {
            Self::Current => usage.live_bytes,
            Self::Older => usage.abandoned_kept_bytes,
            Self::Freed => usage.deleting_bytes,
            Self::Recovery => usage.recovery_copy_bytes,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Slice {
    pub part: Part,
    /// Its size, or a dash when engram didn't give it.
    pub size: String,
    /// Its share of the limit, in percent; none when either is unknown.
    pub share: Option<f32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Storage {
    /// "38.4 GB of 100 GB", or a dash before both are known.
    pub big: String,
    pub slices: Vec<Slice>,
    /// When it fills, and whether that is soon enough to warn.
    pub forecast: Option<(String, bool)>,
}

/// Under the restore points, where reading those before them failed. The
/// app goes on trying quietly.
pub const OLDER_UNREAD: &str = "The older restore points couldn\u{2019}t be read.";
pub const TRY_AGAIN: &str = "Try again";

const DASH: &str = "\u{2014}";

const DAY: i64 = 86_400_000;

/// Within this many days a forecast is drawn as a warning.
const SOON: i64 = 14;

pub fn storage(usage: Option<&Usage>, overview: Option<&Overview>, now: i64) -> Storage {
    let used = usage
        .and_then(|usage| usage.used_bytes)
        .or(overview.and_then(|overview| overview.used_bytes));
    let limit = usage
        .and_then(|usage| usage.limit_bytes)
        .or(overview.and_then(|overview| overview.limit_bytes));
    let big = match (used, limit) {
        (Some(used), Some(limit)) => format!("{} of {}", size(used), size(limit)),
        _ => DASH.into(),
    };
    // The parts are worded in the unit of what is used, so a small part reads
    // "0.7 GB" beside "38.4 GB".
    let unit = used.map(unit_of);
    let slices = Part::ALL
        .into_iter()
        .map(|part| {
            let bytes = usage.and_then(|usage| part.bytes(usage));
            Slice {
                part,
                size: match (bytes, unit) {
                    (Some(bytes), Some(unit)) => size_in(bytes, unit),
                    (Some(bytes), None) => size(bytes),
                    (None, _) => DASH.into(),
                },
                share: match (bytes, limit) {
                    (Some(bytes), Some(limit)) if limit > 0 => {
                        Some((bytes as f64 / limit as f64 * 100.).clamp(0., 100.) as f32)
                    }
                    _ => None,
                },
            }
        })
        .collect();
    Storage {
        big,
        slices,
        forecast: forecast(usage, overview, now),
    }
}

fn forecast(
    usage: Option<&Usage>,
    overview: Option<&Overview>,
    now: i64,
) -> Option<(String, bool)> {
    let full_by = match usage.and_then(|usage| usage.forecast) {
        Some(forecast) => forecast.full_by,
        None if usage.is_some_and(|usage| usage.forecast_unavailable.is_some()) => {
            return Some(("Too early to say when it fills.".into(), false));
        }
        None => Some(overview?.full_by?),
    };
    let Some(full_by) = full_by else {
        return Some((
            "At the last week\u{2019}s pace, it isn\u{2019}t filling up.".into(),
            false,
        ));
    };
    if full_by <= now {
        return Some(("The storage is full.".into(), true));
    }
    let days = (full_by - now + DAY - 1) / DAY;
    let span = match days {
        ..14 => plural(days as u64, "day", "days"),
        14..60 => plural(((days as f64) / 7.).round() as u64, "week", "weeks"),
        60..730 => plural(((days as f64) / 30.44).round() as u64, "month", "months"),
        _ => plural(((days as f64) / 365.).round() as u64, "year", "years"),
    };
    Some((
        format!("At the last week\u{2019}s pace, full in about {span}."),
        days < SOON,
    ))
}

// ---- Computers ----

/// The account's computers, each with what it is called on every page for a
/// name. The place's rules take the list from here.
pub fn named(computers: &[Computer], called: &Machines<'_>) -> Vec<Computer> {
    // The fleet's id is the one the other pages know. Without it a computer
    // goes by the name it wrote for itself.
    let id = |one: &'_ Computer| one.machine.clone().unwrap_or_else(|| one.computer.clone());
    let ids: Vec<_> = computers.iter().map(id).collect();
    let sent = computers.iter().map(|one| one.name.as_deref());
    let labels = called.list(ids.iter().map(String::as_str).zip(sent));
    let here = called.here().map(Called::label);
    computers
        .iter()
        .zip(&ids)
        .map(|(computer, id)| {
            let label = labels.get(id).map(Called::label);
            let here = here.filter(|_| computer.this_computer);
            Computer {
                name: here.or(label).map(str::to_owned),
                ..computer.clone()
            }
        })
        .collect()
}

/// A computer's name in a list from [`named`], else the added-date fallback
/// the place has always shown for a computer without one.
pub fn computer_name(computer: &Computer, now: i64, zone: Zone) -> String {
    match (&computer.name, computer.this_computer, computer.added_at) {
        (Some(name), ..) => name.clone(),
        (None, true, _) => "This computer".into(),
        (None, false, Some(added)) => format!("Computer added {}", date(added, now, zone)),
        (None, false, None) => "Another computer".into(),
    }
}

/// The name of the computer `id`, from the account's computers when they
/// have been read.
pub fn name_of(
    id: &str,
    here: bool,
    computers: Option<&[Computer]>,
    now: i64,
    zone: Zone,
) -> String {
    computers
        .into_iter()
        .flatten()
        .find(|computer| computer.computer == id)
        .map(|computer| computer_name(computer, now, zone))
        .unwrap_or_else(|| {
            if here {
                "This computer".into()
            } else {
                "Another computer".into()
            }
        })
}

/// The name the computer `id` gave itself, where one is known. A computer
/// that was removed from the account may not be listed any more.
pub fn own_name<'a>(id: &str, computers: Option<&'a [Computer]>) -> Option<&'a str> {
    computers?
        .iter()
        .find(|computer| computer.computer == id)?
        .name
        .as_deref()
        .filter(|name| !name.trim().is_empty())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComputerRow {
    pub id: String,
    pub name: String,
    pub here: bool,
    pub line: String,
    /// The row offers [`removal::FINISH`].
    pub finish_removal: bool,
}

/// The Computers card: this computer first, each with its last backup and
/// how many restore points it keeps. A computer whose removal somebody has to
/// finish says so instead.
pub fn computer_rows(computers: &[Computer], now: i64, zone: Zone) -> Vec<ComputerRow> {
    let mut rows: Vec<_> = computers.iter().collect();
    rows.sort_by_key(|computer| !computer.this_computer);
    rows.into_iter()
        .map(|computer| {
            if computer.key_change_owed {
                return ComputerRow {
                    id: computer.computer.clone(),
                    name: if computer.removed && computer.name.is_none() {
                        removal::UNNAMED.into()
                    } else {
                        computer_name(computer, now, zone)
                    },
                    here: computer.this_computer,
                    line: if computer.removed {
                        removal::REMOVED
                    } else {
                        removal::UNFINISHED
                    }
                    .into(),
                    finish_removal: true,
                };
            }
            let mut parts = Vec::new();
            match computer.last_backup_at {
                Some(at) => parts.push(format!("Last backup {}", last_backup(at, now, zone))),
                // A known summary with no backup is "behind" with no time.
                None if computer.state.is_some() => parts.push("No backup yet".into()),
                None => {}
            }
            if let Some(points) = computer.restore_points {
                parts.push(plural(points, "restore point", "restore points"));
            }
            ComputerRow {
                id: computer.computer.clone(),
                name: computer_name(computer, now, zone),
                here: computer.this_computer,
                line: if parts.is_empty() {
                    DASH.into()
                } else {
                    parts.join(" · ")
                },
                finish_removal: false,
            }
        })
        .collect()
}

// ---- Recent backups ----

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunRow {
    pub when: String,
    pub size: Option<String>,
    /// Drawn with the alert mark: a failed or skipped run.
    pub failed: bool,
    /// Why it failed or was skipped or, for any other run, what became of its
    /// upload.
    pub reason: Option<String>,
}

/// How many runs the Recent backups card shows.
pub const RECENT: usize = 4;

pub fn run_rows(runs: &[Run], now: i64, zone: Zone) -> Vec<RunRow> {
    runs.iter()
        .take(RECENT)
        .map(|run| {
            let when = when(run.started_at, now, zone);
            let skipped = run.outcome == Outcome::Skipped || run.trigger == Trigger::Skipped;
            match run.outcome {
                _ if skipped => RunRow {
                    when,
                    size: None,
                    failed: true,
                    reason: Some(
                        run.reason
                            .clone()
                            .unwrap_or_else(|| "This backup was skipped.".into()),
                    ),
                },
                Outcome::Failed => RunRow {
                    when,
                    size: None,
                    failed: true,
                    reason: Some(
                        run.reason
                            .clone()
                            .unwrap_or_else(|| "This backup didn\u{2019}t finish.".into()),
                    ),
                },
                Outcome::Staged => RunRow {
                    when: format!("{when} · saved here, upload waiting"),
                    size: None,
                    failed: false,
                    // engram says why an upload it had begun stopped, and
                    // when it goes on.
                    reason: run.reason.clone(),
                },
                Outcome::Published | Outcome::Skipped | Outcome::Unknown => RunRow {
                    when: match run.ended_at {
                        Some(ended) => format!("{when} · {}", duration(ended - run.started_at)),
                        None => when,
                    },
                    size: run.bytes_uploaded.map(size),
                    failed: false,
                    reason: None,
                },
            }
        })
        .collect()
}

// ---- Restore points ----

/// "Daily" or "Manual"; nothing when engram didn't say.
pub fn kind_word(kind: Option<PointKind>) -> &'static str {
    match kind {
        Some(PointKind::Scheduled) => "Daily",
        Some(PointKind::Manual) => "Manual",
        Some(PointKind::Unknown) | None => "",
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PointRow {
    pub when: String,
    pub kind: &'static str,
    /// "14 items · 214 MB new", or a dash when neither is known.
    pub holds: String,
    /// "Kept until 9 Dec" for a point past its kept days.
    pub state: Option<String>,
}

pub fn point_row(point: &RestorePoint, now: i64, zone: Zone) -> PointRow {
    let parts: Vec<String> = [
        point.entries.map(items),
        point.new_bytes.map(|bytes| format!("{} new", size(bytes))),
    ]
    .into_iter()
    .flatten()
    .collect();
    PointRow {
        when: when(point.captured_at, now, zone),
        kind: kind_word(point.kind),
        holds: if parts.is_empty() {
            DASH.into()
        } else {
            parts.join(" · ")
        },
        state: match point.state {
            PointState::RestorableUntil => point
                .restorable_until
                .map(|until| format!("Kept until {}", date(until, now, zone))),
            PointState::Removing => Some("Being removed".into()),
            PointState::Kept | PointState::Unknown => None,
        },
    }
}

/// The restore points of one computer, newest first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group<'a> {
    pub computer: &'a str,
    pub name: String,
    /// "This computer", beside this computer's own name.
    pub note: Option<&'static str>,
    pub points: Vec<&'a RestorePoint>,
}

/// The list's groups: this computer first, then the others in engram's
/// order, each newest first.
pub fn groups<'a>(
    points: &'a [RestorePoint],
    computers: Option<&[Computer]>,
    now: i64,
    zone: Zone,
) -> Vec<Group<'a>> {
    let mut groups: Vec<Group<'a>> = Vec::new();
    for point in points {
        match groups
            .iter_mut()
            .find(|group| group.computer == point.computer)
        {
            Some(group) => group.points.push(point),
            None => {
                let name = name_of(&point.computer, point.this_computer, computers, now, zone);
                groups.push(Group {
                    computer: &point.computer,
                    note: (point.this_computer && name != "This computer")
                        .then_some("This computer"),
                    name,
                    points: vec![point],
                })
            }
        }
    }
    groups.sort_by_key(|group| {
        group
            .points
            .first()
            .is_none_or(|point| !point.this_computer)
    });
    for group in &mut groups {
        group
            .points
            .sort_by_key(|point| std::cmp::Reverse(point.generation));
    }
    groups
}

/// The restore points in the order the list draws them, which the arrow keys
/// follow.
pub fn order<'a>(groups: &[Group<'a>]) -> Vec<&'a RestorePoint> {
    groups
        .iter()
        .flat_map(|group| group.points.iter().copied())
        .collect()
}

/// The count beside the card's title: "12 kept · each kept 7 days, then 2
/// more days restorable". Each computer's own count of the points it keeps
/// is used when every computer gives one, as the list may not be read whole.
pub fn kept_line(points: &[RestorePoint], computers: Option<&[Computer]>) -> String {
    let counted: Option<u64> = computers
        .filter(|computers| !computers.is_empty())
        .and_then(|computers| {
            computers
                .iter()
                .map(|computer| computer.restore_points)
                .sum()
        });
    let kept = counted.unwrap_or_else(|| {
        points
            .iter()
            .filter(|point| point.state != PointState::Removing)
            .count() as u64
    });
    format!("{} kept · {KEPT_RULE}", count(kept))
}

// ---- A restore point opened ----

/// A part's name as the person reads it, and the help its row gives on
/// hover: a path's last folder with the whole path as help, and a module's
/// data by the module's own plain name (`module_name` looks it up), or the
/// id when no name is known.
pub fn entry_name(
    entry: &Entry,
    module_name: impl Fn(&str) -> Option<String>,
) -> (String, Option<String>) {
    let id = entry.entry.as_str();
    if entry.kind == EntryKind::ModuleDatabase {
        let named = module_name(id).or_else(|| {
            let module = id.split(['/', ':']).find(|part| !part.is_empty())?;
            module_name(module)
        });
        return match named {
            Some(name) => (name, Some(id.to_owned())),
            None => (id.to_owned(), None),
        };
    }
    let trimmed = id.trim_end_matches(['/', '\\']);
    match trimmed.rsplit(['/', '\\']).next() {
        Some(last) if !last.is_empty() && last != trimmed => (last.to_owned(), Some(id.to_owned())),
        _ => (id.to_owned(), None),
    }
}

/// What a part holds, beside its name: "412 items", or "repository".
pub fn entry_items(entry: &Entry) -> Option<String> {
    match entry.kind {
        EntryKind::Repo => Some("repository".into()),
        _ => entry.items.map(items),
    }
}

/// Whether a part opens to its files: a module's data can only be restored
/// whole.
pub fn opens(kind: EntryKind) -> bool {
    matches!(
        kind,
        EntryKind::Folder | EntryKind::Repo | EntryKind::Settings
    )
}

/// Whether a file or folder inside a part opens.
pub fn child_opens(kind: ChildKind) -> bool {
    kind == ChildKind::Folder
}

/// The line under an opened restore point's title: the computer, the kind
/// of backup and, at its top, how many parts it holds.
pub fn opened_sub(point: &RestorePoint, computer: &str, top: bool) -> String {
    let mut parts = vec![computer.to_owned()];
    match point.kind {
        Some(PointKind::Scheduled) => parts.push("daily backup".into()),
        Some(PointKind::Manual) => parts.push("manual backup".into()),
        _ => {}
    }
    if top && let Some(entries) = point.entries {
        parts.push(items(entries));
    }
    parts.join(" · ")
}

/// The line under a page of a folder's files, while more pages remain:
/// "Showing 5 of 214 · more load as you scroll", or without the total
/// where engram doesn't give it.
pub fn more_line(shown: usize, total: Option<u64>) -> String {
    match total {
        Some(total) if total >= shown as u64 => format!(
            "Showing {} of {} · more load as you scroll",
            count(shown as u64),
            count(total)
        ),
        _ => format!("Showing {} · more load as you scroll", count(shown as u64)),
    }
}

// ---- The restore dialog ----

pub fn dialog_title(name: &str) -> String {
    format!("Restore {name}")
}

/// "From today 03:12 · mac-garden · 6.1 GB".
pub fn dialog_sub(
    point: &RestorePoint,
    computer: &str,
    bytes: Option<u64>,
    now: i64,
    zone: Zone,
) -> String {
    let mut parts = vec![
        format!("From {}", lower_first(&when(point.captured_at, now, zone))),
        computer.to_owned(),
    ];
    parts.extend(bytes.map(size));
    parts.join(" · ")
}

/// The folder a part restores into unless the person picks another, under
/// their home: "Restored/Context and Memory Manager 2026-12-07", dated by the
/// restore point so two restores of different points don't meet. It is built
/// from parts so the system's own separator joins them: a "/" inside a
/// Windows path would show as "~\Restored/…" and mix two kinds of path.
pub fn default_folder(name: &str, captured_at: i64, zone: Zone) -> std::path::PathBuf {
    let date = local(captured_at, zone)
        .map_or_else(String::new, |at| format!(" {}", at.format("%Y-%m-%d")));
    // A name can't hold a path separator; one would make another folder.
    let name: String = name
        .chars()
        .map(|c| {
            if matches!(c, '/' | '\\' | ':') {
                '-'
            } else {
                c
            }
        })
        .collect();
    std::path::Path::new(RESTORED).join(format!("{name}{date}"))
}

/// A folder as the person reads it: under their home, from "~".
pub fn shown_path(path: &str, home: Option<&str>) -> String {
    let Some(home) = home.map(|home| home.trim_end_matches(['/', '\\'])) else {
        return path.into();
    };
    match path.strip_prefix(home) {
        Some("") => "~".into(),
        Some(rest) if rest.starts_with(['/', '\\']) => format!("~{rest}"),
        _ => path.into(),
    }
}

// ---- Keys ----

/// The keys the status bar names: inside a restore point, or on the list,
/// where p pauses or resumes backups while they are on.
pub fn hints(opened: bool, overview: Option<&Overview>, zone: Zone) -> crate::pane_keys::Hints {
    if opened {
        return crate::pane_keys::BACKUP_OPENED;
    }
    match overview {
        Some(overview) if !is_on(overview) => crate::pane_keys::BACKUP_OFF,
        Some(overview) if head(overview, 0, zone).paused => crate::pane_keys::BACKUP_PAUSED,
        _ => crate::pane_keys::BACKUP,
    }
}
