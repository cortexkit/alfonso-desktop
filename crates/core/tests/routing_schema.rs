//! The service expands the provider's local definitions before sending
//! them to Settings. Exercise the field reader on that expanded shape.

use alfonso_core::wire::settings::{Field, decode_schema};
use serde_json::json;

fn field<'a>(fields: &'a [Field], path: &str) -> &'a Field {
    fields
        .iter()
        .find(|f| f.pointer == path)
        .unwrap_or_else(|| panic!("missing {path}"))
}

#[test]
fn the_served_routing_schema_names_the_account_choices_and_their_defaults() {
    let raw: serde_json::Value = serde_json::from_str(include_str!(
        "../../../fixtures/route-settings-schema-v1.2/served.json"
    ))
    .unwrap();
    let body = json!({"module_id":"striatum", "schema_digest":"sample", "schema":raw});
    let schema = decode_schema(&serde_json::to_vec(&body).unwrap()).unwrap();
    let accounts = field(&schema.fields, "/accounts");
    let providers = field(&schema.fields, "/providers");
    assert_eq!(providers.pattern_properties.len(), 1);
    let template = providers.pattern_properties.values().next().unwrap();
    let local = field(&template.children, "/accounts");
    let inherited: Vec<_> = local
        .children
        .iter()
        .filter_map(|f| f.annotations.get("x-ck-inherits").map(|from| (f, from)))
        .collect();
    assert_eq!(inherited.len(), 9);
    for (item, from) in inherited {
        assert_eq!(from, &item.pointer);
        let parent = field(&accounts.children, &item.pointer);
        assert_eq!(parent.choices, item.choices);
    }
    for (path, count) in [("/accounts/ordered", 2), ("/accounts/strategy", 4)] {
        for list in [accounts, local] {
            let item = field(&list.children, path);
            assert_eq!(item.choices.len(), count);
            assert_eq!(item.choice_titles.len(), count);
            assert!(
                item.choice_titles
                    .iter()
                    .all(|title| title.as_ref().is_some_and(|s| !s.is_empty()))
            );
        }
    }
}
