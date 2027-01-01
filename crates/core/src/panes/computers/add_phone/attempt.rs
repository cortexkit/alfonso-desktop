//! One attempt at adding a phone, or at letting an added one prove itself
//! again: what the dialog shows after each answer, and what is asked next.
//!
//! Nothing here sends. Each step gives back what the caller does next: follow
//! the window that opened, look at the device list, or end a window nobody
//! waits for any more. The phone counts as added only when Connected Devices
//! says so, or when it stands in the device list.

use super::{Over, Reason, Unconfirmed};
use crate::wire::computers::Inventory;
use crate::wire::phone_code::{Notice, OpenRefusal, Purpose, Refusal, Reply, Write};

/// How long the person has to type the words once a phone used the code.
/// Connected Devices counts them from the scan, on this same computer.
pub const WORDS_MS: i64 = 120_000;

/// What the dialog shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stage {
    /// The code was asked for.
    Making,
    Code {
        until_ms: i64,
        /// A device that isn't on the account tried it.
        stranger: bool,
    },
    Words {
        name: Option<String>,
        until_ms: i64,
        /// Why the last press of Add phone added nothing.
        note: Option<String>,
        /// This phone is paired with this computer already; a new pairing
        /// replaces what was chosen for it before.
        already_paired: bool,
    },
    /// This computer checks that it's the person.
    Checking {
        name: Option<String>,
        until_ms: i64,
        note: Option<String>,
        already_paired: bool,
    },
    Added {
        name: Option<String>,
        unconfirmed: Option<Unconfirmed>,
    },
    Over(Over),
    CannotOpen(OpenRefusal),
    /// The words were right, but Connected Devices didn't pair the phone and
    /// said `reason` for it. Its window is over: this code takes no more
    /// words.
    NotPaired {
        reason: Reason,
        name: Option<String>,
    },
}

impl Stage {
    fn ended(&self) -> bool {
        matches!(
            self,
            Self::Added { .. } | Self::Over(_) | Self::CannotOpen(_) | Self::NotPaired { .. }
        )
    }

    /// Whether it counts down the time that is left.
    pub fn counts_down(&self) -> bool {
        matches!(self, Self::Code { .. } | Self::Words { .. })
    }
}

/// What the caller does next, once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    /// Follow this window until its last state.
    Watch(u64),
    /// Read this computer's devices.
    Look,
    /// End this window: nobody waits for it any more.
    Cancel(u64),
}

/// The end the watch gave, held back while the words' own answer is on its
/// way, which says more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End {
    Granted,
    Declined,
    Expired,
}

/// What is known of the words that were sent last.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Sent {
    #[default]
    Nothing,
    /// Their answer is on its way.
    Waiting,
    /// Their answer was lost: they may have been right or wrong.
    Lost,
}

#[derive(Debug)]
struct Session {
    purpose: Purpose,
    stage: Stage,
    /// The page that sent a new open, kept in place while it waits.
    making_from: Option<Stage>,
    window: Option<u64>,
    /// The fingerprint of the phone that used the code.
    phone: Option<String>,
    /// Whether that phone is paired here already.
    already_paired: bool,
    end: Option<End>,
    sent: Sent,
    /// The watch is open.
    followed: bool,
    /// The device list is being read, to find out how this ended.
    looking: bool,
}

/// The attempt the dialog shows, if it is open. An answer to an earlier one
/// changes nothing here.
#[derive(Debug, Default)]
pub struct Attempt {
    session: Option<Session>,
    number: u64,
}

impl Attempt {
    /// Starts an attempt in place of any before it, whose code stops working
    /// when the new one is made. Gives its number, which its answers carry.
    pub fn begin(&mut self, purpose: Purpose) -> u64 {
        self.begin_from(purpose, false)
    }

    pub fn begin_from(&mut self, purpose: Purpose, keep_page: bool) -> u64 {
        let making_from = self.session.take().filter(|_| keep_page).map(|s| s.stage);
        self.number += 1;
        self.session = Some(Session {
            purpose,
            stage: Stage::Making,
            making_from,
            window: None,
            phone: None,
            already_paired: false,
            end: None,
            sent: Sent::Nothing,
            followed: false,
            looking: false,
        });
        self.number
    }

    /// For pictures: an attempt that stands at `stage`.
    pub fn at(purpose: Purpose, stage: Stage) -> Self {
        let mut attempt = Self::default();
        attempt.begin(purpose);
        if let Some(session) = &mut attempt.session {
            session.stage = stage;
        }
        attempt
    }

    pub fn number(&self) -> u64 {
        self.number
    }

    pub fn purpose(&self) -> Option<&Purpose> {
        self.session.as_ref().map(|session| &session.purpose)
    }

    pub fn stage(&self) -> Option<&Stage> {
        self.session.as_ref().map(|session| &session.stage)
    }

    pub fn making_from(&self) -> Option<&Stage> {
        self.session
            .as_ref()
            .filter(|s| matches!(s.stage, Stage::Making))?
            .making_from
            .as_ref()
    }

    /// Whether the words can be sent now.
    pub fn takes_words(&self) -> bool {
        self.session.as_ref().is_some_and(|session| {
            matches!(session.stage, Stage::Words { .. })
                && session.end.is_none()
                && !session.looking
        })
    }

    fn current(&mut self, number: u64) -> Option<&mut Session> {
        (self.number == number)
            .then_some(self.session.as_mut())
            .flatten()
    }

    /// The answer to opening the window: which it is and when its code stops
    /// working. A window that opened after its attempt was left is ended.
    pub fn opened(&mut self, number: u64, opened: Option<(u64, i64)>) -> Option<Next> {
        let Some(session) = self.current(number) else {
            return opened.map(|(window, _)| Next::Cancel(window));
        };
        let Some((window, until_ms)) = opened else {
            session.stage = Stage::Over(Over::NoCode);
            return None;
        };
        session.window = Some(window);
        session.stage = Stage::Code {
            until_ms,
            stranger: false,
        };
        session.followed = true;
        Some(Next::Watch(window))
    }

    /// The code came as a text no code can hold.
    pub fn no_code(&mut self, number: u64) {
        if let Some(session) = self.current(number) {
            session.stage = Stage::Over(Over::NoCode);
        }
    }

    pub fn open_refused(&mut self, number: u64, why: OpenRefusal) {
        if let Some(session) = self.current(number) {
            session.stage = Stage::CannotOpen(why);
        }
    }

    /// What the watch sent, at `now`.
    pub fn heard(&mut self, number: u64, notice: Notice, now: i64) -> Option<Next> {
        let session = self.current(number)?;
        if session.stage.ended() || session.end.is_some() {
            return None;
        }
        let end = match notice {
            Notice::Open => return None,
            Notice::Stranger => {
                if let Stage::Code { stranger, .. } = &mut session.stage {
                    *stranger = true;
                }
                return None;
            }
            Notice::Claimed {
                name,
                fingerprint,
                already_paired,
            } => {
                // The same phone said again moves nothing. Another device
                // taking the window replaces it: its own name and whether
                // it is paired already stand now.
                let other_device = matches!(session.stage, Stage::Words { .. })
                    && session.phone.as_deref() != Some(fingerprint.as_str());
                if matches!(session.stage, Stage::Code { .. }) || other_device {
                    session.phone = Some(fingerprint);
                    session.already_paired = already_paired;
                    session.stage = Stage::Words {
                        name,
                        until_ms: now + WORDS_MS,
                        note: None,
                        already_paired,
                    };
                }
                return None;
            }
            Notice::Granted => End::Granted,
            Notice::Declined => End::Declined,
            Notice::Expired => End::Expired,
        };
        session.end = Some(end);
        session.settle(end)
    }

    /// The watch is over. Without a last state, the device list says what is
    /// known; words that are on their way are answered first.
    pub fn unfollowed(&mut self, number: u64) -> Option<Next> {
        let session = self.current(number)?;
        session.followed = false;
        if session.stage.ended() || session.end.is_some() || session.sent == Sent::Waiting {
            return None;
        }
        session.look()
    }

    /// The write that sends `words`, which are [`super::typed`]'s, if they
    /// can go now. [`Attempt::sent`] follows once it goes.
    pub fn confirm(&self, words: &str) -> Option<Write> {
        let window = self.session.as_ref()?.window?;
        self.takes_words().then(|| Write::Confirm {
            window,
            words: crate::wire::phone_code::Secret::new(words),
        })
    }

    /// The words went.
    pub fn sent(&mut self) {
        if let Some(session) = &mut self.session
            && let Stage::Words {
                name,
                until_ms,
                note,
                already_paired,
            } = &mut session.stage
        {
            session.stage = Stage::Checking {
                name: name.take(),
                until_ms: *until_ms,
                note: note.take(),
                already_paired: *already_paired,
            };
            session.sent = Sent::Waiting;
        }
    }

    /// The answer to the words.
    pub fn answered(&mut self, number: u64, answer: Result<Reply, Refusal>) -> Option<Next> {
        let session = self.current(number)?;
        if session.sent != Sent::Waiting {
            return None;
        }
        session.sent = Sent::Nothing;
        let refusal = match answer {
            Ok(Reply::Granted { proof }) => {
                let unconfirmed = proof.as_ref().and_then(Unconfirmed::of);
                return session.added(unconfirmed);
            }
            Ok(Reply::Mismatch { proof, reason }) => {
                // Right words that didn't pair end the window, whatever
                // its proof says; `reason` then explains why.
                if let Some(reason) = reason {
                    session.stage = Stage::NotPaired {
                        reason: Reason::read(&reason),
                        name: session.name(),
                    };
                    return None;
                }
                // Only the phone that proves itself again is turned away for
                // its proof. For a new one the words decide, whatever its
                // proof says.
                let why = proof
                    .as_ref()
                    .filter(|_| matches!(session.purpose, Purpose::Check(_)))
                    .and_then(Unconfirmed::of);
                session.stage = match why {
                    Some(why) => Stage::Added {
                        name: session.name(),
                        unconfirmed: Some(why),
                    },
                    None => Stage::Over(Over::Mismatch),
                };
                return None;
            }
            Ok(Reply::Opened(_) | Reply::Cancelled) => Refusal::Unanswered,
            Err(refusal) => refusal,
        };
        if refusal == Refusal::Unanswered {
            session.sent = Sent::Lost;
        }
        if let Some(end) = session.end {
            return session.settle(end);
        }
        if !session.followed {
            return session.look();
        }
        let Some(note) = super::refused(&refusal) else {
            // The window is over, or may be: the watch says how.
            return None;
        };
        if let Stage::Checking { name, until_ms, .. } = &mut session.stage {
            session.stage = Stage::Words {
                name: name.take(),
                until_ms: *until_ms,
                note: Some(note),
                already_paired: session.already_paired,
            };
        }
        None
    }

    /// What the device list held, or none when it couldn't be read.
    pub fn looked(&mut self, number: u64, list: Option<&Inventory>) {
        let Some(session) = self.current(number) else {
            return;
        };
        let device = session.phone.as_ref().and_then(|phone| {
            list?
                .devices
                .iter()
                .find(|device| device.fingerprint == *phone)
        });
        let proof = device.and_then(|device| device.proof.as_ref());
        if let Stage::Added { unconfirmed, .. } = &mut session.stage {
            // The phone was added without an answer here that says how its
            // proof was taken. Its row does.
            if unconfirmed.is_none() {
                *unconfirmed = proof.and_then(Unconfirmed::of);
            }
            return;
        }
        if !std::mem::take(&mut session.looking) || session.stage.ended() {
            return;
        }
        let there = match &session.purpose {
            Purpose::Add => device.is_some(),
            // It was in the list before, so only its proof tells.
            Purpose::Check(_) => {
                proof.is_some_and(|proof| proof.state == "accepted")
                    || device.is_some_and(|device| device.pairing_release_build == Some(true))
            }
        };
        session.stage = match (there, list) {
            (true, _) => Stage::Added {
                name: session.name(),
                unconfirmed: proof.and_then(Unconfirmed::of),
            },
            (false, Some(_)) => Stage::Over(Over::Gone),
            (false, None) => Stage::Over(Over::Unknown),
        };
    }

    /// The dialog is gone. A window that may still be waiting is ended.
    pub fn leave(&mut self) -> Option<Next> {
        let session = self.session.take()?;
        self.number += 1;
        let over = session.end.is_some()
            || match session.stage {
                Stage::Added { .. } | Stage::NotPaired { .. } => true,
                Stage::Over(over) => !matches!(over, Over::NoCode | Over::Gone | Over::Unknown),
                _ => false,
            };
        session.window.filter(|_| !over).map(Next::Cancel)
    }
}

impl Session {
    fn name(&self) -> Option<String> {
        match &self.stage {
            Stage::Words { name, .. } | Stage::Checking { name, .. } => name.clone(),
            _ => None,
        }
    }

    fn look(&mut self) -> Option<Next> {
        (!std::mem::replace(&mut self.looking, true)).then_some(Next::Look)
    }

    /// The phone is added. One read then brings it into the list.
    fn added(&mut self, unconfirmed: Option<Unconfirmed>) -> Option<Next> {
        self.stage = Stage::Added {
            name: self.name(),
            unconfirmed,
        };
        Some(Next::Look)
    }

    /// Shows the end the watch gave, unless the words' answer is still to
    /// come.
    fn settle(&mut self, end: End) -> Option<Next> {
        match (end, self.sent) {
            (_, Sent::Waiting) => return None,
            (End::Granted, _) => return self.added(None),
            // Wrong words end it the same way as the phone does. With their
            // answer lost, only the list says what is known.
            (End::Declined, Sent::Lost) => return self.look(),
            (End::Declined, Sent::Nothing) => self.stage = Stage::Over(Over::Declined),
            (End::Expired, _) => {
                self.stage = Stage::Over(if self.phone.is_some() {
                    Over::WordsLate
                } else {
                    Over::CodeRanOut
                });
            }
        }
        None
    }
}

#[cfg(test)]
mod tests;
