//! The recovery file choice and the rules shared with making a password
//! file for a key the vault already keeps. The window holds the secrets and
//! the save picker; these steps only contain what is needed to draw and to
//! decide which answer still belongs to the current try.

use std::path::PathBuf;

use super::{passkey_file as passkey, recovery};
use crate::clock::Zone;
use crate::gate::Operation;
use crate::wire::Op;
use crate::wire::recovery::{Failure, FileMade, Prepared, Status, password};

pub mod words;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Passkey,
    Password,
    Paper,
}

impl Way {
    pub fn offered(passkey: bool) -> &'static [Self] {
        if passkey {
            &[Self::Passkey, Self::Password, Self::Paper]
        } else {
            &[Self::Password, Self::Paper]
        }
    }

    /// The files a kept key can be copied into on this computer: a passkey
    /// file where its system makes passkeys, and a password file
    /// everywhere. A kept key's words are never shown again, so paper isn't
    /// one.
    pub fn copies(passkey: bool) -> &'static [Self] {
        if passkey {
            &[Self::Passkey, Self::Password]
        } else {
            &[Self::Password]
        }
    }

    pub fn prepare_operation(self) -> Operation {
        let mut operation = recovery::prepare_operation(false);
        operation.choice = match self {
            Self::Passkey => "create-and-seal-with-passkey",
            Self::Password => "create-for-password-file",
            Self::Paper => return operation,
        }
        .into();
        operation
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Scope {
    Create,
    Kept(String),
}

#[derive(Debug, PartialEq, Eq)]
pub struct File {
    pub way: Way,
    pub name: String,
    pub size: usize,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Saved {
    pub file: File,
    pub path: PathBuf,
    pub folder: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    Choose {
        checking: bool,
        notice: Option<&'static str>,
    },
    Password {
        checking: bool,
        notice: Option<&'static str>,
    },
    Passkey(passkey::Step),
    Save {
        file: File,
        choosing: bool,
        notice: Option<String>,
    },
    Confirming {
        saved: Saved,
        sent_at_ms: i64,
    },
    Verify {
        saved: Saved,
        sent_at_ms: i64,
        refusal: Option<&'static str>,
        restarting: bool,
        notice: Option<&'static str>,
    },
    NotKept {
        refusal: Option<&'static str>,
    },
    Saved {
        saved: Saved,
        showing_words: bool,
    },
}

pub struct Flow {
    pub scope: Scope,
    pub way: Way,
    pub prepared: Option<recovery::Ids>,
    pub step: Step,
}

impl Flow {
    pub fn create(passkey_offered: bool) -> Self {
        Self {
            scope: Scope::Create,
            way: Way::offered(passkey_offered)[0],
            prepared: None,
            step: Step::Choose {
                checking: false,
                notice: None,
            },
        }
    }

    pub fn kept(key_id: String) -> Self {
        Self {
            scope: Scope::Kept(key_id),
            way: Way::Password,
            prepared: None,
            step: Step::Password {
                checking: false,
                notice: None,
            },
        }
    }

    /// Another file for the kept key `key_id`, from Manage's Make a copy:
    /// the choice between the files this computer can make
    /// ([`Way::copies`]), or the password straight away where that is the
    /// only one.
    pub fn copy(key_id: String, passkey_offered: bool) -> Self {
        if !passkey_offered {
            return Self::kept(key_id);
        }
        Self {
            scope: Scope::Kept(key_id),
            way: Way::Passkey,
            prepared: None,
            step: Step::Choose {
                checking: false,
                notice: None,
            },
        }
    }

    /// Continue on the choice of another file for a kept key. Returns the
    /// way picked, whose own steps follow with nothing sent yet: the
    /// password moves this flow on to its password step, and a passkey file
    /// has a dialog of its own. Returns none when this step can't go on: the
    /// page no longer reads the key this flow is for as plainly kept, or a
    /// read since failed, which the step then says.
    pub fn copy_chosen(&mut self, known: &recovery::Known, passkey_offered: bool) -> Option<Way> {
        let Scope::Kept(key) = &self.scope else {
            return None;
        };
        let stale = recovery::manage::stale(key, known);
        let Step::Choose {
            checking: false,
            notice,
        } = &mut self.step
        else {
            return None;
        };
        if let Some(stale) = stale {
            *notice = Some(stale.notice());
            return None;
        }
        if !Way::copies(passkey_offered).contains(&self.way) {
            return None;
        }
        if self.way == Way::Password {
            self.step = Step::Password {
                checking: false,
                notice: None,
            };
        }
        Some(self.way)
    }

    pub fn abandon(&mut self, notice: Option<&'static str>) {
        self.prepared = None;
        self.step = match self.scope {
            Scope::Create => Step::Choose {
                checking: false,
                notice,
            },
            Scope::Kept(_) => Step::Password {
                checking: false,
                notice,
            },
        };
    }

    pub fn expired(&self, now: i64) -> bool {
        matches!(
            self.step,
            Step::Passkey(_) | Step::Password { .. } | Step::Save { .. }
        ) && self
            .prepared
            .as_ref()
            .is_some_and(|ids| now >= ids.expires_at_ms)
    }

    pub fn prepared(&mut self, prepared: &Prepared) {
        self.prepared = Some(recovery::Ids::of(prepared));
        self.step = match self.way {
            Way::Passkey => {
                let mut step = passkey::Step::intro();
                step.continue_pressed();
                Step::Passkey(step)
            }
            Way::Password => Step::Password {
                checking: false,
                notice: None,
            },
            Way::Paper => unreachable!("paper uses the words dialog"),
        };
    }

    fn key_id(&self) -> Option<&str> {
        match &self.scope {
            Scope::Create => self
                .prepared
                .as_ref()
                .map(|ids| ids.recovery_key_id.as_str()),
            Scope::Kept(id) => Some(id),
        }
    }

    pub fn password_operation(&self) -> Option<Operation> {
        if !matches!(
            self.step,
            Step::Password {
                checking: false,
                ..
            }
        ) {
            return None;
        }
        Some(Operation {
            kind: Op::VaultRecoveryPasswordFileCreate.name(),
            target: match &self.scope {
                Scope::Create => self.prepared.as_ref()?.request_id.clone(),
                Scope::Kept(id) => id.clone(),
            },
            choice: match self.scope {
                Scope::Create => "prepared",
                Scope::Kept(_) => "kept",
            }
            .into(),
        })
    }

    pub fn password_file(
        &mut self,
        answer: Result<crate::wire::recovery::passkey::Sealed, Failure>,
    ) -> Option<Vec<u8>> {
        if !matches!(self.step, Step::Password { checking: true, .. }) {
            return None;
        }
        match answer {
            Ok(sealed) if self.key_id() == Some(&sealed.recovery_key_id) => {
                self.ready(File {
                    way: Way::Password,
                    // A name from the vault never becomes a local path.
                    name: format!(
                        "cortexkit-recovery-{}-password.ckrec",
                        &sealed.recovery_key_id[..8]
                    ),
                    size: sealed.file.len(),
                });
                Some(sealed.file)
            }
            Ok(_) => {
                self.abandon(Some(recovery::words::CHANGED));
                None
            }
            Err(failure) => {
                let line = words::refusal(&failure);
                if matches!(
                    failure.code(),
                    Some("request_unknown" | "file_limit_reached" | "recovery_key_changed")
                ) {
                    self.abandon(Some(line));
                } else {
                    self.step = Step::Password {
                        checking: false,
                        notice: Some(line),
                    };
                }
                None
            }
        }
    }

    pub fn ready(&mut self, file: File) {
        self.step = Step::Save {
            file,
            choosing: false,
            notice: None,
        };
    }

    pub fn confirmed(&mut self, answer: Result<String, Failure>) {
        let Step::Confirming { saved, sent_at_ms } =
            std::mem::replace(&mut self.step, Step::NotKept { refusal: None })
        else {
            unreachable!("confirm only answers a saved file");
        };
        self.step = match answer {
            Ok(key) if self.key_id() == Some(&key) => Step::Saved {
                saved,
                showing_words: false,
            },
            answer => Step::Verify {
                saved,
                sent_at_ms,
                refusal: match answer {
                    Ok(_) | Err(Failure::Lost | Failure::Unreadable) => None,
                    Err(failure) => Some(words::refusal(&failure)),
                },
                restarting: false,
                notice: None,
            },
        };
    }

    /// What the vault's status says of a confirm whose answer didn't settle
    /// it. The prepared key's id as the kept key means it was kept. Another
    /// id, or none, means it wasn't only once that is certain: the vault
    /// refused the confirm outright, or it has started again since the
    /// confirm went, which is when it finishes or drops a key change it was
    /// cut off in. Before that a status without the new key proves nothing.
    pub fn checked(&mut self, status: &Status) {
        let Step::Verify {
            sent_at_ms,
            refusal,
            restarting,
            ..
        } = &self.step
        else {
            return;
        };
        let readable = !status.recovery_key_unreadable;
        let matches = self.key_id() == status.recovery_key_id.as_deref();
        if readable && matches {
            let Step::Verify { saved, .. } =
                std::mem::replace(&mut self.step, Step::NotKept { refusal: None })
            else {
                unreachable!()
            };
            self.step = Step::Saved {
                saved,
                showing_words: false,
            };
        } else if readable
            && !status.recovery_change_pending
            && (refusal.is_some() || (*restarting && status.vault_opened_at_ms > *sent_at_ms))
        {
            self.prepared = None;
            self.step = Step::NotKept { refusal: *refusal };
        }
    }
}

pub fn password_notice(first: &str, second: &str) -> Option<&'static str> {
    if first.len() > password::MAX_BYTES || second.len() > password::MAX_BYTES {
        Some(words::TOO_LONG)
    } else if second.is_empty() {
        None
    } else if first.chars().count() < password::MIN_SCALARS {
        Some(words::TOO_SHORT)
    } else if first != second {
        Some(words::DIFFER)
    } else {
        None
    }
}

pub fn password_valid(first: &str, second: &str) -> bool {
    !second.is_empty() && password_notice(first, second).is_none()
}

pub fn password_strip(status: Option<&Status>, now: i64, zone: Zone) -> Option<passkey::Strip> {
    let status = status?;
    if status.recovery_key_id.is_none()
        || status.recovery_change_pending
        || status.recovery_key_unreadable
    {
        return None;
    }
    let (state, line, action) = match status.password_file_made_at_ms {
        FileMade::Unsaid => (None, words::STRIP_LINE, words::MAKE_ACTION),
        FileMade::None => (
            Some(passkey::words::NONE_STATUS.to_owned()),
            words::STRIP_LINE,
            words::MAKE_ACTION,
        ),
        FileMade::At(ms) => (
            Some(super::short_day(ms, now, zone).map_or_else(
                || passkey::words::MADE_STATUS.to_owned(),
                |day| passkey::words::made(&day),
            )),
            words::STRIP_MADE_LINE,
            passkey::words::ANOTHER_ACTION,
        ),
    };
    Some(passkey::Strip {
        status: state,
        line,
        action,
    })
}
