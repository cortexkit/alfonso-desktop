//! Names for a set of computers, as reported by a single source. The set
//! includes this computer when checking for another one with the same name.

use std::collections::BTreeMap;

/// A paired computer with no name or a shared name gets enough of its
/// machine id to tell it apart. Callers supply validated hexadecimal ids.
pub fn peers<'a>(
    here: Option<&str>,
    here_name: Option<&str>,
    others: impl Iterator<Item = (&'a str, Option<&'a str>)>,
) -> BTreeMap<String, String> {
    let clean = |name: &'a str| (!name.trim().is_empty()).then(|| name.trim());
    let others: Vec<_> = others
        .map(|(id, name)| (id, name.and_then(clean)))
        .collect();
    let mut counts = BTreeMap::new();
    for name in here_name
        .into_iter()
        .chain(others.iter().filter_map(|(_, name)| *name))
    {
        *counts.entry(name.trim().to_lowercase()).or_insert(0) += 1;
    }
    let ids: Vec<_> = here
        .into_iter()
        .chain(others.iter().map(|(id, _)| *id))
        .collect();
    others
        .into_iter()
        .map(|(id, name)| {
            let label = match name {
                Some(name) if counts[&name.to_lowercase()] == 1 => name.to_owned(),
                name => format!(
                    "{} · {}",
                    name.unwrap_or("Another computer"),
                    short_id(id, &ids)
                ),
            };
            (id.to_owned(), label)
        })
        .collect()
}

/// The shortest start of `machine`, at least 8 digits, that no other id
/// in `ids` starts with.
pub(crate) fn short_id<'m>(machine: &'m str, ids: &[&str]) -> &'m str {
    let len = (8..machine.len())
        .find(|&len| {
            ids.iter()
                .all(|other| *other == machine || !other.starts_with(&machine[..len]))
        })
        .unwrap_or(machine.len());
    &machine[..len]
}
