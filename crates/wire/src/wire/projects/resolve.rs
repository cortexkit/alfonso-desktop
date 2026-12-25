use serde::Deserialize;
use serde_json::json;

use super::{Op, Request, decode};

/// Ask Entorhinal to resolve a path on its computer, not on the caller's.
pub fn resolve(canonical_root: &str) -> Request {
    Request::new(Op::ProjectResolve, json!({"canonicalRoot": canonical_root}))
}

/// Evidence supplied by the computer that resolved the path. Missing and
/// null fields both supply no evidence; paths retain that computer's spelling.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Resolution {
    pub project_id: Option<String>,
    pub gone: Option<bool>,
    pub canonical_root: Option<String>,
    pub via: Option<ResolveVia>,
    pub matched_root: Option<String>,
    pub source_root: Option<String>,
    pub worktree_of: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResolveVia {
    Root,
    Walk,
    Containment,
    Worktree,
    Implicit,
    #[serde(other)]
    Unknown,
}

pub fn resolution(bytes: &[u8]) -> serde_json::Result<Resolution> {
    decode(bytes)
}

#[cfg(test)]
mod tests;
