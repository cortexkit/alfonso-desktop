//! Entorhinal's reads of the kinds of project (`project.kinds`), one
//! project's kind (`project.get_domain`) and the catalog packages this
//! computer has recorded (`catalog.installed`). They come with Entorhinal
//! 0.1.123. An older Entorhinal refuses each as an operation it doesn't
//! offer, which [`Answer::NotYet`] keeps apart from a read that failed.

mod words;

pub use words::{PERSONAL, SOFTWARE, kind_name, kind_summary, kind_title};

use serde::Deserialize;
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::{Domain, Op, Request, decode};

pub fn kinds() -> Request {
    Request::new(Op::ProjectKinds, json!({}))
}

pub fn get_domain(project_id: &str) -> Request {
    Request::new(Op::ProjectGetDomain, json!({"project_id": project_id}))
}

pub fn installed() -> Request {
    Request::new(Op::CatalogInstalled, json!({}))
}

/// What one of these reads answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer<T> {
    Read(T),
    /// Entorhinal on this computer doesn't offer the read yet.
    NotYet,
    /// The read failed or its reply couldn't be read; the log says why.
    Failed,
}

impl<T> Answer<T> {
    pub fn read(&self) -> Option<&T> {
        match self {
            Self::Read(value) => Some(value),
            Self::NotYet | Self::Failed => None,
        }
    }
}

/// Reads `result` with `decode`, telling a refusal of the operation itself
/// from any other failure.
pub fn answer<T>(
    op: Op,
    result: Result<Vec<u8>, CallError>,
    decode: impl FnOnce(&[u8]) -> serde_json::Result<T>,
) -> Answer<T> {
    match result {
        Ok(bytes) => match decode(&bytes) {
            Ok(value) => Answer::Read(value),
            Err(error) => {
                log_line!("projects: {} reply: {error}", op.name());
                Answer::Failed
            }
        },
        Err(CallError::Module(refusal)) if super::super::not_offered(&refusal.code) => {
            log_line!(
                "projects: {}: not offered yet ({})",
                op.name(),
                refusal.code
            );
            Answer::NotYet
        }
        Err(error) => {
            log_line!("projects: {}: {error}", op.name());
            Answer::Failed
        }
    }
}

/// One kind of project, named by its domain package (`@scope/name`).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Kind {
    pub domain: String,
    /// A kind only an installed pack names has no default pack, and its row
    /// leaves the member out.
    #[serde(default)]
    pub default_pack: Option<PackName>,
    /// Where the kind came from: the signed defaults, an installed pack, or
    /// both. Not drawn; kept for the log.
    pub sources: Vec<String>,
    /// The kind's name from the signed defaults list; a kind the list
    /// doesn't describe leaves it out.
    #[serde(default)]
    title: Option<String>,
    /// What the kind is for, from the same list; left out like the title.
    #[serde(default)]
    summary: Option<String>,
}

impl Kind {
    /// The kind's title, when it has one of the 1 to 40 bytes the list
    /// allows; one outside that is left unused rather than drawn cut.
    pub fn title(&self) -> Option<&str> {
        self.title
            .as_deref()
            .filter(|title| (1..=40).contains(&title.trim().len()))
    }

    /// What the kind is for, when it has one of the 1 to 160 bytes the list
    /// allows.
    pub fn summary(&self) -> Option<&str> {
        self.summary
            .as_deref()
            .filter(|summary| (1..=160).contains(&summary.trim().len()))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct PackName {
    pub name: String,
}

#[derive(Deserialize)]
struct Kinds {
    kinds: Vec<Value>,
}

/// The kinds, row by row: a row the app can't read is left out and logged,
/// and the others stay.
pub fn kinds_reply(bytes: &[u8]) -> serde_json::Result<Vec<Kind>> {
    let rows = decode::<Kinds>(bytes)?.kinds;
    Ok(rows
        .into_iter()
        .filter_map(|row| {
            serde_json::from_value(row)
                .inspect_err(|error| log_line!("project.kinds row: {error}"))
                .ok()
        })
        .collect())
}

/// `project.get_domain` answers with the same members as the project
/// context's domain: the project's id and its domain, `null` when it has
/// none.
pub fn domain_reply(bytes: &[u8]) -> serde_json::Result<Domain> {
    decode(bytes)
}

/// A catalog package this computer has recorded, with what uses it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Installed {
    pub kind: String,
    pub name: String,
    pub version: String,
    /// The display title of this exact installed version. Missing, null or
    /// invalid titles default to `None`, even if another version has a title.
    #[serde(default, deserialize_with = "crate::wire::catalog_title::optional")]
    pub title: Option<String>,
    #[serde(flatten)]
    pub origin: Origin,
    pub used_by: UsedBy,
    /// What the signed manifest of exactly this version says about a
    /// memory pack. Entorhinal includes it only when it holds and verified
    /// that manifest; a member that is malformed is read as absent, and the
    /// row itself is kept either way.
    #[serde(default, deserialize_with = "memory_profile")]
    pub memory_profile: Option<MemoryProfile>,
    #[serde(flatten)]
    pub selection: Selection,
    #[serde(flatten)]
    pub local: Local,
}

/// A fleet pin can be a direct selection, a dependency, or both. These
/// facts belong to this exact version and must not be inferred from usage.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Selection {
    /// Only packages chosen directly carry the marker. Without either
    /// marker, a pinned package's place in the graph isn't known yet.
    #[serde(default, deserialize_with = "supplied")]
    pub selected: Option<bool>,
    /// Direct parents only, absent when there are none or this computer
    /// doesn't yet have the dependency graph for the current selection.
    #[serde(default, deserialize_with = "supplied")]
    pub required_by: Option<Vec<String>>,
    /// Only a release needing approval on this computer carries the marker.
    #[serde(default, deserialize_with = "supplied")]
    pub approval_here: Option<ApprovalHere>,
}

/// The service omits these fields rather than sending null.
pub(super) fn supplied<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    de: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(de).map(Some)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalHere {
    Needed,
}

/// A memory pack's own description from its verified manifest.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct MemoryProfile {
    pub role: Role,
    /// The kinds of project (domain packages) the pack is made for.
    pub serves: Vec<String>,
    /// The kinds the pack declares itself the default for. Only the kind's
    /// signed defaults list makes a pack a kind's default; this is the
    /// pack's own claim.
    pub default_for: Vec<String>,
    pub summary: String,
}

/// Which memory a pack is for. Only a project pack can be a project's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Project,
    Base,
    Agent,
}

/// Reads `memory_profile`, leaving it out when any part of it doesn't read,
/// so one bad member never costs the package its row.
fn memory_profile<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<MemoryProfile>, D::Error> {
    let value = Value::deserialize(deserializer)?;
    if value.is_null() {
        return Ok(None);
    }
    Ok(serde_json::from_value(value)
        .inspect_err(|error| log_line!("catalog.installed memory_profile: {error}"))
        .ok())
}

/// A fleet selection and what this computer has ready can be two different
/// versions. Only the selected row may be updated or removed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Local {
    /// Older replies recorded the install without reporting readiness.
    Recorded,
    Selected(Readiness),
    /// Still in use locally after replacement or removal from the fleet.
    Previous,
    /// A partial or contradictory report cannot identify a change target.
    Unclear,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Readiness {
    Active,
    Waiting,
    Skipped,
    Unknown,
}

impl<'de> Deserialize<'de> for Local {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // Read the pair together. A missing pair is an older install record;
        // a null, partial or malformed pair is not.
        let fields = Value::deserialize(deserializer)?;
        Ok(match (fields.get("pinned"), fields.get("here")) {
            (None, None) => Self::Recorded,
            (Some(Value::Bool(false)), Some(Value::String(here))) if here == "active" => {
                Self::Previous
            }
            (Some(Value::Bool(true)), Some(Value::String(here))) => {
                Self::Selected(match here.as_str() {
                    "active" => Readiness::Active,
                    "waiting" => Readiness::Waiting,
                    "skipped" => Readiness::Skipped,
                    _ => Readiness::Unknown,
                })
            }
            _ => Self::Unclear,
        })
    }
}

/// Where an installed version comes from. A signed catalog package names its
/// publisher. A skill pinned straight from GitHub (named
/// `github:<owner>/<repo>#<skill>`, its `version` the full commit) names its
/// source on the row instead, since no publisher key signs it. Any other row
/// without a publisher can't be read: it is left out, which keeps the list
/// incomplete, so nothing can be installed or updated against it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum Origin {
    Catalog { publisher: Publisher },
    Github(GithubSkill),
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct GithubSkill {
    pub source: GithubSource,
    pub repository: String,
    pub skill: String,
    pub content_sha256: String,
}

/// Only the word `github`: a row naming any other source isn't a GitHub pin.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GithubSource {
    Github,
}

impl Installed {
    /// Only a signed package can be CortexKit's own; a GitHub pin never is.
    pub fn first_party(&self) -> bool {
        matches!(&self.origin, Origin::Catalog { publisher } if publisher.first_party())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Publisher {
    pub scope: String,
    /// Present only when Entorhinal holds CortexKit's certification for this
    /// exact package; absent means the package is not CortexKit's own.
    #[serde(default)]
    first_party: Option<bool>,
}

impl Publisher {
    pub fn first_party(&self) -> bool {
        self.first_party == Some(true)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct UsedBy {
    pub agents: Vec<String>,
    pub projects: Vec<String>,
    /// The computers that use the package as a whole (a base memory pack,
    /// say), by id. An Entorhinal from before the fleet's one install leaves
    /// the member out.
    #[serde(default)]
    pub computer: Vec<String>,
}

#[derive(Deserialize)]
struct Packages {
    packages: Vec<Value>,
}

/// The recorded packages, row by row, as [`kinds_reply`] reads its rows.
pub fn installed_reply(bytes: &[u8]) -> serde_json::Result<Vec<Installed>> {
    let rows = decode::<Packages>(bytes)?.packages;
    Ok(rows.into_iter().filter_map(installed_row).collect())
}

pub(super) fn installed_row(row: Value) -> Option<Installed> {
    let row: Installed = serde_json::from_value(row)
        .inspect_err(|error| log_line!("catalog.installed row: {error}"))
        .ok()?;
    // Only skills can be pinned directly from GitHub.
    if matches!(row.origin, Origin::Github(_)) && row.kind != "skill" {
        log_line!(
            "catalog.installed row: {} comes from GitHub as a {}, not a skill",
            row.name,
            row.kind
        );
        return None;
    }
    Some(row)
}

#[cfg(test)]
mod tests;
