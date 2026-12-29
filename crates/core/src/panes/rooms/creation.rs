//! What the New room dialog offers and what each press on Create sends.

use crate::gate::{Operation, Press};

/// Up and Down move through the people the room can invite.
pub const MOVE_INVITEE_HINT: &str = "Pick invitee";
/// Space or Return toggles the selected invitation.
pub const TOGGLE_INVITEE_HINT: &str = "Toggle invite";
/// Return in the title field starts the room.
pub const CREATE_HINT: &str = "Create";
/// The button that leaves the form and creates nothing.
pub const CANCEL: &str = "Cancel";
use std::time::{Duration, Instant};

use crate::model::{Agent, Model};
use crate::wire::fleet::Fleet;
use crate::wire::rooms::{NotCreated, NotDone, create_params};

/// What the form says when the room hub on this computer asked for a wait
/// before it can make a room. Create stays off until that wait is over.
pub const NOT_READY: &str =
    "Shared rooms aren\u{2019}t ready on this computer yet. Try again in a moment.";

/// What the computer check asks the person to confirm before a press that
/// may not be their own creates the room. It names no title, member or id,
/// and stays the same when the form invites no one.
pub const CHECK: &str = "Create the room with the selected members";

/// The title field's label and placeholder.
pub const TITLE: &str = "Room title";
/// The heading over the choices of who can join.
pub const JOIN: &str = "Who may join";
/// The heading over the Alfonsos the person can seat as the room is made.
pub const AGENTS: &str = "Fonsos to invite";

/// One of the two ways the room can let people in.
pub struct Policy {
    /// Whether an agent can join without being invited.
    pub open: bool,
    /// The choice's name.
    pub label: &'static str,
    /// A sentence explaining the choice.
    pub detail: &'static str,
}

/// The two choices of who can join, in display order.
pub const POLICIES: [Policy; 2] = [
    Policy {
        open: false,
        label: "Only those invited",
        detail: "You and the Fonsos you add.",
    },
    Policy {
        open: true,
        label: "Anyone",
        detail: "Any Fonso can join it.",
    },
];

/// The fleet's Alfonsos, in the order the person can pick them.
pub fn agents(model: &Model) -> Vec<Agent> {
    let mut agents = model.agents.clone();
    agents.sort_by_key(|agent| agent.name.to_lowercase());
    agents
}

/// What a screen reader calls the choice to seat this Alfonso.
pub fn invite_label(name: &str) -> String {
    format!("Invite {name}")
}

/// The choices held in one New room dialog, and how far Create got.
pub struct Draft {
    /// Anyone may join it; otherwise only those invited.
    open: bool,
    /// The Alfonso row the arrow keys reached in the list.
    pub cursor: Option<usize>,
    invited: Vec<String>,
    send_id: String,
    sending: bool,
    note: Option<String>,
    /// The wait the room hub asked for before this form's next Create, while
    /// it lasts: its end on the monotonic clock, or None when that end lies
    /// past what the clock can count, and the wait then lasts as long as
    /// the form. Create is off throughout, and its end turns Create on
    /// without sending anything ([`Draft::end_wait`]).
    wait: Option<Option<Instant>>,
    /// How many times the person changed the form: each edit of the title's
    /// text, each change of who may join, each Alfonso picked or taken off.
    /// A press that may not be the person's own waits for the system to
    /// confirm it (the computer check), and holds only while this stays as
    /// it was at the press: typing a letter and undoing it ends the wait
    /// even though the title reads the same again.
    edits: u64,
}

impl Draft {
    /// Whether the form with `title` holds anything a new one doesn't.
    pub fn filled(&self, title: &str) -> bool {
        !title.trim().is_empty()
            || !self.invited.is_empty()
            || self.open != Self::new(String::new()).open
    }
}

/// What a Create press was reviewed with: the fields of the request it
/// sends, the name the form showed for each Alfonso it invites, how many
/// changes the form had seen, and whether the fleet's own list had been
/// read. A waiting computer check compares the form against it by
/// borrowing, so a poll builds no request and copies no list.
#[derive(Clone, Debug, PartialEq)]
pub struct Reviewed {
    title: String,
    open: bool,
    send_id: String,
    edits: u64,
    /// Each invited Alfonso's id with the name the form showed for it, in
    /// the order they were picked.
    invitees: Vec<(String, String)>,
    /// The fleet's own list had been read at the press. A list read once
    /// has to stay readable for the press to hold: without it the names
    /// can't be checked against it.
    fleet_read: bool,
}

impl Reviewed {
    /// Whether `fleet` agrees with what the press reviewed: once the fleet's
    /// own list has been read, it lists each invited Alfonso under the name
    /// the form showed. A list that renames or drops one of them changes
    /// what was reviewed, even before the window's Alfonsos are built again
    /// from it. With no list read, as in the recorded samples, there is
    /// nothing to compare, unless a list had been read at the press.
    pub fn named_in(&self, fleet: &Fleet) -> bool {
        if !fleet.read {
            return !self.fleet_read;
        }
        self.invitees
            .iter()
            .all(|(id, name)| fleet.name(id) == Some(name.as_str()))
    }

    /// Whether `model` still has each invited Alfonso under the name the
    /// form showed, and `fleet` agrees ([`Reviewed::named_in`]).
    fn shown(&self, model: &Model, fleet: &Fleet) -> bool {
        self.invitees
            .iter()
            .all(|(id, name)| model.agent(id).is_some_and(|agent| agent.name == *name))
            && self.named_in(fleet)
    }
}

/// What pressing Create does before the input gate decides whether it can send.
pub enum Create {
    /// It sends nothing while a creation is on its way, while Create is off
    /// for a wait the room hub asked for, or for a refused press.
    Ignore,
    /// It sends nothing for a blank title and shows why.
    Note,
    /// It may send these fields if the press passes the input gate.
    Ready {
        /// What the press authorises.
        operation: Operation,
        /// The exact creation request's parameters.
        params: serde_json::Value,
    },
}

impl Draft {
    /// Starts with an invitation-only room and no Alfonsos picked to seat.
    pub fn new(send_id: String) -> Self {
        Self {
            open: false,
            cursor: None,
            invited: Vec::new(),
            send_id,
            sending: false,
            note: None,
            wait: None,
            edits: 0,
        }
    }

    /// Whether anyone may join the room; otherwise only those invited.
    pub fn open(&self) -> bool {
        self.open
    }

    /// Picks who may join, counting it as a change when it is one.
    pub fn pick_policy(&mut self, open: bool) {
        if self.open != open {
            self.open = open;
            self.edits += 1;
        }
    }

    /// Counts one edit of the title's text, as the title field reports it.
    pub fn title_edited(&mut self) {
        self.edits += 1;
    }

    /// How many changes the form has seen ([`Draft::title_edited`],
    /// [`Draft::pick_policy`], [`Draft::toggle`]).
    pub fn edits(&self) -> u64 {
        self.edits
    }

    /// What the Create button says, including when a send is on its way.
    pub fn button(&self, hub_away: bool) -> &'static str {
        if self.sending {
            crate::panes::room::shared::creating(hub_away)
        } else {
            "Create room"
        }
    }

    /// Why the room was not made, or why it may not have been made.
    pub fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }

    /// Whether Create is off for a wait the room hub asked for. A press
    /// during the wait does nothing, and none is kept for its end.
    pub fn held(&self) -> bool {
        self.wait.is_some()
    }

    /// How long from `now` until the wait the room hub asked for is over:
    /// zero once it is. None with no wait, or with one whose end the clock
    /// can't count, which no wake can reach.
    pub fn wait_left(&self, now: Instant) -> Option<Duration> {
        let until = self.wait??;
        Some(until.saturating_duration_since(now))
    }

    /// Turns Create on again once the wait the room hub asked for is over at
    /// `now`. It sends nothing: only a fresh press creates the room, with
    /// the send id the turned-away request had. Before the wait's end it
    /// changes nothing.
    pub fn end_wait(&mut self, now: Instant) {
        if self.wait_left(now).is_some_and(|left| left.is_zero()) {
            self.wait = None;
        }
    }

    /// Whether the Alfonso with this id is picked to be seated.
    pub fn invited(&self, id: &str) -> bool {
        self.invited.iter().any(|picked| picked == id)
    }

    /// The count beside the list of Alfonsos the person can seat.
    pub fn invited_count(&self) -> String {
        match self.invited.len() {
            0 => "No one yet".to_string(),
            1 => "1 Fonso".to_string(),
            n => format!("{n} Fonsos"),
        }
    }

    /// Picks this Alfonso to seat when the room is made, or takes them off.
    pub fn toggle(&mut self, id: &str) {
        match self.invited.iter().position(|picked| picked == id) {
            Some(at) => {
                self.invited.remove(at);
            }
            None => self.invited.push(id.to_string()),
        }
        self.edits += 1;
    }

    /// Moves through the list with Up and Down, and toggles the reached row with
    /// Space or Enter. Returns whether the list took the key.
    pub fn list_key(&mut self, key: &str, agents: &[Agent]) -> bool {
        let Some(last) = agents.len().checked_sub(1) else {
            return false;
        };
        match key {
            "down" => self.cursor = Some(self.cursor.map_or(0, |at| (at + 1).min(last))),
            "up" => self.cursor = Some(self.cursor.map_or(last, |at| at.saturating_sub(1))),
            "space" | "enter" => {
                if let Some(agent) = self.cursor.and_then(|at| agents.get(at)) {
                    self.toggle(&agent.id);
                }
            }
            _ => return false,
        }
        true
    }

    /// Builds the next Create's params from the fields as they stand now.
    pub fn params(&self, title: &str) -> serde_json::Value {
        create_params(title, self.open, &self.invited, &self.send_id)
    }

    /// Checks a press and builds the operation for the gate if it can send.
    pub fn prepare(&mut self, title: &str, press: Press) -> Create {
        if self.sending || self.held() || press == Press::Refused {
            return Create::Ignore;
        }
        if title.trim().is_empty() {
            self.note = Some("A room needs a title.".into());
            return Create::Note;
        }
        Create::Ready {
            operation: self.operation(title),
            params: self.params(title),
        }
    }

    fn operation(&self, title: &str) -> Operation {
        Operation {
            kind: "rooms.create",
            target: self.send_id.clone(),
            choice: title.to_string(),
        }
    }

    /// What a press on Create with `title` would be reviewed with: the
    /// fields of the request [`Draft::prepare`] builds, the names `model`
    /// gives the invited Alfonsos, the form's change count, and whether
    /// `fleet` had been read. None while a creation is on its way, while
    /// Create is off for a wait the room hub asked for, or while the title
    /// is blank, and None once an invited Alfonso is no longer shown
    /// as it was picked: gone from `model`, or, once the fleet's own list
    /// has been read, gone from it or named differently there. Such a pick
    /// is out of date, so Create does nothing and says nothing. This
    /// changes nothing in the draft.
    pub fn review(&self, title: &str, model: &Model, fleet: &Fleet) -> Option<Reviewed> {
        if self.sending || self.held() || title.trim().is_empty() {
            return None;
        }
        let invitees = self
            .invited
            .iter()
            .map(|id| Some((id.clone(), model.agent(id)?.name.clone())))
            .collect::<Option<Vec<_>>>()?;
        let reviewed = Reviewed {
            title: title.to_owned(),
            open: self.open,
            send_id: self.send_id.clone(),
            edits: self.edits,
            invitees,
            fleet_read: fleet.read,
        };
        reviewed.named_in(fleet).then_some(reviewed)
    }

    /// Whether the form, with `title` in its field, still holds exactly what
    /// `reviewed` was: nothing on its way and no wait the room hub asked
    /// for, the same title, policy, send id and change count, the same
    /// invitees in the same order, each still shown under the same name by
    /// `model` and, once read, by `fleet`. It only borrows, so a computer
    /// check can ask it on every poll.
    pub fn still(&self, title: &str, reviewed: &Reviewed, model: &Model, fleet: &Fleet) -> bool {
        !self.sending
            && !self.held()
            && title == reviewed.title
            && self.open == reviewed.open
            && self.send_id == reviewed.send_id
            && self.edits == reviewed.edits
            && self.invited.len() == reviewed.invitees.len()
            && self
                .invited
                .iter()
                .zip(&reviewed.invitees)
                .all(|(id, (shown, _))| id == shown)
            && reviewed.shown(model, fleet)
    }

    /// Records the creation going out after the gate let the press through.
    pub fn sent(&mut self) {
        self.sending = true;
        self.note = None;
    }

    /// Gives back the new room's id, or keeps the dialog with why it didn't close.
    /// Only a refusal needs `new_id`: Prefrontal keeps its first answer to each id.
    /// A creation the room hub turned away for a wait keeps its send id and
    /// turns Create off until `now` plus that wait.
    pub fn finished(
        &mut self,
        result: Result<String, NotCreated>,
        new_id: impl FnOnce() -> String,
        now: Instant,
    ) -> Option<String> {
        self.sending = false;
        match result {
            Ok(room) => Some(room),
            Err(NotCreated::Action(NotDone::Refused(reason))) => {
                self.send_id = new_id();
                self.note = Some(reason);
                None
            }
            Err(NotCreated::Action(NotDone::Unknown(reason))) => {
                self.note = Some(format!(
                    "{reason} Press Create again: it makes the room at most once."
                ));
                None
            }
            Err(NotCreated::NotReady { retry_after }) => {
                // The hub reserved nothing, so the same send id goes again.
                // A wait too long for the clock to count never ends while
                // the form is open, rather than overflowing.
                self.note = Some(NOT_READY.into());
                self.wait = Some(now.checked_add(retry_after));
                None
            }
        }
    }
}

#[cfg(test)]
mod tests;
