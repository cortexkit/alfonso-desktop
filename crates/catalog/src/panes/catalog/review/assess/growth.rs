//! Describe the service's comparison, never infer a permission from script text.
//! A change we cannot explain blocks the update: nobody can allow what they
//! aren't told.

use super::AccessLine;
use crate::wire::projects::review::{FlowUpdate, Growth};
use std::collections::HashSet;

const UNKNOWN: &str = "This automation requests additional access that Alfonso can’t describe.";

/// What stands there when the service has no words for a change of a template.
pub(in crate::panes::catalog::review) const TEMPLATE_CHANGED: &str =
    "The automation template changed.";

/// A line for each change, and whether every one could be said.
pub(super) fn describe(update: &FlowUpdate, together: bool) -> (Vec<AccessLine>, bool) {
    let mut seen = HashSet::new();
    let mut lines = Vec::new();
    let mut all = true;
    for row in update.access.iter().flat_map(|access| &access.growth) {
        let own_words = (together || row.kind == "template_changed").then_some(&row.text);
        if seen.insert((&row.kind, &row.item, own_words)) {
            let line = described(row).or_else(|| {
                line(&row.kind, &row.item, together).map(|words| AccessLine { words, exact: None })
            });
            all &= line.is_some();
            lines.push(line.unwrap_or_else(|| AccessLine {
                words: UNKNOWN.into(),
                exact: None,
            }));
        }
    }
    (lines, all)
}

/// A new thing about an operation in the words of its own service, with the
/// operation's exact name, as those words are its publisher's.
fn described(row: &Growth) -> Option<AccessLine> {
    let text = row.text.as_deref()?.trim();
    let clean = |words: &str| {
        !words
            .chars()
            .any(|c| c.is_control() || crate::code_text::is_invisible(c))
    };
    if !clean(text) || !clean(&row.item) {
        return None;
    }
    // The lines beside it are whole sentences. A text cut short ends in "…".
    let end = if text.ends_with(char::is_alphanumeric) {
        "."
    } else {
        ""
    };
    let words = match row.kind.as_str() {
        "op_added" => format!("New: {text}{end}"),
        "op_mutate" => format!("Can now change data with this: {text}{end}"),
        "op_model_spend" => format!("Can spend money on model calls with this: {text}{end}"),
        "delegate_added" => format!("Can do this on behalf of another Fonso: {text}{end}"),
        "template_changed" => format!("{text}{end}"),
        _ => return None,
    };
    Some(AccessLine {
        words,
        // Which part of the template changed is the service's own name for it,
        // and its sentence says it already.
        exact: (row.kind != "template_changed").then(|| row.item.clone()),
    })
}

/// An operation as a person can place it: whose it is, then its name.
fn operation(item: &str) -> String {
    item.split_once('.')
        .and_then(|(module, name)| Some((crate::module_names::plain(module)?, name)))
        .map_or_else(
            || item.to_owned(),
            |(module, name)| format!("{module}: {}", name.replace('_', " ")),
        )
}

fn recipient(item: &str) -> &str {
    match item {
        "$self" => "the Fonso running this automation",
        "$audience" => "the Fonsos in its audience",
        _ => item,
    }
}

fn line(kind: &str, item: &str, together: bool) -> Option<String> {
    if item
        .chars()
        .any(|c| c.is_control() || crate::code_text::is_invisible(c))
    {
        return None;
    }
    Some(match (kind, item) {
        ("op_added", _) => format!("Can use a new operation of {}", operation(item)),
        ("op_mutate", _) => format!("Can now change data with {}", operation(item)),
        ("op_model_spend", "model_cost_usd") => "Can spend money on model calls.".into(),
        ("op_model_spend", _) => {
            format!("Can spend money on model calls with {}", operation(item))
        }
        ("delegate_added", _) => {
            format!("Can use {} on behalf of another Fonso.", operation(item))
        }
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
        ("break_through", _) => format!("Can wake {} during quiet hours.", recipient(item)),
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
        ("template_changed", _) if together => TEMPLATE_CHANGED.into(),
        ("template_changed", "params") => "The template settings changed.".into(),
        ("template_changed", "template") => TEMPLATE_CHANGED.into(),
        _ => return None,
    })
}
