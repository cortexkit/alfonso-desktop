//! Only published module names and paths declared in the schema belong in
//! a help link. A map key can be a person's account, project or folder.

use super::Page;
use crate::wire::settings::{Field, Schema};

pub fn link(page: &Page, schema: Option<&Schema>) -> Option<String> {
    let module = page.module()?;
    let id = match module {
        "daemon" => return Some("https://docs.cortexkit.io/how-it-works/settings/".into()),
        "mc" => "magic-context",
        "thalamus" => "thalamus-harness",
        "prefrontal-core" => "prefrontal",
        "Subconscious" => return None,
        id => {
            crate::module_names::plain(id)?;
            id
        }
    };
    let mut url = format!("https://docs.cortexkit.io/modules/{id}/");
    if let Page::Values(_, path) = page
        && let Some(schema) = schema
        && schema.module_id == module
        && declared(&schema.fields, path)
        && path.starts_with('/')
        && path
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"/-_.~".contains(&c))
    {
        url.push('#');
        url.push_str(path);
    }
    Some(url)
}

fn declared(fields: &[Field], path: &str) -> bool {
    fields
        .iter()
        .any(|field| field.pointer == path || declared(&field.children, path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn declared_sections_link_directly_but_entries_stay_on_the_module_page() {
        let schema = crate::wire::settings::decode_schema(br#"{
            "module_id":"aft", "schema_digest":"example",
            "schema":{"type":"object","properties":{
                "bash":{"type":"object","properties":{"foreground_wait_window_ms":{"type":"integer"}}},
                "accounts":{"type":"object","additionalProperties":{"type":"string"}}
            }}
        }"#).unwrap();
        let target =
            |path: &str| link(&Page::Values("aft".into(), path.into()), Some(&schema)).unwrap();
        assert_eq!(
            target("/bash/foreground_wait_window_ms"),
            "https://docs.cortexkit.io/modules/aft/#/bash/foreground_wait_window_ms"
        );
        assert_eq!(
            target("/accounts/personal"),
            "https://docs.cortexkit.io/modules/aft/"
        );
    }

    #[test]
    fn addresses_use_public_names_and_never_personal_map_keys() {
        for (id, slug) in [
            ("aft", "aft"),
            ("prefrontal-core", "prefrontal"),
            ("mc", "magic-context"),
            ("thalamus", "thalamus-harness"),
        ] {
            let url = link(&Page::Module(id.into()), None).unwrap();
            assert_eq!(url, format!("https://docs.cortexkit.io/modules/{slug}/"));
        }
        assert_eq!(
            link(&Page::Module("daemon".into()), None).as_deref(),
            Some("https://docs.cortexkit.io/how-it-works/settings/")
        );
        assert_eq!(
            link(&Page::Values("aft".into(), "/users/person".into()), None),
            link(&Page::Module("aft".into()), None)
        );
        assert!(link(&Page::Module("private-module".into()), None).is_none());
        assert!(link(&Page::Module("../other".into()), None).is_none());
        assert!(link(&Page::Appearance, None).is_none());
    }
}
