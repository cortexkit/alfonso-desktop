//! The one read-only line about the chat programs on a paired computer.

use crate::panes::harness_install;
use crate::wire::harness_programs::{
    ANTIGRAVITY, CLAUDE_CODE, OPENCODE, PI, Program, ReasonCode, State,
};

pub const LABEL: &str = "Chat programs";
pub const READING: &str = "Reading…";

pub fn update(computer: &str) -> String {
    format!("Update CortexKit on {computer} to see them.")
}

pub fn empty(computer: &str) -> String {
    format!("None yet. Add one on {computer}.")
}

pub struct Item {
    pub label: String,
    pub tip: Option<String>,
    pub warns: bool,
}

pub fn items(rows: &[Program], computer: &str) -> Vec<Item> {
    let order = [CLAUDE_CODE, ANTIGRAVITY, OPENCODE, PI];
    let mut items: Vec<_> = order
        .iter()
        .filter_map(|&id| {
            let row = rows.iter().find(|row| row.harness == id)?;
            let name = harness_install::name(id)?;
            let warns =
                row.state == State::Failed && row.reason_code == Some(ReasonCode::DoesntStart);
            if !warns
                && !matches!(row.state, State::Ready | State::NeedsUpdate)
                && !row.own_unused()
            {
                return None;
            }
            let version = row
                .version
                .as_ref()
                .map(|version| format!("{name} {version}"));
            let (label, tip) = if warns {
                let mut tip: Vec<_> = version.into_iter().collect();
                tip.extend(
                    row.reason
                        .clone()
                        .filter(|reason| !reason.trim().is_empty()),
                );
                tip.push(format!("Repair it on {computer}."));
                (format!("{name} doesn’t start"), Some(tip.join("\n")))
            } else {
                (name.into(), version)
            };
            Some(Item { label, tip, warns })
        })
        .collect();
    items.sort_by_key(|item| item.warns);
    items
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::harness_programs::status;

    #[test]
    fn computers_programs_use_the_apps_order_except_the_one_that_cannot_start() {
        let mut rows = status(include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/thalamus-harness-status-computer-v1.1-pretag/status.reply.json"
        )))
        .unwrap();
        rows.extend(
            status(br#"{"result":{"harnesses":[{"harness":"other","state":"ready"}]}}"#).unwrap(),
        );
        let opencode = rows.iter_mut().find(|row| row.harness == OPENCODE).unwrap();
        opencode.state = State::Ready;
        opencode.version = Some("1.6".into());
        rows.reverse();
        let line = items(&rows, "Laptop");
        assert_eq!(
            line.iter()
                .map(|item| item.label.as_str())
                .collect::<Vec<_>>(),
            ["Claude Code", "OpenCode 2", "Antigravity doesn’t start"]
        );
        assert_eq!(line[0].tip.as_deref(), Some("Claude Code 2.1.401"));
        assert_eq!(line[1].tip.as_deref(), Some("OpenCode 2 1.6"));
        assert!(!line[0].warns && !line[1].warns && line[2].warns);
        let tip = line[2].tip.as_deref().unwrap();
        assert!(tip.contains("exit status: 4"));
        assert!(tip.ends_with("Repair it on Laptop."));
    }
}
