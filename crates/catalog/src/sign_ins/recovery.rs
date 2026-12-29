//! The vault's recovery key on Sign-ins & keys: what the strip at the top of
//! the page says of it, and the steps of the one dialog that creates,
//! replaces or repairs it. The words themselves never pass through here:
//! the app holds them apart from every step, and a step only says whether
//! they are on screen ([`Step::shows_words`]).
//!
//! Each change goes out only from the person's press, once, and nothing is
//! sent again on its own. When the vault's answer to "I've written them
//! down" is lost, the person restarts the vault (through the daemon) and
//! the app reads its state once it has opened again: a key kept from then
//! on is the one the words make, or the words were not kept.

pub mod manage;
pub mod one_key;
pub mod words;

#[cfg(test)]
mod tests;

use std::borrow::Cow;
use std::time::Duration;

use crate::clock::Zone;
use crate::gate::Operation;
use crate::wire::Op;
use crate::wire::recovery::{Failure, Prepared, Status, VAULT};

/// What the strip's button opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Create,
    Replace,
    Finish,
    /// Taking the key the person's other computers keep
    /// ([`super::key_import`]).
    Import,
}

impl Action {
    pub fn words(self) -> &'static str {
        match self {
            Self::Create => words::CREATE_ACTION,
            Self::Replace => words::REPLACE_ACTION,
            Self::Finish => words::FINISH_ACTION,
            Self::Import => words::IMPORT_ACTION,
        }
    }
}

/// The strip at the top of Sign-ins & keys while the key isn't plainly
/// kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Strip {
    /// A few words beside the strip's name: "None yet", "Change not
    /// finished".
    pub status: Cow<'static, str>,
    pub line: &'static str,
    pub action: Option<Action>,
    /// Drawn in the soft amber of things that need the person.
    pub attention: bool,
}

/// What the page last heard of the key: the last good answer, which a
/// failed read keeps, and the last failure when no read has answered.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Known {
    pub status: Option<Status>,
    pub failure: Option<Failure>,
}

impl Known {
    /// Takes a read's answer. Returns whether anything the strip draws
    /// changed.
    pub fn answered(&mut self, answer: Result<Status, Failure>) -> bool {
        let before = self.clone();
        match answer {
            Ok(status) => {
                self.status = Some(status);
                self.failure = None;
            }
            Err(failure) => self.failure = Some(failure),
        }
        *self != before
    }
}

/// The strip for what the page knows, or none: before any read has
/// answered, when the vault doesn't offer its recovery key's state, and
/// while the key is plainly kept, which the compact row shows instead
/// ([`manage::row`]).
pub fn strip(known: &Known) -> Option<Strip> {
    let Some(status) = &known.status else {
        let failure = known.failure.as_ref()?;
        if failure.code().is_some_and(crate::wire::not_offered) {
            return None;
        }
        return Some(Strip {
            status: words::UNKNOWN_STATUS.into(),
            line: words::UNKNOWN_LINE,
            action: None,
            attention: false,
        });
    };
    let (status, line, action, attention): (Cow<'static, str>, _, _, _) = match fault(status) {
        Some(Fault::Unfinished) => (
            words::UNFINISHED_STATUS.into(),
            words::UNFINISHED_LINE,
            Some(Action::Finish),
            true,
        ),
        Some(Fault::Unreadable) => (
            words::UNREADABLE_STATUS.into(),
            words::UNREADABLE_LINE,
            Some(Action::Replace),
            true,
        ),
        // A computer with no key yet whose other computers agree on one is
        // offered theirs rather than a new key of its own.
        Some(Fault::None) if super::key_import::offered(status).is_some() => (
            words::NONE_STATUS.into(),
            words::JOINING_LINE,
            Some(Action::Import),
            true,
        ),
        Some(Fault::None) => (
            words::NONE_STATUS.into(),
            words::NONE_LINE,
            Some(Action::Create),
            true,
        ),
        // When the other computers disagree among themselves the fix is on
        // those computers, so the strip offers nothing.
        Some(Fault::FleetConflict) => (
            words::FLEET_CONFLICT_STATUS.into(),
            words::FLEET_CONFLICT_LINE,
            None,
            false,
        ),
        Some(Fault::FleetDiffers) => (
            words::FLEET_DIFFERS_STATUS.into(),
            words::FLEET_DIFFERS_LINE,
            Some(Action::Import),
            false,
        ),
        None => return None,
    };
    Some(Strip {
        status,
        line,
        action,
        attention,
    })
}

/// What, if anything, stands in the way of a plainly kept key. A state of
/// this computer's own key comes before its other computers'.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fault {
    Unfinished,
    Unreadable,
    None,
    FleetConflict,
    FleetDiffers,
}

fn fault(status: &Status) -> Option<Fault> {
    if status.recovery_change_pending {
        Some(Fault::Unfinished)
    } else if status.recovery_key_unreadable {
        Some(Fault::Unreadable)
    } else if status.recovery_key_id.is_none() {
        Some(Fault::None)
    } else if status.fleet_recovery_key_conflict {
        Some(Fault::FleetConflict)
    } else if status
        .fleet_recovery_key_id
        .as_ref()
        .is_some_and(|fleet| status.recovery_key_id.as_ref() != Some(fleet))
    {
        Some(Fault::FleetDiffers)
    } else {
        None
    }
}

/// A day such as "8 Dec 2026", in the computer's time zone.
fn day(ms: i64, zone: Zone) -> Option<String> {
    zone.at(ms).map(|at| at.format("%-d %b %Y").to_string())
}

/// Which first step the dialog opens on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Intent {
    Create,
    Replace,
    /// Replacing a key the vault can't read.
    ReplaceUnreadable,
}

impl Intent {
    /// Whether the vault is asked to replace a key it has.
    pub fn replaces(self) -> bool {
        self != Self::Create
    }
}

/// What the dialog opens on for `status`, as the strip's button or Start
/// again opens it.
pub fn opening(status: Option<&Status>) -> Step {
    match status.and_then(fault) {
        Some(Fault::Unfinished) => Step::finish(),
        Some(Fault::Unreadable) => Step::intro(Intent::ReplaceUnreadable),
        Some(Fault::None) => Step::intro(Intent::Create),
        Some(Fault::FleetConflict | Fault::FleetDiffers) => Step::intro(Intent::Replace),
        // Before the vault has said, the first key is the safe guess: the
        // vault refuses to make one over a key it has, and nothing changes.
        None if status.is_none() => Step::intro(Intent::Create),
        None => Step::intro(Intent::Replace),
    }
}

/// What the vault's answer to "I've written them down" needs to be checked
/// against: the new key, and the request that made it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ids {
    pub request_id: String,
    pub recovery_key_id: String,
    /// The vault keeps the words only if they are confirmed before this.
    pub expires_at_ms: i64,
}

impl Ids {
    pub fn of(prepared: &Prepared) -> Self {
        Self {
            request_id: prepared.request_id.clone(),
            recovery_key_id: prepared.recovery_key_id.clone(),
            expires_at_ms: prepared.expires_at_ms,
        }
    }
}

/// One step of the dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// What the words are for. Continue asks this computer's check, and
    /// `checking` holds while it is open.
    Intro {
        intent: Intent,
        checking: bool,
        notice: Option<&'static str>,
    },
    /// The words, shown once, until the person says they wrote them down;
    /// `confirming` holds while that is on its way.
    Words {
        intent: Intent,
        ids: Ids,
        confirming: bool,
        notice: Option<&'static str>,
    },
    /// The vault keeps the new words.
    Kept { replaced: bool },
    /// The answer to "I've written them down" was lost, sent at
    /// `sent_at_ms` by this computer's clock. The words stay on screen
    /// until the vault, restarted, says whether it kept them.
    Unsure {
        intent: Intent,
        ids: Ids,
        sent_at_ms: i64,
        restarting: bool,
        notice: Option<&'static str>,
    },
    /// The vault didn't keep these words.
    Discarded { notice: Option<&'static str> },
    /// Throwing away a change that didn't finish. Its button asks this
    /// computer's check, and `checking` holds while it is open. `lost` says
    /// the vault's answer was lost, until a read of its state tells.
    Finish {
        checking: bool,
        lost: bool,
        notice: Option<&'static str>,
    },
    /// The change is gone; the dialog offers what comes next.
    Finished { next: Intent },
}

impl Step {
    pub fn intro(intent: Intent) -> Self {
        Self::Intro {
            intent,
            checking: false,
            notice: None,
        }
    }

    pub fn finish() -> Self {
        Self::Finish {
            checking: false,
            lost: false,
            notice: None,
        }
    }

    /// Whether the words are on screen at this step. At every other step
    /// the app has wiped them.
    pub fn shows_words(&self) -> bool {
        matches!(self, Self::Words { .. } | Self::Unsure { .. })
    }

    /// Whether a change is on its way to the vault or the daemon, so the
    /// step's button waits.
    pub fn busy(&self) -> bool {
        matches!(
            self,
            Self::Intro { checking: true, .. }
                | Self::Words {
                    confirming: true,
                    ..
                }
                | Self::Unsure {
                    restarting: true,
                    ..
                }
                | Self::Finish { checking: true, .. }
        )
    }

    /// Continue on the first step: the vault is asked for new words, with
    /// this computer's check. Returns whether it replaces a key, or none
    /// when this step can't ask now.
    pub fn continue_pressed(&mut self) -> Option<bool> {
        let Self::Intro {
            intent,
            checking: checking @ false,
            notice,
        } = self
        else {
            return None;
        };
        *checking = true;
        *notice = None;
        Some(intent.replaces())
    }

    /// The vault's answer to Continue. New words move the dialog to them,
    /// and are handed back for the app to hold; any other answer stays on
    /// the first step and says why. Words that come when the dialog has
    /// moved on are dropped, which wipes them.
    pub fn prepared(
        &mut self,
        answer: Result<Prepared, Failure>,
    ) -> Option<crate::wire::recovery::Words> {
        let Self::Intro {
            intent,
            checking: true,
            ..
        } = *self
        else {
            return None;
        };
        match answer {
            Ok(prepared) => {
                *self = Self::Words {
                    intent,
                    ids: Ids::of(&prepared),
                    confirming: false,
                    notice: None,
                };
                Some(prepared.words)
            }
            Err(failure) => {
                *self = Self::Intro {
                    intent,
                    checking: false,
                    notice: Some(words::refusal(&failure)),
                };
                None
            }
        }
    }

    /// "I've written them down": the vault is asked to keep the words.
    /// Returns what to confirm, or none when this step can't ask now.
    pub fn confirm_pressed(&mut self) -> Option<Ids> {
        let Self::Words {
            ids,
            confirming: confirming @ false,
            notice,
            ..
        } = self
        else {
            return None;
        };
        *confirming = true;
        *notice = None;
        Some(ids.clone())
    }

    /// The vault's answer to "I've written them down", sent at
    /// `sent_at_ms`.
    pub fn confirmed(&mut self, answer: Result<String, Failure>, sent_at_ms: i64) {
        let Self::Words {
            intent,
            ids,
            confirming: true,
            ..
        } = self
        else {
            return;
        };
        let (intent, ids) = (*intent, ids.clone());
        *self = match answer {
            Ok(kept) if kept == ids.recovery_key_id => Self::Kept {
                replaced: intent.replaces(),
            },
            // The vault keeps another key than the one these words make.
            Ok(_) => Self::Discarded { notice: None },
            // An answer that came back unread may have said it kept them.
            Err(Failure::Lost | Failure::Unreadable) => Self::Unsure {
                intent,
                ids,
                sent_at_ms,
                restarting: false,
                notice: None,
            },
            // It never reached the vault: nothing changed, and the words
            // stay for another press.
            Err(Failure::NotSent) => Self::Words {
                intent,
                ids,
                confirming: false,
                notice: Some(words::NOT_REACHED_YET),
            },
            // Past the deadline, or not the key the vault made: nothing kept.
            Err(Failure::Refused { code, .. })
                if matches!(code.as_str(), "request_unknown" | "recovery_key_mismatch") =>
            {
                Self::Discarded { notice: None }
            }
            Err(failure) => Self::Discarded {
                notice: Some(words::refusal(&failure)),
            },
        };
    }

    /// "Restart the vault and check". Returns whether the restart goes now.
    pub fn restart_pressed(&mut self) -> bool {
        let Self::Unsure {
            restarting: restarting @ false,
            notice,
            ..
        } = self
        else {
            return false;
        };
        *restarting = true;
        *notice = None;
        true
    }

    /// The vault's state, read while the dialog waits to hear whether the
    /// vault kept the words, or `None` once the vault hasn't opened again
    /// in time. Returns whether the dialog waits for another read.
    pub fn settling(&mut self, status: Option<&Status>) -> bool {
        let Self::Unsure {
            intent,
            ids,
            sent_at_ms,
            restarting: true,
            ..
        } = self
        else {
            return false;
        };
        let (intent, settled) = (
            *intent,
            status.map(|status| settle(status, ids, *sent_at_ms)),
        );
        match settled {
            None => {
                if let Self::Unsure {
                    restarting, notice, ..
                } = self
                {
                    *restarting = false;
                    *notice = Some(words::NOT_BACK);
                }
                false
            }
            Some(None) => true,
            Some(Some(true)) => {
                *self = Self::Kept {
                    replaced: intent.replaces(),
                };
                false
            }
            Some(Some(false)) => {
                *self = Self::Discarded { notice: None };
                false
            }
        }
    }

    /// The daemon refused the restart, or it couldn't be asked.
    pub fn restart_failed(&mut self) {
        if let Self::Unsure {
            restarting: restarting @ true,
            notice,
            ..
        } = self
        {
            *restarting = false;
            *notice = Some(words::RESTART_REFUSED);
        }
    }

    /// The button on the step that throws away a change that didn't
    /// finish. Returns whether the vault is asked now.
    pub fn finish_pressed(&mut self) -> bool {
        let Self::Finish {
            checking: checking @ false,
            lost,
            notice,
        } = self
        else {
            return false;
        };
        *checking = true;
        *lost = false;
        *notice = None;
        true
    }

    /// The vault's answer to throwing the change away.
    pub fn discarded(&mut self, answer: Result<Status, Failure>) {
        if !matches!(self, Self::Finish { checking: true, .. }) {
            return;
        }
        *self = match answer {
            Ok(status) => after_discard(&status),
            // It may have thrown the change away: the next read of the
            // vault's state tells ([`Step::status_read`]).
            Err(Failure::Lost | Failure::Unreadable) => Self::Finish {
                checking: false,
                lost: true,
                notice: None,
            },
            Err(failure) => Self::Finish {
                checking: false,
                lost: false,
                notice: Some(words::refusal(&failure)),
            },
        };
    }

    /// The connection to the vault was lost or replaced, and with it the
    /// answer to what the step waits for. `sent_at_ms` is when "I've written
    /// them down" last went. Returns whether the step was waiting.
    pub fn link_lost(&mut self, sent_at_ms: i64) -> bool {
        if !self.busy() {
            return false;
        }
        match self {
            Self::Intro { .. } => drop(self.prepared(Err(Failure::Lost))),
            Self::Words { .. } => self.confirmed(Err(Failure::Lost), sent_at_ms),
            Self::Unsure { .. } => {
                self.settling(None);
            }
            Self::Finish { .. } => self.discarded(Err(Failure::Lost)),
            Self::Kept { .. } | Self::Discarded { .. } | Self::Finished { .. } => {}
        }
        true
    }

    /// A read of the vault's state, which settles a discard whose answer
    /// was lost.
    pub fn status_read(&mut self, status: &Status) {
        if let Self::Finish {
            checking: false,
            lost: lost @ true,
            notice,
        } = self
        {
            if status.recovery_change_pending {
                *lost = false;
                *notice = Some(words::NO_ANSWER);
            } else {
                *self = after_discard(status);
            }
        }
    }
}

fn after_discard(status: &Status) -> Step {
    match opening(Some(status)) {
        Step::Intro { intent, .. } => Step::Finished { next: intent },
        // Still not finished: the vault answered, so it says why itself
        // next time; the step offers to try again.
        _ => Step::Finish {
            checking: false,
            lost: false,
            notice: Some(words::COULDNT),
        },
    }
}

/// Whether the vault kept the words, from a state read after the lost
/// answer: `None` while the vault hasn't opened again since the words were
/// sent, as its state may still change then.
pub fn settle(status: &Status, ids: &Ids, sent_at_ms: i64) -> Option<bool> {
    if status.vault_opened_at_ms <= sent_at_ms {
        return None;
    }
    Some(
        !status.recovery_change_pending
            && status.recovery_key_id.as_deref() == Some(ids.recovery_key_id.as_str()),
    )
}

/// How long the app waits between reads of the vault's state while it
/// restarts.
pub const SETTLE_PAUSE: Duration = Duration::from_secs(1);

/// How many reads the app makes before it says the vault hasn't started
/// again yet: about a minute.
pub const SETTLE_READS: u32 = 60;

/// The operation the input gate lets a press do: exactly the change shown.
pub fn prepare_operation(replace: bool) -> Operation {
    Operation {
        kind: Op::VaultRecoveryPrepare.name(),
        target: VAULT.into(),
        choice: if replace { "replace" } else { "create" }.into(),
    }
}

pub fn confirm_operation(ids: &Ids) -> Operation {
    Operation {
        kind: Op::VaultRecoveryConfirm.name(),
        target: ids.request_id.clone(),
        choice: ids.recovery_key_id.clone(),
    }
}

pub fn discard_operation() -> Operation {
    Operation {
        kind: Op::VaultRecoveryDiscard.name(),
        target: VAULT.into(),
        choice: String::new(),
    }
}

/// Restarting the vault through the daemon, to learn whether it kept the
/// words.
pub fn restart_operation() -> Operation {
    Operation {
        kind: subc_control::ops::SUPERVISOR_RESTART,
        target: VAULT.into(),
        choice: String::new(),
    }
}
