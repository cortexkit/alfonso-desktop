//! Describe the service's comparison, never infer a permission from script text.
//! Even a change we cannot explain blocks the update.

use crate::wire::projects::review::FlowUpdate;
use std::collections::HashSet;

const UNKNOWN: &str = "This flow requests additional access that Alfonso can’t describe.";

pub(super) fn describe(update: &FlowUpdate) -> String {
    let mut seen = HashSet::new();
    let mut lines = Vec::new();
    for row in update.access.iter().flat_map(|access| &access.growth) {
        if seen.insert((&row.kind, &row.item)) {
            lines.push(line(&row.kind, &row.item).unwrap_or_else(|| UNKNOWN.into()));
        }
    }
    lines.join("\n")
}

fn recipient(item: &str) -> &str {
    match item {
        "$self" => "the Fonso running this flow",
        "$audience" => "the Fonsos in its audience",
        _ => item,
    }
}

fn line(kind: &str, item: &str) -> Option<String> {
    if item
        .chars()
        .any(|c| c.is_control() || crate::code_text::is_invisible(c))
    {
        return None;
    }
    Some(match (kind, item) {
        ("op_added", _) => format!("Can use a new operation: {item}"),
        ("op_mutate", _) => format!("Can now change data with {item}"),
        ("op_model_spend", "model_cost_usd") => "Can spend money on model calls.".into(),
        ("op_model_spend", _) => format!("Can spend money on model calls with {item}"),
        ("delegate_added", _) => format!("Can use {item} on behalf of another Fonso."),
        ("target_added", "board") => "Can act on additional boards.".into(),
        ("target_added", "board_read") => "Can read additional boards.".into(),
        ("target_added", "status") => "Can check the status of additional Fonsos.".into(),
        ("max_targets_higher", _) => format!(
            "Can now act on up to {} Fonsos per run.",
            item.parse::<u64>().ok()?
        ),
        ("audience_wider", "agent") => "Can reach a different Fonso.".into(),
        ("audience_wider", "workspace") => "Can reach Fonsos in a new workspace.".into(),
        ("audience_wider", "global") => "Can reach Fonsos across all workspaces.".into(),
        ("sink_added", "digest") => "Can send summaries to an additional recipient.".into(),
        ("sink_added", "room") => "Can post in an additional room.".into(),
        ("sink_added", "wait") => "Can end waits on a board.".into(),
        ("digest_louder", "wake") => "Can wake a Fonso to deliver a summary.".into(),
        ("digest_louder", "piggyback") => {
            "Can include a summary with another message without waking the Fonso.".into()
        }
        ("digest_louder", "silent") => "Can store a summary silently.".into(),
        ("notice_sink_added", "notice") => "Can send notices to the owner.".into(),
        ("notice_louder", "attention") => "Can mark notices as needing attention.".into(),
        ("break_through", _) => format!("Can wake {} during Do not disturb.", recipient(item)),
        ("room_mentions_added", _) => format!("Can mention additional Fonsos in {item}."),
        ("facts_added", "facts") => "Can read facts about Fonsos.".into(),
        ("facts_target_added", _) => format!("Can read facts about {}.", recipient(item)),
        ("facts_text", "text") => "Can read the private text of facts.".into(),
        ("claims_added", _) => {
            #[derive(serde::Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Claim {
                agent: String,
                source_kind: String,
            }
            let claim: Claim = serde_json::from_str(item).ok()?;
            if [&claim.agent, &claim.source_kind].iter().any(|word| {
                !super::visible(word)
                    || word
                        .chars()
                        .any(|c| c.is_control() || crate::code_text::is_invisible(c))
            }) {
                return None;
            }
            format!(
                "Requests a claim for {} for {}. Agent Coordination does not act on this claim.",
                claim.source_kind,
                recipient(&claim.agent)
            )
        }
        ("root_added", _) => format!("Can access an additional folder: {item}"),
        ("root_wider", _) => format!("Has more access to this folder: {item}"),
        ("root_write", _) => format!("Can now write to this folder: {item}"),
        ("web_host_added", _) => format!("Can contact another site: {item}"),
        ("web_method_added", _) => {
            let (host, method) = item.split_once(' ')?;
            if host.is_empty() || method.is_empty() || method.contains(' ') {
                return None;
            }
            format!("Can now use {method} on {host}")
        }
        // The item contains a serialized credential target, not a key name.
        ("secret_added", _) => "Can use an additional key.".into(),
        ("secret_changed", _) => "Can use a key for more types of requests.".into(),
        ("private_provider_added", _) => {
            format!("Can send private content to another model provider: {item}")
        }
        ("spend_cap_higher", "removed") => "A model spending limit was removed.".into(),
        ("spend_cap_higher", "per_run") => "Can spend more on model calls per run.".into(),
        ("spend_cap_higher", "usd") => "Can spend more on model calls.".into(),
        ("spend_cap_higher", "window") => "Can spend the allowed amount again sooner.".into(),
        ("event_trigger_added", _) => format!("Can start when {item} reports an event."),
        ("template_changed", "params") => "The template settings changed.".into(),
        ("template_changed", "template") => "The flow template changed.".into(),
        _ => return None,
    })
}
