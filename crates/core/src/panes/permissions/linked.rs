//! Keyboard navigation and drawing must keep the same order, including
//! when another computer also lists a permission with the same id.
use super::Grant;
use std::collections::{HashMap, HashSet};

/// Keep the entire linked set when any action matches. In particular a
/// search must not hide a consequence of removing a repository permission.
/// The source and module are part of the id, even for equal display names.
pub fn filter(
    rows: &mut Vec<super::elsewhere::Listed<'_>>,
    query: &str,
    computer: impl Fn(usize) -> String,
) {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return;
    }
    let matches = |value: &str| value.to_lowercase().contains(&query);
    let mut scoped = HashMap::new();
    fn key<'a>(one: &super::elsewhere::Listed<'a>) -> (usize, &'a str, &'a str) {
        (
            one.source,
            &one.grant.module,
            one.grant.ends_with_row.as_deref().unwrap_or(&one.grant.id),
        )
    }
    let mut found = HashSet::new();
    for row in rows.iter() {
        let grant = row.grant;
        let on = scoped
            .entry(row.source)
            .or_insert_with(|| matches(&computer(row.source)));
        if *on
            || matches(&grant.subject)
            || matches(&grant.scope)
            || matches(&grant.module)
            || grant.service.as_deref().is_some_and(matches)
            || grant.plugin.as_deref().is_some_and(matches)
            || grant.shared.as_ref().is_some_and(|shared| {
                shared.computers.iter().any(|c| {
                    super::computers::names_a_computer(c.name_source.as_deref())
                        && c.name.as_deref().is_some_and(matches)
                })
            })
        {
            found.insert(key(row));
        }
    }
    rows.retain(|row| found.contains(&key(row)));
}

/// Comparing every pair here made large lists expensive even before a
/// single card came into view. Each subject is now computed and counted once.
pub(super) fn repeated(subjects: &[String]) -> Vec<bool> {
    let mut counts = HashMap::new();
    for name in subjects {
        *counts.entry(name).or_insert(0usize) += 1;
    }
    subjects.iter().map(|name| counts[name] > 1).collect()
}

/// A dangerous permission brings its whole group forward. A link whose
/// main row was omitted during the merge remains a separate card.
pub(super) fn order<'a, T>(rows: &mut Vec<T>, grant: impl Fn(&T) -> (usize, &'a Grant)) {
    if !rows.iter().any(|row| grant(row).1.ends_with_row.is_some()) {
        rows.sort_by_key(|row| !grant(row).1.danger);
        return;
    }
    let mut parents = HashMap::new();
    let mut dangerous = Vec::with_capacity(rows.len());
    for (at, row) in rows.iter().enumerate() {
        let (source, one) = grant(row);
        if !one.dependents.is_empty() {
            parents.insert((source, one.module.as_str(), one.id.as_str()), at);
        }
        dangerous.push(one.danger);
    }
    let parent = |row: &T| {
        let (source, one) = grant(row);
        parents
            .get(&(source, one.module.as_str(), one.ends_with_row.as_deref()?))
            .copied()
    };
    for row in rows.iter() {
        if let Some(at) = parent(row) {
            dangerous[at] |= grant(row).1.danger;
        }
    }
    let mut groups: Vec<_> = rows
        .drain(..)
        .enumerate()
        .map(|(index, row)| {
            let main = parent(&row).unwrap_or(index);
            ((!dangerous[main], main, main != index), row)
        })
        .collect();
    groups.sort_by_key(|(key, _)| *key);
    rows.extend(groups.into_iter().map(|(_, row)| row));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::permissions::{InventoryRead, inventory};
    use serde_json::Value;

    #[test]
    fn an_action_search_keeps_the_whole_group_but_not_unrelated_permissions() {
        use super::super::{Workers, elsewhere::listed};
        let data: Value = serde_json::from_slice(include_bytes!(
            "../../../../../fixtures/permissions-linked-rows-v1/list-live.json"
        ))
        .unwrap();
        let mut state = crate::wire::permissions::Permissions::default();
        state.apply_read(inventory(&data["reply"]));
        for (query, count) in [
            ("", 5),
            ("  OPen issUES ", 4),
            ("Cedar", 4),
            ("forgehub", 4),
            ("Studio", 5),
            ("branches", 1),
            ("missing", 0),
        ] {
            let mut rows = listed(&state, &[], None, Workers::default());
            filter(&mut rows, query, |_| "Studio".into());
            assert_eq!(rows.len(), count, "{query}");
            if count == 4 {
                assert_eq!(rows[0].grant.id, "bot-wren");
            }
        }
    }

    #[test]
    fn a_search_can_never_attach_a_child_to_another_computers_grant() {
        let data: Value = serde_json::from_slice(include_bytes!(
            "../../../../../fixtures/permissions-linked-rows-v1/list-live.json"
        ))
        .unwrap();
        let (InventoryRead::Full(held), _) = inventory(&data["reply"]).unwrap() else {
            panic!()
        };
        let find = |id: &str| held.shown().find(|row| row.id == id).unwrap();
        let main = find("bot-wren");
        let child = find("repo-alder");
        let mut rows = vec![(0, child), (1, main), (0, main), (1, child)];
        order(&mut rows, |one| *one);
        assert_eq!(rows, [(1, main), (1, child), (0, main), (0, child)]);
        let mut rows = vec![(0, child), (1, main)];
        order(&mut rows, |one| *one);
        assert_eq!(rows, [(0, child), (1, main)]);
    }

    #[test]
    fn only_equal_titles_need_their_scope_to_tell_them_apart() {
        let mut subjects: Vec<_> = (0..370).map(|id| id.to_string()).collect();
        subjects[368] = "2".into();
        let flags = repeated(&subjects);
        assert_eq!(flags.iter().filter(|v| **v).count(), 2);
        assert!(flags[2] && flags[368]);
    }
}
