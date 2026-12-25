//! One script of a review, read range by range from the computer that
//! prepared the review.
//!
//! Each range is checked against the review's declaration of the script
//! before any of it is kept: the same digest, whole length and language,
//! the offset asked for, and exactly what remains up to one read's length.
//! The answer names no package, so nothing else in it is relied on. Once
//! the declared length is read, the whole script's length and digest are
//! checked, and only then is it decoded, strictly, as UTF-8 text. Nothing
//! is shown before that, and a script is never run, logged or saved.

use sha2::{Digest, Sha256};

use super::{Asked, Declared, Disclosure, Invalid, Reviewed, Ticket};
use crate::wire::projects::review::{self as wire, CHUNK_MAX, Chunk, Failure, Reply};

/// One script's disclosure and its read.
#[derive(Clone, Debug)]
pub(super) struct Script {
    declared: Declared,
    pub(super) open: bool,
    state: State,
}

#[derive(Clone, Debug)]
enum State {
    /// The read of the range that starts at `received.len()` is out under
    /// `ticket`.
    Reading { received: Vec<u8>, ticket: Ticket },
    /// The read of that range got no answer.
    Failed { received: Vec<u8> },
    /// Read in full, checked and decoded.
    Read(String),
}

impl Script {
    /// The disclosure of `declared`, opened, and the offset of its first
    /// read under `ticket`. An empty script has nothing to read: it is
    /// checked at once, with no offset.
    pub(super) fn start(
        declared: Declared,
        ticket: Ticket,
    ) -> Result<(Self, Option<u64>), Invalid> {
        let (state, offset) = if declared.bytes == 0 {
            (State::Read(whole(&declared, Vec::new())?), None)
        } else {
            // The review's assessment kept the declaration only within the
            // app's limit, so this reserves no more than that.
            let received = Vec::with_capacity(declared.bytes as usize);
            (State::Reading { received, ticket }, Some(0))
        };
        let opened = Self {
            declared,
            open: true,
            state,
        };
        Ok((opened, offset))
    }

    /// Whether this disclosure holds approval: open, and not read in full.
    pub(super) fn holds(&self) -> bool {
        self.open && !self.read()
    }

    pub(super) fn read(&self) -> bool {
        matches!(self.state, State::Read(_))
    }

    pub(super) fn waits_for(&self, ticket: Ticket) -> bool {
        matches!(&self.state, State::Reading { ticket: out, .. } if *out == ticket)
    }

    /// Asks again, under `ticket`, for the range whose read got no answer:
    /// its offset, or none when no read failed.
    pub(super) fn retry(&mut self, ticket: Ticket) -> Option<u64> {
        let State::Failed { received } = &mut self.state else {
            return None;
        };
        let received = std::mem::take(received);
        let offset = received.len() as u64;
        self.state = State::Reading { received, ticket };
        self.open = true;
        Some(offset)
    }

    /// Takes the answer to the read that is out: the offset of the next
    /// read, under `next`, while more of the script remains. A read with no
    /// answer can be tried again; any other failure ends the review.
    pub(super) fn take(
        &mut self,
        reply: Reply<Chunk>,
        next: Ticket,
    ) -> Result<Option<u64>, Invalid> {
        let State::Reading { received, ticket } = &mut self.state else {
            return Ok(None);
        };
        let chunk = match reply {
            Reply::Read(chunk) => chunk,
            Reply::NoAnswer(_) => {
                let received = std::mem::take(received);
                self.state = State::Failed { received };
                return Ok(None);
            }
            Reply::Refused(refusal) => return Err(Invalid::Refused(refusal.code())),
            Reply::Unreadable(Failure::TooLarge) => return Err(Invalid::TooLarge),
            Reply::Unreadable(Failure::Malformed(_)) => return Err(Invalid::Malformed),
        };
        let declared = &self.declared;
        if chunk.sha256 != declared.sha256
            || chunk.total != declared.bytes
            || chunk.language != declared.language
        {
            return Err(Invalid::Range);
        }
        let at = received.len() as u64;
        let due = (declared.bytes - at).min(CHUNK_MAX as u64);
        // The range asked for, and all of it: a short range, an empty last
        // one or one at another offset never completes the script.
        if chunk.offset != at || chunk.bytes.len() as u64 != due {
            return Err(Invalid::Range);
        }
        received.extend_from_slice(&chunk.bytes);
        if (received.len() as u64) < declared.bytes {
            *ticket = next;
            return Ok(Some(received.len() as u64));
        }
        let text = whole(declared, std::mem::take(received))?;
        self.state = State::Read(text);
        Ok(None)
    }

    pub(super) fn shown(&self) -> Disclosure<&str> {
        if !self.open {
            return Disclosure::Closed;
        }
        match &self.state {
            State::Reading { .. } => Disclosure::Loading,
            State::Failed { .. } => Disclosure::Retry,
            State::Read(text) => Disclosure::Shown(text),
        }
    }
}

impl Reviewed {
    /// Ask again only for ranges that were out when the inventory changed.
    /// Previously verified bytes and any completed disclosures stay put.
    pub(super) fn resume_source_reads(&mut self) -> Vec<Asked> {
        self.scripts
            .iter_mut()
            .filter_map(|(source_ref, script)| {
                let State::Reading { received, ticket } = &mut script.state else {
                    return None;
                };
                *ticket = Ticket::next();
                Some(Asked {
                    ticket: *ticket,
                    route: self.opening.route.clone(),
                    request: wire::source(
                        &self.review.review_id,
                        source_ref,
                        received.len() as u64,
                    ),
                })
            })
            .collect()
    }
}

/// The whole script as text, once its length and SHA-256 digest are the
/// declared ones; only then is it decoded, and only as strict UTF-8.
fn whole(declared: &Declared, bytes: Vec<u8>) -> Result<String, Invalid> {
    if bytes.len() as u64 != declared.bytes {
        return Err(Invalid::Range);
    }
    if hex::encode(Sha256::digest(&bytes)) != declared.sha256 {
        return Err(Invalid::Digest);
    }
    String::from_utf8(bytes).map_err(|_| Invalid::NotText)
}
