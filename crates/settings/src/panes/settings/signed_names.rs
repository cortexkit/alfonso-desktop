//! What a shared setting that is signed is called, and its value: the words
//! Budgets and the review of a settings change use for it. A person decides
//! by these whether they want it, so nothing of a value is left out, and a
//! setting is never called by its place in a settings file.

use serde_json::Value;

use crate::panes::spending::{Named as Entry, named_maps::Category, settings as limits, shared};
use crate::wire::health::ModuleNames;
use crate::wire::settings::{Level, Schema};

use super::file_change::module_name;
use super::review::shown;
use super::state::SettingsState;

/// What follows a service's name in place of a setting this app can't name.
pub const NOT_KNOWN: &str = "a setting this version of Alfonso doesn\u{2019}t know";

/// One setting in words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    /// The service it belongs to.
    pub service: String,
    /// Its own name; none for one this app doesn't know.
    pub name: Option<String>,
    /// Its value, one line for each thing in it; none beside a missing name.
    pub lines: Vec<String>,
}

impl Named {
    /// The name a row gives it.
    pub fn title(&self) -> String {
        match &self.name {
            Some(name) => name.clone(),
            None => format!("{}: {NOT_KNOWN}", self.service),
        }
    }
}

/// The setting at `pointer` of `module` with `value`. `schema` is what the
/// service says of its settings; none where it couldn't be asked. `entries`
/// gives the names of the things that have a budget of their own.
pub fn named(
    module: &str,
    pointer: &str,
    value: &Value,
    schema: Option<&Schema>,
    state: &SettingsState,
    names: &ModuleNames,
    entries: &dyn Fn(Category) -> Vec<Entry>,
) -> Named {
    let service = module_name(state, names, module);
    let budget = (module == limits::MODULE)
        .then(|| shared::signed_budget(pointer, value, entries))
        .flatten();
    let known = budget.or_else(|| {
        let field = super::editing::known_field(schema?, pointer)?;
        let title = field.title.clone()?;
        let mut name = shown::trail(schema, module, pointer);
        // The setting's own page is the last step of its trail, if it has one.
        if name.last() != Some(&title) {
            name.push(title);
        }
        let side = shown::side(state, Some(field), Some(value), None, &Level::User);
        Some((name.join(" \u{b7} "), side.lines))
    });
    let (name, lines) = known.unzip();
    Named {
        service,
        name,
        lines: lines.unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::wire::settings::decode_schema;

    fn says(module: &str, pointer: &str, value: Value, schema: Option<&Schema>) -> Named {
        let (state, names) = (SettingsState::default(), ModuleNames::default());
        let entries = |category| match category {
            Category::Project => vec![Entry {
                id: "p1".into(),
                name: "Website".into(),
                about: None,
                provider: None,
            }],
            _ => Vec::new(),
        };
        named(module, pointer, &value, schema, &state, &names, &entries)
    }

    #[track_caller]
    fn is(named: Named, title: &str, lines: &[&str]) {
        assert_eq!(named.title(), title);
        assert_eq!(named.lines, lines);
    }

    #[test]
    fn a_budget_goes_by_its_name_in_budgets_with_its_whole_value() {
        let budget = |pointer: &str, value| says("astrocyte", pointer, value, None);
        is(
            budget("/spend_limits/overall/month_usd", json!(200)),
            "All paid usage \u{b7} Monthly limit",
            &["$200.00"],
        );
        is(
            budget("/spend_limits/alfonso_default/day_usd", json!(2.5)),
            "Each Fonso by default \u{b7} Daily limit",
            &["$2.50"],
        );
        is(
            budget(
                "/spend_limits/overall",
                json!({"day_usd": 5, "month_usd": 90}),
            ),
            "All paid usage",
            &["$5 a day, $90 a month"],
        );
        is(
            budget("/spend_limits/at_limit", json!("card")),
            "At a limit",
            &["Ask me first"],
        );
        is(
            budget("/spend_limits/time_zone", json!("Europe/Madrid")),
            "Start of the day",
            &["Europe/Madrid"],
        );
        // Every project is said, also one this computer can't name.
        is(
            budget(
                "/spend_limits/project",
                json!({"p1": {"month_usd": 40}, "p2": {"day_usd": 1}}),
            ),
            "Projects",
            &["Website: $40 a month", "Unnamed project 1: $1 a day"],
        );
    }

    #[test]
    fn any_other_setting_goes_by_its_title_and_never_by_its_place() {
        let schema = decode_schema(
            &serde_json::to_vec(&json!({
                "module_id": "a", "schema_digest": "",
                "schema": {"properties": {
                    "limit": {"type": "boolean", "title": "Keep a copy", "x-ck-fleet": true},
                    "note": {"type": "string", "x-ck-fleet": true},
                }}
            }))
            .unwrap(),
        )
        .unwrap();
        is(
            says("a", "/limit", json!(true), Some(&schema)),
            "Keep a copy",
            &["On"],
        );
        // One without a title, one the service doesn't have, and a service
        // that couldn't be asked.
        for (pointer, schema) in [
            ("/note", Some(&schema)),
            ("/other", Some(&schema)),
            ("/limit", None),
        ] {
            let named = says("a", pointer, json!("x"), schema);
            assert!(named.title().ends_with(NOT_KNOWN), "{}", named.title());
            assert!(!named.title().contains('/') && named.lines.is_empty());
        }
        // A budget in a form Budgets can't read is never half said.
        let odd = says(
            "astrocyte",
            "/spend_limits/project",
            json!({"p1": {"week_usd": 4}}),
            None,
        );
        assert!(odd.name.is_none());
    }
}
