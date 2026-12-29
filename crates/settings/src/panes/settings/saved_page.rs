//! The stable names a window file gives a Settings page and an AI Model
//! Routing tab.
//!
//! The names in the file are words of their own, never the Rust variants'
//! debug names, so renaming a variant in code doesn't orphan saved windows.
//! A name a build doesn't know is read as absent rather than failing the
//! rest of the window record: the rest of what that window shows still loads.

use serde::Deserialize;

use super::Page;
use super::navigation::Tab;
use crate::wire::Op;

/// `page`'s name in the window file.
pub fn page_name(page: &Page) -> String {
    match page {
        Page::Appearance => "appearance".to_owned(),
        Page::Module(id) => format!("module:{id}"),
        Page::Values(id, path) => format!("values:{id}:{path}"),
        Page::Setup => "setup".to_owned(),
        Page::ComputerPermissions => "computer-permissions".to_owned(),
        Page::Updates => "updates".to_owned(),
        Page::Safety => "safety".to_owned(),
        Page::Approval => "approval".to_owned(),
        Page::Spending => "spending".to_owned(),
        Page::Check(id) => format!("check:{id}"),
        Page::Licenses => "licenses".to_owned(),
        Page::License { name, version } => format!("license:{name}:{version}"),
    }
}

/// The page `name` stands for, or None for a name this build doesn't know or
/// a malformed one.
pub fn page_from_name(name: &str) -> Option<Page> {
    match name {
        "appearance" => return Some(Page::Appearance),
        "safety" => return Some(Page::Safety),
        "setup" => return Some(Page::Setup),
        "computer-permissions" => return Some(Page::ComputerPermissions),
        "updates" => return Some(Page::Updates),
        "approval" => return Some(Page::Approval),
        "spending" => return Some(Page::Spending),
        "licenses" => return Some(Page::Licenses),
        _ => {}
    }
    if let Some(id) = name.strip_prefix("module:") {
        return (!id.is_empty()).then(|| Page::Module(id.to_owned()));
    }
    if let Some(rest) = name.strip_prefix("values:") {
        let (id, path) = rest.split_once(':')?;
        return (!id.is_empty() && !path.is_empty())
            .then(|| Page::Values(id.to_owned(), path.to_owned()));
    }
    if let Some(id) = name.strip_prefix("check:") {
        return (!id.is_empty()).then(|| Page::Check(id.to_owned()));
    }
    if let Some(rest) = name.strip_prefix("license:") {
        // A version never holds a colon; a project's name may.
        let (name, version) = rest.rsplit_once(':')?;
        return (!name.is_empty() && !version.is_empty()).then(|| Page::License {
            name: name.to_owned(),
            version: version.to_owned(),
        });
    }
    None
}

/// Whether `page` is AI Model Routing's own page, whose tab a record keeps
/// beside `settings_page`.
pub fn keeps_tab(page: &Page) -> bool {
    matches!(page, Page::Module(id) if id == Op::RoutingSettingsPage.module())
}

/// `tab`'s name in the window file.
pub fn tab_name(tab: Tab) -> &'static str {
    match tab {
        Tab::Tasks => "tasks",
        Tab::Models => "models",
        Tab::Plans => "plans",
        Tab::Simulation => "simulation",
        Tab::Advanced => "advanced",
    }
}

/// The tab `name` stands for, or None for a name this build doesn't know.
pub fn tab_from_name(name: &str) -> Option<Tab> {
    match name {
        "tasks" => Some(Tab::Tasks),
        "models" => Some(Tab::Models),
        "plans" => Some(Tab::Plans),
        "simulation" => Some(Tab::Simulation),
        "advanced" => Some(Tab::Advanced),
        _ => None,
    }
}

/// Serde writer for a window record's `settings_page`.
pub fn serialize_page<S: serde::Serializer>(
    page: &Option<Page>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    match page {
        Some(page) => serializer.serialize_str(&page_name(page)),
        None => serializer.serialize_none(),
    }
}

/// Serde reader for `settings_page`: a value that isn't a known page's name
/// counts as absent and never fails the record.
pub fn deserialize_page<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Page>, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(value.as_str().and_then(page_from_name))
}

/// Serde writer for a record's `settings_tab`.
pub fn serialize_tab<S: serde::Serializer>(
    tab: &Option<Tab>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    match tab {
        Some(tab) => serializer.serialize_str(tab_name(*tab)),
        None => serializer.serialize_none(),
    }
}

/// Serde reader for `settings_tab`, absent for an unknown name or non-string.
pub fn deserialize_tab<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Tab>, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(value.as_str().and_then(tab_from_name))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn every_page() -> Vec<Page> {
        vec![
            Page::Appearance,
            Page::Module("magic-context".into()),
            Page::Values("aft".into(), "/providers/anthropic/models".into()),
            Page::Setup,
            Page::ComputerPermissions,
            Page::Updates,
            Page::Safety,
            Page::Approval,
            Page::Spending,
            Page::Check("striatum".into()),
            Page::Licenses,
            Page::License {
                name: "serde".into(),
                version: "1.0.0".into(),
            },
        ]
    }

    #[test]
    fn every_page_has_a_stable_name_that_reads_back() {
        let pages = every_page();
        let mut names = std::collections::BTreeSet::new();
        for page in &pages {
            let name = page_name(page);
            assert!(!name.is_empty(), "{page:?}");
            assert!(names.insert(name.clone()), "duplicate name {name}");
            assert_eq!(page_from_name(&name), Some(page.clone()), "{name}");
        }
        // Prefixes carry their parts whole, including colons inside a
        // pointer or a project's name.
        for page in [
            Page::Values("aft".into(), "/a:b/c~1d".into()),
            Page::License {
                name: "org:example".into(),
                version: "2.1.0".into(),
            },
        ] {
            assert_eq!(page_from_name(&page_name(&page)), Some(page));
        }
        assert_eq!(page_name(&Page::Updates), "updates");
        assert_eq!(page_name(&Page::Module("aft".into())), "module:aft");
    }

    #[test]
    fn unknown_or_malformed_names_read_as_none() {
        for bad in [
            "",
            "Updates",
            "Module(aft)",
            "Page::Updates",
            "module:",
            "values:",
            "values:a",
            "values::/limit",
            "values:a:",
            "check:",
            "license:",
            "license:serde",
            "license::1.0.0",
            "telepathy",
        ] {
            assert_eq!(page_from_name(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn every_tab_has_a_stable_name_that_reads_back() {
        let mut names = std::collections::BTreeSet::new();
        for tab in Tab::ALL {
            let name = tab_name(tab);
            assert!(names.insert(name), "duplicate tab name {name}");
            assert_eq!(tab_from_name(name), Some(tab));
        }
        for bad in ["", "Models", "Tab::Models", "other"] {
            assert_eq!(tab_from_name(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn only_routing_s_own_page_keeps_a_tab() {
        assert!(keeps_tab(&Page::Module(
            Op::RoutingSettingsPage.module().to_owned()
        )));
        assert!(!keeps_tab(&Page::Module("aft".into())));
        assert!(!keeps_tab(&Page::Values(
            Op::RoutingSettingsPage.module().to_owned(),
            "/accounts".into()
        )));
        assert!(!keeps_tab(&Page::Updates));
    }
}
