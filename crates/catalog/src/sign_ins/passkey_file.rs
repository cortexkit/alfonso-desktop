//! The passkey file on Sign-ins & keys: a small copy of the vault's recovery
//! key, sealed so that one passkey opens it, which the person keeps in their
//! cloud drive. This holds what the strip under the recovery key's says, the
//! steps of the dialog that makes a file, the file's name, the passkey's
//! name, and how long a request lasts.
//!
//! The dialog goes: what the file is; the system's own passkey window; the
//! vault sealing the file after this computer's check; the save window;
//! where the file went. Continue's one press authorises the vault's
//! preparing and then sealing that one request with what the passkey window
//! answered ([`operation`]); nothing is sent again on its own. The vault
//! uses up a request at its seal, whatever the answer, so every refusal goes
//! back to the first step, where Continue prepares a new one.
//!
//! The passkey's secret answer never passes through a step: it goes from
//! the passkey window's answer straight into the seal ([`Seal`]).

pub mod words;

#[cfg(test)]
mod tests;

use std::path::PathBuf;

use sha2::{Digest, Sha256};

use crate::clock::Zone;
use crate::gate::Operation;
use crate::wire::Op;
use crate::wire::recovery::passkey::{Prepared, PrfOutput, RP_ID, Sealed};
use crate::wire::recovery::{Failure, FileMade, Status, VAULT};

/// How long the vault keeps a prepared request, which the app holds to by
/// its own clock as well: the seal goes only within it.
pub const LIFETIME_MS: i64 = 10 * 60 * 1000;

/// How many bytes a passkey's user handle has.
pub const USER_HANDLE_BYTES: usize = 32;

/// The first eight hex digits of an id, which name a key or a file.
pub(crate) fn short_id(id: &str) -> &str {
    id.get(..8).unwrap_or(id)
}

/// The strip under the recovery key's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Strip {
    /// Beside the strip's name: "None for this key yet", "Made 9 Dec", or
    /// nothing when the vault doesn't say.
    pub status: Option<String>,
    pub line: &'static str,
    /// The button's words; it always opens the dialog.
    pub action: &'static str,
}

/// The strip for the vault's `status`, or none: before the vault has said,
/// while no key is plainly kept (none, a change not finished, or one it
/// can't read), and on a computer whose system makes no passkey this file
/// can use (`offered`). `now_ms` is the model's clock, which says whether a
/// day needs its year.
pub fn strip(status: Option<&Status>, offered: bool, now_ms: i64, zone: Zone) -> Option<Strip> {
    let status = status?;
    if !offered
        || status.recovery_key_id.is_none()
        || status.recovery_change_pending
        || status.recovery_key_unreadable
    {
        return None;
    }
    let none_line = if status.passkey_file_older_key {
        words::OLDER_LINE
    } else {
        words::LINE
    };
    Some(match status.passkey_file_made_at_ms {
        // A vault from before passkey files: no claim either way.
        FileMade::Unsaid => Strip {
            status: None,
            line: none_line,
            action: words::MAKE_ACTION,
        },
        FileMade::None => Strip {
            status: Some(words::NONE_STATUS.into()),
            line: none_line,
            action: words::MAKE_ACTION,
        },
        FileMade::At(ms) => Strip {
            status: Some(
                super::short_day(ms, now_ms, zone)
                    .map_or_else(|| words::MADE_STATUS.to_owned(), |day| words::made(&day)),
            ),
            line: words::MADE_LINE,
            action: words::ANOTHER_ACTION,
        },
    })
}

/// The name the app gives the file it saves:
/// `cortexkit-recovery-<key>-<file>.ckrec`, where `<key>` is the first
/// eight hex digits of the key's id and `<file>` the first eight of the
/// SHA-256 of the passkey's credential id, as the vault names it. Made here
/// from what the app holds, so a name from an answer never becomes a path.
pub fn file_name(recovery_key_id: &str, credential_id: &[u8]) -> String {
    let file = hex::encode(&Sha256::digest(credential_id)[..4]);
    format!(
        "cortexkit-recovery-{}-{file}.ckrec",
        short_id(recovery_key_id)
    )
}

/// What the input gate lets Continue's press do: the vault prepares a
/// request, and then seals that one request with what the passkey window
/// answers. One press, one chain; a seal never goes on its own.
pub fn operation() -> Operation {
    Operation {
        kind: Op::VaultRecoveryPasskeyPrepare.name(),
        target: VAULT.into(),
        choice: "seal".into(),
    }
}

/// What the system's passkey window answered.
#[derive(Debug)]
pub enum Made {
    /// A new passkey, `credential_id`, and what its PRF gave for the
    /// vault's input.
    Made {
        credential_id: Vec<u8>,
        prf_output: PrfOutput,
    },
    /// The person closed the passkey window.
    Cancelled,
    /// The passkey was made by an app that can't give a PRF answer, as some
    /// password managers can't.
    NoPrf,
    /// The system couldn't make one: on this computer, this copy of the app
    /// can't. The reason is for the log only.
    Failed(String),
}

/// What the app asks the system's passkey window to make.
#[derive(Clone, PartialEq, Eq)]
pub struct Ask {
    /// The relying party the passkey belongs to: [`RP_ID`].
    pub rp_id: &'static str,
    /// The passkey's name in the person's passwords
    /// ([`words::passkey_name`]).
    pub name: String,
    /// Fresh random bytes for this passkey alone, never stored: no two
    /// recovery passkeys share one, so making one never replaces another.
    pub user_handle: [u8; USER_HANDLE_BYTES],
    /// What the passkey's PRF runs over: the vault's input.
    pub prf_input: Vec<u8>,
}

impl std::fmt::Debug for Ask {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ask")
            .field("rp_id", &self.rp_id)
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

/// A fresh user handle from the system's random source.
pub fn user_handle() -> std::io::Result<[u8; USER_HANDLE_BYTES]> {
    use hpke::rand_core::{OsRng, RngCore as _};
    let mut handle = [0; USER_HANDLE_BYTES];
    OsRng
        .try_fill_bytes(&mut handle)
        .map_err(|error| std::io::Error::other(error.to_string()))?;
    Ok(handle)
}

/// What the seal sends: the request, the passkey, and its secret answer.
#[derive(Debug)]
pub struct Seal {
    pub request_id: String,
    pub credential_id: Vec<u8>,
    pub prf_output: PrfOutput,
}

/// The request the vault prepared, as the dialog keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub request_id: String,
    /// The kept key the file will hold.
    pub recovery_key_id: String,
    /// The seal goes only before this, by this computer's clock: the
    /// vault's deadline, or [`LIFETIME_MS`] from its answer if that comes
    /// sooner.
    pub expires_at_ms: i64,
}

impl Request {
    pub fn expired(&self, now_ms: i64) -> bool {
        now_ms >= self.expires_at_ms
    }
}

/// The sealed file, as the dialog shows it. Its bytes stay with the window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    /// [`file_name`].
    pub name: String,
    pub size: usize,
    /// The passkey that opens it ([`words::passkey_name`]).
    pub passkey: String,
}

/// One step of the dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// What the file is. Continue asks the vault to prepare, and
    /// `preparing` holds while it does; `notice` says why an earlier try
    /// made no file.
    Intro {
        preparing: bool,
        notice: Option<&'static str>,
    },
    /// The system's passkey window is open.
    Passkey { request: Request },
    /// The vault seals the file, after this computer's check; the file
    /// will be named `file_name`.
    Checking { request: Request, file_name: String },
    /// The file, not saved anywhere yet. `choosing` holds while the save
    /// window is open; `notice` says why the last save failed.
    Save {
        file: File,
        choosing: bool,
        notice: Option<String>,
    },
    /// The file is at `path`, in the folder named `folder`.
    Saved {
        file: File,
        folder: String,
        path: PathBuf,
    },
}

impl Step {
    pub fn intro() -> Self {
        Self::Intro {
            preparing: false,
            notice: None,
        }
    }

    /// Whether something is on its way, so Continue waits.
    pub fn busy(&self) -> bool {
        matches!(
            self,
            Self::Intro {
                preparing: true,
                ..
            } | Self::Passkey { .. }
                | Self::Checking { .. }
        )
    }

    /// Continue: the vault is asked to prepare. Returns whether it goes now.
    pub fn continue_pressed(&mut self) -> bool {
        let Self::Intro {
            preparing: preparing @ false,
            notice,
        } = self
        else {
            return false;
        };
        *preparing = true;
        *notice = None;
        true
    }

    /// The vault's answer to Continue, received at `now_ms`. A prepared
    /// request opens the system's passkey window, with `user_handle` for
    /// the new passkey: the returned ask. Any other answer stays on the
    /// first step and says why.
    pub fn prepared(
        &mut self,
        answer: Result<Prepared, Failure>,
        now_ms: i64,
        user_handle: [u8; USER_HANDLE_BYTES],
    ) -> Option<Ask> {
        if !matches!(
            self,
            Self::Intro {
                preparing: true,
                ..
            }
        ) {
            return None;
        }
        match answer {
            Ok(prepared) => {
                let ask = Ask {
                    rp_id: RP_ID,
                    name: words::passkey_name(&prepared.recovery_key_id),
                    user_handle,
                    prf_input: prepared.prf_input,
                };
                *self = Self::Passkey {
                    request: Request {
                        request_id: prepared.request_id,
                        recovery_key_id: prepared.recovery_key_id,
                        expires_at_ms: prepared
                            .expires_at_ms
                            .min(now_ms.saturating_add(LIFETIME_MS)),
                    },
                };
                Some(ask)
            }
            Err(failure) => {
                *self = refused(words::refusal(&failure, false));
                None
            }
        }
    }

    /// The passkey window's answer, at `now_ms`. A passkey made in time
    /// moves on to the vault's seal, which is returned to send; a late one
    /// sends nothing. Any other answer goes back to the first step.
    pub fn passkey_made(&mut self, made: Made, now_ms: i64) -> Option<Seal> {
        let Self::Passkey { request } = self else {
            return None;
        };
        let (credential_id, prf_output) = match made {
            Made::Made {
                credential_id,
                prf_output,
            } => (credential_id, prf_output),
            Made::Cancelled => {
                *self = refused(words::PASSKEY_CANCELLED);
                return None;
            }
            Made::NoPrf => {
                *self = refused(words::UNSUPPORTED);
                return None;
            }
            Made::Failed(_) => {
                *self = refused(super::recovery::words::THIS_COPY);
                return None;
            }
        };
        if request.expired(now_ms) {
            *self = refused(words::EXPIRED);
            return None;
        }
        let request = request.clone();
        let seal = Seal {
            request_id: request.request_id.clone(),
            credential_id,
            prf_output,
        };
        *self = Self::Checking {
            file_name: file_name(&request.recovery_key_id, &seal.credential_id),
            request,
        };
        Some(seal)
    }

    /// The vault's answer to the seal, at `now_ms`. The file moves the
    /// dialog to saving it, and its bytes are handed back for the window to
    /// hold; any other answer goes back to the first step and says why.
    pub fn sealed(&mut self, answer: Result<Sealed, Failure>, now_ms: i64) -> Option<Vec<u8>> {
        let Self::Checking { request, file_name } = self else {
            return None;
        };
        match answer {
            Ok(sealed) if sealed.recovery_key_id == request.recovery_key_id => {
                let file = File {
                    name: std::mem::take(file_name),
                    size: sealed.file.len(),
                    passkey: words::passkey_name(&request.recovery_key_id),
                };
                *self = Self::Save {
                    file,
                    choosing: false,
                    notice: None,
                };
                Some(sealed.file)
            }
            // A file for another key than the one prepared: the key changed.
            Ok(_) => {
                *self = refused(super::recovery::words::CHANGED);
                None
            }
            Err(failure) => {
                let expired = request.expired(now_ms);
                *self = refused(words::refusal(&failure, expired));
                None
            }
        }
    }

    /// The daemon's connection to the vault was lost, or replaced by a
    /// fresh one, at `now_ms`, so no answer on its way through it will come.
    /// A try that hadn't reached the seal (the prepare, or the passkey
    /// window) ends, and Continue prepares a new one. A seal on its way is
    /// an answer never known, as when its answer is lost ([`Self::sealed`]),
    /// and is never sent again. A file to save, or saved, stays.
    pub fn link_lost(&mut self, now_ms: i64) {
        match self {
            Self::Intro {
                preparing: true, ..
            }
            | Self::Passkey { .. } => {
                *self = refused(super::recovery::words::UNREACHABLE);
            }
            Self::Checking { .. } => {
                self.sealed(Err(Failure::Lost), now_ms);
            }
            Self::Intro {
                preparing: false, ..
            }
            | Self::Save { .. }
            | Self::Saved { .. } => {}
        }
    }

    /// Save…: the system's save window opens, offering the returned name.
    /// Returns none when the step can't open it now.
    pub fn save_pressed(&mut self) -> Option<String> {
        let Self::Save {
            file,
            choosing: choosing @ false,
            ..
        } = self
        else {
            return None;
        };
        *choosing = true;
        Some(file.name.clone())
    }

    /// The save window closed with no place chosen.
    pub fn save_cancelled(&mut self) {
        if let Self::Save { choosing, .. } = self {
            *choosing = false;
        }
    }

    /// The file was written at `path`, in the folder named `folder`
    /// ([`folder_words`]), or `written` says it couldn't be.
    pub fn written(&mut self, path: PathBuf, folder: String, written: bool) {
        let Self::Save {
            file,
            choosing: true,
            ..
        } = self
        else {
            return;
        };
        *self = if written {
            if let Some(name) = path.file_name() {
                file.name = name.to_string_lossy().into_owned();
            }
            Self::Saved {
                file: file.clone(),
                folder,
                path,
            }
        } else {
            Self::Save {
                file: file.clone(),
                choosing: false,
                notice: Some(words::not_saved(&folder)),
            }
        };
    }
}

fn refused(notice: &'static str) -> Step {
    Step::Intro {
        preparing: false,
        notice: Some(notice),
    }
}

/// The folder `folder`, as the saved step names it: from the nearest place
/// the person knows by name, each folder after it joined with " › ". The
/// places are iCloud Drive, a cloud drive's folder (OneDrive, Google Drive,
/// Dropbox, Box), and the home folder, named by its own name; a folder
/// outside the home folder is written whole, as the system writes it.
/// `separator` is the system's: `/`, or `\` on Windows. Names are compared
/// without case, as macOS and Windows compare them.
pub fn folder_words(folder: &str, home: Option<&str>, separator: char) -> String {
    let parts = |path: &'_ str| -> Vec<String> {
        path.split(separator)
            .filter(|part| !part.is_empty())
            .map(str::to_owned)
            .collect()
    };
    let whole = || {
        let trimmed = folder.trim_end_matches(separator);
        let whole = if trimmed.is_empty() { folder } else { trimmed };
        whole.to_owned()
    };
    let Some(home) = home else {
        return whole();
    };
    let (folder_parts, home_parts) = (parts(folder), parts(home));
    let inside = !home_parts.is_empty()
        && folder_parts.len() >= home_parts.len()
        && folder_parts
            .iter()
            .zip(&home_parts)
            .all(|(a, b)| a.eq_ignore_ascii_case(b));
    if !inside {
        return whole();
    }
    let rest = &folder_parts[home_parts.len()..];
    let starts = |names: &[&str]| {
        rest.len() >= names.len()
            && rest
                .iter()
                .zip(names)
                .all(|(a, b)| a.eq_ignore_ascii_case(b))
    };
    let (root, after) = if starts(&["Library", "Mobile Documents", "com~apple~CloudDocs"]) {
        ("iCloud Drive".to_owned(), &rest[3..])
    } else if starts(&["Library", "CloudStorage"]) && rest.len() >= 3 {
        (cloud_storage(&rest[2]), &rest[3..])
    } else if rest.first().is_some_and(|first| {
        first.eq_ignore_ascii_case("OneDrive")
            || first
                .get(..11)
                .is_some_and(|start| start.eq_ignore_ascii_case("OneDrive - "))
    }) {
        (rest[0].clone(), &rest[1..])
    } else if starts(&["iCloudDrive"]) {
        // iCloud for Windows keeps the drive here.
        ("iCloud Drive".to_owned(), &rest[1..])
    } else {
        (home_parts.last().cloned().unwrap_or_default(), rest)
    };
    std::iter::once(root)
        .chain(after.iter().cloned())
        .collect::<Vec<_>>()
        .join(" › ")
}

/// A cloud drive's folder under macOS's `~/Library/CloudStorage`, named
/// `<Provider>-<account>`: the provider by its usual spelling, or the
/// folder's whole name for one this app doesn't know.
fn cloud_storage(folder: &str) -> String {
    let provider = folder.split('-').next().unwrap_or(folder);
    match provider {
        "OneDrive" => "OneDrive",
        "GoogleDrive" => "Google Drive",
        "Dropbox" => "Dropbox",
        "Box" => "Box",
        _ => folder,
    }
    .to_owned()
}
