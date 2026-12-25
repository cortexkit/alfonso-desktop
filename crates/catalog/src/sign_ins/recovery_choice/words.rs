use super::Way;
use crate::sign_ins::recovery::words as recovery;
use crate::wire::recovery::Failure;

pub const CHOOSE_TITLE: &str = "Create your recovery key";
pub const CHOOSE_BODY: &str = "If this computer is lost or replaced, your recovery key opens your vault on a new one. Choose how to keep it. You can add another way later from Sign-ins & keys.";
/// The same choice for another file of a key the vault already keeps.
pub const COPY_TITLE: &str = "Make a copy of your recovery key";
pub const COPY_BODY: &str = "Save the same key in another file. Choose what opens it.";

pub fn card(way: Way) -> (&'static str, &'static str) {
    match way {
        Way::Passkey => (
            "A passkey file",
            "A small file that Touch ID opens. Keep it in your cloud drive.",
        ),
        Way::Password => (
            "A password file",
            "A small file that opens with a password you choose. Keep the password apart from the file.",
        ),
        Way::Paper => (
            "The 24 words on paper",
            "Words you write down and keep somewhere safe.",
        ),
    }
}

pub const PASSWORD_TITLE: &str = "Choose the file’s password";
pub const PASSWORD_BODY: &str = "The file opens only with this password. Nobody can reset it, so keep it somewhere other than the file, such as your password manager.";
pub const PASSWORD: &str = "Password";
pub const AGAIN: &str = "Type it again";
pub const MINIMUM: &str = "At least 12 characters.";
pub const TOO_SHORT: &str = "Use at least 12 characters.";
pub const TOO_LONG: &str =
    "Use a shorter password. Some characters take up more space than others.";
pub const DIFFER: &str = "The two passwords aren’t the same.";
pub const BACK: &str = "Back";
pub const MAKE: &str = "Make the file";
pub const MAKING: &str = "Making the file…";
pub const KEEPING: &str = "Keeping the recovery key…";

pub const PASSKEY_TITLE: &str = "Make your passkey";
pub const PASSKEY_UNSUPPORTED: &str =
    "Your passkey app can’t make a recovery passkey, so the new key wasn’t kept.";
pub fn passkey_body(name: &str) -> String {
    format!(
        "Make the passkey in the window that opened. It’s saved in Passwords as “{name}”, and only it opens the file."
    )
}

pub const PASSWORD_SAVE_TITLE: &str = "Save your password file";
pub const PASSWORD_SAVE_BODY: &str = "The file isn’t saved anywhere yet. Keep it somewhere a new computer can reach, such as your cloud drive or a USB stick, and keep its password apart from it.";
pub fn passkey_save_body(name: &str) -> String {
    format!(
        "Your passkey is in Passwords as “{name}”. The file it opens isn’t saved anywhere yet. Keep it in your cloud drive, so a new computer can reach it."
    )
}

pub fn deadline(clock: &str) -> String {
    format!("Nothing is kept until the file is saved, by {clock}.")
}

pub fn file_line(way: Way, size: usize) -> String {
    let opens = match way {
        Way::Passkey => "opens with your passkey",
        Way::Password => "opens with its password",
        Way::Paper => unreachable!("paper has no file"),
    };
    format!("Recovery file · {opens} · {} KB", size.div_ceil(1024))
}

pub const KEPT_TITLE: &str = "Your recovery key is kept";
pub const PASSWORD_SAVED_TITLE: &str = "Password file saved";
pub const PASSWORD_RECOVER: &str = "This file holds your recovery key, not your vault. If you lose every computer, you’ll also need a vault backup. Keep the password apart from the file.";
pub fn kept_file(folder: &str, file: &str) -> String {
    format!("Your recovery file is saved in {folder} as {file}.")
}
pub fn kept_opens(way: Way) -> &'static str {
    match way {
        Way::Passkey => crate::sign_ins::passkey_file::words::RECOVER,
        Way::Password => PASSWORD_RECOVER,
        Way::Paper => unreachable!("paper has no file"),
    }
}
pub const SHOW_WORDS: &str = "Show the 24 words";
pub const HIDE_WORDS: &str = "Hide the words";
pub const WORDS_NOTE: &str = "The same key as 24 words. Write them on paper if you want a second way; they won’t be shown again after you close this.";

pub const UNSURE_TITLE: &str = "Did the vault keep your recovery key?";
pub const UNSURE_BODY: &str = "The file is saved, but the vault hasn’t said whether it kept the recovery key. It can tell once it starts again.";
pub const UNSURE_NOTICE: &str = "Keep the file you saved until this is settled. Restarting the vault takes a few seconds; your Fonsos keep working.";
pub const NOT_KEPT_TITLE: &str = "The vault didn’t keep this recovery key";
pub const NOT_KEPT_BODY: &str = "The file you saved doesn’t open this vault. You can delete it. Your recovery key is as it was.";

pub const STRIP_TITLE: &str = "Password file";
pub const STRIP_LINE: &str = "A small file in your cloud drive that a password opens. If you lose this computer and the paper, it gives your recovery key back.";
pub const STRIP_MADE_LINE: &str = "A password file opens this key. If you lose this computer and the paper, it gives your recovery key back.";
pub const MAKE_ACTION: &str = "Make a password file…";

pub const EXPIRED: &str = "The ten minutes are up, so the new key wasn’t kept.";
const UNKNOWN: &str = "The vault no longer has this request, so the new key wasn’t kept.";
const FILE_LIMIT: &str = "This request has made too many files, so the new key wasn’t kept.";
const BUSY: &str = "The vault is busy with another recovery password, so no file was made.";
const MISMATCH: &str = "The file and the prepared key don’t match, so the new key wasn’t kept.";

pub fn refusal(failure: &Failure) -> &'static str {
    match failure.code() {
        Some("password_rejected") => TOO_SHORT,
        Some("request_unknown") => UNKNOWN,
        Some("file_limit_reached") => FILE_LIMIT,
        Some("recovery_busy") => BUSY,
        Some("recovery_key_mismatch") => MISMATCH,
        _ => recovery::refusal(failure),
    }
}
