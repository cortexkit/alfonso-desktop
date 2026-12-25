//! Send again on a message whose file Occipital refused for good to place
//! in the chat's project folder, because the computer's folder permissions
//! or privacy settings don't let it write there. Occipital keeps the upload
//! whole, so once the person has changed those settings, one press makes
//! the refused call again with the same upload: `upload.finish` for a file
//! headed for the folder, `upload.place` for one held for the prompt. Only
//! after that placement goes through does the message carry on as it would
//! have: its other files, then the message itself, under its own id unless
//! the runner had already turned it away for its files.
//!
//! The press is offered only for an upload whose `upload.begin` promised
//! that each later placement reads the chat's folder again, so a file never
//! lands in a folder the project left, and only until Occipital lets go of
//! that upload or of another the message still needs. Nothing makes the
//! call again by itself.

use super::{Key, Outbox, SendState, Sent, Upload, upload};
use upload::{Placing, Refusal, Then};

#[cfg(test)]
mod tests;

/// Where Send again picks up a refused placement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resume {
    /// The file whose placement was refused, by its place among the
    /// message's files.
    pub file: usize,
    /// The id of that file's upload, which the call names again.
    pub upload: String,
    pub call: Placing,
    pub then: Then,
    /// When the offer ends, in Unix milliseconds: the soonest time
    /// Occipital lets go of this upload or of another one the message
    /// still uses.
    pub until: i64,
}

impl Sent {
    /// Why Occipital refused for good to place one of the files of this
    /// message, which wasn't sent. Its reason is then the app's own words
    /// for that refusal, shown exactly as they were made. None for a
    /// message whose try is over for good under its id: it goes again only
    /// as a new message, its files uploaded afresh.
    pub fn placement_refusal(&self) -> Option<Refusal> {
        if !matches!(self.state, SendState::NotSent(_)) || self.renew {
            return None;
        }
        self.uploads
            .iter()
            .find_map(Upload::refused)
            .map(|refused| refused.refusal)
    }

    /// Where Send again picks up, when it is offered at `wall` (Unix
    /// milliseconds) for this message as it stands. The chat it went to
    /// must still be where it goes now; the caller checks that.
    pub fn placement_offer(&self, wall: i64) -> Option<Resume> {
        if !matches!(self.state, SendState::NotSent(_)) || self.resuming.is_some() {
            return None;
        }
        self.resumable().filter(|resume| wall < resume.until)
    }

    /// Whether this message is on its way after a press on Send again that
    /// picks up a refused placement.
    pub fn resuming_placement(&self) -> bool {
        self.resuming.is_some()
    }

    /// Lets go of every placement refusal its uploads keep: a try other
    /// than Send again on that refusal places those files afresh.
    pub(super) fn forget_refused_placement(&mut self) {
        for upload in &mut self.uploads {
            if let Some(refused) = upload.refused_mut() {
                *refused = None;
            }
        }
    }

    /// Whether the press on Send again that set this message on its way
    /// may still go at `wall` (Unix milliseconds): nothing about the
    /// message changed, and Occipital still holds every upload it uses.
    pub fn resume_holds(&self, wall: i64) -> bool {
        self.resuming.is_some()
            && self.state == SendState::Sending
            && self.resumable().is_some_and(|resume| wall < resume.until)
    }

    /// The refused placement Send again would make again, whatever the
    /// time: exactly one upload refused because the computer can't write
    /// in the folder, one whose begin promised the folder is read again,
    /// and every other upload either finished, held under that same
    /// promise, or not started yet where the message starts it afresh.
    /// Anything else is progress the press can't vouch for, and so is a
    /// message an earlier try may have delivered.
    pub(super) fn resumable(&self) -> Option<Resume> {
        if self.uncertain
            || self.renew
            || self.movement.is_some()
            || self.waiting.is_some()
            || self.session.is_empty()
            || self.uploads.len() != self.files.len()
        {
            return None;
        }
        let mut marked = self
            .uploads
            .iter()
            .enumerate()
            .filter(|(_, upload)| upload.refused().is_some());
        let (file, refused_upload) = marked.next()?;
        if marked.next().is_some() {
            return None;
        }
        let refused = *refused_upload.refused()?;
        if refused.refusal != Refusal::DestinationNotPermitted {
            return None;
        }
        let upload = match (refused_upload, refused.call, refused.then) {
            (Upload::Begun(started), Placing::Finish, Then::Uploads)
                if started.prompt.is_none() =>
            {
                started.id.clone()
            }
            // A file over the model's limits, placed right after its finish.
            (Upload::Begun(started), Placing::Place, Then::Uploads) if started.prompt.is_some() => {
                started.id.clone()
            }
            (Upload::Held { upload, .. }, Placing::Place, Then::Paths | Then::NewMessage) => {
                upload.clone()
            }
            _ => return None,
        };
        let mut until = refused_upload.checks_folder_until()?;
        for (index, other) in self.uploads.iter().enumerate() {
            match other {
                _ if index == file => {}
                Upload::Done(_) => {}
                Upload::NotDone if refused.then == Then::Uploads && index > file => {}
                Upload::Held { .. } => until = until.min(other.checks_folder_until()?),
                Upload::NotDone | Upload::Begun(_) => return None,
            }
        }
        Some(Resume {
            file,
            upload,
            call: refused.call,
            then: refused.then,
            until,
        })
    }
}

impl Outbox {
    /// Sets message `id` on its way after a press on Send again that picks
    /// up its refused placement, under the binding `binding` the press was
    /// made on. Only while it is offered at `wall` (Unix milliseconds), and
    /// only to the computer `computer`, the session `key` and the runner
    /// `runner` the message went to: the press never takes it anywhere
    /// else. Returns its id when it goes.
    pub fn resume_placement(
        &mut self,
        id: &str,
        (computer, binding): (Option<&str>, Option<u64>),
        key: &Key,
        runner: Option<&str>,
        wall: i64,
    ) -> Option<String> {
        let sent = self.sent.iter_mut().find(|sent| sent.id == id)?;
        let SendState::NotSent(words) = &sent.state else {
            return None;
        };
        if sent.placement_offer(wall).is_none()
            || sent.computer.as_deref() != computer
            || (&sent.harness, &sent.session) != (&key.0, &key.1)
            || runner.is_none()
            || sent.runner() != runner
        {
            return None;
        }
        sent.resuming = Some(words.clone());
        sent.state = SendState::Sending;
        sent.binding = binding;
        sent.not_before = None;
        Some(sent.id.clone())
    }

    /// Takes back the press on Send again that set message `id` on its
    /// way, before anything left: the message shows the words it showed
    /// before, and another press is needed. Returns whether it did.
    pub fn abort_resume(&mut self, id: &str) -> bool {
        let Some(sent) = self.sent.iter_mut().find(|sent| sent.id == id) else {
            return false;
        };
        let Some(words) = sent.resuming.take() else {
            return false;
        };
        crate::log_line!("message {id}: Send again stopped before it left");
        sent.state = SendState::NotSent(words);
        sent.ready = false;
        sent.attempted = None;
        true
    }

    /// When the next offer of Send again on a refused placement ends, of
    /// those offered at `wall` (Unix milliseconds), so the chat can stop
    /// offering it then.
    pub fn placement_deadline(&self, wall: i64) -> Option<i64> {
        self.sent
            .iter()
            .filter_map(|sent| sent.placement_offer(wall))
            .map(|resume| resume.until)
            .min()
    }
}
