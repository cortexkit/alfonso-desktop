//! A plainly kept recovery key on Sign-ins & keys: the one compact row the
//! page shows for it, and what the Manage dialog behind that row lists. All
//! of it comes from the vault's status alone. A file is named only once the
//! vault says one was made for the kept key, and nothing is said of paper or
//! of a backup of the vault, which the vault doesn't know about.
//!
//! Manage changes nothing itself. Its buttons open the dialogs that do, and
//! only while the key it opened for is still the one the page last read as
//! plainly kept ([`stale`]).

#[cfg(test)]
mod tests;

use std::borrow::Cow;

use super::{Known, day, fault, words};
use crate::clock::Zone;
use crate::wire::recovery::{FileMade, Status};

/// Whether the vault keeps a key it can read, with no change left
/// unfinished, that the person's other computers don't contradict. Only
/// then does the page show the compact row and Manage; every other state
/// keeps its own strip, with its warning and its fix.
pub fn plainly_kept(status: &Status) -> bool {
    fault(status).is_none()
}

/// The row at the top of the page for a plainly kept key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// "Set up 12 Dec 2026", or "Set up" when the vault doesn't say when.
    pub status: Cow<'static, str>,
    pub line: &'static str,
    /// The passkey files the person has open an earlier key only: the row
    /// warns instead of reassuring.
    pub older_file: bool,
}

/// The row for what the page knows, or none while the key isn't plainly
/// kept (or no read has answered), when the page shows the strip instead.
pub fn row(known: &Known, zone: Zone) -> Option<Row> {
    let status = known
        .status
        .as_ref()
        .filter(|status| plainly_kept(status))?;
    let made = |file: &FileMade| matches!(file, FileMade::At(_));
    let line = if status.passkey_file_older_key {
        words::OLDER_FILE_LINE
    } else {
        match (
            made(&status.passkey_file_made_at_ms),
            made(&status.password_file_made_at_ms),
        ) {
            (true, true) => words::BOTH_FILES_LINE,
            (true, false) => words::PASSKEY_FILE_LINE,
            (false, true) => words::PASSWORD_FILE_LINE,
            (false, false) => words::NO_FILE_LINE,
        }
    };
    Some(Row {
        status: words::set_up(status.kept_at_ms.and_then(|ms| day(ms, zone))),
        line,
        older_file: status.passkey_file_older_key,
    })
}

/// One kind of recovery file the vault says was made for the kept key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    /// "Passkey file" or "Password file".
    pub kind: &'static str,
    /// "Made 12 Dec 2026": when the newest file of the kind was made.
    pub made: Cow<'static, str>,
}

/// The kinds of file the vault says were made for the key `status` keeps,
/// passkey file first. A kind it says none of, or doesn't say anything
/// of, isn't listed: Manage is no list of things left to do.
pub fn files(status: &Status, zone: Zone) -> Vec<File> {
    [
        (words::PASSKEY_FILE, &status.passkey_file_made_at_ms),
        (words::PASSWORD_FILE, &status.password_file_made_at_ms),
    ]
    .into_iter()
    .filter_map(|(kind, made)| match made {
        FileMade::At(ms) => Some(File {
            kind,
            made: words::made(day(*ms, zone)),
        }),
        FileMade::None | FileMade::Unsaid => None,
    })
    .collect()
}

/// The line beside Make a copy…, by the files this computer can make:
/// both kinds where its system makes passkeys, otherwise password files
/// only.
pub fn copy_line(passkey_offered: bool) -> &'static str {
    if passkey_offered {
        words::COPY_LINE
    } else {
        words::COPY_PASSWORD_LINE
    }
}

/// Why Manage, opened for one key, may no longer act.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stale {
    /// A read failed since, or none has answered: nothing says the key
    /// changed, but nothing confirms it either.
    Unconfirmed,
    /// The page last read another key, none, or one no longer plainly kept.
    Changed,
}

impl Stale {
    /// What Manage says in place of the files it listed.
    pub fn notice(self) -> &'static str {
        match self {
            Self::Unconfirmed => words::UNCONFIRMED,
            Self::Changed => words::CHANGED,
        }
    }

    /// What Manage holds once a read lands, given what it held (`was`) and
    /// what the read says (`now`). Once stale it stays so, even when a
    /// later read shows its key again: the person opens Manage afresh to
    /// act. A change outweighs a failed read.
    pub fn after(was: Option<Self>, now: Option<Self>) -> Option<Self> {
        was.max(now)
    }
}

/// Whether Manage, opened for the key `key`, may act on what the page last
/// read: none while that is still `key`, plainly kept, with no failed read
/// since.
pub fn stale(key: &str, known: &Known) -> Option<Stale> {
    match &known.status {
        Some(status) if !plainly_kept(status) || status.recovery_key_id.as_deref() != Some(key) => {
            Some(Stale::Changed)
        }
        Some(_) if known.failure.is_none() => None,
        _ => Some(Stale::Unconfirmed),
    }
}
