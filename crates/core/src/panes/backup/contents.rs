//! The complete list of a restore point's entries, folded by module.

use std::collections::BTreeMap;

use crate::wire::backup::{Entry, EntryKind, Place, Restore};

pub const TITLE: &str = "CortexKit’s data";
pub const DETAIL: &str = "Chats, memories, boards, keys and automations";

pub struct Part<'a> {
    id: &'a str,
    pub name: String,
    entries: Vec<&'a Entry>,
}

impl Part<'_> {
    pub fn size(&self) -> Option<u64> {
        sum(self.entries.iter().map(|entry| entry.size))
    }

    pub fn restore(&self, place: &Place, target: String) -> Option<Restore> {
        let mut paths: Vec<_> = self
            .entries
            .iter()
            .map(|entry| entry.entry.as_str())
            .collect();
        paths.sort_unstable();
        Restore::module_copy(place, self.id, paths, target)
    }
}

#[derive(Default)]
pub struct Contents<'a> {
    pub parts: Vec<Part<'a>>,
    pub other: Vec<&'a Entry>,
}

impl Contents<'_> {
    pub fn cortexkit_size(&self) -> Option<u64> {
        sum(self.parts.iter().map(Part::size))
    }
}

fn sum(mut sizes: impl Iterator<Item = Option<u64>>) -> Option<u64> {
    sizes.try_fold(0_u64, |total, size| total.checked_add(size?))
}

pub fn group(entries: &[Entry], name: impl Fn(&str) -> Option<String>) -> Contents<'_> {
    let mut groups = BTreeMap::<_, Part<'_>>::new();
    let mut other = Vec::new();
    for entry in entries {
        // Settings and projects are separate even if their prefixes are also
        // module names. Every other entry belongs to its first segment.
        if matches!(entry.kind, EntryKind::Repo | EntryKind::Settings) {
            other.push(entry);
        } else {
            let id = entry
                .entry
                .split_once('/')
                .map_or(entry.entry.as_str(), |(id, _)| id);
            groups
                .entry(id)
                .or_insert_with(|| Part {
                    id,
                    name: name(id).unwrap_or_else(|| id.to_owned()),
                    entries: Vec::new(),
                })
                .entries
                .push(entry);
        }
    }
    other.sort_by_key(|entry| entry.kind != EntryKind::Settings);
    let mut parts: Vec<_> = groups.into_values().collect();
    parts.sort_by(|left, right| left.name.cmp(&right.name));
    Contents { parts, other }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn backup_contents_groups_every_non_project_non_settings_entry_by_its_first_segment() {
        let entries: Vec<Entry> = serde_json::from_value(json!([
            {"entry": "repo/garden/docs", "kind": "repo", "size": 200},
            {"entry": "engram/settings", "kind": "settings", "size": 96},
            {"entry": "occipital/folder/a", "kind": "folder", "size": 29},
            {"entry": "new-module/not-a-db", "kind": "folder", "size": 27},
            {"entry": "occipital/db", "kind": "module_db", "size": 13}
        ]))
        .unwrap();
        let contents = group(&entries, |id| {
            crate::module_names::plain(id).map(str::to_owned)
        });
        assert_eq!(
            contents
                .parts
                .iter()
                .map(|part| part.name.as_str())
                .collect::<Vec<_>>(),
            ["Chat Views", "new-module"]
        );
        assert_eq!(
            contents
                .other
                .iter()
                .map(|entry| entry.entry.as_str())
                .collect::<Vec<_>>(),
            ["engram/settings", "repo/garden/docs"]
        );
        assert_eq!(contents.parts[0].size(), Some(42));
        assert_eq!(contents.cortexkit_size(), Some(69));

        let mut entries = entries;
        entries[4].size = None;
        assert_eq!(group(&entries, |_| None).cortexkit_size(), None);
    }
}
