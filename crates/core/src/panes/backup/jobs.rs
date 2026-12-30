//! A restore or an export while it runs, when it ends and when it fails: the
//! line the place draws above the page, and the plain words for every
//! refusal engram can answer the place's writes with.

use crate::panes::computer_check::{DID_NOT_COMPLETE, VERIFY};
use crate::wire::backup::{Damaged, Failure, JobKind, JobRefusal, Phase, Refusal, Status, WHO};

use super::{count, items, of, plural};

/// A job the place follows: one the person started here, or one engram named
/// as holding the run slot when a start was refused as busy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Job {
    pub id: String,
    pub kind: JobKind,
    /// What is restored or exported, when the person started it here.
    pub name: Option<String>,
    /// The folder the files go into, when the person started it here.
    pub folder: Option<String>,
    /// The person pressed "Copy to a folder…". Its line says "Copied": after
    /// "Restored AI Model Routing" somebody could think that the running one
    /// was replaced.
    pub copy: bool,
    /// engram's last word on it; none before the first answers.
    pub status: Option<Status>,
    /// engram no longer knows the job: it expired or was never this
    /// account's, before the place saw it end.
    pub lost: bool,
    /// Why the person's Cancel was refused, in plain words.
    pub cancel_refused: Option<String>,
}

impl Job {
    pub fn new(id: String, kind: JobKind, name: Option<String>, folder: Option<String>) -> Self {
        Self {
            id,
            kind,
            name,
            folder,
            copy: false,
            status: None,
            lost: false,
            cancel_refused: None,
        }
    }

    /// Whether nothing more will change.
    pub fn ended(&self) -> bool {
        self.lost
            || self
                .status
                .as_ref()
                .is_some_and(|status| status.phase.ended())
    }

    /// Takes a status engram gave for this job; true when what the line
    /// shows changed. A job that has ended keeps its ending: a late answer
    /// to an earlier read can't bring it back.
    pub fn apply(&mut self, status: Status) -> bool {
        if self.ended() || self.status.as_ref() == Some(&status) {
            return false;
        }
        self.status = Some(status);
        true
    }

    /// engram answered that it doesn't know the job.
    pub fn lose(&mut self) -> bool {
        if self.ended() {
            return false;
        }
        self.lost = true;
        true
    }
}

/// How the job's line looks: its mark and colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Running,
    Done,
    /// The restore is done, and some of what came back needs a look.
    Attention,
    Failed,
    /// Cancelled by the person: neither a success nor a failure.
    Stopped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Cancel,
    /// Shows the folder the files went into, in the system's file manager.
    Show,
    /// Puts the line away after a success.
    Done,
    /// Puts the line away after a failure or a cancel.
    Close,
}

impl Button {
    pub fn words(self) -> &'static str {
        match self {
            Self::Cancel => "Cancel",
            Self::Show => crate::panes::document::FileCommand::ShowInFolder.label(),
            Self::Done => "Done",
            Self::Close => "Close",
        }
    }
}

/// The job's line above the page.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub look: Look,
    pub title: String,
    /// How far it is, in percent, once engram knows its totals.
    pub progress: Option<f32>,
    /// "2.5 of 6.1 GB · 1,204 of 2,930 items".
    pub figures: Option<String>,
    pub lines: Vec<String>,
    /// The restored files the person should look at.
    pub damaged: Vec<DamagedFile>,
    pub failure: Option<String>,
    pub buttons: Vec<Button>,
}

/// A restored file that was already damaged in the backup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DamagedFile {
    /// engram's own sentence about it.
    pub sentence: String,
    /// The file's name, where engram gave its path.
    pub name: Option<String>,
    /// The whole path, where the name leaves some of it out.
    pub path: Option<String>,
    /// What the check of the file said, for a person who asks for it.
    pub detail: Option<String>,
}

/// The control that shows and hides [`DamagedFile::detail`].
pub const SHOW_DETAILS: &str = "Show details";
pub const HIDE_DETAILS: &str = "Hide details";

fn damaged_file(damaged: Damaged) -> DamagedFile {
    let path = damaged.path.filter(|path| !path.trim().is_empty());
    let name = path.as_deref().map(|path| {
        let trimmed = path.trim_end_matches(['/', '\\']);
        match trimmed.rsplit(['/', '\\']).next() {
            Some(last) if !last.is_empty() => last.to_owned(),
            _ => path.to_owned(),
        }
    });
    DamagedFile {
        sentence: damaged
            .sentence
            .filter(|sentence| !sentence.trim().is_empty())
            .unwrap_or_else(|| "One of the restored files may be damaged.".into()),
        path: path.filter(|path| name.as_ref() != Some(path)),
        name,
        detail: damaged.detail.filter(|detail| !detail.trim().is_empty()),
    }
}

/// What the job works on, for its title.
fn subject(job: &Job) -> String {
    match (&job.name, job.kind) {
        (Some(name), _) => name.clone(),
        (None, JobKind::Restore) => "from a restore point".into(),
        (None, JobKind::Export) => "a restore point".into(),
    }
}

/// `folder` as the person reads it.
fn shown(job: &Job, home: Option<&str>) -> Option<String> {
    job.folder
        .as_deref()
        .map(|folder| super::shown_path(folder, home))
}

pub fn line(job: &Job, home: Option<&str>) -> Line {
    let (noun, doing, done) = match job.kind {
        JobKind::Restore if job.copy => ("Copy", "Copying", "Copied"),
        JobKind::Restore => ("Restore", "Restoring", "Restored"),
        JobKind::Export => ("Export", "Exporting", "Exported"),
    };
    let mut line = Line {
        look: Look::Running,
        title: String::new(),
        progress: None,
        figures: None,
        lines: Vec::new(),
        damaged: Vec::new(),
        failure: None,
        buttons: Vec::new(),
    };
    if job.lost {
        line.look = Look::Failed;
        line.title = format!("{noun} ended");
        line.failure = Some(format!(
            "{WHO} no longer knows this {}, so how it ended can\u{2019}t be shown.",
            noun.to_lowercase()
        ));
        line.buttons = vec![Button::Close];
        return line;
    }
    let status = job.status.as_ref();
    match status.map(|status| status.phase) {
        Some(Phase::Done) => {
            let status = status.unwrap();
            line.look = Look::Done;
            line.title = format!("{done} {}", subject(job));
            line.damaged = status
                .damaged_databases()
                .into_iter()
                .map(damaged_file)
                .collect();
            match line.damaged.len() {
                0 => {}
                1 => line.title = format!("{done}, with one file to look at"),
                n => line.title = format!("{done}, with {} files to look at", count(n as u64)),
            }
            if !line.damaged.is_empty() {
                line.look = Look::Attention;
            }
            let made = match job.kind {
                JobKind::Restore => status
                    .files_restored()
                    .map(|n| plural(n as u64, "file", "files")),
                JobKind::Export => status.objects_exported().map(items),
            };
            let folder = shown(job, home);
            line.lines.extend(match (made, &folder) {
                (Some(made), Some(folder)) => Some(format!("{made} into {folder}.")),
                (None, Some(folder)) => Some(format!("Into {folder}.")),
                (Some(made), None) => Some(format!("{made}.")),
                (None, None) => None,
            });
            if folder.is_some() {
                line.buttons.push(Button::Show);
            }
            line.buttons.push(Button::Done);
        }
        Some(Phase::Failed) => {
            line.look = Look::Failed;
            line.title = format!("{noun} didn\u{2019}t finish");
            line.failure = Some(match &status.unwrap().refusal {
                Some(refusal) => job_failure(job.kind, refusal),
                None => ended_badly(job.kind),
            });
            line.buttons = vec![Button::Close];
        }
        Some(Phase::Cancelled) => {
            line.look = Look::Stopped;
            line.title = format!("{noun} cancelled");
            line.lines.push(status.unwrap().message().map_or(
                "Nothing half-written was left behind.".into(),
                str::to_owned,
            ));
            line.buttons = vec![Button::Close];
        }
        _ => {
            line.title = format!("{doing} {}", subject(job));
            if let Some(status) = status {
                line.progress = progress(status);
                line.figures = figures(status);
            }
            line.lines.extend(job.cancel_refused.clone());
            line.buttons = vec![Button::Cancel];
        }
    }
    line
}

/// How far the job is, in percent: by its bytes, or by its pieces where its
/// bytes aren't known.
pub fn progress(status: &Status) -> Option<f32> {
    let share = |done: Option<u64>, total: Option<u64>| match (done, total) {
        (Some(done), Some(total)) if total > 0 => {
            Some((done as f64 / total as f64 * 100.).clamp(0., 100.) as f32)
        }
        _ => None,
    };
    share(status.bytes_done, status.bytes_total)
        .or_else(|| share(status.objects_done, status.objects_total))
}

/// "2.5 of 6.1 GB · 1,204 of 2,930 items", with what is known of each.
pub fn figures(status: &Status) -> Option<String> {
    let parts: Vec<String> = [
        status
            .bytes_done
            .zip(status.bytes_total)
            .map(|(done, total)| of(done, total)),
        status
            .objects_done
            .zip(status.objects_total)
            .map(|(done, total)| format!("{} of {} items", count(done), count(total))),
    ]
    .into_iter()
    .flatten()
    .collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// What a write the place sends is for, so a refusal can say what didn't
/// happen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Pause,
    Resume,
    Restore,
    Export,
    Cancel,
    Delete,
    Limit,
    /// Moving the recovery copy to the vault's recovery key.
    Move,
    /// Finishing the removal of a computer from the backup.
    Remove,
}

impl Action {
    /// What didn't happen, after a refusal.
    fn undone(self) -> &'static str {
        match self {
            Self::Pause => "backups weren\u{2019}t paused",
            Self::Resume => "backups weren\u{2019}t resumed",
            Self::Restore => "nothing was restored",
            Self::Export => "nothing was exported",
            Self::Cancel => "it wasn\u{2019}t cancelled",
            Self::Delete => "nothing was deleted",
            Self::Limit => "the limit wasn\u{2019}t changed",
            Self::Move => "nothing moved",
            Self::Remove => "nothing changed",
        }
    }
}

/// A refusal of a write, in plain words.
pub fn refusal(action: Action, refusal: &Refusal) -> String {
    let undone = action.undone();
    match refusal.code.as_str() {
        "operator_declined" | "operator_confirm_failed" => {
            format!("{DID_NOT_COMPLETE}, so {undone}.")
        }
        "operator_presence_unavailable" => {
            format!("{VERIFY} couldn\u{2019}t be shown, so {undone}.")
        }
        "busy" => {
            "Another restore or export is running. It shows above; try again when it ends.".into()
        }
        "restore_recovery_pending" => {
            format!("An earlier restore is still being recovered, so {undone}. Try again later.")
        }
        "request_key_reused" => format!(
            "{WHO} took this for an earlier request with other details, so {undone}. Press again to send it anew."
        ),
        "unknown_job" => format!("{WHO} no longer knows this job, so {undone}."),
        "restore_installing" => {
            "The files are already being put in place, so it can\u{2019}t be stopped now.".into()
        }
        "generation_required" | "restore_paths_unmatched" | "not_found" => {
            format!("This part isn\u{2019}t in the restore point anymore, so {undone}.")
        }
        "device_not_local" => "Only this computer\u{2019}s restore points can be exported.".into(),
        "export_cloud_not_configured" | "publish_cloud_not_configured" | "cloud_config_invalid" => {
            format!("Cloud backup isn\u{2019}t set up on this computer, so {undone}.")
        }
        "not_enrolled" => "Backups aren\u{2019}t set up for this account yet.".into(),
        "no_storage" | "store_error" => {
            format!("{WHO} couldn\u{2019}t use its storage on this computer, so {undone}.")
        }
        "objects_unavailable" | "object_corrupt" | "browse_signer_unverified" => {
            format!("This restore point can\u{2019}t be read right now, so {undone}.")
        }
        "target_in_use" => "That folder is in use. Choose another folder.".into(),
        "restore_point_changed" => {
            format!("This backup was made anew since the list was read, so {undone}.")
        }
        "restore_point_conflict" if !refusal.message.is_empty() => refusal.message.clone(),
        "restore_point_deleted" => format!("This restore point was deleted, so {undone}."),
        "export_failed" => export_failure(refusal.detail_message()),
        "invalid_request" => format!("{WHO} couldn\u{2019}t take this request, so {undone}."),
        _ => format!("Something went wrong in {WHO}, so {undone}."),
    }
}

/// A write that brought back no usable answer, in plain words.
pub fn failure(action: Action, failure: &Failure) -> String {
    match failure {
        Failure::Refused(refused) => refusal(action, refused),
        Failure::Unanswered { maybe_sent, words } if *maybe_sent => format!(
            "{words} It may still happen; press again to check, and it won\u{2019}t happen twice."
        ),
        Failure::Unanswered { words, .. } => format!("{words} Nothing was sent."),
        Failure::Unreadable => format!(
            "{WHO}\u{2019}s answer couldn\u{2019}t be read. Press again to check, and it won\u{2019}t happen twice."
        ),
    }
}

/// A local report cannot use the computer's setup advice if the refusal
/// itself gives a more precise reason for not confirming.
pub fn cannot_ask(failure: &Failure) -> bool {
    failure.refusal().is_some_and(|refusal| {
        crate::wire::projects::cannot_ask(&refusal.code, refusal.detail.as_ref())
    })
}

pub fn with_prompt(
    first: String,
    failure: &Failure,
    prompt: Option<&crate::wire::settings::lifecycle::OperatorPrompt>,
) -> String {
    if cannot_ask(failure) {
        return crate::wire::projects::cannot_ask_words(&first, prompt).into_owned();
    }
    first
}

/// Why a job that ran failed.
pub fn job_failure(kind: JobKind, refusal: &JobRefusal) -> String {
    match refusal.code.as_str() {
        "export_failed" => export_failure(refusal.message()),
        "interrupted_by_restart" => {
            "It stopped when this computer restarted, before anything was put in place. Nothing was left behind.".into()
        }
        "target_in_use" => "The folder was in use. Nothing outside it changed.".into(),
        "objects_unavailable" | "object_corrupt" | "browse_signer_unverified" | "not_found" => {
            "This restore point couldn\u{2019}t be read. Nothing was left behind.".into()
        }
        _ => ended_badly(kind),
    }
}

/// A job's failure engram gave no reason this app knows for.
fn ended_badly(kind: JobKind) -> String {
    match kind {
        JobKind::Restore => "Nothing outside the folder changed.".into(),
        JobKind::Export => {
            "The export didn\u{2019}t finish. Nothing was written to the disk.".into()
        }
    }
}

/// An export engram couldn't make. When no recovery copy of the keys is
/// stored with the backups, or the folder chosen is already there, engram
/// says so in its own words; the person reads what that means for them.
fn export_failure(message: Option<&str>) -> String {
    if message.is_some_and(|message| message.contains("recovery wrapper")) {
        "This restore point can\u{2019}t be opened: its recovery copy isn\u{2019}t stored. Nothing was written to the disk.".into()
    } else if message.is_some_and(|message| message.contains("already exists")) {
        "That folder is already there, and an export goes into a new one. Choose another place."
            .into()
    } else {
        "The export didn\u{2019}t finish. Nothing was written to the disk.".into()
    }
}

/// A read that failed, in plain words, where the place has nothing earlier
/// to show instead: `what` names what was read.
pub fn read_failure(what: &str, failure: &Failure) -> String {
    match failure {
        Failure::Refused(refusal) => match refusal.code.as_str() {
            "not_enrolled" => "Backups aren\u{2019}t set up for this account yet.".into(),
            "browse_path_not_found" => "This folder isn\u{2019}t in the restore point.".into(),
            "browse_not_directory" => {
                "This part can\u{2019}t be opened; it can only be restored whole.".into()
            }
            "invalid_cursor" => {
                "The list changed while it was being read. Open it again to read it afresh.".into()
            }
            "restore_point_conflict" if !refusal.message.is_empty() => refusal.message.clone(),
            code => crate::wire::read_refusal("engram", what, code, &refusal.message, false, None),
        },
        Failure::Unanswered { words, .. } => words.clone(),
        Failure::Unreadable => {
            format!("{WHO}\u{2019}s answer about {what} couldn\u{2019}t be read.")
        }
    }
}
