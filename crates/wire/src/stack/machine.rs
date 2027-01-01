//! Only the installed CortexKit command (`ck`) lists the choices it supports. The service
//! reports the same state but not the command's choices. A service reply
//! alone can therefore tell us to pause, never to offer a switch.

use crate::wire::projects::computers::is_machine_id;
use serde::Deserialize;
use subc_control::machine::{MachineDecision, MachineState, MachineStatusReply, MachineStep};

pub mod stream;

pub const CAPABILITY: &str = "machine-copy/v1";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Running,
    /// The service lets the modules run while it notifies the account.
    Notifying,
    Copied,
    Replaced {
        same_key: bool,
    },
    /// The choice is saved but the vault is still closed.
    OpeningVault,
    /// Only the sign-in services can run. This isn't a completed switch.
    NeedsSignIn,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    ReplaceOld,
}

/// Keep the computer and the decision times in comparisons. A second copy
/// or a later takeover can have exactly the same title and buttons.
#[derive(Clone, PartialEq, Eq)]
pub struct Status {
    report: MachineStatusReply,
    command: Option<Command>,
}

#[derive(Clone, PartialEq, Eq, Deserialize)]
struct Command {
    op: String,
    // Only the command lists the supported choices and sign-in actions.
    choices: Option<Vec<String>>,
    can: Option<Vec<String>>,
    next: Option<Vec<String>>,
}

impl Status {
    pub fn from_service(report: MachineStatusReply) -> Option<Self> {
        is_machine_id(&report.machine_id).then_some(Self {
            report,
            command: None,
        })
    }

    pub fn read(bytes: &[u8]) -> Option<Self> {
        let command: Command = serde_json::from_slice(bytes).ok()?;
        if command.op != "machine.status" {
            return None;
        }
        let mut status = Self::from_service(serde_json::from_slice(bytes).ok()?)?;
        status.command = Some(command);
        Some(status)
    }

    /// A command started after the service read can describe a later switch.
    /// Its buttons apply only to the same decision on the same computer.
    pub fn with_choices(self, bytes: &[u8]) -> Option<Self> {
        let command = Self::read(bytes)?;
        (command.report == self.report).then_some(command)
    }

    pub fn state(&self) -> State {
        let pending = match &self.report.pending {
            None => None,
            Some(p) if p.decision == MachineDecision::ReplacesOld => Some(p.step),
            Some(_) => return State::Unknown,
        };
        let same_key = self.report.replaced.as_ref().map(|r| r.same_key);
        match (&self.report.state, same_key, pending) {
            (MachineState::Ok, None, None) => State::Running,
            (MachineState::Ok, None, Some(MachineStep::Account)) => State::Notifying,
            (MachineState::Copied, None, None) => State::Copied,
            (MachineState::Replaced, Some(same_key), None) => State::Replaced { same_key },
            (MachineState::Copied, None, Some(MachineStep::Vault))
            | (MachineState::Replaced, Some(_), Some(MachineStep::Vault)) => State::OpeningVault,
            (state, Some(true), Some(MachineStep::Account)) if state.needs_sign_in() => {
                State::NeedsSignIn
            }
            _ => State::Unknown,
        }
    }

    pub fn choice(&self) -> Option<Choice> {
        let command = self.command.as_ref()?;
        let system = self.report.machine.system.as_deref()?;
        if system.len() != 64
            || !system
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        {
            return None;
        }
        // Even old commands that list `use_again` must not be used: some
        // versions could delete the original computer's Fonsos and chats.
        if !matches!(self.state(), State::Copied | State::OpeningVault)
            || self.report.state != MachineState::Copied
        {
            return None;
        }
        let listed = |list: &[String]| list.iter().any(|entry| entry == "replaces_old");
        (listed(command.choices.as_deref()?) && listed(command.can.as_deref()?))
            .then_some(Choice::ReplaceOld)
    }

    pub fn allows_workspace(&self) -> bool {
        matches!(self.state(), State::Running | State::Notifying)
    }

    pub fn can_sign_in(&self) -> bool {
        self.offers("sign_in")
    }

    pub fn can_take_back(&self) -> bool {
        self.offers("undecide")
    }

    fn offers(&self, action: &str) -> bool {
        self.state() == State::NeedsSignIn
            && self
                .command
                .as_ref()
                .and_then(|c| c.next.as_ref())
                .is_some_and(|next| next.iter().any(|v| v == action))
    }
}

#[cfg(test)]
mod tests;
