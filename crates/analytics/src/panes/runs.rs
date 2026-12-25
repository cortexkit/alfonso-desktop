//! Words and marks shared by the read-only transcripts of runs: a chart
//! step's session, a delegated worker's session and a run opened from
//! Analytics' Runs tab. Each says why it shows no messages yet in the same
//! words, names a harness as the whole app does, and marks a reply with
//! its Alfonso's picture or its runner's initial.

use crate::model::Agent;
use crate::wire::transcript::{State as TranscriptState, Transcript};

/// A harness's name for the person: the one name the whole app uses.
pub fn harness_name(harness: &str) -> String {
    crate::model::harness_name(harness)
}

/// Why a read-only pane following a session shows no messages yet. `reading`
/// is what it says while the session's newest page is on its way; a chart
/// step and a worker's transcript word that differently.
pub fn session_notice(transcript: Option<&Transcript>, reading: &str) -> Option<String> {
    let Some(transcript) = transcript else {
        return Some(reading.into());
    };
    if let Some(reason) = transcript.readable.waiting() {
        return Some(reason.into());
    }
    Some(match &transcript.state {
        TranscriptState::Idle => crate::wire::reconnect::THERE_IS_NO_LINK.into(),
        TranscriptState::Loading => reading.into(),
        TranscriptState::Empty(Some(reason)) if reason == "provider_unavailable" => {
            "This session's transcript is not open to this app.".into()
        }
        TranscriptState::Unlocking(cause) if transcript.messages.is_empty() => cause.words().into(),
        TranscriptState::Empty(_) | TranscriptState::Live | TranscriptState::Unlocking(_) => {
            empty_notice(transcript)
        }
        TranscriptState::Failed(reason) => reason.clone(),
    })
}

/// What a transcript holding no messages says: that its earlier history is
/// being read, or why it could not be, when the newest page pointed further
/// back; otherwise that there are no messages yet.
fn empty_notice(transcript: &Transcript) -> String {
    match (&transcript.older, &transcript.older_error) {
        (Some(_), Some(reason)) => format!("Earlier messages couldn\u{2019}t be read: {reason}"),
        (Some(_), None) => "Reading earlier messages\u{2026}".into(),
        (None, _) => "No messages yet.".into(),
    }
}

/// The picture beside a run's replies, or the letter of its runner if its
/// Alfonso is unknown.
pub enum Lead<'a> {
    /// An Alfonso known to the window.
    Avatar(&'a Agent),
    /// A runner's initial for a run with no known Alfonso.
    Initial(char),
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A session that holds no messages yet says why: its newest page on
    /// its way, its earlier history being read or failing, or no messages.
    #[test]
    fn a_session_without_messages_says_why() {
        assert_eq!(session_notice(None, "Reading").as_deref(), Some("Reading"));
        let mut transcript = Transcript::default();
        transcript.readable = crate::wire::transcript::Readable::Ready;
        transcript.state = TranscriptState::Failed("The read failed.".into());
        assert_eq!(
            session_notice(Some(&transcript), "Reading").as_deref(),
            Some("The read failed.")
        );
        transcript.state = TranscriptState::Live;
        assert_eq!(
            session_notice(Some(&transcript), "Reading").as_deref(),
            Some("No messages yet.")
        );
    }
}
