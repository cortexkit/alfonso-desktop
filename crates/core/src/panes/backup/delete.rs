//! Deleting restore points: why an opened restore point can't be deleted,
//! the box that confirms deleting it, the box under a computer's heading
//! that deletes every restore point older than a span or, for a computer that
//! was removed, all of them, and engram's refusals in plain words.
//!
//! engram previews a deletion before it is sent, and asks this computer's
//! check (Touch ID, Windows Hello or the password) for every deletion, even
//! one from this app.

use crate::clock::Zone;
use crate::wire::backup::{Computer, Failure, Kept, Plan, RestorePoint};

use super::jobs::{self, Action};
use super::{count, date, size, taken_at};

/// An opened restore point's button that previews deleting it.
pub const DELETE: &str = "Delete\u{2026}";
/// The delete box's button that deletes one restore point.
pub const DELETE_ONE: &str = "Delete restore point";
/// The check was cancelled at the computer.
pub const DECLINED: &str = concat!(
    "Nothing was deleted. ",
    crate::panes::computer_check::verify_its_you!(did_not_complete),
    "."
);
/// The restore points no longer stand as the preview showed them: the place
/// reads them and the preview again, and the person looks at it anew.
pub const CHANGED: &str = "The restore points changed. Check again.";
/// The quiet action on a computer's heading in the restore point list.
pub const OLDER: &str = "Delete older\u{2026}";
/// The head of the box that action opens, above the spans to pick.
pub const OLDER_HEAD: &str = "Delete restore points older than";

/// The quiet action after [`OLDER`] on the heading of a computer that was
/// removed.
/// The last points that hold the only copy of some files go only when all that
/// are left are chosen together, which no span is sure to do.
pub const ALL: &str = "Delete all\u{2026}";

/// The reasons engram gives for keeping a point that this file looks for.
const IN_USE: &str = "in_use";
const LAST_COPY: &str = "holds_last_copy";

/// Why an opened restore point can't be deleted, said where its Delete…
/// would stand. None for a point already being removed, whose row says so,
/// and none where engram couldn't tell.
pub fn blocker(reason: &str) -> Option<&'static str> {
    match reason {
        "newest" => Some("The newest restore point can\u{2019}t be deleted."),
        IN_USE => Some("A restore or export is using it."),
        LAST_COPY => Some("It holds the only copy of some files."),
        _ => None,
    }
}

/// What an opened restore point's head offers about deleting it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deletable {
    /// Delete…
    Offered,
    /// A quiet line saying why it can't go.
    Blocked(&'static str),
    /// Nothing: an engram that doesn't say, a point already being removed,
    /// or a reason this app doesn't know.
    Silent,
}

pub fn deletable(point: &RestorePoint) -> Deletable {
    match (point.deletable, point.deletable_reason.as_deref()) {
        (Some(true), _) => Deletable::Offered,
        (Some(false), Some(reason)) => {
            blocker(reason).map_or(Deletable::Silent, Deletable::Blocked)
        }
        _ => Deletable::Silent,
    }
}

/// The quiet line for `why` the opened `point` can't be deleted. `removed` is
/// its computer if that was removed: then the last copies of its files can
/// still go, with everything else it left.
pub fn blocked(point: &RestorePoint, why: &'static str, removed: Option<&Computer>) -> String {
    match removed {
        Some(computer) if point.deletable_reason.as_deref() == Some(LAST_COPY) => {
            let name = name_of(computer);
            format!("{why} It goes only together with all others of {name}.")
        }
        _ => why.into(),
    }
}

fn name_of(computer: &Computer) -> &str {
    let name = computer.name.as_deref();
    name.filter(|name| !name.trim().is_empty())
        .unwrap_or(UNNAMED)
}

/// Whether a computer's heading offers to delete its older restore points:
/// when engram says one of its points listed can be deleted now.
pub fn offers_older<'a>(points: impl IntoIterator<Item = &'a RestorePoint>) -> bool {
    points
        .into_iter()
        .any(|point| point.deletable == Some(true))
}

/// Why a restore point a preview chose stays, as a sentence of its own.
pub fn kept_sentence(reason: &str) -> &'static str {
    match reason {
        "removing" => "It is already being removed.",
        "changed" => CHANGED,
        _ => blocker(reason).unwrap_or(concat!(
            crate::module_name!(ENGRAM),
            " can\u{2019}t delete it now."
        )),
    }
}

/// "Delete the restore point from today at 08:00?"
pub fn one_title(point: &RestorePoint, now: i64, zone: Zone) -> String {
    format!(
        "Delete the restore point from {}?",
        taken_at(point.captured_at, now, zone)
    )
}

/// What deleting one restore point means, with how much it frees at most
/// when engram knows. `name` is the name of the point's computer, where known.
pub fn one_says(plan: &Plan, name: Option<&str>) -> String {
    let frees = plan.frees_about_bytes.map_or_else(String::new, |bytes| {
        format!(
            " This frees up to {} once the nightly cleanup runs.",
            size(bytes)
        )
    });
    if plan.removes_last {
        let name = name.unwrap_or(UNNAMED);
        return format!(
            "This is the last restore point of {name}. Once it\u{2019}s deleted, nothing of {name} is left in your backups, and you can\u{2019}t restore anything from it.{frees}"
        );
    }
    format!(
        "You can\u{2019}t restore anything from it afterwards.{frees} Your other restore points stay."
    )
}

/// A computer whose name isn't known, inside a sentence. Its heading stands
/// right above the box.
const UNNAMED: &str = "that computer";

/// Why the one restore point previewed can't go, when the preview keeps
/// it instead of deleting it.
pub fn one_kept(plan: &Plan) -> Option<&'static str> {
    if !plan.delete.is_empty() {
        return None;
    }
    Some(
        plan.keep
            .first()
            .map_or(CHANGED, |kept| kept_sentence(&kept.reason)),
    )
}

/// A span the older-than box offers, counted back from now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Span {
    Week,
    Month,
    Quarter,
}

impl Span {
    pub const ALL: [Self; 3] = [Self::Week, Self::Month, Self::Quarter];
    /// The span picked when the box opens.
    pub const FIRST: Self = Self::Month;

    pub fn words(self) -> &'static str {
        match self {
            Self::Week => "1 week",
            Self::Month => "1 month",
            Self::Quarter => "3 months",
        }
    }

    /// The span in milliseconds: a month counted as 30 days.
    pub fn millis(self) -> i64 {
        const DAY: i64 = 86_400_000;
        match self {
            Self::Week => 7 * DAY,
            Self::Month => 30 * DAY,
            Self::Quarter => 90 * DAY,
        }
    }

    /// The instant the restore points chosen were taken before.
    pub fn before(self, now: i64) -> i64 {
        now - self.millis()
    }
}

/// "3 restore points", "1 restore point".
fn points(n: u64) -> String {
    super::plural(n, "restore point", "restore points")
}

/// The most common reason the restore points kept stay for; the first one
/// listed among equals.
fn most_common(keep: &[Kept]) -> Option<&str> {
    let mut best: Option<(&str, usize)> = None;
    for kept in keep {
        let n = keep
            .iter()
            .filter(|other| other.reason == kept.reason)
            .count();
        if best.is_none_or(|(_, most)| n > most) {
            best = Some((&kept.reason, n));
        }
    }
    best.map(|(reason, _)| reason)
}

/// A sentence made a clause after a colon: its first letter in lower case
/// and its last full stop left out.
fn clause(sentence: &str) -> String {
    let sentence = sentence.strip_suffix('.').unwrap_or(sentence);
    let mut chars = sentence.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_lowercase().chain(chars).collect()
    })
}

/// What the box under a heading says once its preview is read, and the words of
/// its delete button; no button when there is nothing to delete, and the
/// box then offers only Close.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Older {
    pub lines: Vec<String>,
    pub button: Option<String>,
}

/// "Delete all restore points of Attic laptop?"
pub fn all_title(name: Option<&str>) -> String {
    format!("Delete all restore points of {}?", name.unwrap_or(UNNAMED))
}

/// What the box says that deletes all restore points of a computer that was
/// removed. `name` is the computer's, where known.
///
/// engram takes the oldest 256 at a time. While more are left it keeps the last
/// copies among those out as well, without counting them in `remaining`: they
/// go with the next deletion. While a restore or export reads one of the
/// points, they wait for that instead, so deleting again wouldn't take them.
pub fn all(plan: &Plan, name: Option<&str>) -> Older {
    let name = name.unwrap_or(UNNAMED);
    let in_use = plan.keep.iter().any(|kept| kept.reason == IN_USE);
    let why = |keep: &[Kept]| {
        let reason = if in_use {
            Some(IN_USE)
        } else {
            most_common(keep)
        };
        reason.map(|reason| clause(kept_sentence(reason)))
    };
    if plan.delete.is_empty() {
        let line = match why(&plan.keep) {
            Some(reason) => format!("No restore point of {name} can be deleted: {reason}."),
            None => format!("No restore point of {name} is left."),
        };
        return Older {
            lines: vec![line],
            button: None,
        };
    }
    let next = |kept: &Kept| kept.reason == LAST_COPY && !in_use;
    let (next, stays): (Vec<Kept>, Vec<Kept>) = plan.keep.iter().cloned().partition(next);
    let left = plan.remaining.unwrap_or(0) + next.len() as u64;
    let n = plan.delete.len() as u64;
    let mut lines = Vec::new();
    if plan.removes_last && plan.keep.is_empty() && left == 0 {
        let are = if n == 1 { "is" } else { "are" };
        lines.push(format!(
            "Deletes {}, all that {are} left of {name}.",
            points(n)
        ));
        lines.push(format!(
            "Nothing of {name} is left in your backups afterwards."
        ));
    } else {
        lines.push(format!("Deletes {} of {name}.", points(n)));
    }
    if let Some(bytes) = plan.frees_about_bytes {
        lines.push(format!(
            "Frees up to {} once the nightly cleanup runs.",
            size(bytes)
        ));
    }
    if let Some(reason) = why(&stays).filter(|_| !stays.is_empty()) {
        let k = stays.len() as u64;
        let stay = if k == 1 { "stays" } else { "stay" };
        lines.push(format!("{} of them {stay}: {reason}.", count(k)));
    }
    match left {
        0 => {}
        1 => lines.push("1 more is left. Delete again to remove it.".into()),
        more => lines.push(format!(
            "{} more are left. Delete again to remove them.",
            count(more)
        )),
    }
    Older {
        lines,
        button: Some(format!("Delete {}", points(n))),
    }
}

/// `name` is the name of the points' computer, where known.
pub fn older(plan: &Plan, name: Option<&str>, before: i64, now: i64, zone: Zone) -> Older {
    let day = date(before, now, zone);
    let reason = most_common(&plan.keep).map(|reason| clause(kept_sentence(reason)));
    if plan.delete.is_empty() {
        let line = match reason {
            Some(reason) => {
                format!("No restore point from before {day} can be deleted: {reason}.")
            }
            None => format!("No restore point is older than {day}."),
        };
        return Older {
            lines: vec![line],
            button: None,
        };
    }
    let n = plan.delete.len() as u64;
    let mut first = format!("Deletes {} from before {day}.", points(n));
    if let Some(bytes) = plan.frees_about_bytes {
        first.push_str(&format!(
            " Frees up to {} once the nightly cleanup runs.",
            size(bytes)
        ));
    }
    let mut lines = vec![first];
    if plan.removes_last {
        let name = name.unwrap_or(UNNAMED);
        lines.push(if n == 1 {
            format!(
                "This is the last restore point of {name}. Nothing of {name} is left in your backups afterwards."
            )
        } else {
            format!(
                "These are the last restore points of {name}. Nothing of {name} is left in your backups afterwards."
            )
        });
    }
    if let Some(reason) = reason {
        let k = plan.keep.len() as u64;
        let stay = if k == 1 { "stays" } else { "stay" };
        lines.push(format!("{} of them {stay}: {reason}.", count(k)));
    }
    match plan.remaining {
        Some(1) => lines.push("1 more is older than these. Delete again to remove it.".into()),
        Some(more) if more > 1 => lines.push(format!(
            "{} more are older than these. Delete again to remove them.",
            count(more)
        )),
        _ => {}
    }
    Older {
        lines,
        button: Some(format!("Delete {}", points(n))),
    }
}

/// A deletion engram refused, or whose answer was lost, in plain words, and
/// whether the restore points changed under the preview, so the place reads
/// them and the preview again before the person can press once more.
pub fn failure(failure: &Failure) -> (String, bool) {
    let Some(refusal) = failure.refusal() else {
        return (jobs::failure(Action::Delete, failure), false);
    };
    match refusal.code.as_str() {
        "operator_declined" => (DECLINED.into(), false),
        "restore_point_changed"
        | "restore_point_deleted"
        | "restore_point_is_newest"
        | "restore_point_in_use"
        | "restore_point_holds_last_copy" => (CHANGED.into(), true),
        _ if !refusal.ranks().is_empty() => (CHANGED.into(), true),
        "delete_not_supported_by_all_computers" => (UNSUPPORTED.into(), false),
        _ => (jobs::failure(Action::Delete, failure), false),
    }
}

/// Another computer of the account runs a Backup and Restore too old to
/// read a deletion, so engram deletes nothing yet.
pub const UNSUPPORTED: &str = concat!(
    "Another computer of this account needs a newer ",
    crate::module_name!(ENGRAM),
    " before restore points can be deleted."
);

/// A preview that couldn't be read, in plain words.
pub fn preview_failure(failure: &Failure) -> String {
    match failure.code() {
        Some("delete_not_supported_by_all_computers") => UNSUPPORTED.into(),
        _ => jobs::read_failure("what would be deleted", failure),
    }
}

/// A deletion engram answered as having removed nothing: the restore
/// points it would have taken were gone or changed by then.
pub fn nothing_deleted(plan: &Plan) -> bool {
    plan.deleted == Some(false)
}
