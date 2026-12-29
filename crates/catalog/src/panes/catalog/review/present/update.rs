//! The first page of one update. The full review, including the unchanged
//! packages and file comparisons, is available on Details.

use super::{Block, FleetChange, Noun, Reviewed};
use crate::panes::catalog::review::Access;

/// Keep every decision on Changes. In particular a warning or an access
/// comparison on an installed automation is not an unchanged row.
pub fn changes<'a>(shown: &'a Reviewed, noun: Noun) -> Vec<Block<'a>> {
    let root = &shown.opening().package;
    let assessment = shown.assessment();
    let mut result = Vec::new();
    let mut caption = None;
    for mut block in super::blocks(shown, super::Operation::Update, noun) {
        match &mut block {
            Block::Caption(_) => {
                caption = Some(block);
                continue;
            }
            Block::Lead(_) => continue,
            // The description of the persona and each of its skills belongs
            // with the complete contents. Do not hide other modules' reports.
            Block::Report(text)
                if noun == Noun::Persona
                    && assessment.parts.iter().any(|part| {
                        matches!(part, super::Part::Report { module_id, text: report, .. }
                    if module_id == "prefrontal" && report == text)
                    }) =>
            {
                caption = None;
                continue;
            }
            Block::Compare(package) if *package == root.as_str() => continue,
            Block::Package(row) => {
                let Some(package) = &row.package else {
                    continue;
                };
                if &package.package == root
                    || assessment
                        .line(&package.package)
                        .is_some_and(|p| p.change == Some(FleetChange::AlreadyInstalled))
                {
                    continue;
                }
            }
            Block::Flow(flow) => {
                // A caption counting every automation would overstate the
                // number of changes once the unchanged ones are omitted.
                caption = None;
                if flow.card.change == Some(FleetChange::AlreadyInstalled)
                    && flow.card.access.is_none()
                    && flow.warnings.is_empty()
                {
                    continue;
                }
                // The mandatory access box above already names this change.
                // Keep warnings, new automations and unchecked access here.
                if matches!(flow.card.change, Some(FleetChange::Updated { .. }))
                    && flow.warnings.is_empty()
                    && matches!(flow.card.access, Some(Access::Wider(_)))
                    && assessment
                        .new_access
                        .iter()
                        .any(|a| a.package == flow.card.package)
                {
                    continue;
                }
                flow.comparable &= &flow.card.package != root;
            }
            Block::Plugin(plugin) => plugin.comparable &= &plugin.card.package != root,
            Block::UsedBy { names, more: 0 } if names.is_empty() => {
                caption = None;
                continue;
            }
            _ => {}
        }
        result.extend(caption.take());
        result.push(block);
    }
    result
}

/// A Fonso may use a persona and its automation. Count it once, and only
/// count Fonsos when the complete list identifies everyone as a Fonso.
pub fn use_line<'a>(blocks: &[Block<'a>]) -> Option<(String, Vec<String>)> {
    let [.., Block::Caption(_), Block::UsedBy { names, more: 0 }] = blocks else {
        return None;
    };
    if names.is_empty() || names.iter().any(|n| n.kind != super::UserKind::Agent) {
        return None;
    }
    let mut seen = std::collections::BTreeSet::new();
    let users: Vec<_> = names
        .iter()
        .filter(|one| seen.insert(&one.id))
        .map(|one| one.id.clone())
        .collect();
    let line = match users.len() {
        1 => "Used by 1 Fonso".into(),
        n => format!("Used by {n} Fonsos"),
    };
    Some((line, users))
}
