//! The box that exports one of this computer's restore points into a new
//! folder: its words, and the folder it offers. The export then runs as a
//! job, whose line is `jobs`'s.

use std::path::{Path, PathBuf};

use crate::clock::Zone;
use crate::wire::backup::{PointState, RestorePoint};

use super::{local, taken_at};

/// An opened restore point's button that opens the export box.
pub const EXPORT: &str = "Export\u{2026}";
/// What the export box says under its question.
pub const SAYS: &str = "Every file it holds is copied into a new folder, as it was then. Nothing in your backups changes.";
/// Before the folder the export goes into.
pub const INTO: &str = "Into";
/// The folder, under the person's home, that exports go into by default.
pub const EXPORTS: &str = "Exports";

/// Whether a restore point can be exported here: only this computer's own
/// can, and not one already being removed.
pub fn offered(point: &RestorePoint) -> bool {
    point.this_computer && point.state != PointState::Removing
}

/// "Export the restore point from today at 08:00?"
pub fn title(point: &RestorePoint, now: i64, zone: Zone) -> String {
    format!(
        "Export the restore point from {}?",
        taken_at(point.captured_at, now, zone)
    )
}

/// The new folder's own name: the computer and when the restore point was
/// taken, "Example computer 2027-01-15 08.00". The time is written with a
/// dot, since a colon can't stand in a folder's name on every system, and a
/// path separator in the computer's name would make another folder.
pub fn folder_name(computer: &str, captured_at: i64, zone: Zone) -> String {
    let computer: String = computer
        .chars()
        .map(|c| {
            if matches!(c, '/' | '\\' | ':') {
                '-'
            } else {
                c
            }
        })
        .collect();
    match local(captured_at, zone) {
        Some(at) => format!("{computer} {}", at.format("%Y-%m-%d %H.%M")),
        None => computer,
    }
}

/// The folder an export goes into unless the person picks another place:
/// "Exports/Example computer 2027-01-15 08.00", under their home. engram
/// makes the folders above it, and refuses a folder that is already there.
pub fn default_folder(computer: &str, captured_at: i64, zone: Zone) -> PathBuf {
    Path::new(EXPORTS).join(folder_name(computer, captured_at, zone))
}
