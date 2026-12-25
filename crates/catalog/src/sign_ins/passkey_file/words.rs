//! Every word the passkey file's strip and dialog show, in one place, so a
//! change to the wording is one edit here. The refusals the dialog shares
//! with the recovery key's come from [`super::super::recovery::words`].

use crate::sign_ins::recovery::words as key_words;
use crate::wire::recovery::Failure;

/// The strip's name for the file.
pub const TITLE: &str = "Passkey file";

pub const NONE_STATUS: &str = "None for this key yet";
/// Followed by the day the newest file was made.
pub const MADE_STATUS: &str = "Made";
pub const LINE: &str = "A small file in your cloud drive that a passkey opens. If you lose this computer and the paper, it gives your recovery key back.";
pub const MADE_LINE: &str = "A passkey file opens this key. If you lose this computer and the paper, it gives your recovery key back.";
pub const OLDER_LINE: &str =
    "The recovery key was replaced, so files made before open the old key only. Make a new one.";
pub const MAKE_ACTION: &str = "Make a passkey file…";
pub const ANOTHER_ACTION: &str = "Make another…";

/// "Made 9 Dec", given the day.
pub fn made(day: &str) -> String {
    format!("{MADE_STATUS} {day}")
}

pub const DIALOG_TITLE: &str = "Make a passkey file";
pub const INTRO: [&str; 2] = [
    "This makes a passkey just for recovery, and a small file that only this passkey opens. Keep the file in your cloud drive, such as iCloud Drive or OneDrive.",
    RECOVER,
];
pub const CONTINUE: &str = key_words::CONTINUE;
/// While the system's own passkey window is open.
pub const IN_PASSKEY_WINDOW: &str = "Finish in the passkey window.";
/// While the vault seals the file, after this computer's own check.
pub const CHECKING: &str = key_words::CHECKING;

pub const UNSUPPORTED: &str =
    "Your passkey app can’t make a recovery passkey. Your paper still opens the vault.";
/// Opening a passkey file to take the other computers' key, when the
/// passkey answered but its passkey app gave no PRF output.
pub const CANT_OPEN: &str = "Your passkey app can’t open this file. Nothing changed.";
pub const PASSKEY_CANCELLED: &str = "The passkey wasn’t made. Nothing changed.";
pub const DECLINED: &str = concat!(
    crate::panes::computer_check::verify_its_you!(did_not_complete),
    ", so no file was made."
);
pub const EXPIRED: &str = "This took more than 10 minutes. Start again.";

pub const SAVE_TITLE: &str = "Save your passkey file";
pub const SAVE_BODY: &str = "Pick a folder in your cloud drive, so the file outlives this computer. It isn’t saved anywhere yet.";
pub const SAVE: &str = "Save…";

/// The file couldn't be written in `folder`, named as the saved step names
/// it.
pub fn not_saved(folder: &str) -> String {
    format!("The file couldn’t be saved in {folder}. Pick another folder.")
}

pub const SAVED_TITLE: &str = "Passkey file saved";

/// "Saved in iCloud Drive › CortexKit."
pub fn saved_in(folder: &str) -> String {
    format!("Saved in {folder}.")
}

pub const RECOVER: &str = "This file holds your recovery key, not your vault. If you lose every computer, you’ll also need a vault backup. Until the desktop can restore it, keep a password file or the 24 words on paper too.";

/// The system's own name for its file browser where the app names it.
pub const SHOW_IN_FOLDER: &str = if cfg!(target_os = "macos") {
    "Show in Finder"
} else {
    "Show in folder"
};
pub const DONE: &str = key_words::DONE;

/// The passkey's name in the person's passwords, from the kept key's id:
/// "CortexKit recovery 98eb7541".
pub fn passkey_name(recovery_key_id: &str) -> String {
    format!("CortexKit recovery {}", super::short_id(recovery_key_id))
}

/// The line under the file's name: "About 200 bytes · opened by the passkey
/// “CortexKit recovery 98eb7541”".
pub fn file_line(size: usize, passkey: &str) -> String {
    format!("{} · opened by the passkey “{passkey}”", about_bytes(size))
}

/// A file's size to the nearest hundred bytes, never under a hundred.
pub fn about_bytes(size: usize) -> String {
    let hundreds = size.saturating_add(50) / 100;
    format!("About {} bytes", hundreds.max(1) * 100)
}

/// Why no file was made, in plain words. `expired` says the request's ten
/// minutes had passed by this computer's clock: a vault that no longer knows
/// the request then has let it go for that.
pub fn refusal(failure: &Failure, expired: bool) -> &'static str {
    match failure.code() {
        Some("approval_declined") => DECLINED,
        Some("request_unknown") if expired => EXPIRED,
        _ => key_words::refusal(failure),
    }
}
