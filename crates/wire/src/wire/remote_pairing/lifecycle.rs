use super::{Candidate, Failure, Notice, Write, WriteReply};
use crate::wire::Op;

/// Whether the notice belongs to the attempt named by this card's open reply.
/// A watch reports the current attempt on the computer, which may have been
/// opened elsewhere. Without our open reply there is no way to tie it to this card.
pub fn notice_belongs_to_attempt(attempt_from_open: Option<&str>, notice: &Notice) -> bool {
    attempt_from_open.is_some_and(|id| notice.attempt_id.as_deref() == Some(id))
}

/// The state of the last request of its kind, for the card that sent it.
#[derive(Debug, PartialEq, Eq)]
pub enum WriteStatus {
    /// The reply has not arrived; a system prompt may still be open.
    Sending,
    /// The reply, refusal, or reason no usable answer arrived.
    Answered(Result<WriteReply, Failure>),
}

/// What the computer has said about adding a device or changing its access.
#[derive(Default)]
pub struct RemotePairing {
    /// The last list of phones and desktop apps to choose from, if read.
    pub candidates: Option<Vec<Candidate>>,
    /// Whether a candidate list request is already running.
    pub candidates_loading: bool,
    /// The latest failure to read the list, if any.
    pub candidates_failure: Option<Failure>,
    /// The attempt this app follows, once the computer has named it.
    pub attempt_id: Option<String>,
    /// The last update about the attempt.
    pub notice: Option<Notice>,
    /// Why updates stopped, if they stopped before the result.
    pub watch_failure: Option<Failure>,
    watch_generation: u64,
    watching: bool,
    writes: Vec<(Write, WriteStatus)>,
}

impl RemotePairing {
    /// Includes the original selection so a result cannot be mistaken for a
    /// change to a different computer, device or attempt.
    pub fn last_write(&self, op: Op) -> Option<&(Write, WriteStatus)> {
        self.writes.iter().find(|(write, _)| write.op() == op)
    }

    /// Whether a request of this kind is still waiting for its answer.
    pub fn sending(&self, op: Op) -> bool {
        matches!(self.last_write(op), Some((_, WriteStatus::Sending)))
    }

    /// Whether a watch is open or being opened.
    pub fn watching(&self) -> bool {
        self.watching
    }

    /// Records this request as on its way, unless one of its kind is still on its way.
    pub fn begin_write(&mut self, write: Write) -> bool {
        if self.sending(write.op()) {
            return false;
        }
        self.writes
            .retain(|(previous, _)| previous.op() != write.op());
        self.writes.push((write, WriteStatus::Sending));
        true
    }

    /// Records an answer or refusal, returning the attempt id a successful open supplies.
    pub fn finish_write(&mut self, op: Op, result: Result<WriteReply, Failure>) -> Option<String> {
        let opened = match &result {
            Ok(WriteReply::Opened(opened)) => Some(opened.attempt_id.clone()),
            _ => None,
        };
        if let Some((_, status)) = self.writes.iter_mut().find(|(write, _)| write.op() == op) {
            *status = WriteStatus::Answered(result);
        }
        opened
    }

    /// Clears the old failure when a fresh list read goes out.
    pub fn begin_candidates(&mut self) {
        self.candidates_loading = true;
        self.candidates_failure = None;
    }

    /// Keeps the last usable list when a refresh fails.
    pub fn finish_candidates(&mut self, result: Result<Vec<Candidate>, Failure>) {
        self.candidates_loading = false;
        match result {
            Ok(candidates) => self.candidates = Some(candidates),
            Err(error) => self.candidates_failure = Some(error),
        }
    }

    /// Starts following an attempt. The returned number distinguishes this
    /// watch from one that may still be delivering its last updates.
    pub fn begin_watch(&mut self, expected: Option<&str>) -> u64 {
        self.watch_generation += 1;
        self.watching = true;
        self.watch_failure = None;
        if let Some(expected) = expected {
            self.attempt_id = Some(expected.into());
            self.notice = None;
        }
        self.watch_generation
    }

    /// Stops following an attempt without forgetting what the watch already said.
    pub fn stop_watch(&mut self) {
        self.watch_generation += 1;
        self.watching = false;
    }

    /// Takes a notice only from the watch still open and for the expected attempt.
    pub fn apply_notice(&mut self, generation: u64, expected: Option<&str>, notice: Notice) {
        // Callosum's watch follows whichever attempt is current, not the one
        // this app opened. Keep only notices of the attempt the app opened,
        // so another attempt's six-digit code is never shown as this one's.
        if generation == self.watch_generation
            && expected.is_none_or(|id| notice.attempt_id.as_deref() == Some(id))
        {
            self.attempt_id.clone_from(&notice.attempt_id);
            self.notice = Some(notice);
        }
    }

    /// Records why updates ended if this is still the watch being followed.
    pub fn finish_watch(&mut self, generation: u64, result: Result<(), Failure>) {
        if self.watch_generation == generation {
            self.watching = false;
            self.watch_failure = result.err();
            if self.watch_failure.is_none() && self.notice.is_none() {
                self.watch_failure = Some(Failure::WatchEnded);
            }
        }
    }

    /// Forgets the attempt and its answers without forgetting the list or other device changes.
    pub fn put_away(&mut self) {
        self.stop_watch();
        self.attempt_id = None;
        self.notice = None;
        self.watch_failure = None;
        self.writes.retain(|(write, _)| {
            !matches!(
                write,
                Write::Open { .. } | Write::Confirm { .. } | Write::Cancel { .. }
            )
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::remote_pairing::State;

    #[test]
    fn a_notice_belongs_only_to_the_attempt_named_by_the_open_reply() {
        let mut notice = Notice {
            state: State::Code {
                code: "012 345".into(),
                confirm_by_ms: 123,
            },
            attempt_id: Some("own".into()),
            reason: None,
            retry_after_s: None,
        };
        assert!(notice_belongs_to_attempt(Some("own"), &notice));
        assert!(!notice_belongs_to_attempt(Some("another"), &notice));
        assert!(!notice_belongs_to_attempt(None, &notice));

        notice.attempt_id = None;
        assert!(!notice_belongs_to_attempt(Some("own"), &notice));
        assert!(!notice_belongs_to_attempt(None, &notice));
    }

    #[test]
    fn a_watch_only_updates_the_attempt_it_follows() {
        let mut state = RemotePairing {
            watch_generation: 2,
            attempt_id: Some("current".into()),
            ..Default::default()
        };
        let notice = |id: &str| Notice {
            state: State::Code {
                code: "012 345".into(),
                confirm_by_ms: 123,
            },
            attempt_id: Some(id.into()),
            reason: None,
            retry_after_s: None,
        };
        state.apply_notice(1, None, notice("previous"));
        state.apply_notice(2, Some("current"), notice("different"));
        assert_eq!(state.attempt_id.as_deref(), Some("current"));
        assert_eq!(state.notice, None);
        let current = notice("current");
        state.apply_notice(2, Some("current"), current.clone());
        assert_eq!(state.notice, Some(current));
    }
}
