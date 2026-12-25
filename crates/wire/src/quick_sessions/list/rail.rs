use std::{cmp::Reverse, collections::BTreeMap};

use super::{ConsumerId, Row, RowKey, Sessions};

/// The first available label source. The fallback's fields can be formatted
/// by the caller without requiring a transcript read.
#[derive(Debug, PartialEq, Eq)]
pub enum RailLabel<'a> {
    /// The title from the latest-issued observation.
    Title(&'a str),
    /// The first message already supplied by the caller.
    FirstMessage(String),
    /// Fields for a label when no title or first message is available.
    Fallback {
        /// The exact folder of the session.
        folder: &'a str,
        /// The computer's display name.
        computer: &'a str,
        /// Creation time in Unix milliseconds.
        created_at_ms: u64,
    },
}

/// A visible session with its navigation key and resolved label source.
#[derive(Debug)]
pub struct RailRow<'a> {
    /// The address used for selection and navigation.
    pub key: RowKey,
    /// The row retained by its owner's store.
    pub row: &'a Row,
    /// Title, caller-supplied first message, or row fields, in that order.
    pub label: RailLabel<'a>,
}

impl Sessions {
    /// Merge the listed consumers' projections without duplicating rows. Sort
    /// by the later of creation and caller activity (newest first), then by
    /// owner and row ID. Both caller lookups use the exact navigation address.
    pub fn rail(
        &self,
        visible: &[ConsumerId],
        mut activity: impl FnMut(&RowKey) -> Option<u64>,
        mut first_message: impl FnMut(&RowKey) -> Option<String>,
    ) -> Vec<RailRow<'_>> {
        let mut unique = BTreeMap::new();
        for &id in visible {
            if let Some(consumer) = self.consumers.get(&id) {
                for row in self.projection(id) {
                    unique.insert(
                        RowKey {
                            owner: consumer.owner.clone(),
                            id: row.id.clone(),
                        },
                        row,
                    );
                }
            }
        }
        let mut rows: Vec<_> = unique
            .into_iter()
            .map(|(key, row)| {
                let latest = row
                    .created_at_ms
                    .max(activity(&key).unwrap_or(row.created_at_ms));
                (Reverse(latest), key, row)
            })
            .collect();
        rows.sort_unstable_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
        rows.into_iter()
            .map(|(_, key, row)| {
                let label = if let Some(title) = &row.title {
                    RailLabel::Title(title)
                } else if let Some(text) = first_message(&key) {
                    RailLabel::FirstMessage(text)
                } else {
                    RailLabel::Fallback {
                        folder: &row.folder,
                        computer: &row.computer.name,
                        created_at_ms: row.created_at_ms,
                    }
                };
                RailRow { key, row, label }
            })
            .collect()
    }
}
