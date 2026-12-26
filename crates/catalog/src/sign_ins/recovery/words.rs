//! Every word the recovery key's strip and dialog show, in one place, so a
//! change to the wording is one edit here.

use std::borrow::Cow;

use crate::panes::computer_check::verify_its_you;
use crate::wire::recovery::Failure;

/// The strip's name for the key.
pub const TITLE: &str = "Recovery key";

pub const NONE_STATUS: &str = "None yet";
pub const NONE_LINE: &str = "If this computer is lost or replaced, the recovery key’s 24 words are the only way to open your vault again, from a backup on a new computer.";
pub const UNFINISHED_STATUS: &str = "Change not finished";
pub const UNFINISHED_LINE: &str = "A change to the recovery key didn’t finish. Until it does, the key can’t be created or replaced.";
pub const UNREADABLE_STATUS: &str = "Can’t be read";
pub const UNREADABLE_LINE: &str = "The vault can’t read its recovery key, so its words may not open it. Replace it with new words.";
pub const FLEET_CONFLICT_STATUS: &str = "Your computers differ";
pub const FLEET_CONFLICT_LINE: &str = "Your other computers keep different recovery keys, so no one set of words opens them all. Each computer’s own words still open its own backups.";
pub const FLEET_DIFFERS_STATUS: &str = "Differs from your other computers";
pub const FLEET_DIFFERS_LINE: &str = "This computer’s recovery key differs from your other computers’. Use theirs here, and one set of words opens every computer.";
/// A computer with no key yet whose other computers keep one.
pub const JOINING_LINE: &str = "Your other computers have a recovery key. Use it here too, and one set of words opens every computer.";
pub const UNKNOWN_STATUS: &str = "Unknown";
pub const UNKNOWN_LINE: &str = "The vault couldn’t say whether there’s a recovery key.";

pub const CREATE_ACTION: &str = "Create recovery key…";
pub const REPLACE_ACTION: &str = "Replace…";
pub const FINISH_ACTION: &str = "Finish the change…";
pub const IMPORT_ACTION: &str = "Use their key…";

/// Beside the row's name once the key is plainly kept, followed by the day
/// it was set up when the vault says.
pub const SET_UP_STATUS: &str = "Set up";

/// "Set up 12 Dec 2026", or "Set up" when the vault doesn't say when.
pub fn set_up(day: Option<String>) -> Cow<'static, str> {
    match day {
        Some(day) => format!("{SET_UP_STATUS} {day}").into(),
        None => SET_UP_STATUS.into(),
    }
}

/// The row's line for a plainly kept key, by the recovery files the vault
/// says were made for it.
pub const PASSKEY_FILE_LINE: &str =
    "Keep the passkey file somewhere safe. You’ll need its passkey to open it.";
pub const PASSWORD_FILE_LINE: &str =
    "Keep the password file somewhere safe. You’ll need its password to open it.";
pub const BOTH_FILES_LINE: &str =
    "Keep your recovery files somewhere you can reach from another device.";
pub const NO_FILE_LINE: &str =
    "Keep a copy of your recovery key somewhere safe, away from this computer.";
/// A passkey file was made for an earlier key and none yet for this one.
pub const OLDER_FILE_LINE: &str = "Your earlier passkey file opens the previous key, not this one.";
pub const MANAGE_ACTION: &str = "Manage…";

/// The Manage dialog's words. Its title is [`TITLE`].
pub const MANAGE_HEADLINE: &str = "Your vault has a recovery key.";
pub const MANAGE_BODY: &str =
    "A recovery file holds a copy of the key, not a backup of your vault.";
/// The kinds of recovery file Manage lists, each beside the day it was
/// made.
pub const PASSKEY_FILE: &str = "Passkey file";
pub const PASSWORD_FILE: &str = "Password file";
/// Followed by the day the newest file of a kind was made.
pub const MADE_STATUS: &str = "Made";

/// "Made 12 Dec 2026", or "Made" when the day can't be put on this
/// computer's calendar.
pub fn made(day: Option<String>) -> Cow<'static, str> {
    match day {
        Some(day) => format!("{MADE_STATUS} {day}").into(),
        None => MADE_STATUS.into(),
    }
}

pub const COPY_TITLE: &str = "Another copy";
/// Where this computer can make both kinds of file.
pub const COPY_LINE: &str =
    "Save the same key in another file. Choose a passkey or a password to open it.";
/// Where this computer can make only a password file.
pub const COPY_PASSWORD_LINE: &str = "Save the same key in another file that a password opens.";
pub const COPY_ACTION: &str = "Make a copy…";
pub const REPLACE_LINE: &str =
    "Use a new key if someone else may have the old one. Keep the old key for older backups.";
/// A read while Manage was open failed: nothing says the key changed.
pub const UNCONFIRMED: &str = "The vault couldn’t confirm the recovery key. Try again.";

pub const CREATE_TITLE: &str = "Create a recovery key";
/// The story `ck setup` tells before the words, so a person reads the same
/// thing in the terminal and in the app. It says "kept on this computer"
/// where the terminal says "keychain", which is a Mac word.
pub const CREATE_BODY: [&str; 2] = [
    "The vault is locked with a key kept on this computer. If this computer is lost, broken or replaced, your recovery key is the only way to open your vault again, for example from a CortexKit backup on a new computer.",
    "Next you’ll see 24 words. Together they are your recovery key. Anyone who has these words can open your vault, and nobody, CortexKit included, can show them again or reset them for you.",
];
pub const REPLACE_TITLE: &str = "Replace the recovery key";
pub const REPLACE_BODY: [&str; 2] = [
    "The vault makes 24 new words. Once you confirm you’ve written them down, only the new words open it. The old ones still open older backups.",
    "Nothing changes if you stop before that.",
];
pub const UNREADABLE_BODY: [&str; 2] = [
    "The vault can’t read its recovery key. It makes 24 new words, and once you confirm you’ve written them down, they open this vault.",
    "Nothing changes if you stop before that.",
];
pub const CONTINUE: &str = "Continue";
/// While this computer's own check (Touch ID, Windows Hello or the
/// password) is open. The check shows the vault's words for what it
/// allows, so the app doesn't repeat them.
pub const CHECKING: &str = concat!(verify_its_you!(), " on this computer.");
pub const DECLINED: &str = concat!(verify_its_you!(did_not_complete), ". Nothing changed.");

pub const WORDS_TITLE: &str = "Your recovery key";
/// The line `ck setup` and the vault print under the words, word for word,
/// so a person reads the same thing in the terminal and in the app.
pub const WORDS_BODY: &str = "Write these words on paper and keep them somewhere safe. Anyone who has them can open your vault, and they won’t be shown again.";
pub const WRITTEN: &str = "I’ve written them down";
/// What a screen reader says of the grid of words.
pub const WORDS_LABEL: &str = "The 24 words, in order";

/// The vault keeps the words only if they are confirmed by `clock`, a
/// time of day such as "00:42".
pub fn deadline(clock: &str) -> String {
    format!("Nothing changes until you confirm, by {clock}.")
}

pub const NOT_REACHED_YET: &str =
    "The vault couldn’t be reached, so nothing changed yet. Try again.";

pub const KEPT_TITLE: &str = "Recovery key kept";
pub const KEPT_BODY: &str = "The vault opens with these words now. Keep the paper somewhere safe.";
/// The old words still open what was sealed with them: every older backup,
/// and for up to a day the copy that Backup & Restore keeps, which it seals
/// again once a day.
pub const REPLACED_BODY: &str = "The vault opens with the new words now. Keep the old words, too, for one more day, and for as long as you may need an older backup.";
pub const DONE: &str = "Done";

pub const UNSURE_TITLE: &str = "Did the vault keep your words?";
pub const UNSURE_BODY: &str = "The vault’s answer was lost, so it may have kept the new words, or not. It can tell once it starts again.";
pub const UNSURE_NOTICE: &str = "Keep the words you wrote down until this is settled. Restarting the vault takes a few seconds; your Fonsos keep working.";
pub const RESTART: &str = "Restart the vault and check";
pub const RESTARTING: &str = "Restarting the vault…";
pub const RESTART_REFUSED: &str = "The vault couldn’t be restarted. Try again.";
pub const NOT_BACK: &str = "The vault hasn’t started again yet. Try again in a moment.";

pub const DISCARDED_TITLE: &str = "The vault didn’t keep these words";
pub const DISCARDED_BODY: &str = "Throw away the words you wrote down: they don’t open this vault. Your recovery key is as it was.";
pub const START_AGAIN: &str = "Start again";

pub const FINISH_TITLE: &str = "Finish the change";
pub const FINISH_BODY: &str = "A change to the recovery key didn’t finish. Finishing it throws that change away: words written down for it won’t open this vault afterwards.";
pub const FINISH: &str = "Finish the change";

pub const FINISHED_TITLE: &str = "Change finished";
pub const FINISHED_BODY: &str = "Your recovery key is as it was.";
pub const FINISHED_REPLACE: &str = "You can replace it now.";
pub const FINISHED_CREATE: &str = "There’s no recovery key yet.";

pub const UNAVAILABLE: &str = concat!(
    "Try again when this computer can ",
    verify_its_you!(mid),
    "."
);
pub const STORE_ERROR: &str = "The vault couldn’t save it. Nothing changed.";
pub const CHANGED: &str = "The recovery key changed while this was open. Start again.";
pub const UNFINISHED_FIRST: &str = "A change to the recovery key didn’t finish. Finish it first.";
pub const UNREADABLE_INSTEAD: &str = "The vault can’t read its recovery key. Replace it instead.";
pub const NO_CHANGE: &str = "The change had already finished. Nothing changed.";
pub const THIS_COPY: &str = "This copy of the app can’t change the recovery key.";
pub const COULDNT: &str = "The vault couldn’t do this. Nothing changed.";
pub const UNREACHABLE: &str = "The vault can’t be reached right now. Nothing changed.";
pub const NO_ANSWER: &str = "The vault didn’t answer. Check Sign-ins & keys before trying again.";

/// What went wrong, including when the outcome is unknown. A
/// refusal these words don't name that the vault marks as temporary, such
/// as it being busy opening another file, takes the app's shared words for
/// a busy service.
pub fn refusal(failure: &Failure) -> &'static str {
    match failure {
        Failure::Refused { code, .. } | Failure::Route(code) => match code.as_str() {
            "approval_declined" => DECLINED,
            "approval_unavailable" => UNAVAILABLE,
            "store_error" => STORE_ERROR,
            "recovery_key_changed" | "recovery_key_exists" | "no_recovery_key" => CHANGED,
            "recovery_change_unfinished" => UNFINISHED_FIRST,
            "recovery_key_unreadable" => UNREADABLE_INSTEAD,
            "no_recovery_change" => NO_CHANGE,
            "operator_carrier_required" => THIS_COPY,
            // Any other route refusal comes from the daemon before the
            // vault was asked, as while it isn't running.
            _ if matches!(failure, Failure::Route(_)) => UNREACHABLE,
            _ if matches!(
                failure,
                Failure::Refused {
                    transient: true,
                    ..
                }
            ) =>
            {
                crate::wire::BUSY_WRITE
            }
            _ => COULDNT,
        },
        Failure::NotSent => UNREACHABLE,
        Failure::Lost => NO_ANSWER,
        Failure::Unreadable => COULDNT,
    }
}
