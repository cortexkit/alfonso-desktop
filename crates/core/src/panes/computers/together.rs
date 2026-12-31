//! Pairing this computer and the app itself with another computer on one
//! "They match". The person's press, and the system's one question after it,
//! can name this app too: then the app is added to the other computer and,
//! where its approval key was named, may answer that computer's questions,
//! with no further press. These rules decide whether the app goes along, what
//! goes out after which answer, and how each answer leads on. They do no I/O:
//! the app tells them what happened ([`Event`]) and does what they say
//! ([`Action`]).
//!
//! Connected Devices keeps the person's yes for two minutes after the
//! pairing, once for each of the two steps that follow, and only on the
//! connection it was given on. Anything that isn't certain therefore ends
//! here, and the row goes on with the buttons it has without all this
//! (`onward`). One refusal is followed by the same request again: that the
//! computer isn't connected yet, which proves that nothing ran. An answer
//! that never came never is.

use std::time::{Duration, Instant};

use crate::approval_registration::{ApprovalKey, Slot};
use crate::gate::Operation;
use crate::panes::approval_key::System;
use crate::wire::Op;
use crate::wire::pairing::{Allows, Unconfirmed, WithApp};
use crate::wire::remote_pairing_batch::{Failure, Refusal};

use super::one_step::{Standing, Who, refusal_words, unpaired_words};
use super::onward::Failed;

/// How long after the pairing a step may still go out on the person's yes.
/// Ten seconds less than Connected Devices keeps it, so that the last try
/// isn't answered as too late.
pub const LASTS: Duration = Duration::from_secs(110);

/// How long the row waits for the account to say whether the app was added
/// after an answer about it was lost.
const READ_FOR: Duration = Duration::from_secs(5);

/// What goes along with "They match" beside the two computers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Along {
    /// This app's account key, 64 lowercase hex characters.
    pub device_key: String,
    /// None when the app isn't to answer the other computer's questions yet.
    pub approval: Option<KeyAlong>,
    /// Whether the person ticked that the other computer may add computers
    /// here, too. None where that isn't offered beside the code
    /// ([`super::introductions::offered`]).
    pub computers: Option<bool>,
}

/// The approval key that goes along.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyAlong {
    Held(ApprovalKey),
    /// There is none yet, and this system makes one without asking the
    /// person. The press allows that, once.
    ToMake,
}

/// What decides whether the app goes along.
pub struct Facts<'a> {
    pub system: System,
    /// This app's account key while it is in the account.
    pub device_key: Option<String>,
    /// The app is paired with the computer already.
    pub paired: bool,
    /// Another pairing of the app, or of a phone or app from here, runs.
    pub busy: bool,
    /// The approval key as the key store last showed it; none before it was
    /// looked at.
    pub approval: Option<&'a Slot<ApprovalKey>>,
    /// As in [`Along::computers`].
    pub computers: Option<bool>,
}

impl Along {
    /// What goes along as `facts` stand; none where only the two computers
    /// pair.
    pub fn of(facts: Facts<'_>) -> Option<Self> {
        // On Linux nothing tells Connected Devices that the installed Alfonso
        // is asking, so it would refuse the app there.
        if facts.system == System::Linux || facts.paired || facts.busy {
            return None;
        }
        let approval = match facts.approval {
            Some(Slot::Found(key)) => Some(KeyAlong::Held(key.clone())),
            // Windows Hello asks the person while it makes a key; the Secure
            // Enclave doesn't.
            Some(Slot::Missing) if facts.system == System::Mac => Some(KeyAlong::ToMake),
            _ => None,
        };
        Some(Self {
            device_key: facts.device_key?,
            approval,
            computers: facts.computers,
        })
    }

    /// The line under the code that says what the press adds.
    pub fn words(&self, name: &str, here: &str) -> String {
        let answers = match self.approval {
            Some(_) => " and can answer for it",
            None => "",
        };
        format!("This also adds Alfonso on {here} to {name}: you see its Fonsos here{answers}.")
    }

    /// The operation of a "They match" for window `window` that names all of
    /// this.
    pub fn operation(&self, window: u64) -> Operation {
        let key = match &self.approval {
            None => "none".into(),
            Some(KeyAlong::ToMake) => "new key".into(),
            Some(KeyAlong::Held(key)) => hex::encode(key.fingerprint()),
        };
        let computers = if self.introductions() {
            "; may add computers here"
        } else {
            ""
        };
        Operation {
            kind: Op::CallosumPairConfirm.name(),
            target: window.to_string(),
            choice: format!(
                "match; app {}; approval key {key}{computers}",
                self.device_key
            ),
        }
    }

    /// Whether the other computer may add computers here.
    fn introductions(&self) -> bool {
        self.computers == Some(true)
    }

    fn with_app(&self) -> WithApp {
        WithApp {
            device_key: self.device_key.clone(),
            approval_key: match &self.approval {
                Some(KeyAlong::Held(key)) => Some(key.base64()),
                _ => None,
            },
        }
    }
}

/// What happened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The approval key was made; none when it couldn't be.
    KeyMade(Option<ApprovalKey>),
    /// "They match" with the app was answered.
    Answered(Result<(), Unconfirmed>),
    /// The two computers are paired. `typed` when the system asked no
    /// question, so that its answer covers only that.
    Paired {
        typed: bool,
    },
    /// The pairing ended without pairing, or another took its place.
    NotPaired,
    /// How adding the app stands.
    BatchReported(Report),
    /// The account says that the app is paired with the computer.
    ListRead,
    KeyAnswered(KeyAnswer),
    /// The connection to the daemon was lost or replaced, and the yes with it.
    EpochChanged,
    Tick,
    /// The person pressed "Not now", or the two computers were unpaired.
    Stopped,
}

/// How adding the app to the computer stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Report {
    /// Connected Devices took the request, and both sides are at it.
    Opened,
    /// The request was refused, or its answer was lost.
    Refused(Failure),
    Added,
    /// It ended without adding the app.
    NotAdded(Failed),
    /// It ended, and how isn't known.
    Unknown,
}

impl Report {
    /// What the end `standing` of the app's own side means, for the computer
    /// `name` whose key's fingerprint starts with `short_fp`; none while it
    /// goes on.
    pub fn of(here: &str, name: &str, short_fp: &str, standing: &Standing) -> Option<Self> {
        Some(match standing {
            Standing::Waiting | Standing::Pairing => return None,
            Standing::Paired | Standing::AlreadyPaired => Self::Added,
            Standing::NoAnswer { .. } => Self::Unknown,
            ended => {
                let (words, danger) = unpaired_words(here, name, short_fp, ended)?;
                let not_allowed = *ended == Standing::NotAllowed;
                Self::NotAdded(Failed::of_app(name, words, danger, not_allowed))
            }
        })
    }
}

impl Report {
    /// The app's own side couldn't start, for the reason in `words`.
    pub fn not_started(name: &str, words: String) -> Self {
        Self::NotAdded(Failed::of_app(name, words, true, false))
    }
}

/// Why the app wasn't added, for the row that offers its own pairing next.
pub fn refused_words(name: &str, here: &str, failure: &Failure) -> String {
    match failure {
        Failure::Refused(Refusal::PeerUnreachable { .. }) => {
            format!("{name} couldn\u{2019}t be reached yet.")
        }
        failure => refusal_words(here, Who::ThisApp, failure),
    }
}

/// How letting the app answer the computer's questions stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyAnswer {
    /// Set up, and nothing of it is out any more.
    Registered,
    /// Nothing went out yet, or the computer wasn't connected and nothing ran.
    NotYet,
    /// It ended any other way. The approvals row says how.
    Ended,
}

/// What the app does next. Each write among these is one the press named.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Make the approval key.
    MakeKey,
    /// Send "They match", with the app or without it.
    Confirm(Allows),
    /// Nothing was sent, though the row waits for an answer.
    NotSent,
    /// Add the app to the computer, on the yes to the pairing.
    OpenBatch,
    /// Ask the account's list again. A read.
    ReadList,
    /// Let the app answer the computer's questions, on the same yes.
    ConfirmKey,
    /// End the app's own side of being added.
    StopBatch,
    /// Send nothing more for the approval key.
    StopKey,
}

/// How it ended. The row then shows what is left to do, with its buttons.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum End {
    /// Before the computers were paired; their own pairing says how it goes
    /// on.
    Early,
    /// The computers are paired. The app isn't added as far as is known, with
    /// why when it was refused.
    NotAdded(Option<Failure>),
    /// The app was turned away.
    Failed(Failed),
    /// The app is added. Whether it may answer there shows where that always
    /// shows.
    Added,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum At {
    MakingKey,
    Asking,
    /// Asked to add the app.
    Opening,
    /// The computer wasn't connected yet: ask again then.
    OpenAgain(Instant),
    /// The app is being added.
    Adding,
    /// Waiting for the account's list, until then.
    Reading(Instant),
    ConfirmingKey,
    ConfirmKeyAgain(Instant),
    Over(End),
}

/// One "They match" that takes the app along, until everything it allowed is
/// done or can't be done any more.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Together {
    /// The other computer, by its fingerprint.
    pub computer: String,
    /// The window of the pairing.
    pub window: u64,
    along: Along,
    at: At,
    /// Until when a step may go out, once the computers are paired.
    until: Option<Instant>,
    /// How often in a row the computer wasn't connected yet.
    missed: u32,
}

/// Connected Devices' codes for turning down the app before anybody was
/// asked. The window's answer isn't used up by them, so the same press's
/// smaller answer, the two computers alone, may follow.
const APP_REFUSED: [&str; 6] = [
    "fed_not_authorized",
    // An older version answers this to a question that names the app.
    "fed_bad_request",
    "fed_not_account_device",
    "fed_class_not_allowed",
    "fed_not_enrolled",
    "fed_target_unavailable",
];

impl Together {
    /// The person pressed "They match" for `window` of the pairing with
    /// `computer`, and the input gate allowed exactly [`Along::operation`].
    pub fn pressed(computer: String, window: u64, along: Along) -> (Self, Action) {
        let mut this = Self {
            computer,
            window,
            along,
            at: At::MakingKey,
            until: None,
            missed: 0,
        };
        let first = if this.along.approval == Some(KeyAlong::ToMake) {
            Action::MakeKey
        } else {
            this.ask()
        };
        (this, first)
    }

    pub fn along(&self) -> &Along {
        &self.along
    }

    /// The approval key that went along.
    pub fn approval(&self) -> Option<&ApprovalKey> {
        match &self.along.approval {
            Some(KeyAlong::Held(key)) => Some(key),
            _ => None,
        }
    }

    /// Whether the computers are paired and the rest goes on.
    pub fn under_way(&self) -> bool {
        self.until.is_some() && self.end().is_none()
    }

    /// Whether the app is being added, so its own side and the batch are
    /// worth following.
    pub fn follows_batch(&self) -> bool {
        matches!(self.at, At::Opening | At::Adding | At::Reading(_))
    }

    /// Whether the approval key's confirmation went out and isn't settled.
    pub fn follows_key(&self) -> bool {
        self.at == At::ConfirmingKey
    }

    /// Whether the account's list is awaited.
    pub fn reads_list(&self) -> bool {
        matches!(self.at, At::Reading(_))
    }

    pub fn end(&self) -> Option<&End> {
        match &self.at {
            At::Over(end) => Some(end),
            _ => None,
        }
    }

    /// When [`Event::Tick`] next has something to do.
    pub fn due(&self) -> Option<Instant> {
        match self.at {
            At::OpenAgain(at) | At::ConfirmKeyAgain(at) | At::Reading(at) => Some(at),
            _ => None,
        }
    }

    fn ask(&mut self) -> Action {
        self.at = At::Asking;
        Action::Confirm(Allows {
            app: Some(self.along.with_app()),
            introductions: self.along.introductions(),
            take_place_of: None,
        })
    }

    fn over(&mut self, end: End) -> Option<Action> {
        self.at = At::Over(end);
        None
    }

    /// When to ask again after another answer that the computer isn't
    /// connected yet; none once that is too late for the yes.
    fn again(&mut self, now: Instant) -> Option<Instant> {
        let wait = match self.missed {
            0 => 1,
            1 => 2,
            _ => 3,
        };
        self.missed += 1;
        let at = now + Duration::from_secs(wait);
        self.in_time(at).then_some(at)
    }

    fn in_time(&self, at: Instant) -> bool {
        self.until.is_some_and(|until| at <= until)
    }

    /// Takes what happened at `now` and says what to do, if anything. An event
    /// that doesn't belong to where this stands, such as an answer that comes
    /// after the person stopped it, does nothing.
    pub fn apply(&mut self, event: Event, now: Instant) -> Option<Action> {
        if self.end().is_some() {
            return None;
        }
        match event {
            Event::EpochChanged | Event::Stopped => return self.stop(),
            // Until the computers are paired, their pairing's end ends this.
            Event::NotPaired if self.until.is_none() => return self.over(End::Early),
            _ => {}
        }
        match (self.at.clone(), event) {
            (At::MakingKey, Event::KeyMade(key)) => {
                self.along.approval = key.map(KeyAlong::Held);
                Some(self.ask())
            }
            (At::Asking, Event::Answered(Err(refused))) => match refused.code.as_deref() {
                Some(code) if APP_REFUSED.contains(&code) => {
                    self.at = At::Over(End::Early);
                    // The app alone was turned down, not the rest of what
                    // the person allowed.
                    Some(Action::Confirm(Allows {
                        app: None,
                        introductions: self.along.introductions(),
                        take_place_of: None,
                    }))
                }
                Some(_) => self.over(End::Early),
                // Lost: the pairing's own watch tells whether it arrived.
                None => None,
            },
            // Only this answer can have confirmed the window, so a pairing
            // that is seen before it is answered was confirmed with the app.
            (At::Asking, Event::Paired { typed: false }) => {
                self.until = Some(now + LASTS);
                self.at = At::Opening;
                Some(Action::OpenBatch)
            }
            (At::Asking, Event::Paired { typed: true }) => self.over(End::NotAdded(None)),
            (At::Opening, Event::BatchReported(Report::Opened)) => {
                self.at = At::Adding;
                None
            }
            (At::Opening, Event::BatchReported(Report::Refused(failure))) => {
                self.refused(failure, now)
            }
            (At::Opening | At::Adding, Event::BatchReported(Report::Unknown)) => self.read(now),
            (At::Opening | At::Adding | At::Reading(_), Event::BatchReported(Report::Added))
            | (At::Reading(_), Event::ListRead) => self.added(now),
            (
                At::Opening | At::Adding | At::Reading(_),
                Event::BatchReported(Report::NotAdded(failed)),
            ) => self.over(End::Failed(failed)),
            (At::ConfirmingKey, Event::KeyAnswered(answer)) => match answer {
                KeyAnswer::Registered | KeyAnswer::Ended => self.over(End::Added),
                KeyAnswer::NotYet => match self.again(now) {
                    Some(at) => {
                        self.at = At::ConfirmKeyAgain(at);
                        None
                    }
                    None => self.over(End::Added),
                },
            },
            (At::OpenAgain(at), Event::Tick) if now >= at => {
                if self.in_time(now) {
                    self.at = At::Opening;
                    return Some(Action::OpenBatch);
                }
                self.over(End::NotAdded(Some(not_connected())))
            }
            (At::ConfirmKeyAgain(at), Event::Tick) if now >= at => {
                if self.in_time(now) {
                    self.at = At::ConfirmingKey;
                    return Some(Action::ConfirmKey);
                }
                self.over(End::Added)
            }
            (At::Reading(at), Event::Tick) if now >= at => self.over(End::NotAdded(None)),
            _ => None,
        }
    }

    fn refused(&mut self, failure: Failure, now: Instant) -> Option<Action> {
        match failure {
            Failure::Refused(Refusal::PeerUnreachable { retryable: true }) => {
                match self.again(now) {
                    Some(at) => {
                        self.at = At::OpenAgain(at);
                        None
                    }
                    None => self.over(End::NotAdded(Some(not_connected()))),
                }
            }
            // The yes no longer counts. Nothing went wrong that a person has
            // to know.
            Failure::Refused(Refusal::ConfirmationStale) => self.over(End::NotAdded(None)),
            Failure::OutcomeUnknown => self.read(now),
            failure => self.over(End::NotAdded(Some(failure))),
        }
    }

    fn read(&mut self, now: Instant) -> Option<Action> {
        self.at = At::Reading(now + READ_FOR);
        Some(Action::ReadList)
    }

    /// The computer added the app, and not before that may its approval key
    /// go: a refusal there would use the yes up. After an answer that was
    /// lost, the person goes on by a press.
    fn added(&mut self, now: Instant) -> Option<Action> {
        let certain = !self.reads_list();
        if !certain || self.approval().is_none() || !self.in_time(now) {
            return self.over(End::Added);
        }
        self.missed = 0;
        self.at = At::ConfirmingKey;
        Some(Action::ConfirmKey)
    }

    /// What wasn't sent yet isn't sent any more.
    fn stop(&mut self) -> Option<Action> {
        let (end, action) = match self.at {
            At::MakingKey => (End::Early, Some(Action::NotSent)),
            At::Asking => (End::Early, None),
            At::Opening | At::Adding | At::Reading(_) => {
                (End::NotAdded(None), Some(Action::StopBatch))
            }
            At::OpenAgain(_) => (End::NotAdded(None), None),
            At::ConfirmingKey => (End::Added, Some(Action::StopKey)),
            At::ConfirmKeyAgain(_) => (End::Added, None),
            At::Over(_) => return None,
        };
        self.at = At::Over(end);
        action
    }
}

fn not_connected() -> Failure {
    Failure::Refused(Refusal::PeerUnreachable { retryable: true })
}

#[cfg(test)]
mod tests;
