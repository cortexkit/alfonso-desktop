use std::collections::HashMap;

use super::{EmailAccount, Grant, ScopeKind};
use crate::wire::connections::Overview;

/// A connection ID belongs to one computer. Count names over its whole
/// inventory, not just the permissions visible after filtering the list.
#[derive(Default)]
pub struct Connections<'a> {
    computer: Option<&'a str>,
    /// Nothing is said of a rule's connection.
    unsaid: bool,
    names: HashMap<&'a str, Option<&'a str>>,
    counts: HashMap<String, usize>,
}

impl<'a> Connections<'a> {
    /// For the rules of another computer, whose connections this one knows
    /// nothing of: naming each by its id would tell the person nothing.
    pub fn unsaid() -> Self {
        Self {
            unsaid: true,
            ..Self::default()
        }
    }

    pub fn from_overview(computer: &'a str, overview: &'a Overview) -> Self {
        let mut labels = Self::default();
        if !overview.connections_complete {
            return labels;
        }
        labels.computer = Some(computer);
        for connection in &overview.connections {
            let name = connection
                .name
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty() && !s.chars().any(char::is_control));
            if let Some(name) = name {
                *labels.counts.entry(name.to_lowercase()).or_default() += 1;
            }
            labels
                .names
                .entry(&connection.connection_id)
                .and_modify(|saved| *saved = None)
                .or_insert(name);
        }
        labels
    }

    pub fn label(&self, grant: &Grant) -> Option<String> {
        let Some(ScopeKind::Email(Some(scope))) =
            grant.scope_kind.as_ref().filter(|_| !self.unsaid)
        else {
            return None;
        };
        let EmailAccount::Gmail { connection_id, .. } = &scope.account else {
            return None;
        };
        let name = self
            .computer
            .filter(|id| *id == scope.computer)
            .and_then(|_| self.names.get(connection_id.as_str()).copied().flatten());
        let mut line = format!("Connection: {}", name.unwrap_or("Unknown connection"));
        if name.is_none_or(|name| self.counts.get(&name.to_lowercase()) != Some(&1)) {
            line.push_str("\nConnection ID: ");
            line.push_str(connection_id);
        }
        Some(line)
    }
}
