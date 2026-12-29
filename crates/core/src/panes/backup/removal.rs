//! What the place says of a computer that was removed from the backup, and
//! of one whose removal still waits for a person because the backup keys
//! stayed the same, with what a press on that one's button came to.

use super::jobs::{self, Action};
use crate::wire::backup::Failure;

/// Under the name of a computer that was removed and has only its restore
/// points left, before how many, and beside its name over those.
pub const DONE: &str = "Removed";

/// Beside the name over the restore points that this computer's old entry
/// left, from before it lost its backup keys and got new ones.
pub const OLD_ENTRY: &str = "Old entry of this computer";

/// The same under its name, in place of what is said of any other computer.
pub const OLD_ENTRY_GOES: &str = "Old entry of this computer, goes away by itself";

/// The button that changes the keys, after this computer's check.
pub const FINISH: &str = "Finish removing\u{2026}";

/// Under the name of a computer that is no longer in the backup.
pub const REMOVED: &str = "Removal isn\u{2019}t finished";

/// Under the name of one whose removal didn't get that far.
pub const UNFINISHED: &str = "Its removal isn\u{2019}t finished";

/// The name of a removed computer whose own name isn't known.
pub const UNNAMED: &str = "A removed computer";

/// What a press that brought back no finished removal came to.
pub fn after(failure: &Failure) -> String {
    let Failure::Refused(refusal) = failure else {
        return jobs::failure(Action::Remove, failure);
    };
    match refusal.code.as_str() {
        "recovery_key_outdated" => {
            "This computer doesn\u{2019}t have your current recovery key, so nothing changed. Bring it in on Sign-ins & keys, then try again.".into()
        }
        "recovery_key_changed" | "revoke_changed" => {
            "Something changed in the meantime, so nothing happened. Press Finish removing\u{2026} again.".into()
        }
        "recovery_key_missing" => {
            "Your vault has no recovery key, so nothing changed. Create one in Sign-ins & keys first.".into()
        }
        "rotation_unsettled" => {
            "An earlier try may still go through, so nothing changed. Try again later.".into()
        }
        "recovery_copy_limit" => {
            "Your account has no room for a new recovery copy right now, so nothing changed. Try again later.".into()
        }
        // It finished meanwhile, here or on another computer. The list is
        // read again and doesn't ask for it any more.
        "device_not_found" => "It\u{2019}s already finished.".into(),
        _ => jobs::refusal(Action::Remove, refusal),
    }
}
