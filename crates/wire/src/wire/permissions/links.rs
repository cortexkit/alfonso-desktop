//! A row may end when another permission is revoked. Resolve that relationship
//! before combining computers or filtering the list. A stale copy from a
//! provider that is down is one answer of its own, never joined to a live one.

use super::{Effect, Grant, Identity};
use serde_json::Value;
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dependent {
    pub id: String,
    pub identity: Option<Identity>,
    pub subject: String,
    pub scope: String,
}

/// Older services forward unverified links. Compare the complete holder
/// objects before decoding loses fields such as labels. Even a skipped
/// row can make its id ambiguous. Preserve provider order for the review.
pub(super) fn within(
    values: &[Value],
    mut read: impl FnMut(&Value) -> Option<usize>,
) -> Vec<(usize, usize)> {
    let mut ids = HashMap::new();
    for row in values {
        let at = read(row);
        if let Some(id) = row
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
        {
            ids.entry(id)
                .and_modify(|entry| *entry = None)
                .or_insert(at.map(|index| (index, row)));
        }
    }
    values
        .iter()
        .filter_map(|row| {
            let parent = row.get("ends_with_row")?.as_str()?;
            let (at, main) = ids.get(parent).copied().flatten()?;
            let (index, _) = ids.get(row.get("id")?.as_str()?).copied().flatten()?;
            let holder = row.get("holder")?;
            (at != index
                && main.get("ends_with_row").is_none()
                && holder.get("kind")?.is_string()
                && main.get("holder") == Some(holder))
            .then_some((index, at))
        })
        .collect()
}

pub(super) fn resolve(rows: &mut [Grant], pairs: Vec<(usize, usize)>) {
    let eligible =
        |grant: &Grant| grant.effect == Effect::Allow && !grant.aliased && !grant.flagged();
    for (index, at) in pairs {
        if !eligible(&rows[index]) || !eligible(&rows[at]) {
            continue;
        }
        rows[index].ends_with_row = Some(rows[at].id.clone());
        let row = &rows[index];
        let child = Dependent {
            id: row.id.clone(),
            identity: row.identity(),
            subject: row.subject.clone(),
            scope: row.scope.clone(),
        };
        rows[at].dependents.push(child);
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Inventory, InventoryRead, inventory};
    use serde_json::{Value, json};

    fn read(file: &str) -> Inventory {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/permissions-linked-rows-v1")
            .join(format!("{file}.json"));
        let data: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let (InventoryRead::Full(rows), errors) = inventory(&data["reply"]).unwrap() else {
            panic!("{file}")
        };
        assert!(errors.is_empty(), "{file}: {errors:?}");
        rows
    }

    #[test]
    fn the_live_and_last_read_lists_identify_the_same_three_effects() {
        for file in ["list-live", "list-last-read"] {
            let list = read(file);
            let main = list.shown().find(|row| row.id == "bot-wren").unwrap();
            assert_eq!(main.service.as_deref(), Some("forgehub"));
            assert_eq!(
                main.dependents
                    .iter()
                    .map(|r| r.id.as_str())
                    .collect::<Vec<_>>(),
                ["repo-alder", "repo-birch", "repo-cedar"]
            );
            assert_eq!(
                list.shown()
                    .filter(|row| row.ends_with_row.as_deref() == Some("bot-wren"))
                    .count(),
                3
            );
        }
    }

    #[test]
    fn an_absent_or_ambiguous_link_never_hides_a_row() {
        for (case, count) in [
            ("agent-filtered", 1),
            ("chain", 2),
            ("denial", 2),
            ("dependent-denial", 2),
            ("duplicate-id", 3),
            ("itself", 2),
            ("missing", 1),
            ("not-a-string", 2),
            ("other-holder", 2),
        ] {
            let list = read(&format!("link-{case}"));
            assert_eq!(list.shown().count(), count, "{case}");
            assert!(
                list.shown()
                    .all(|row| row.ends_with_row.is_none() && row.dependents.is_empty()),
                "{case}"
            );

            // Older services forward a provider's rows without removing
            // invalid links. Reapply the recording's agent_id filter so
            // the absent parent cannot be found in the unfiltered data.
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../fixtures/permissions-linked-rows-v1")
                .join(format!("link-{case}.json"));
            let mut data: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
            let mut rows = data["provider_rows"].take();
            if case == "agent-filtered" {
                rows.as_array_mut()
                    .unwrap()
                    .retain(|v| v["id"] == data["reply"]["modules"][0]["grants"][0]["id"]);
            }
            data["reply"]["modules"][0]["grants"] = rows;
            let (InventoryRead::Full(unfiltered), _) = inventory(&data["reply"]).unwrap() else {
                panic!("{case}")
            };
            assert_eq!(unfiltered.shown().count(), count, "{case}");
            assert!(
                unfiltered
                    .shown()
                    .all(|r| r.ends_with_row.is_none() && r.dependents.is_empty()),
                "raw {case}"
            );
        }
    }

    #[test]
    fn permission_relationships_use_one_provider_entry_and_the_whole_original_holder() {
        let main = json!({"id":"m","module":"area","holder":{"kind":"agent","agent_id":"example"}});
        let mut extra = main.clone();
        extra["id"] = "child".into();
        extra["ends_with_row"] = "m".into();
        let entry = |rows: Value| json!({"module":"area","status":"ok","grants":rows});
        let linked = |entries: Vec<Value>| {
            let (InventoryRead::Full(list), _) =
                inventory(&json!({"version":"1","modules":entries})).unwrap()
            else {
                panic!()
            };
            assert!(list.shown().count() >= 2);
            let parents = list.shown().map(|g| g.dependents.len()).sum::<usize>();
            assert_eq!(
                parents,
                list.shown().filter(|g| g.ends_with_row.is_some()).count()
            );
            parents
        };
        assert_eq!(linked(vec![entry(json!([main, extra]))]), 1);
        assert_eq!(linked(vec![entry(json!([main])), entry(json!([extra]))]), 0);
        let mut other = extra.clone();
        other["holder"]["workers"] = false.into();
        assert_eq!(linked(vec![entry(json!([main, other]))]), 0);
        let mut ambiguous = main.clone();
        ambiguous["ends_with_row"] = Value::Null;
        assert_eq!(linked(vec![entry(json!([ambiguous, extra]))]), 0);
        ambiguous = main.clone();
        ambiguous["module"] = "not-area".into();
        assert_eq!(linked(vec![entry(json!([main, extra, ambiguous]))]), 0);
        let mut absent = main;
        absent["holder"] = json!({});
        extra["holder"] = json!({});
        assert_eq!(linked(vec![entry(json!([absent, extra]))]), 0);
    }
}
