//! What the person's drafts on a review look like until they go, in the
//! words the Artifacts reader and the document pane's notes margin share: a
//! mark waiting on a sent note, a reply waiting in its thread, the line
//! that counts what waits, and what that line says after a send or a
//! refusal.
//!
//! Everything the person writes on a review (new notes, replies, Done,
//! Won't fix and Reopen) waits on this computer and goes to the agent
//! together in one round, which wakes the agent once
//! ([`crate::wire::notes`]).

use crate::clock::Zone;
use crate::wire::notes::{Item, Last, Notes, Waiting};
use crate::wire::reviews::MarkState;

/// Said of a draft reply or a new note that waits to be sent.
pub const NOT_SENT: &str = "Not sent";
/// Said after a note's waiting state: "Done · not sent".
pub const MARK_NOT_SENT: &str = "not sent";
/// Takes a waiting mark back.
pub const UNDO: &str = "Undo";
/// Opens a draft's words again.
pub const EDIT: &str = "Edit";
/// Removes a draft reply, or a new note in the reader.
pub const DELETE: &str = "Delete";
/// Puts the reply field's words at the end of the note's thread, as a draft.
pub const ADD_REPLY: &str = "Add reply";
/// Closes the reply field and keeps nothing it held.
pub const CANCEL: &str = "Cancel";
/// What the empty reply field asks for, and its spoken label.
pub const REPLY_PLACEHOLDER: &str = "Write a reply";
/// Who wrote a reply, when it is the person.
pub const YOU: &str = "You";
/// Under a mark the last round was refused for.
pub const MARK_REFUSED: &str = "This mark can\u{2019}t be sent.";
/// Under a reply whose note was gone when the last round went.
pub const REPLY_REMOVED: &str = "This note was removed, so the reply can\u{2019}t be sent.";
/// The send line after a round was refused for one item.
pub const FIX_ITEM: &str = "Not sent. Fix or remove the marked item, then send again.";
/// The send line while no answer has come to a round that went.
pub const UNKNOWN: &str =
    "No answer came, so the notes may have arrived. Sending again sends the same notes.";
/// The Send control while its round is on its way.
pub const SENDING: &str = "Sending\u{2026}";

/// A state the person gave a note, in the words a note's state reads in.
pub fn state_word(state: MarkState) -> &'static str {
    match state {
        MarkState::Done => "Done",
        MarkState::WontFix => "Won\u{2019}t fix",
        MarkState::Open => "Open",
    }
}

/// What waits, one count per kind in the order notes, replies, marks,
/// leaving out kinds with none: "1 note, 1 reply and 1 mark not sent", or
/// "2 marks not sent". Empty when nothing waits.
pub fn waiting(waiting: Waiting) -> String {
    let counts = counts(waiting);
    if counts.is_empty() {
        counts
    } else {
        format!("{counts} not sent")
    }
}

/// The counts of [`waiting`] alone: "1 note, 1 reply and 1 mark".
pub fn counts(waiting: Waiting) -> String {
    let mut counts: Vec<String> = [
        (waiting.notes, "note", "notes"),
        (waiting.replies, "reply", "replies"),
        (waiting.marks, "mark", "marks"),
    ]
    .into_iter()
    .filter(|(count, ..)| *count > 0)
    .map(|(count, one, many)| format!("{count} {}", if count == 1 { one } else { many }))
    .collect();
    let Some(last) = counts.pop() else {
        return String::new();
    };
    if counts.is_empty() {
        last
    } else {
        format!("{} and {last}", counts.join(", "))
    }
}

/// The line after a round went: "Sent to Alma at 01:42.", at the time
/// Prefrontal's answer came, in the computer's time zone.
pub fn sent_line(addressee: &str, at: Option<i64>, zone: Zone) -> String {
    match at.and_then(|ms| zone.at(ms)) {
        Some(time) => format!("Sent to {addressee} at {}.", time.format("%H:%M")),
        None => format!("Sent to {addressee}."),
    }
}

/// The line under the draft the last round was refused for.
pub fn refusal_line(item: &Item) -> &'static str {
    match item {
        Item::Mark(_) => MARK_REFUSED,
        Item::Removed(_) => REPLY_REMOVED,
    }
}

/// How a send line reads, which a front end gives a colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// What waits, or a round that went.
    Plain,
    /// The round was refused or could not be sent.
    Refused,
    /// No answer came back, so the round may have landed.
    Unknown,
}

/// The reader's bar at the foot of a review: one line, and Send while
/// anything waits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bar {
    pub line: String,
    pub tone: Tone,
    /// The Send control, while there is something to send.
    pub send: Option<Send>,
}

/// The Send control's words, and whether it can be pressed now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Send {
    pub label: String,
    pub enabled: bool,
}

/// The Send control's words in the reader: "Send to Alma".
pub fn send_label(addressee: &str) -> String {
    format!("Send to {addressee}")
}

/// The reader's bar for the drafts `notes` that go from review `on`, while
/// their round is on its way (`sending`) or after the `last` one ended. None
/// while nothing waits and nothing was sent.
pub fn bar(
    notes: Option<&Notes>,
    on: &str,
    sending: bool,
    last: Option<&Last>,
    addressee: &str,
    zone: Zone,
) -> Option<Bar> {
    let counts = notes
        .map(|notes| notes.waiting_on(Some(on)))
        .unwrap_or_default();
    let can_send = notes.is_some_and(|notes| notes.has_sendable(Some(on)));
    let send = (can_send || sending).then(|| Send {
        label: if sending {
            SENDING.into()
        } else {
            send_label(addressee)
        },
        enabled: can_send && !sending,
    });
    let (line, tone) = match last {
        _ if sending => (waiting(counts), Tone::Plain),
        Some(Last::RefusedItem(_)) => (FIX_ITEM.to_string(), Tone::Refused),
        Some(Last::Refused(reason)) => (reason.clone(), Tone::Refused),
        Some(Last::Unknown(_)) => (UNKNOWN.to_string(), Tone::Unknown),
        _ if counts != Waiting::default() => (waiting(counts), Tone::Plain),
        Some(Last::Sent { at, .. }) => (sent_line(addressee, *at, zone), Tone::Plain),
        None => return None,
    };
    Some(Bar { line, tone, send })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(notes: usize, replies: usize, marks: usize) -> String {
        waiting(Waiting {
            notes,
            replies,
            marks,
            empty: 0,
        })
    }

    #[test]
    fn the_count_names_each_kind_that_waits_in_order() {
        assert_eq!(count(1, 1, 1), "1 note, 1 reply and 1 mark not sent");
        assert_eq!(count(0, 0, 1), "1 mark not sent");
        assert_eq!(count(2, 0, 3), "2 notes and 3 marks not sent");
        assert_eq!(count(0, 2, 0), "2 replies not sent");
        assert_eq!(count(0, 0, 0), "");
    }

    #[test]
    fn a_sent_round_says_to_whom_and_when() {
        let at = chrono::NaiveDate::from_ymd_opt(2026, 12, 6)
            .unwrap()
            .and_hms_opt(1, 42, 0)
            .unwrap()
            .and_utc()
            .timestamp_millis();
        assert_eq!(
            sent_line("Alma", Some(at), Zone::Utc),
            "Sent to Alma at 01:42."
        );
        assert_eq!(sent_line("Alma", None, Zone::Utc), "Sent to Alma.");
    }
}
