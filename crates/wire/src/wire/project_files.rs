//! Bringing a project's backed-up files from its folder on one computer to
//! its folder on another: what each of engram's requests for it sends and
//! what each answer holds. A backup of the project (`backup.project_run`)
//! runs on the source; the pairs brought before (`project_files.sources`),
//! the preview of what a copy would change (`project_files.preview`) and
//! the copy itself (`project_files.bring`) run on the destination.
//!
//! The source is named by its backup id (the `computer` of its row in
//! `backup.computers`) and its folder by that computer's own path; the
//! destination folder by the destination's own path. No path is rewritten.
//!
//! Replies come as `{"result": …}` or bare, and each decoder takes either
//! (see [`super::backup::unwrap`]). A member an answer must carry, such as a
//! point's generation or a list's count, makes the answer unreadable when
//! it is missing or null, rather than read as zero or empty; a member engram
//! may leave out is an `Option`, and `None` means engram didn't say.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::Op;
use super::backup::{Failure, Refusal, Request, answer, from_value};

/// How many names a page of a preview's list asks for: engram gives at most
/// this many per list in a preview, and pages the rest by this limit.
pub const PREVIEW_PAGE: u32 = 100;

/// The source folder of a preview or a copy: its computer by backup id,
/// and the folder by that computer's own path.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Source {
    pub computer: String,
    pub path: String,
}

/// What a preview and the copy after it are about: the project, the
/// source folder, and the destination folder by the destination's own
/// path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pair {
    pub project_id: String,
    pub from: Source,
    pub target_root: String,
}

/// One of a preview's lists of names that can be read further, page by
/// page. Unchanged files are only counted, so they have no list here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum List {
    NewFiles,
    Updated,
    KeptLocal,
    Conflicts,
    RemovedOnSource,
    Skipped,
}

impl List {
    pub const ALL: [Self; 6] = [
        Self::NewFiles,
        Self::Updated,
        Self::KeptLocal,
        Self::Conflicts,
        Self::RemovedOnSource,
        Self::Skipped,
    ];

    /// The list's name in a request and in a reply.
    pub fn key(self) -> &'static str {
        match self {
            Self::NewFiles => "newFiles",
            Self::Updated => "updated",
            Self::KeptLocal => "keptLocal",
            Self::Conflicts => "conflicts",
            Self::RemovedOnSource => "removedOnSource",
            Self::Skipped => "skipped",
        }
    }
}

/// A backup of every bound folder of `project_id` on the computer it is
/// sent to, which publishes a new point to preview and copy from.
pub fn project_run(project_id: &str, request_key: &str) -> Request {
    (
        Op::BackupProjectRun,
        json!({"projectId": project_id, "requestKey": request_key}),
    )
}

/// The pairs the computer it is sent to has brought `project_id`'s files
/// through before.
pub fn sources(project_id: &str) -> Request {
    (Op::ProjectFilesSources, json!({"projectId": project_id}))
}

impl Pair {
    fn params(&self) -> Value {
        json!({
            "projectId": self.project_id,
            "from": self.from,
            "targetRoot": self.target_root,
        })
    }

    /// What copying the source's point `generation` would change in the
    /// destination folder, or its latest point when `None`. A preview
    /// lists at most [`PREVIEW_PAGE`] names of each kind beside the counts.
    pub fn preview(&self, generation: Option<u64>) -> Request {
        let mut params = self.params();
        if let Some(generation) = generation {
            params["generation"] = json!(generation);
        }
        (Op::ProjectFilesPreview, params)
    }

    /// A page of one of a preview's lists, at the point that preview gave.
    /// The first page of a list has no `after`; each further one starts
    /// after the exact `next` the page before it gave.
    pub fn preview_page(&self, generation: u64, list: List, after: Option<&str>) -> Request {
        let mut params = self.params();
        params["generation"] = json!(generation);
        params["list"] = json!(list.key());
        params["limit"] = json!(PREVIEW_PAGE);
        if let Some(after) = after {
            params["after"] = json!(after);
        }
        (Op::ProjectFilesPreview, params)
    }

    /// The copy of the point `generation` a preview gave, into the
    /// destination folder. A copy tried again after a lost answer goes
    /// under the same `request_key` with the same pair and generation.
    pub fn bring(&self, generation: u64, request_key: &str) -> Request {
        let mut params = self.params();
        params["generation"] = json!(generation);
        params["requestKey"] = json!(request_key);
        (Op::ProjectFilesBring, params)
    }
}

/// What `backup.project_run` answers once its backup is published.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ProjectRun {
    /// The computer the backup is of.
    pub computer: RunComputer,
    /// Each folder of the project that was backed up there.
    pub folders: Vec<RunFolder>,
    /// The new point.
    pub generation: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct RunComputer {
    /// The computer's backup id.
    pub id: String,
    pub name: Option<String>,
}

/// One backed-up folder, by its computer's own path.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct RunFolder {
    pub path: String,
    pub files: Option<u64>,
    pub bytes: Option<u64>,
    /// What the backup left out of the folder.
    pub skipped: Option<Vec<Skip>>,
}

/// Something a backup left out, and engram's own sentence on why.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Skip {
    pub path: String,
    pub reason: Option<String>,
}

/// A pair the destination has brought a project's files through, from
/// `project_files.sources`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedPair {
    pub from: PairSource,
    /// The destination folder, by the destination's own path.
    pub target_root: String,
    /// The point last brought. It says what was brought, and is never
    /// sent: a preview names only the latest point or one just backed up.
    pub generation: Option<u64>,
    /// When the last copy finished: not when its backup was made.
    pub brought_at_ms: Option<i64>,
    pub last_bring: Option<LastBring>,
}

/// The source of a saved pair.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct PairSource {
    /// The source computer's backup id.
    pub computer: String,
    /// The fleet's id for the source computer; null or absent when engram
    /// doesn't know it.
    pub machine: Option<String>,
    pub name: Option<String>,
    /// The source folder, by the source computer's own path.
    pub path: String,
}

/// What the last copy through a pair changed.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LastBring {
    pub at: Option<i64>,
    pub new_files: Option<u64>,
    pub updated: Option<u64>,
    pub conflicts: Option<ConflictsBrought>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ConflictsBrought {
    pub count: u64,
    pub items: Option<Vec<Conflict>>,
}

/// A file changed on both sides: the destination's file stays at `path`,
/// and the incoming one is put beside it as `copy`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Conflict {
    pub path: String,
    pub copy: String,
}

/// What a preview says a copy would change, or what a copy changed: each
/// list's names, at most [`PREVIEW_PAGE`] of them, and how many it has in
/// all. Unchanged files are only counted. A copy checks every file again,
/// so its answer can differ from the preview before it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Changes {
    /// The point the preview or copy is of.
    pub generation: u64,
    pub new_files: Vec<String>,
    pub new_files_count: u64,
    pub updated: Vec<String>,
    pub updated_count: u64,
    /// Files changed or deleted only at the destination, which stay as
    /// they are there.
    pub kept_local: Vec<String>,
    pub kept_local_count: u64,
    pub conflicts: Vec<Conflict>,
    pub conflicts_count: u64,
    /// Files gone from the source, which the copy leaves at the
    /// destination.
    pub removed_on_source: Vec<String>,
    pub removed_on_source_count: u64,
    /// Files the copy can't bring, by their path in the folder.
    pub skipped: Vec<String>,
    pub skipped_count: u64,
    pub unchanged_count: u64,
}

impl Changes {
    /// How many names `list` has in all.
    pub fn count(&self, list: List) -> u64 {
        match list {
            List::NewFiles => self.new_files_count,
            List::Updated => self.updated_count,
            List::KeptLocal => self.kept_local_count,
            List::Conflicts => self.conflicts_count,
            List::RemovedOnSource => self.removed_on_source_count,
            List::Skipped => self.skipped_count,
        }
    }

    /// How many of `list`'s names this answer gives.
    pub fn given(&self, list: List) -> usize {
        match list {
            List::NewFiles => self.new_files.len(),
            List::Updated => self.updated.len(),
            List::KeptLocal => self.kept_local.len(),
            List::Conflicts => self.conflicts.len(),
            List::RemovedOnSource => self.removed_on_source.len(),
            List::Skipped => self.skipped.len(),
        }
    }

    /// Whether `list` counts more names than this answer gives.
    pub fn partial(&self, list: List) -> bool {
        u64::try_from(self.given(list)).is_ok_and(|given| given < self.count(list))
    }
}

/// One page of a preview's list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewPage {
    /// The point the page is of.
    pub generation: u64,
    pub names: Names,
    /// Where the next page starts, or `None` on the list's last page.
    pub next: Option<String>,
}

/// The names a page gives, in engram's order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Names {
    Paths(Vec<String>),
    Conflicts(Vec<Conflict>),
}

/// Reads `backup.project_run`'s answer.
pub fn run(result: Result<Vec<u8>, CallError>) -> Result<ProjectRun, Failure> {
    answer(result, "project backup")
}

/// Reads `project_files.sources`' answer. A pair this app can't read
/// fails the whole read rather than drop out: a pair left out would look
/// as though the destination had never brought it.
pub fn pairs(result: Result<Vec<u8>, CallError>) -> Result<Vec<SavedPair>, Failure> {
    answer(result, "saved pairs")
}

/// Reads the answer to a preview without a list.
pub fn previewed(result: Result<Vec<u8>, CallError>) -> Result<Changes, Failure> {
    answer(result, "preview")
}

/// Reads `project_files.bring`'s answer.
pub fn brought(result: Result<Vec<u8>, CallError>) -> Result<Changes, Failure> {
    answer(result, "copy")
}

/// Reads the answer to a preview of `list`'s next page. Its `next` must be
/// there, null on the last page: without it a page can't say whether more
/// follow.
pub fn page(result: Result<Vec<u8>, CallError>, list: List) -> Result<PreviewPage, Failure> {
    #[derive(Deserialize)]
    struct Raw {
        generation: u64,
        next: Option<String>,
    }
    let value: Value = answer(result, "preview page")?;
    let names = match (value.get(list.key()), value.get("next")) {
        (Some(names), Some(_)) => names.clone(),
        _ => {
            log_line!(
                "project files: a preview page has no {} or no next",
                list.key()
            );
            return Err(Failure::Unreadable);
        }
    };
    let raw: Raw = from_value(value, "preview page")?;
    let names = match list {
        List::Conflicts => Names::Conflicts(from_value(names, "preview page")?),
        _ => Names::Paths(from_value(names, "preview page")?),
    };
    Ok(PreviewPage {
        generation: raw.generation,
        names,
        next: raw.next,
    })
}

/// What engram's refusal of one of these requests says, by its code. The
/// app words each one itself and never shows engram's sentence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// The point a preview or copy named is no longer kept.
    GenerationUnavailable,
    /// Another engram run holds the one run slot, so this one didn't start.
    Busy,
    /// The receiving computer can't ask for its confirmation because it
    /// has no approval key set up (`operator_presence_unavailable` with
    /// the reason `no_key`).
    NoApprovalKey,
    /// The receiving computer's confirmation wasn't given: it was declined
    /// (`operator_declined`), or couldn't be asked for any other reason.
    NotConfirmed,
    /// No published backup of the source to bring from
    /// (`source_not_backed_up`), or nothing of the project to back up on
    /// the source (`project_not_here`, `nothing_listed`).
    NotBackedUp,
    /// The computer has no backup account (`not_enrolled`).
    NotEnrolled,
    /// The destination folder isn't a bound folder of the project there
    /// (`target_not_project_folder`).
    NotProjectFolder,
    /// The computer doesn't serve the operation: its engram is older, or
    /// it has none.
    Unsupported,
    /// A code this app doesn't know.
    Unrecorded,
}

impl Refused {
    pub fn of(refusal: &Refusal) -> Self {
        let reason = refusal
            .detail
            .as_ref()
            .and_then(|detail| detail.get("reason"))
            .and_then(Value::as_str);
        match refusal.code.as_str() {
            "generation_unavailable" => Self::GenerationUnavailable,
            "busy" => Self::Busy,
            "operator_presence_unavailable" if reason == Some("no_key") => Self::NoApprovalKey,
            "operator_presence_unavailable" | "operator_declined" => Self::NotConfirmed,
            "source_not_backed_up" | "project_not_here" | "nothing_listed" => Self::NotBackedUp,
            "not_enrolled" => Self::NotEnrolled,
            "target_not_project_folder" => Self::NotProjectFolder,
            // The daemon names a module it has no route to this way.
            "unknown_module" | "module_removed" => Self::Unsupported,
            code if super::not_offered(code) => Self::Unsupported,
            _ => Self::Unrecorded,
        }
    }
}

#[cfg(test)]
mod tests;
