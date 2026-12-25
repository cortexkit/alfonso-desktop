//! Entorhinal's answer to "what would changing this project's memory pack do":
//! how many of the project's memories the new pack has no category for, and,
//! for a clear, which pack the project would fall back to.

use serde::Deserialize;
use serde_json::json;

use super::{Op, Pack, Request, decode};

/// A preview of setting `target` (name and version), or of clearing the
/// project's own pack when `target` is `None`.
pub fn pack_change_preview(project_id: &str, target: Option<&Pack>) -> Request {
    let mut params = json!({"project_id": project_id});
    if let Some(pack) = target {
        params["name"] = json!(pack.name);
        params["version"] = json!(pack.version);
    }
    Request::new(Op::ProjectPackChangePreview, params)
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct PackChangePreview {
    pub project_id: String,
    // A project with no pack of its own is written as null; an older reply
    // may leave the member out, which says the same.
    #[serde(default)]
    pub current_pack: Option<Pack>,
    // A clear has no target, and Entorhinal writes it as null.
    #[serde(default)]
    pub target_pack: Option<Pack>,
    // Present only when Magic Context counted; `count_unavailable` says why
    // it didn't otherwise.
    #[serde(default)]
    pub affected: Option<u64>,
    // Present only when Magic Context didn't count.
    #[serde(default)]
    pub count_unavailable: Option<CountUnavailable>,
    // Only a clear that Magic Context counted names the pack the project
    // falls back to; a set preview, or an uncounted clear, has no member.
    #[serde(default)]
    pub default: Option<Fallback>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct CountUnavailable {
    // Kept as text for the log; no reason changes what the place shows.
    pub reason: String,
}

/// The pack a project with no pack of its own uses.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Fallback {
    Chosen {
        name: String,
        version: String,
        // Which rule chose the pack; a reply without it is read as the
        // domain's default.
        #[serde(default)]
        selected_by: SelectedBy,
    },
    /// The project's domain has no default pack.
    Unresolved,
    /// The project's domain has more than one default pack.
    Conflict {
        // The names are only logged, so a reply without them still says
        // that there is no one default.
        #[serde(default)]
        candidates: Vec<String>,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SelectedBy {
    #[default]
    DomainDefault,
    /// The pack bundled with Magic Context, used by a project with no domain.
    BundledDefault,
    #[serde(other)]
    Unknown,
}

pub fn pack_change(bytes: &[u8]) -> serde_json::Result<PackChangePreview> {
    let reply: PackChangePreview = decode(bytes)?;
    if let Some(missing) = &reply.count_unavailable {
        log_line!(
            "project.pack_change_preview: no count for {}: {}",
            reply.project_id,
            missing.reason
        );
    }
    if let Some(Fallback::Conflict { candidates }) = &reply.default {
        log_line!(
            "project.pack_change_preview: {} has several default packs: {}",
            reply.project_id,
            candidates.join(", ")
        );
    }
    Ok(reply)
}
