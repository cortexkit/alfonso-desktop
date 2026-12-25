//! Every word the dialog that takes the other computers' recovery key
//! shows, in one place, so a change to the wording is one edit here. The
//! strip's words are the recovery key's ([`super::super::recovery::words`]),
//! as are the refusals the dialog shares with its dialog.

use crate::sign_ins::passkey_file::words as file_words;
use crate::sign_ins::recovery::words as key_words;

pub const TITLE: &str = "Use your computers’ recovery key";
/// The first step, on a computer that keeps a key of its own.
pub const CHOOSE_BODY: &str = "Your other computers share one recovery key, and this computer keeps another. Use theirs here, and one set of 24 words opens all your computers.";
pub const OLD_WORDS: &str = "This computer’s own words no longer open it once it’s done.";
/// The first step, on a computer with no key yet.
pub const CHOOSE_NEW_BODY: &str = "Your other computers share one recovery key. Use it here too, and one set of 24 words opens all your computers.";

pub const WORDS_SOURCE: &str = "The 24 words";
pub const WORDS_DETAIL: &str = "The paper you wrote your computers’ key on.";
pub const PASSKEY_SOURCE: &str = "A passkey file";
pub const PASSKEY_DETAIL: &str = "A .ckrec file that your passkey opens.";
pub const PASSWORD_SOURCE: &str = "A password file";
pub const PASSWORD_DETAIL: &str = "A recovery file and the password it was saved with.";

pub const WORDS_BODY: &str = "Type the 24 words of your other computers’ recovery key, in order. They aren’t saved on this computer.";
/// What a screen reader says of a word field whose word isn't one a
/// recovery key is written in.
pub const NOT_IN_LIST: &str = "Not in the word list";
pub const PASSKEY_BODY: &str =
    "Choose the passkey file of your other computers’ key. Your passkey opens it.";
pub const PASSWORD_BODY: &str = "Choose the recovery file of your other computers’ key, and type the password it was saved with.";
pub const PASSWORD: &str = "Password";
pub const CHOOSE_ANOTHER: &str = "Choose another file…";

pub const CONTINUE: &str = key_words::CONTINUE;
/// While the system's own passkey window is open.
pub const IN_PASSKEY_WINDOW: &str = file_words::IN_PASSKEY_WINDOW;
/// While the vault opens the key and this computer checks it's you.
pub const CHECKING: &str = key_words::CHECKING;

pub const DONE_TITLE: &str = "This computer uses your computers’ key";
pub const DONE_BODY: &str = "One set of words opens all your computers now.";
/// Only for a computer that kept a key of its own before.
pub const DONE_OLD_WORDS: &str = "This computer’s old words no longer open it. Keep them only if you may need a backup from before today.";
pub const DONE: &str = key_words::DONE;

pub const WORDS_WRONG: &str =
    "These words don’t make a recovery key. Check each word and its place, and try again.";
pub const WORDS_OTHER: &str = "These words open a different recovery key, not the one your other computers keep. Nothing changed.";
pub const FILE_OTHER: &str = "This file opens a different recovery key, not the one your other computers keep. Nothing changed.";
pub const PASSWORD_WRONG: &str = "That password doesn’t open the file. Nothing changed.";
/// A file that isn't a recovery file, is damaged, or is too large to be one.
pub const NOT_A_FILE: &str = "This isn’t a CortexKit recovery file. Nothing changed.";
/// The person closed the system's passkey window.
pub const PASSKEY_CANCELLED: &str = "Nothing changed.";
pub const PASSKEY_CANT_OPEN: &str = file_words::CANT_OPEN;

/// The line under a password file's name: "About 200 bytes · opened with a
/// password".
pub fn password_file_line(size: usize) -> String {
    format!("{} · opened with a password", file_words::about_bytes(size))
}

/// The line under a passkey file's name: which passkey opens it, or only
/// its size when the file has no header to say.
pub fn passkey_file_line(size: usize, passkey: Option<&str>) -> String {
    match passkey {
        Some(passkey) => file_words::file_line(size, passkey),
        None => file_words::about_bytes(size),
    }
}
