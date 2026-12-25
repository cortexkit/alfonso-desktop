//! Entorhinal's answer to "what would giving this project another kind do to
//! its memory pack", asked with `project.pack_change_preview` naming the
//! proposed kind in place of a pack. The request is its own: one that named
//! a kind and a pack together would be refused, and a pack's own preview
//! ([`super::pack_change_preview`]) never names a kind.

use serde_json::json;
use subc_client_rs::CallError;

use super::{Op, PackChangePreview, Request, pack_change};

/// A preview of giving project `project_id` the kind `domain`, or no kind
/// when `None`, which is sent as an explicit `null`. It names no pack and no
/// version.
pub fn kind_change_preview(project_id: &str, domain: Option<&str>) -> Request {
    Request::new(
        Op::ProjectPackChangePreview,
        json!({"project_id": project_id, "domain": domain}),
    )
}

/// What a kind preview answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KindPreviewReply {
    Read(Box<PackChangePreview>),
    /// Entorhinal refused a request that named only the project and the
    /// kind as having parameters it doesn't take: a build from before kind
    /// previews, which doesn't know `domain`.
    Unsupported,
    /// No answer the app can use: the call failed or wasn't answered,
    /// Entorhinal refused it for another reason, or its reply couldn't be
    /// read. The log says which.
    Failed,
}

/// Reads the answer to `request`. A refusal counts as [`KindPreviewReply::Unsupported`]
/// only for a request that names a kind and no pack: Entorhinal gives the
/// same refusal to a request naming both, and that says nothing about
/// whether it can preview a kind.
pub fn kind_preview_reply(
    request: &Request,
    result: Result<Vec<u8>, CallError>,
) -> KindPreviewReply {
    match result {
        Ok(bytes) => match pack_change(&bytes) {
            Ok(preview) => KindPreviewReply::Read(Box::new(preview)),
            Err(error) => {
                log_line!("project.pack_change_preview for a kind: reply: {error}");
                KindPreviewReply::Failed
            }
        },
        Err(CallError::Module(refusal))
            if refusal.code == "invalid_params" && names_only_a_kind(request) =>
        {
            log_line!(
                "project.pack_change_preview: this computer can't preview a kind yet ({})",
                refusal.message
            );
            KindPreviewReply::Unsupported
        }
        Err(error) => {
            log_line!("project.pack_change_preview for a kind: {error}");
            KindPreviewReply::Failed
        }
    }
}

/// Whether `request` previews a kind and nothing else: the project and the
/// kind, with no pack name or version beside them.
fn names_only_a_kind(request: &Request) -> bool {
    let params = request.params();
    request.op() == Op::ProjectPackChangePreview
        && params.get("project_id").is_some_and(|id| id.is_string())
        && params
            .get("domain")
            .is_some_and(|domain| domain.is_string() || domain.is_null())
        && params.as_object().is_some_and(|members| members.len() == 2)
}

#[cfg(test)]
mod tests;
