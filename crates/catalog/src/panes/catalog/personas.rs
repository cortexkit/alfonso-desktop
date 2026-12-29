//! The order of the Personas page. Headings are not selectable rows.

use std::collections::BTreeMap;

use super::{Pick, publisher};
use crate::wire::cloud_catalog::browse::Package;
use crate::wire::persona_authoring::private::ListRow;

pub const MORE: &str = "More…";

pub struct Group {
    pub heading: String,
    pub rows: Vec<Pick>,
}

pub fn groups(private: &[&ListRow], packages: &[&Package]) -> Vec<Group> {
    let mut groups = Vec::new();
    if !private.is_empty() {
        let mut private = private.to_vec();
        private.sort_by_cached_key(|row| row.title().to_lowercase());
        groups.push(Group {
            heading: "Yours".into(),
            rows: private
                .iter()
                .map(|row| Pick::Private(row.slot().clone()))
                .collect(),
        });
    }
    let (ours, others): (Vec<_>, Vec<_>) =
        packages.iter().copied().partition(|row| row.first_party);
    if !ours.is_empty() {
        groups.push(group("From CortexKit".into(), ours));
    }
    let mut publishers: BTreeMap<String, Vec<&Package>> = BTreeMap::new();
    for package in others {
        publishers
            .entry(publisher(package))
            .or_default()
            .push(package);
    }
    groups.extend(publishers.into_iter().map(|(name, rows)| group(name, rows)));
    groups
}

fn group(heading: String, mut packages: Vec<&Package>) -> Group {
    packages.sort_by_cached_key(|row| row.title.as_deref().unwrap_or(&row.name).to_lowercase());
    Group {
        heading,
        rows: packages
            .iter()
            .map(|row| Pick::Package(row.name.clone()))
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn personas_group_cortexkit_before_other_publishers_and_omit_empty_groups() {
        let rows = [
            ("@alpha/persona-helper", "Helper", false),
            ("@cortexkit/persona-reviewer", "Reviewer", true),
            ("@zulu/persona-helper", "Helper", false),
            ("@cortexkit/persona-assistant", "Assistant", true),
        ]
        .map(|(name, title, first_party)| {
            json!({
                "name": name, "title": title, "first_party": first_party, "kind": "persona",
                "latest_version":"1.0.0", "published_at":"2026-12-10T09:00:00Z", "summary":""
            })
        });
        let page = json!({"schema":"ck-catalog-browse/v1", "next_cursor":null, "packages":rows});
        let packages =
            crate::wire::cloud_catalog::browse::decode(&serde_json::to_vec(&page).unwrap())
                .unwrap()
                .packages;
        let groups = groups(&[], &packages.iter().collect::<Vec<_>>());
        assert_eq!(
            groups
                .iter()
                .map(|one| one.heading.as_str())
                .collect::<Vec<_>>(),
            ["From CortexKit", "@alpha", "@zulu"]
        );
        assert_eq!(
            groups[0].rows,
            [
                Pick::Package("@cortexkit/persona-assistant".into()),
                Pick::Package("@cortexkit/persona-reviewer".into())
            ]
        );
    }
}
