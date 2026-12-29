//! One confirmed project removal, from the person's first press of Remove
//! to its answer, for one opening of the confirmation. The removal is built
//! once, from the reviewed preview and the request key the caller chose,
//! and every send repeats exactly those bytes to the same computer. A send
//! goes only on a press: nothing here retries on its own, and a second send
//! never starts while one is on its way.
//!
//! Only an unknown outcome lets the person press Try removal again: no
//! answer arrived, or the answer could not be read or did not name this
//! removal. The service recognises a repeated send by its request key, so
//! sending the same bytes again cannot remove twice. A refusal and a
//! matching receipt are final. Nothing here reads the registration again to
//! guess whether a lost removal went through.
//!
//! Each press must pass the app's input gate on its own (`crate::gate`,
//! which checks that a person pressed the control showing this exact
//! operation), with [`Attempt::operation`], before it is handed to
//! [`Attempt::dispatch`]. Nothing here sends a request.

use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

use subc_client_rs::CallError;

use super::{Affected, Receipt, Reviewed};
use crate::{
    gate::Operation,
    wire::projects::{
        Request,
        computers::is_machine_id,
        removal::{
            self,
            selection::{Problem, Selection, progress::Progress},
        },
    },
};

/// Every attempt in the app draws its press revisions from one counter, so
/// no two attempts ever offer the same number, even two made from
/// identical inputs in the same opening.
static PRESSES: AtomicU64 = AtomicU64::new(1);

fn next_press() -> u64 {
    PRESSES.fetch_add(1, Ordering::Relaxed)
}

impl Reviewed {
    /// Builds the one removal this opening of the confirmation may send,
    /// to `computer`, the computer that serves the request. The reviewed
    /// preview goes with it: the attempt is the only way left to send it,
    /// and ends when the opening drops it.
    ///
    /// A computer that is not a computer id is refused as an invalid roster.
    pub fn into_attempt(
        self,
        computer: &str,
        opening: u64,
        key: &str,
        now_ms: u64,
    ) -> Result<Attempt, Problem> {
        if !is_machine_id(computer) {
            return Err(Problem::InvalidRoster);
        }
        let (request, operation) = self.removal(key, now_ms)?;
        Ok(Attempt {
            reviewed: self,
            computer: computer.to_owned(),
            opening,
            key: key.to_owned(),
            request,
            operation,
            state: State::Unsent,
            press: next_press(),
        })
    }
}

/// Where an attempt stands.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Stage {
    /// Remove has not been pressed yet.
    Unsent,
    /// A send is on its way and its answer has not been handed back.
    Sending,
    /// The last send's outcome is unknown: no answer, or an answer that
    /// could not be read or did not name this removal. The removal may or
    /// may not have happened. Only this stage offers Try removal again.
    Unknown(removal::Failure),
    /// The service refused the removal. Nothing is sent again.
    Refused(removal::Failure),
    /// The service removed the registration and named this removal.
    Removed(Receipt),
}

enum State {
    Unsent,
    /// Holds the identity of the one ticket the send handed out.
    Sending(Arc<()>),
    Unknown(removal::Failure),
    Refused(removal::Failure),
    Removed(Receipt),
}

/// Why a press sent nothing. A refused press changes nothing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Held {
    /// The press came from another computer's connection or from another
    /// opening than the one the removal was built for.
    Elsewhere,
    /// The press carried a revision this attempt is not offering now: a
    /// press already spent, or one made before the last change of stage.
    StalePress,
    /// A send is already on its way.
    Sending,
    /// The outcome is known: refused or removed.
    Settled,
    /// The review expired. Not even the same bytes are sent again.
    Expired,
}

/// What handing back a send's answer did.
#[derive(Debug)]
pub enum Completion {
    /// The ticket is not this attempt's current send. Nothing changed.
    Stale,
    /// The registry removed the registration and named this removal. The
    /// reader follows each checked group's outcome under that receipt.
    Removed(Progress),
    /// The send failed. [`Attempt::stage`] tells whether the failure is
    /// final or leaves the outcome unknown.
    Failed(removal::Failure),
}

/// Proof that one send left. It can be handed back once, only to the
/// attempt that made it, and it cannot be copied.
pub struct Ticket {
    send: Arc<()>,
}

/// One opening's confirmed removal. It cannot be copied, and it keeps the
/// computer, opening, request key and exact request it was built with for
/// as long as it lives.
pub struct Attempt {
    reviewed: Reviewed,
    computer: String,
    opening: u64,
    key: String,
    request: Request,
    operation: Operation,
    state: State,
    /// The revision a press must carry to send now. It changes with every
    /// send and every outcome, and never repeats.
    press: u64,
}

impl Attempt {
    pub fn selection(&self) -> &Selection {
        self.reviewed.selection()
    }

    /// The service's own confirmation words, exactly as it sent them.
    pub fn summary(&self) -> &str {
        self.reviewed.summary()
    }

    pub fn affected(&self) -> &[Affected] {
        self.reviewed.affected()
    }

    /// What a press on Remove or Try removal again authorises at the input
    /// gate: the exact body every send repeats.
    pub fn operation(&self) -> &Operation {
        &self.operation
    }

    /// The computer the removal is sent to.
    pub fn computer(&self) -> &str {
        &self.computer
    }

    pub fn opening(&self) -> u64 {
        self.opening
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    /// The revision to attach to the button drawn now. A press carrying any
    /// other revision sends nothing.
    pub fn press_revision(&self) -> u64 {
        self.press
    }

    pub fn stage(&self) -> Stage {
        match &self.state {
            State::Unsent => Stage::Unsent,
            State::Sending(_) => Stage::Sending,
            State::Unknown(failure) => Stage::Unknown(failure.clone()),
            State::Refused(failure) => Stage::Refused(failure.clone()),
            State::Removed(receipt) => Stage::Removed(receipt.clone()),
        }
    }

    pub fn receipt(&self) -> Option<&Receipt> {
        match &self.state {
            State::Removed(receipt) => Some(receipt),
            _ => None,
        }
    }

    /// Gives back the choices the removal was built from, so the person can
    /// change them, as long as Remove was never pressed: the attempt ends
    /// here, with its press revision and request key, and a changed choice
    /// needs a new preview and a new attempt. Once a send has left, the
    /// removal may have happened, so the attempt is handed back unchanged
    /// and nothing can be chosen again.
    pub fn into_selection(self) -> Result<Selection, Box<Self>> {
        match self.state {
            State::Unsent => Ok(self.reviewed.selection),
            _ => Err(Box::new(self)),
        }
    }

    /// Once the computer can ask, only the choices go back to the editor.
    /// They need a fresh preview and a new attempt before another press.
    pub fn choices_after_setup(self) -> Result<Selection, Box<Self>> {
        match self.state {
            State::Refused(removal::Failure::CannotAsk) => Ok(self.reviewed.selection),
            _ => Err(Box::new(self)),
        }
    }

    /// Whether a review the removal was built from has expired, after which
    /// nothing is sent.
    pub fn expired(&self, now_ms: u64) -> bool {
        self.reviewed.selection.check_time(now_ms).is_err()
    }

    /// The press on Remove, or on Try removal again after an unknown
    /// outcome: the original request, byte for byte, and the ticket its
    /// answer comes back with. The caller has already passed the press
    /// through the input gate with [`Attempt::operation`]; this checks only
    /// that the press belongs to this attempt's computer, opening and
    /// current revision, and that the review is still current.
    pub fn dispatch(
        &mut self,
        computer: &str,
        opening: u64,
        press: u64,
        now_ms: u64,
    ) -> Result<(Request, Ticket), Held> {
        if computer != self.computer || opening != self.opening {
            return Err(Held::Elsewhere);
        }
        if press != self.press {
            return Err(Held::StalePress);
        }
        match self.state {
            State::Unsent | State::Unknown(_) => {}
            State::Sending(_) => return Err(Held::Sending),
            State::Refused(_) | State::Removed(_) => return Err(Held::Settled),
        }
        if self.expired(now_ms) {
            return Err(Held::Expired);
        }
        let send = Arc::new(());
        self.state = State::Sending(send.clone());
        self.press = next_press();
        Ok((self.request.clone(), Ticket { send }))
    }

    /// Hands back the answer to the send `ticket` came from. A receipt is
    /// read even after the review expired: it answers a send made while it
    /// was current. A ticket of another attempt changes nothing.
    pub fn complete(&mut self, ticket: Ticket, result: Result<Vec<u8>, CallError>) -> Completion {
        match &self.state {
            State::Sending(send) if Arc::ptr_eq(send, &ticket.send) => {}
            _ => return Completion::Stale,
        }
        self.press = next_press();
        let read = result.map_err(removal::write_failure).and_then(|bytes| {
            let receipt = self.reviewed.receipt(Ok(bytes.clone()))?;
            // The reader is made from the same reply the receipt was read
            // from, so it cannot disagree with it.
            let progress = self.reviewed.progress(Ok(bytes))?;
            Ok((receipt, progress))
        });
        match read {
            Ok((receipt, progress)) => {
                self.state = State::Removed(receipt);
                Completion::Removed(progress)
            }
            Err(failure) => {
                self.state = match failure {
                    removal::Failure::CannotAsk
                    | removal::Failure::Refused(_)
                    | removal::Failure::InUse(_) => State::Refused(failure.clone()),
                    removal::Failure::Unreadable | removal::Failure::NoAnswer => {
                        State::Unknown(failure.clone())
                    }
                };
                Completion::Failed(failure)
            }
        }
    }
}
