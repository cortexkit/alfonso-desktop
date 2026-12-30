//! Taking the recovery key the person's other computers keep onto this
//! computer, from the Recovery key strip on Sign-ins & keys. The strip
//! offers it when this computer keeps another key than theirs, or none yet
//! ([`offered`]); the dialog's steps are here.
//!
//! The dialog goes: choose what the person has (the 24 words, a passkey
//! file, a password file); give it (the words typed into masked fields, or
//! a file chosen in the system's window, with its password for a password
//! file); then Continue. For a passkey file the system's passkey window
//! opens it first. The vault opens the key in memory, refuses one that
//! isn't the other computers' before this computer's check, and takes it
//! after the check. Continue's one press authorises opening the source and
//! the import together ([`operation`]); nothing is sent again on its own,
//! and a refused try needs a fresh press.
//!
//! The words, the password, the file's bytes and the passkey's answer never
//! pass through a step: the app holds them apart, and a refusal says which
//! of them to wipe ([`Wipe`]).

pub mod transfer;
pub mod words;

#[cfg(test)]
mod tests;

use std::cmp::Ordering;
use std::sync::OnceLock;

use crate::gate::Operation;
use crate::sign_ins::passkey_file::Made;
use crate::sign_ins::recovery::words as key_words;
use crate::wire::Op;
use crate::wire::recovery::import::PasskeyFile;
use crate::wire::recovery::passkey::{PrfOutput, RP_ID};
use crate::wire::recovery::{Failure, Status, VAULT};

/// The key the dialog takes, fixed when it opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    /// The key the other computers keep. The vault takes the source only if
    /// it opens this key.
    pub expect_id: String,
    /// This computer has no key yet, so it has no old words to retire.
    pub joining: bool,
}

/// Whether the strip offers the other computers' key for `status`, and
/// which: when they agree on a key and this computer keeps another, or
/// none. A change not finished, a key the vault can't read, and computers
/// that disagree among themselves are each fixed another way first.
pub fn offered(status: &Status) -> Option<Target> {
    if status.recovery_change_pending
        || status.recovery_key_unreadable
        || status.fleet_recovery_key_conflict
    {
        return None;
    }
    let fleet = status.fleet_recovery_key_id.as_ref()?;
    match &status.recovery_key_id {
        Some(own) if own == fleet => None,
        own => Some(Target {
            expect_id: fleet.clone(),
            joining: own.is_none(),
        }),
    }
}

/// What the person has to give the key from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Words,
    PasskeyFile,
    PasswordFile,
}

impl Source {
    /// The sources the first step offers: a passkey file only where the
    /// system has a passkey window that can open one.
    pub fn offered(passkey: bool) -> &'static [Source] {
        if passkey {
            &[Self::Words, Self::PasskeyFile, Self::PasswordFile]
        } else {
            &[Self::Words, Self::PasswordFile]
        }
    }

    /// Whether the source is a file the system's window chooses.
    pub fn file(self) -> bool {
        self != Self::Words
    }

    /// The card's name and the line under it.
    pub fn words(self) -> (&'static str, &'static str) {
        match self {
            Self::Words => (words::WORDS_SOURCE, words::WORDS_DETAIL),
            Self::PasskeyFile => (words::PASSKEY_SOURCE, words::PASSKEY_DETAIL),
            Self::PasswordFile => (words::PASSWORD_SOURCE, words::PASSWORD_DETAIL),
        }
    }
}

/// A chosen file, as the dialog shows it. Its bytes stay with the window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    /// The file's own name, as the system gave it.
    pub name: String,
    pub size: usize,
    /// The passkey that opens a passkey file, named from its header
    /// ([`passkey_name`]); none for a password file, or a file with no
    /// header.
    pub passkey: Option<String>,
}

/// The passkey's name in the person's passwords, as the app names one when
/// a passkey file is made: from the key the file's header names.
pub fn passkey_name(header: &PasskeyFile) -> String {
    crate::sign_ins::passkey_file::words::passkey_name(&header.recovery_key_id)
}

/// What the app asks the system's passkey window, to open a passkey file:
/// an existing passkey, the one the file names, with its PRF run over the
/// input the file's header holds, unchanged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Open {
    /// The relying party the passkey belongs to: [`RP_ID`].
    pub rp_id: &'static str,
    /// The only passkey the window may use.
    pub credential_id: Vec<u8>,
    pub prf_input: Vec<u8>,
}

impl Open {
    pub fn of(header: &PasskeyFile) -> Self {
        Self {
            rp_id: RP_ID,
            credential_id: header.credential_id.clone(),
            prf_input: header.prf_input.clone(),
        }
    }
}

/// Where the try that Continue started has got to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Waiting for Continue.
    Ready,
    /// The system's passkey window is open on the passkey file.
    Passkey,
    /// The vault opens the key and this computer checks it's you.
    Checking,
    /// The vault's answer was lost; a read of its state tells whether it
    /// took the key ([`Step::status_read`]).
    Lost,
}

/// One step of the dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// What the person has. `choosing` holds while the system's window
    /// chooses a file for a file source.
    Choose { source: Source, choosing: bool },
    /// The source given: the words typed, or the file chosen.
    Give {
        source: Source,
        /// The chosen file, for a file source.
        file: Option<File>,
        /// Whether Continue may send the file: not once the app or the
        /// vault found it isn't a recovery file, or holds another key,
        /// until another is chosen.
        usable: bool,
        /// The system's window is choosing another file.
        choosing: bool,
        phase: Phase,
        notice: Option<&'static str>,
    },
    /// The vault keeps the other computers' key now.
    Done,
}

/// What a refusal wipes of what the person gave, so it can't be sent again
/// as it was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wipe {
    Nothing,
    /// The typed words: they open another key, so none of them is right.
    Words,
    /// The password typed for the file.
    Password,
}

impl Step {
    pub fn choose() -> Self {
        Self::Choose {
            source: Source::Words,
            choosing: false,
        }
    }

    /// The source the step is about.
    pub fn source(&self) -> Option<Source> {
        match self {
            Self::Choose { source, .. } | Self::Give { source, .. } => Some(*source),
            Self::Done => None,
        }
    }

    /// Whether something is on its way, so Continue waits.
    pub fn busy(&self) -> bool {
        match self {
            Self::Choose { choosing, .. } => *choosing,
            Self::Give {
                choosing, phase, ..
            } => *choosing || *phase != Phase::Ready,
            Self::Done => false,
        }
    }

    /// Whether Continue can go now.
    pub fn ready(&self) -> bool {
        match self {
            Self::Choose { .. } => !self.busy(),
            Self::Give { usable, .. } => *usable && !self.busy(),
            Self::Done => false,
        }
    }

    /// A card on the first step was picked.
    pub fn pick(&mut self, picked: Source) {
        if let Self::Choose {
            source,
            choosing: false,
        } = self
        {
            *source = picked;
        }
    }

    /// Continue on the first step: the words' fields, or, for a file
    /// source, the system's window to choose the file, which is returned to
    /// open. Sends nothing.
    pub fn choice_made(&mut self) -> Option<Source> {
        let Self::Choose {
            source,
            choosing: choosing @ false,
        } = self
        else {
            return None;
        };
        if source.file() {
            *choosing = true;
            return Some(*source);
        }
        *self = Self::give(Source::Words, None, true);
        None
    }

    fn give(source: Source, file: Option<File>, usable: bool) -> Self {
        Self::Give {
            source,
            file,
            usable,
            choosing: false,
            phase: Phase::Ready,
            notice: (!usable).then_some(words::NOT_A_FILE),
        }
    }

    /// Choose another file…: the system's window to choose it, returned to
    /// open, or none when the step can't open it now.
    pub fn choose_another(&mut self) -> Option<Source> {
        match self {
            Self::Give {
                source,
                choosing: choosing @ false,
                phase: Phase::Ready,
                ..
            } if source.file() => {
                *choosing = true;
                Some(*source)
            }
            _ => None,
        }
    }

    /// The system's window chose `file`; `usable` says whether the app could
    /// read it as the source asks (a passkey file's header, a size the
    /// vault opens). The step shows it, and says so when it can't be used.
    /// The caller wipes the password typed for the file before.
    pub fn file_chosen(&mut self, file: File, usable: bool) {
        match self {
            Self::Choose {
                source,
                choosing: true,
            }
            | Self::Give {
                source,
                choosing: true,
                ..
            } => *self = Self::give(*source, Some(file), usable),
            _ => {}
        }
    }

    /// The system's window closed with no file chosen.
    pub fn chooser_closed(&mut self) {
        if let Self::Choose { choosing, .. } | Self::Give { choosing, .. } = self {
            *choosing = false;
        }
    }

    /// Continue on the second step, which the input gate let through: the
    /// passkey window opens for a passkey file, and the vault is asked for
    /// the others. Returns the source to send, or none when the step can't
    /// go now.
    pub fn continue_pressed(&mut self) -> Option<Source> {
        if !self.ready() {
            return None;
        }
        let Self::Give {
            source,
            phase,
            notice,
            ..
        } = self
        else {
            return None;
        };
        *phase = match source {
            Source::PasskeyFile => Phase::Passkey,
            Source::Words | Source::PasswordFile => Phase::Checking,
        };
        *notice = None;
        Some(*source)
    }

    /// What the system's passkey window answered. A passkey's PRF output
    /// moves on to the vault, and is handed back to send at once; any other
    /// answer stays on the step and says why.
    pub fn passkey_answered(&mut self, made: Made) -> Option<PrfOutput> {
        let Self::Give {
            phase: phase @ Phase::Passkey,
            notice,
            ..
        } = self
        else {
            return None;
        };
        let line = match made {
            Made::Made { prf_output, .. } => {
                *phase = Phase::Checking;
                return Some(prf_output);
            }
            Made::Cancelled => words::PASSKEY_CANCELLED,
            Made::NoPrf => words::PASSKEY_CANT_OPEN,
            Made::Failed(_) => key_words::THIS_COPY,
        };
        *phase = Phase::Ready;
        *notice = Some(line);
        None
    }

    /// The vault's answer to the import, for the key `target`. The key
    /// taken finishes the dialog; a refusal stays on the step, says why,
    /// and returns what of the person's input to wipe.
    pub fn answered(&mut self, target: &Target, answer: Result<Status, Failure>) -> Wipe {
        let Self::Give {
            source,
            usable,
            phase: phase @ Phase::Checking,
            notice,
            ..
        } = self
        else {
            return Wipe::Nothing;
        };
        let failure = match answer {
            Ok(status) if taken(&status, target) => {
                *self = Self::Done;
                return Wipe::Nothing;
            }
            // The vault said it succeeded with another key kept: it can't
            // have taken this one.
            Ok(_) => Failure::Unreadable,
            // It may have taken the key: a read of its state tells.
            Err(Failure::Lost | Failure::Unreadable) => {
                *phase = Phase::Lost;
                return Wipe::Nothing;
            }
            Err(failure) => failure,
        };
        let (line, wipe, still_usable) = refusal(*source, &failure);
        *phase = Phase::Ready;
        *notice = Some(line);
        *usable &= still_usable;
        wipe
    }

    /// The daemon's connection to the vault was lost, or replaced by a
    /// fresh one, so no answer on its way through it will come. A passkey
    /// window that hadn't reached the import ends the try, and Continue
    /// starts a fresh one. An import on its way, or the read settling one
    /// whose answer was lost, is an answer never known: the step waits for
    /// a fresh read of the vault's state ([`Self::status_read`]), and true
    /// is returned to ask for it. The import is never sent again.
    pub fn link_lost(&mut self) -> bool {
        let Self::Give { phase, notice, .. } = self else {
            return false;
        };
        match phase {
            Phase::Passkey => {
                *phase = Phase::Ready;
                *notice = Some(key_words::UNREACHABLE);
                false
            }
            Phase::Checking | Phase::Lost => {
                *phase = Phase::Lost;
                true
            }
            Phase::Ready => false,
        }
    }

    /// A read of the vault's state, or none when the read failed, which
    /// settles an import whose answer was lost.
    pub fn status_read(&mut self, target: &Target, status: Option<&Status>) {
        let Self::Give {
            phase: phase @ Phase::Lost,
            notice,
            ..
        } = self
        else {
            return;
        };
        if status.is_some_and(|status| taken(status, target)) {
            *self = Self::Done;
        } else {
            *phase = Phase::Ready;
            *notice = Some(key_words::NO_ANSWER);
        }
    }
}

/// Whether `status` shows the key `target` taken and settled.
fn taken(status: &Status, target: &Target) -> bool {
    !status.recovery_change_pending
        && status.recovery_key_id.as_deref() == Some(target.expect_id.as_str())
}

/// Why a try with `source` took nothing, what it wipes, and whether a
/// chosen file can still be sent.
fn refusal(source: Source, failure: &Failure) -> (&'static str, Wipe, bool) {
    let code = match failure {
        Failure::Refused { code, .. } => code.as_str(),
        _ => "",
    };
    match (code, source) {
        ("recovery_input_invalid", Source::Words) => (words::WORDS_WRONG, Wipe::Nothing, true),
        ("recovery_input_invalid", Source::PasswordFile) => {
            (words::PASSWORD_WRONG, Wipe::Password, true)
        }
        // With the passkey the file names, an answer that doesn't open it
        // means the file was changed: it is damaged.
        ("recovery_input_invalid", Source::PasskeyFile) => {
            (words::NOT_A_FILE, Wipe::Nothing, false)
        }
        ("recovery_key_mismatch", Source::Words) => (words::WORDS_OTHER, Wipe::Words, true),
        ("recovery_key_mismatch", _) => (words::FILE_OTHER, Wipe::Password, false),
        ("recovery_file_invalid", Source::PasskeyFile | Source::PasswordFile) => {
            (words::NOT_A_FILE, Wipe::Password, false)
        }
        _ => (key_words::refusal(failure), Wipe::Nothing, true),
    }
}

/// What the input gate lets Continue's press do: open the source given and
/// take the key `expect_id` from it. One press, one try; the passkey
/// window's answer sends the import without a press of its own.
pub fn operation(expect_id: &str) -> Operation {
    Operation {
        kind: Op::VaultRecoveryImport.name(),
        target: VAULT.into(),
        choice: expect_id.into(),
    }
}

/// The 2,048 words a recovery key is written in: BIP-39's English list,
/// from `bip39-english.txt` (see `bip39-english.md` beside it).
fn word_list() -> &'static [&'static str] {
    static LIST: OnceLock<Vec<&'static str>> = OnceLock::new();
    LIST.get_or_init(|| {
        include_str!("key_import/bip39-english.txt")
            .lines()
            .collect()
    })
}

/// Whether `word` is in the list, whatever its letters' case.
pub fn listed(word: &str) -> bool {
    let lower = |c: u8| c.to_ascii_lowercase();
    word_list()
        .binary_search_by(|listed| -> Ordering { listed.bytes().cmp(word.bytes().map(lower)) })
        .is_ok()
}

/// Whether the word field holding `text` is marked for a word that isn't in
/// the list. A word still being typed isn't judged: the last one, while the
/// field has the keyboard and no space follows it. Only this computer
/// marks; the vault's answer to Continue decides.
pub fn marked(text: &str, typing: bool) -> bool {
    let finished = !typing || text.ends_with(char::is_whitespace);
    let mut each = text.split_whitespace().peekable();
    while let Some(word) = each.next() {
        if each.peek().is_none() && !finished {
            return false;
        }
        if !listed(word) {
            return true;
        }
    }
    false
}
