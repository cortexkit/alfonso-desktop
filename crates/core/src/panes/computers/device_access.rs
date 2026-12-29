//! The reported access and the choices a person has not sent to the computer.

mod projection;
mod rows;
mod words;

pub use projection::{counts, reference, view_only};
pub use rows::{Row, Tree};
pub use words::{
    ASKS, KEYS, LOADING, SAVE_KEY, UNDO, VIEW_ONLY, VIEW_ONLY_DETAIL, button, caption, count,
    empty, unavailable, unsaved, use_label,
};

use crate::gate::Operation;
use crate::wire::device_access::{
    Access, Change, Failure, Kind, Module, Preview, PreviewRequest, Saved, Target, Use, UseRef,
    UseState, Write, WriteKind,
};
use projection::{Projection, find_use, project, rebase};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Control {
    Save,
    Reset,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PreviewTicket {
    pub sequence: u64,
    pub request: PreviewRequest,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Attempt {
    write: Write,
    difference: Vec<(UseRef, UseState)>,
    body_version: u64,
}

impl Attempt {
    fn observed(&self, access: &Access) -> bool {
        access.revision > self.write.revision
            && match &self.write.kind {
                WriteKind::Save(_) => {
                    !self.difference.is_empty()
                        && self.difference.iter().all(|(key, expected)| {
                            find_use(access, key).is_some_and(|item| item.state == *expected)
                        })
                }
                WriteKind::Reset => !access.customized,
            }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum Problem {
    Conflict,
    NotSaved,
    Uncertain,
    Refused(String),
    /// This computer asked for the person's yes and didn't get it, or it
    /// couldn't ask.
    NotConfirmed {
        words: String,
        setup_required: bool,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Press {
    Ignore,
    Arm,
    Send(Write, Operation),
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Editor {
    reported: Option<Access>,
    changes: Vec<Change>,
    sequence: u64,
    body_version: u64,
    preview: Option<Preview>,
    preview_failed: bool,
    read_failed: bool,
    refresh: Option<u64>,
    armed: Option<(u64, Control)>,
    lease: Option<(WriteKind, String)>,
    sending: Option<Attempt>,
    uncertain: Option<Attempt>,
    problem: Option<Problem>,
}

impl Editor {
    pub fn reported(&self) -> Option<&Access> {
        self.reported.as_ref()
    }

    fn projection(&self) -> Option<Projection> {
        self.reported
            .as_ref()
            .map(|body| project(body, &self.changes, self.preview.as_ref()))
    }

    pub fn shown(&self) -> Option<Access> {
        if self.changes.is_empty() {
            return self.reported.clone();
        }
        self.projection().map(|p| p.access)
    }

    pub fn changed_count(&self) -> usize {
        if !self.draft() {
            return 0;
        }
        self.projection().map_or(0, |p| {
            if p.difference.is_empty() {
                0
            } else {
                p.direct_count.max(1)
            }
        })
    }

    pub fn draft(&self) -> bool {
        !self.changes.is_empty()
    }

    pub fn busy(&self) -> bool {
        self.sending.is_some()
    }

    fn invalidate_preview(&mut self) {
        self.sequence += 1;
        self.preview = None;
        self.preview_failed = false;
        self.armed = None;
    }

    fn replace_changes(&mut self, changes: Vec<Change>) {
        if self.changes != changes {
            self.changes = changes;
            self.lease = None;
            self.uncertain = None;
            self.invalidate_preview();
        }
    }

    /// Keep a change only if its module, group or use still has something to turn on or off.
    fn rebase(&mut self) {
        if let Some(body) = &self.reported {
            let mut retained = self.changes.clone();
            rebase(body, &mut retained);
            self.replace_changes(retained);
        }
    }

    fn install(&mut self, body: Access) -> bool {
        if let Some(old) = &self.reported
            && (old.fingerprint != body.fingerprint || old.revision > body.revision || *old == body)
        {
            return false;
        }
        self.reported = Some(body);
        self.body_version += 1;
        true
    }

    /// The computer reported what the device may use, as it does first of all
    /// over a new connection. So a report also stands in for the read a
    /// conflict asked for and didn't get, and has a check of the changes that
    /// failed asked for once more: neither is asked for again by itself.
    pub fn report(&mut self, body: Access) {
        let unread = std::mem::take(&mut self.read_failed) && self.refresh.take().is_some();
        let news = self.install(body);
        if news && self.confirmed() {
            self.clear();
        } else if (news || unread || self.preview_failed)
            && self.uncertain.is_none()
            && !self.busy()
        {
            self.invalidate_preview();
            self.rebase();
        }
    }

    fn confirmed(&self) -> bool {
        self.uncertain
            .as_ref()
            .zip(self.reported.as_ref())
            .is_some_and(|(attempt, access)| attempt.observed(access))
    }

    pub fn failed_read(&mut self) {
        self.read_failed = true;
    }

    pub fn read_problem(&self) -> Option<&'static str> {
        self.read_failed
            .then_some("Couldn't read what this device may use.")
    }

    pub fn refresh(&self) -> Option<u64> {
        self.refresh
    }

    pub fn refreshed(&mut self, version: u64, result: Result<Access, Failure>) {
        if self.refresh != Some(version) {
            return;
        }
        match result {
            Ok(body) => {
                self.refresh = None;
                self.read_failed = false;
                if self.body_version == version
                    || self
                        .reported
                        .as_ref()
                        .is_none_or(|old| body.revision > old.revision)
                {
                    self.install(body);
                }
                self.rebase();
            }
            Err(_) if self.body_version != version => self.refresh = None,
            Err(_) => self.failed_read(),
        }
    }

    pub fn toggle(&mut self, target: Target) {
        if self.busy() {
            return;
        }
        let Some(change) = self
            .shown()
            .and_then(|shown| projection::toggle(&shown, target))
        else {
            return;
        };
        let mut changes = self.changes.clone();
        if changes
            .last()
            .is_some_and(|last| last.target == change.target)
        {
            changes.pop();
        }
        // A use can be off in the preview even when it is on in the report.
        // Turning it back on is another ordered choice, not a redundant press.
        if !changes.is_empty()
            || self
                .reported
                .as_ref()
                .is_some_and(|body| projection::changes_reported_state(body, &change))
        {
            changes.push(change);
        }
        self.replace_changes(changes);
        self.disarm();
        if self.refresh.is_none() {
            self.problem = None;
        }
    }

    fn clear(&mut self) {
        self.replace_changes(Vec::new());
        self.lease = None;
        self.uncertain = None;
        self.problem = None;
        self.disarm();
    }

    pub fn undo(&mut self) {
        if !self.busy() {
            self.clear();
        }
    }

    pub fn disarm(&mut self) -> bool {
        self.armed.take().is_some()
    }

    pub fn preview_request(&self) -> Option<PreviewTicket> {
        let body = self.reported.as_ref()?;
        (!self.changes.is_empty()
            && self.refresh.is_none()
            && self.uncertain.is_none()
            && !self.busy())
        .then(|| PreviewTicket {
            sequence: self.sequence,
            request: PreviewRequest {
                fingerprint: body.fingerprint.clone(),
                revision: body.revision,
                changes: self.changes.clone(),
            },
        })
    }

    pub fn previewed(&mut self, ticket: &PreviewTicket, result: Result<Preview, Failure>) {
        if self.preview_request().as_ref() != Some(ticket) {
            return;
        }
        match result {
            Ok(preview) => {
                self.preview = Some(preview);
                self.preview_failed = false;
            }
            Err(Failure::Conflict) => self.conflict(),
            Err(_) => self.preview_failed = true,
        }
    }

    fn conflict(&mut self) {
        self.invalidate_preview();
        self.refresh = Some(self.body_version);
        self.problem = Some(Problem::Conflict);
    }

    pub fn preview_problem(&self) -> Option<&'static str> {
        self.preview_failed
            .then_some("Couldn't check these changes.")
    }

    pub fn preview_refused(&self) -> bool {
        self.preview
            .as_ref()
            .is_some_and(|preview| !preview.refused.is_empty())
    }

    pub fn preview_words(&self, computer: &str) -> Vec<String> {
        let Some((preview, body)) = self.preview.as_ref().zip(self.reported.as_ref()) else {
            return Vec::new();
        };
        self.projection().map_or_else(Vec::new, |projection| {
            words::preview(preview, body, &projection.difference, computer)
        })
    }

    pub fn problem(&self, computer: &str) -> Option<String> {
        Some(match self.problem.as_ref()? {
            Problem::Conflict => {
                format!("The list on {computer} changed. Check your changes before saving.")
            }
            Problem::NotSaved => format!("The changes weren't saved. {computer} didn't take them."),
            Problem::Uncertain => "Couldn't tell whether the changes were saved.".into(),
            Problem::Refused(names) => format!("Couldn't change: {names}."),
            Problem::NotConfirmed { words, .. } => words.clone(),
        })
    }

    /// The service's words for a change it couldn't ask about, because asking
    /// has to be set up on this computer first.
    pub fn cannot_ask(&self) -> Option<&str> {
        match &self.problem {
            Some(Problem::NotConfirmed {
                words,
                setup_required: true,
            }) => Some(words),
            _ => None,
        }
    }

    /// Drops that refusal once this computer can ask. The choices stay.
    pub fn drop_cannot_ask(&mut self) -> bool {
        let dropped = self.cannot_ask().is_some();
        if dropped {
            self.problem = None;
        }
        dropped
    }

    pub fn armed(&self, pane: u64, control: Control) -> bool {
        self.armed == Some((pane, control))
    }

    pub fn retrying(&self, control: Control) -> bool {
        self.uncertain
            .as_ref()
            .is_some_and(|attempt| control_of(&attempt.write.kind) == control)
    }

    pub fn can_press(&self, control: Control) -> bool {
        if self.busy() {
            return false;
        }
        if self.uncertain.is_some() {
            return self.retrying(control);
        }
        if self.refresh.is_some() || self.read_failed {
            return false;
        }
        match control {
            Control::Save => self.preview.is_some() && self.changed_count() != 0,
            Control::Reset => {
                !self.draft() && self.reported.as_ref().is_some_and(|body| body.customized)
            }
        }
    }

    pub fn press(&self, pane: u64, control: Control) -> Press {
        if !self.can_press(control) {
            return Press::Ignore;
        }
        if !self.armed(pane, control) {
            return Press::Arm;
        }
        let Some(body) = &self.reported else {
            return Press::Ignore;
        };
        let Some((kind, request_id)) = &self.lease else {
            return Press::Ignore;
        };
        let write = self.uncertain.as_ref().map_or_else(
            || Write {
                fingerprint: body.fingerprint.clone(),
                revision: body.revision,
                request_id: request_id.clone(),
                kind: kind.clone(),
            },
            |attempt| attempt.write.clone(),
        );
        // The authorization names the entire request, not just the button or device.
        let operation = Operation {
            kind: write.op().name(),
            target: write.fingerprint.clone(),
            choice: write.params().to_string(),
        };
        Press::Send(write, operation)
    }

    pub fn arm(&mut self, pane: u64, control: Control, new_id: impl FnOnce() -> String) {
        if !self.can_press(control) {
            return;
        }
        let kind = match control {
            Control::Save => WriteKind::Save(self.changes.clone()),
            Control::Reset => WriteKind::Reset,
        };
        if self.lease.as_ref().is_none_or(|(held, _)| *held != kind) {
            self.lease = Some((kind, new_id()));
        }
        self.armed = Some((pane, control));
    }

    /// Marks the request in flight only after a deliberate second press authorizes it.
    pub fn began(&mut self, write: Write) {
        self.disarm();
        self.sending = self.uncertain.take().or_else(|| {
            Some(Attempt {
                write,
                difference: self.projection().map_or_else(Vec::new, |p| p.difference),
                body_version: self.body_version,
            })
        });
    }

    /// After a try that changed nothing, the choices stay for another one,
    /// which gets an id of its own.
    fn keep_choices(&mut self, attempt: &Attempt) {
        self.lease = None;
        if self.body_version != attempt.body_version {
            self.invalidate_preview();
            self.rebase();
        }
    }

    pub fn finished(&mut self, write: &Write, outcome: Result<Saved, Failure>) {
        if !self
            .sending
            .as_ref()
            .is_some_and(|attempt| attempt.write == *write)
        {
            return;
        }
        let attempt = self.sending.take().expect("the request matches");
        match outcome {
            Ok(saved) if saved.access.fingerprint == write.fingerprint => {
                let refused = words::refused_names(&saved.refused, &saved.access);
                // A replay can answer with the original body after the watch
                // has delivered a newer one, including an equal-revision catalog change.
                if self.body_version == attempt.body_version
                    || self
                        .reported
                        .as_ref()
                        .is_none_or(|held| held.revision < saved.access.revision)
                {
                    self.install(saved.access);
                }
                self.clear();
                if let Some(refused) = refused {
                    self.problem = Some(Problem::Refused(refused));
                }
            }
            Err(Failure::Conflict) => self.conflict(),
            Err(Failure::Rejected) => {
                self.clear();
                self.problem = Some(Problem::NotSaved);
            }
            Err(Failure::NotSent) => {
                self.keep_choices(&attempt);
                self.problem = Some(Problem::NotSaved);
            }
            Err(Failure::NotConfirmed {
                words,
                setup_required,
            }) => {
                self.keep_choices(&attempt);
                self.problem = Some(Problem::NotConfirmed {
                    words,
                    setup_required,
                });
            }
            Err(Failure::Unknown) | Ok(_) => {
                self.uncertain = Some(attempt);
                if self.confirmed() {
                    self.clear();
                } else {
                    self.problem = Some(Problem::Uncertain);
                }
            }
        }
    }
}

fn control_of(kind: &WriteKind) -> Control {
    match kind {
        WriteKind::Save(_) => Control::Save,
        WriteKind::Reset => Control::Reset,
    }
}

#[cfg(test)]
mod tests;
