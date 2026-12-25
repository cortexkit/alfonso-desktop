//! What each project of the old 0.49 store has left to bring
//! (`import.projects`, beside the scan on the same service): how many
//! memories and notes its agents still used and no import has copied, and the
//! folders its chats ran in, spelled as [`Scan`](super::Scan) spells them.
//!
//! An import can bring more than these numbers say: it also copies archived
//! and expired memories and dismissed notes.

use super::*;

/// How many chat folders one project names at most. Its other folders, if it
/// has any, aren't in the reply.
pub const MOST_FOLDERS: usize = 50;

/// How many memories and notes there are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Counts {
    pub memories: u64,
    pub notes: u64,
}

/// The folders of one project's chats, the most recently used first.
///
/// One that is neither missing nor unreachable is there, or Magic Context
/// can't tell: it never touches a network folder, for example.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Folders {
    #[serde(rename = "folders")]
    pub all: Vec<String>,
    /// Those that are gone. Left out when there are none, and by a Magic
    /// Context that doesn't look.
    #[serde(default, rename = "missing_folders")]
    pub missing: Vec<String>,
    /// Those on a drive that isn't connected. Left out as the missing ones.
    #[serde(default, rename = "unreachable_folders")]
    pub unreachable: Vec<String>,
}

/// One project of the old store.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Project {
    /// The old store's name for it, which an import by project hands back as
    /// it came. An older Magic Context doesn't say it.
    #[serde(default)]
    pub id: Option<String>,
    /// A folder of the project that exists now, which an import is made for.
    /// It is among [`Self::folders`].
    pub folder: String,
    #[serde(flatten)]
    pub folders: Folders,
    #[serde(flatten)]
    pub counts: Counts,
}

/// A project of the old store that no folder was found for.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct WithoutFolder {
    pub id: String,
    /// Where its chats ran, as far as they are known. Often none is.
    #[serde(flatten)]
    pub folders: Folders,
    #[serde(flatten)]
    pub counts: Counts,
}

/// The whole reply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Projects {
    pub store: Store,
    pub listings: Listings,
    /// The most recently used first.
    pub projects: Vec<Project>,
    /// The projects no folder was found for, the most recently used first.
    /// None from a Magic Context that only counts what they hold.
    pub projects_without_folder: Option<Vec<WithoutFolder>>,
    /// What belongs to all of those together: their folders are gone, or
    /// only a listing that didn't answer knows them.
    pub without_folder: Counts,
    /// Whether there are more projects than the reply lists.
    pub truncated: bool,
}

/// The reply body. A project this app can't read makes the reply unreadable:
/// left out alone, it would look like one with nothing to bring.
pub fn projects(body: &[u8]) -> Result<Projects, String> {
    #[derive(Deserialize)]
    struct Raw {
        store: Store,
        listings: Listings,
        projects: Vec<Project>,
        // Always there, also when it's empty, from the version that has it.
        #[serde(default)]
        projects_without_folder: Option<Vec<WithoutFolder>>,
        without_folder: Counts,
        #[serde(default)]
        truncated: bool,
    }
    let raw: Raw =
        decode(body).map_err(|error| format!("projects this app cannot read: {error}"))?;
    Ok(Projects {
        store: raw.store,
        listings: raw.listings,
        projects: raw.projects,
        projects_without_folder: raw.projects_without_folder,
        without_folder: raw.without_folder,
        truncated: raw.truncated,
    })
}

/// Reads the projects through `call`, which sends the params and gives the
/// reply, and `wait`, which sleeps through a busy refusal's wait. Every
/// failure leaves one line in the log.
pub async fn projects_using<C, CF, W, WF>(mut call: C, mut wait: W) -> Result<Projects, Failure>
where
    C: FnMut(Value) -> CF,
    CF: Future<Output = Result<Vec<u8>, CallError>>,
    W: FnMut(Duration) -> WF,
    WF: Future<Output = ()>,
{
    let body = unless_busy(Op::McImportProjects, || call(json!({})), &mut wait).await?;
    projects(&body).map_err(|error| {
        log_line!("{error}");
        Failure::Unreadable
    })
}

/// Reads the projects from Magic Context on this computer.
pub async fn read(consumer: &SubcConsumer) -> Result<Projects, Failure> {
    projects_using(
        |params| super::call(consumer, Op::McImportProjects, params),
        tokio::time::sleep,
    )
    .await
}

#[cfg(test)]
mod tests;
