//! What the Computers card says of a computer that was removed from the
//! backup while the backup keys stayed the same, and what a press on its
//! button came to.

use super::jobs::{self, Action};
use crate::wire::backup::Failure;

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
        // read again and leaves the row out.
        "device_not_found" => "It\u{2019}s already finished.".into(),
        _ => jobs::refusal(Action::Remove, refusal),
    }
}
