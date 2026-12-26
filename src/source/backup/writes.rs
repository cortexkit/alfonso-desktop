//! The place's writes besides pause, resume, a restore's start and a job's
//! cancel: deleting restore points (read first as a preview), exporting a
//! restore point, and changing the storage limit. Each goes out once, after
//! the person's press passed the input gate; a deletion or an export whose
//! answer was lost keeps its request key, so pressing again can't do it
//! twice. A preview is a read: it asks nothing of the person and records
//! nothing, and is read again when the restore points changed under it.

use alfonso_core::panes::backup::jobs::{self, Action};
use alfonso_core::panes::backup::{delete as deleting, limit as limits};
use alfonso_core::wire::backup::{
    self, Deletion, Failure, JobKind, Plan, QuotaAnswer, RestorePoint, Started, checked_options,
};
use alfonso_core::wire::outbox;

use super::{Event, Held, Writing, call, call_with, key_for, take_job};
use crate::shown::Shown;
use crate::state::App;

/// A deletion of restore points: its preview, and the deletion sent from
/// it. One is held at a time; a window's box shows it while it is the one
/// that box asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Deleting {
    pub deletion: Deletion,
    /// The key the last preview went out under: an answer under another
    /// key is an earlier preview's, and is dropped.
    preview_key: String,
    /// The preview, once one has answered.
    pub plan: Option<Plan>,
    /// A preview is out.
    pub reading: bool,
    /// Why the last preview couldn't be read.
    pub read_failure: Option<String>,
    /// The deletion sent from the preview, once the person pressed.
    pub write: Option<Writing>,
    /// The restore points changed under the preview: the preview is read
    /// again once this batch of answers is applied.
    again: bool,
}

impl Deleting {
    /// Whether the deletion went through: engram removed the points.
    pub(crate) fn done(&self) -> bool {
        self.write.as_ref().is_some_and(Writing::done)
    }

    /// Whether the deletion went through and took `point`.
    pub(crate) fn took(&self, point: &RestorePoint) -> bool {
        let named = |plan: &Plan| {
            plan.delete
                .iter()
                .any(|gone| gone.generation == point.generation)
        };
        self.done()
            && self.deletion.computer == point.computer
            && self.plan.as_ref().is_some_and(named)
    }

    /// Whether the deletion is out, waiting for engram and the check.
    pub(crate) fn sending(&self) -> bool {
        self.write.as_ref().is_some_and(|writing| writing.out)
    }

    /// The deletion as a scene shows it: its preview out, or answered with
    /// `plan`, and the deletion sent from it refused with `refused` when
    /// given.
    pub(crate) fn seeded(deletion: Deletion, plan: Option<Plan>, refused: Option<String>) -> Self {
        Self {
            deletion,
            preview_key: String::new(),
            reading: plan.is_none(),
            plan,
            read_failure: None,
            write: refused.map(|failure| Writing {
                action: Action::Delete,
                key: String::new(),
                about: String::new(),
                out: false,
                failure: Some(failure),
            }),
            again: false,
        }
    }
}

/// Reads the preview of `deletion`, which replaces any deletion held but
/// one already sent and not answered.
pub(crate) fn preview(s: &mut App, deletion: Deletion) {
    if Shown::peek(&s.data.backup)
        .delete
        .as_ref()
        .is_some_and(Deleting::sending)
    {
        return;
    }
    s.data.backup.delete = Some(Deleting {
        deletion,
        preview_key: String::new(),
        plan: None,
        reading: false,
        read_failure: None,
        write: None,
        again: false,
    });
    read_preview(s);
}

/// Sends the preview of the deletion held, under a new key: a key used
/// again would get the first preview's answer.
fn read_preview(s: &mut App) {
    let key = outbox::new_id();
    let Some(held) = s.data.backup.delete.as_mut() else {
        return;
    };
    held.preview_key = key.clone();
    held.reading = true;
    held.again = false;
    let request = held.deletion.preview(&key);
    call(s, request, move |result| {
        Event::Previewed(key, backup::answer(result, "what would be deleted"))
    });
}

/// Sends the deletion of what the preview showed. The caller has let the
/// person's press through the input gate for exactly this digest.
pub(crate) fn delete(s: &mut App) {
    let held = Shown::peek(&s.data.backup);
    let Some(deleting) = held.delete.as_ref().filter(|deleting| !deleting.sending()) else {
        return;
    };
    let Some(digest) = deleting
        .plan
        .as_ref()
        .and_then(|plan| plan.view_digest.clone())
    else {
        return;
    };
    let key = key_for(deleting.write.as_ref(), Action::Delete, &digest);
    let request = deleting.deletion.delete(&digest, &key);
    if let Some(deleting) = s.data.backup.delete.as_mut() {
        deleting.write = Some(Writing {
            action: Action::Delete,
            key: key.clone(),
            about: digest,
            out: true,
            failure: None,
        });
    }
    call_with(s, request, checked_options(), move |result| {
        Event::Deleted(key, backup::answer(result, "deletion"))
    });
}

/// Starts exporting this computer's restore point `generation` into the
/// new folder `dir`. The caller has let the person's press on Export
/// through the input gate. engram asks for the computer's check before it
/// answers.
pub(crate) fn export(s: &mut App, computer: &str, generation: u64, dir: String) {
    let held = Shown::peek(&s.data.backup);
    if held.export.as_ref().is_some_and(|writing| writing.out) {
        return;
    }
    let about = export_about(computer, generation, &dir);
    let key = key_for(held.export.as_ref(), Action::Export, &about);
    s.data.backup.export = Some(Writing {
        action: Action::Export,
        key: key.clone(),
        about,
        out: true,
        failure: None,
    });
    let request = backup::export_start(&key, generation, &dir);
    call_with(s, request, checked_options(), move |result| {
        Event::Exported(key, dir, backup::answer(result, "export start"))
    });
}

/// What an export stands for in the place's writes: the restore point and
/// the folder, so a press for another folder isn't taken as this one.
pub(crate) fn export_about(computer: &str, generation: u64, dir: &str) -> String {
    format!("{computer}/{generation}/{dir}")
}

/// Sets the account's storage limit to `bytes`. The caller has let the
/// person's press on Save through the input gate. engram has no request
/// key for this: a limit sent again after a lost answer sets the same
/// limit, which changes nothing twice.
pub(crate) fn set_limit(s: &mut App, bytes: u64) {
    let held = Shown::peek(&s.data.backup);
    if held.limit.as_ref().is_some_and(|writing| writing.out) {
        return;
    }
    let key = outbox::new_id();
    s.data.backup.limit = Some(Writing {
        action: Action::Limit,
        key: key.clone(),
        about: bytes.to_string(),
        out: true,
        failure: None,
    });
    call_with(
        s,
        backup::quota_set(bytes),
        checked_options(),
        move |result| Event::Limited(key, backup::answer(result, "limit")),
    );
}

/// A deletion's preview answered; true when what a window draws changed.
/// An answer to an earlier preview than the one held is dropped.
pub(super) fn previewed(held: &mut Held, key: String, result: Result<Plan, Failure>) -> bool {
    let Some(deleting) = held
        .delete
        .as_mut()
        .filter(|deleting| deleting.preview_key == key)
    else {
        return false;
    };
    deleting.reading = false;
    match result {
        Ok(plan) => {
            deleting.read_failure = None;
            deleting.plan = Some(plan);
        }
        Err(failure) => {
            deleting.read_failure = Some(deleting::preview_failure(&failure));
        }
    }
    true
}

/// A deletion answered; true when what a window draws changed.
pub(super) fn deleted(
    held: &mut Held,
    key: String,
    result: Result<Plan, Failure>,
    prompt: Option<&alfonso_core::wire::settings::lifecycle::OperatorPrompt>,
) -> bool {
    let Some(deleting) = held.delete.as_mut() else {
        return false;
    };
    let Some(writing) = deleting.write.as_mut().filter(|writing| writing.key == key) else {
        return false;
    };
    writing.out = false;
    match result {
        // engram found nothing left to delete: the points it would have
        // taken went or changed since the preview.
        Ok(plan) if deleting::nothing_deleted(&plan) => {
            writing.key = outbox::new_id();
            writing.failure = Some(deleting::CHANGED.into());
            deleting.again = true;
        }
        Ok(_) => writing.failure = None,
        Err(failure) => {
            if !failure.may_have_landed() {
                // A refusal recorded nothing: the next press is a new
                // attempt under a new key.
                writing.key = outbox::new_id();
            }
            let (words, changed) = deleting::failure(&failure);
            writing.failure = Some(jobs::with_prompt(words, &failure, prompt));
            deleting.again |= changed;
        }
    }
    true
}

/// An export's start answered; true when what a window draws changed.
pub(super) fn exported(
    held: &mut Held,
    key: String,
    dir: String,
    result: Result<Started, Failure>,
    prompt: Option<&alfonso_core::wire::settings::lifecycle::OperatorPrompt>,
) -> bool {
    let Some(writing) = held.export.as_mut().filter(|writing| writing.key == key) else {
        return false;
    };
    writing.out = false;
    match result {
        Ok(started) => {
            writing.failure = None;
            take_job(held, started.job_id, JobKind::Export, None, Some(dir));
        }
        Err(failure) => {
            if !failure.may_have_landed() {
                writing.key = outbox::new_id();
            }
            writing.failure = Some(jobs::with_prompt(
                jobs::failure(Action::Export, &failure),
                &failure,
                prompt,
            ));
            // Another job holds the run slot: the place follows it.
            if let Some(refusal) = failure.refusal()
                && let Some(id) = refusal.job_id()
            {
                take_job(held, id.to_owned(), refusal.busy_kind(), None, None);
            }
        }
    }
    true
}

/// A limit's change answered; true when what a window draws changed.
pub(super) fn limited(
    held: &mut Held,
    key: String,
    result: Result<QuotaAnswer, Failure>,
    prompt: Option<&alfonso_core::wire::settings::lifecycle::OperatorPrompt>,
) -> bool {
    let used = held
        .usage
        .as_ref()
        .and_then(|usage| usage.used_bytes)
        .or(held
            .overview
            .as_ref()
            .and_then(|overview| overview.used_bytes));
    let Some(writing) = held.limit.as_mut().filter(|writing| writing.key == key) else {
        return false;
    };
    writing.out = false;
    writing.failure = match result {
        Ok(_) => None,
        Err(failure) => Some(jobs::with_prompt(
            limits::failure(&failure, used),
            &failure,
            prompt,
        )),
    };
    true
}

/// After a batch of answers: reads the preview again when the restore
/// points changed under it.
pub(super) fn after(s: &mut App) {
    if s.data
        .backup
        .delete
        .as_ref()
        .is_some_and(|deleting| deleting.again)
    {
        read_preview(s);
    }
}

/// What an answer holds that the place's reads act on once a batch of
/// answers is applied, noted before the answer is.
pub(super) enum Seen {
    /// A deletion went through, or the points changed under its preview:
    /// the lists and the storage are read again.
    Deleted,
    /// A limit was set: the storage is read again.
    Limited,
    /// An export started this job, or a busy refusal named it: the place
    /// follows it.
    Job(String),
}

/// What `event` holds that the place's reads act on.
pub(super) fn seen(held: &Held, event: &Event) -> Option<Seen> {
    match event {
        Event::Deleted(key, result) => {
            let ours = held
                .delete
                .as_ref()
                .and_then(|deleting| deleting.write.as_ref())
                .is_some_and(|writing| &writing.key == key);
            let went_or_changed = match result {
                Ok(_) => true,
                Err(failure) => deleting::failure(failure).1,
            };
            (ours && went_or_changed).then_some(Seen::Deleted)
        }
        Event::Limited(_, Ok(_)) => Some(Seen::Limited),
        Event::Exported(_, _, Ok(started)) => Some(Seen::Job(started.job_id.clone())),
        Event::Exported(_, _, Err(Failure::Refused(refusal))) if refusal.code == "busy" => {
            refusal.job_id().map(|id| Seen::Job(id.to_owned()))
        }
        _ => None,
    }
}
