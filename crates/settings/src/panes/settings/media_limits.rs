//! Voice and Media's batch request limits: a map from a provider id to the
//! number of batch requests that provider may receive each minute.
//!
//! The person never types a provider id. A new limit is for one of the
//! remote providers Voice and Media declares on this computer
//! ([`ModuleNames::media_providers`](crate::wire::health::ModuleNames::media_providers)),
//! picked by the name Desktop gives that provider, and a provider that
//! already has a limit isn't offered again. A limit already saved for a
//! provider Voice and Media no longer declares stays listed, marked, so it
//! can still be changed or removed.

use std::collections::BTreeSet;

use serde_json::Value;

use crate::analytics::provider_name;

/// The words of the page and of its Add sheet.
pub mod words {
    /// What the page's lead line says the map is for.
    pub const LEAD: &str = "Set how many batch requests a provider can receive each minute.";
    /// The page's control that opens the Add sheet.
    pub const OPEN: &str = "Add a limit…";
    pub const HEADING: &str = "Add a request limit";
    /// The label of the provider choice.
    pub const PROVIDER: &str = "Provider";
    /// The label of the number field.
    pub const RATE: &str = "Requests per minute";
    /// The sheet's primary button.
    pub const ADD: &str = "Add limit";
    /// Said in place of the provider choice while Voice and Media's
    /// declaration hasn't been read, or was lost with the connection.
    pub const UNKNOWN: &str = "Can't list Voice and Media's providers yet.";
    /// Said in place of the provider choice when Voice and Media declares
    /// only engines that run on this computer, which take no limit.
    pub const NONE: &str = "Voice and Media lists no remote providers on this computer.";
    /// Said in place of the provider choice when every provider Voice and
    /// Media declares already has a limit, saved or in the draft.
    pub const ALL_LIMITED: &str = "Every provider Voice and Media lists already has a limit.";
    /// The mark beside a saved limit whose provider Voice and Media no
    /// longer declares.
    pub const NOT_SERVED: &str = "No longer served by Voice and Media";

    /// The note under the sheet's fields. It says nothing of a zero limit:
    /// the sheet doesn't offer one ([`super::LOWEST`]).
    pub const NOTE: &str =
        "It doesn't affect live dictation or calls. Remove the limit to allow unlimited requests.";
}

/// The setting that holds the limits in Voice and Media's settings: an
/// object whose keys are provider ids and whose values are whole numbers.
pub const MAP: &str = "/provider_rate_per_min";

/// Whether the setting at `pointer` of module `module_id` is Voice and
/// Media's request limits, the map that gets the words and the provider
/// choice of this module in place of the generic ones.
pub fn is_limits(module_id: &str, pointer: &str) -> bool {
    module_id == crate::wire::Op::ColliculusResult.module() && pointer == MAP
}

/// The lowest limit the sheet takes: the minimum Voice and Media's schema
/// serves for a provider's requests per minute. The sheet keeps its own
/// copy so it can say what's wrong before a value is drafted; a test
/// checks the two stay equal.
pub const LOWEST: u64 = 1;

/// What the sheet says under the number when `value`, a value that reads
/// as the schema's whole number, is below [`LOWEST`]; None otherwise.
pub fn below_lowest(value: &Value) -> Option<String> {
    match value.as_u64() {
        Some(limit) if limit >= LOWEST => None,
        _ if value.as_i64().is_some() => Some(super::words::minimum(LOWEST)),
        _ => None,
    }
}

/// One provider the sheet offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Provider {
    /// The id the map is keyed by, which is what a new limit stores.
    pub id: String,
    /// What the person reads: Desktop's name for the provider, with the id
    /// after it where two providers would otherwise read the same.
    pub name: String,
}

/// What the sheet's provider choice holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choices {
    /// Voice and Media's providers aren't known: nothing can be picked, and
    /// the sheet says [`words::UNKNOWN`].
    Unknown,
    /// Voice and Media declares no remote provider: nothing can be picked,
    /// and the sheet says [`words::NONE`].
    NoProviders,
    /// The providers without a limit yet, each once, ordered by name. Empty
    /// when every declared provider already has one.
    Open(Vec<Provider>),
}

impl Choices {
    /// The provider `id`, while it is still one of the choices.
    pub fn get(&self, id: &str) -> Option<&Provider> {
        match self {
            Self::Open(providers) => providers.iter().find(|provider| provider.id == id),
            Self::Unknown | Self::NoProviders => None,
        }
    }

    /// What stays picked after the choices change: `picked` while it is
    /// still offered, else nothing. A provider that left the list, because
    /// the connection dropped, Voice and Media restarted without it, or it
    /// was given a limit elsewhere, is never added on its own.
    pub fn keep(&self, picked: Option<&str>) -> Option<String> {
        picked
            .filter(|id| self.get(id).is_some())
            .map(str::to_owned)
    }
}

/// The providers a new limit can be for: the remote providers Voice and
/// Media declares (`served`, `None` while unknown), without those that
/// already have a limit in the saved map or in the draft's map. A map
/// that isn't there, or isn't an object, has no limits.
pub fn choices(
    served: Option<&BTreeSet<String>>,
    saved: Option<&Value>,
    drafted: Option<&Value>,
) -> Choices {
    let Some(served) = served else {
        return Choices::Unknown;
    };
    if served.is_empty() {
        return Choices::NoProviders;
    }
    let limited: BTreeSet<&str> = keys(saved).chain(keys(drafted)).collect();
    let open: Vec<&str> = served
        .iter()
        .map(String::as_str)
        .filter(|id| !limited.contains(id))
        .collect();
    let mut providers: Vec<Provider> = open
        .iter()
        .map(|id| {
            let name = provider_name(id);
            let shared = open
                .iter()
                .any(|other| other != id && provider_name(other) == name);
            Provider {
                id: (*id).to_owned(),
                name: if shared {
                    format!("{name} ({id})")
                } else {
                    name
                },
            }
        })
        .collect();
    providers.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });
    Choices::Open(providers)
}

/// One limit the page lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Limit {
    pub id: String,
    pub name: String,
    /// Voice and Media declares the provider no more: the row says
    /// [`words::NOT_SERVED`], and keeps its controls. False while the
    /// declared providers aren't known, since nothing then says the
    /// provider has gone.
    pub not_served: bool,
}

/// The limits in `map`, the map as the page shows it, in the map's order,
/// each marked where `served` is known and doesn't name its provider.
pub fn limits(served: Option<&BTreeSet<String>>, map: Option<&Value>) -> Vec<Limit> {
    keys(map).map(|id| limit(served, id)).collect()
}

/// The saved limit for provider `id`, named and marked as [`limits`] lists
/// it, for a page that draws one row at a time.
pub fn limit(served: Option<&BTreeSet<String>>, id: &str) -> Limit {
    Limit {
        id: id.to_owned(),
        name: provider_name(id),
        not_served: served.is_some_and(|served| !served.contains(id)),
    }
}

fn keys(map: Option<&Value>) -> impl Iterator<Item = &str> {
    map.and_then(Value::as_object)
        .into_iter()
        .flat_map(|members| members.keys().map(String::as_str))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::panes::settings::forms::{Form, Position, form};
    use crate::wire::settings::{FieldKind, Schema, decode_schema};

    fn served(ids: &[&str]) -> BTreeSet<String> {
        ids.iter().map(|id| (*id).to_owned()).collect()
    }

    fn ids(choices: &Choices) -> Vec<&str> {
        match choices {
            Choices::Open(providers) => providers.iter().map(|p| p.id.as_str()).collect(),
            other => panic!("expected choices, got {other:?}"),
        }
    }

    #[test]
    fn each_declared_provider_is_offered_once_by_name() {
        let declared: BTreeSet<String> = served(&["openai", "google", "elevenlabs"]);
        let choices = choices(Some(&declared), None, None);
        assert_eq!(
            choices,
            Choices::Open(vec![
                Provider {
                    id: "elevenlabs".into(),
                    name: "ElevenLabs".into()
                },
                Provider {
                    id: "google".into(),
                    name: "Google".into()
                },
                Provider {
                    id: "openai".into(),
                    name: "OpenAI".into()
                },
            ])
        );
    }

    #[test]
    fn the_pinned_declaration_offers_its_remote_providers() {
        let declaration: Value = serde_json::from_slice(include_bytes!(
            "../../../../../fixtures/desktop-media-provider-v1/media-provider-v1-declaration.json"
        ))
        .unwrap();
        let list = serde_json::from_value(json!({
            "op": "catalog.list", "generation": 1,
            "modules": [{"module_id": "colliculus", "roles": [], "control_ops": [],
                "role_declarations": {"media-provider/v1": declaration}}]
        }))
        .unwrap();
        let names = crate::wire::health::ModuleNames::from_catalog(&list);
        let saved = json!({"openai": 10});
        let choices = choices(names.media_providers(), Some(&saved), None);
        assert_eq!(ids(&choices), ["elevenlabs", "google"]);
    }

    #[test]
    fn providers_with_a_saved_or_drafted_limit_are_left_out() {
        let declared = served(&["openai", "google", "elevenlabs", "fal"]);
        let saved = json!({"openai": 0});
        let drafted = json!({"openai": 0, "fal": 30});
        assert_eq!(
            ids(&choices(Some(&declared), Some(&saved), Some(&drafted))),
            ["elevenlabs", "google"]
        );
        // A limit saved but removed in the draft still isn't offered again
        // while the saved one stands.
        assert_eq!(
            ids(&choices(Some(&declared), Some(&saved), Some(&json!({})))),
            ["elevenlabs", "fal", "google"]
        );
        // Every provider limited: nothing left to pick, which is not the
        // same as having no providers.
        let all = json!({"openai": 1, "google": 1, "elevenlabs": 1, "fal": 1});
        assert_eq!(
            choices(Some(&declared), Some(&all), None),
            Choices::Open(Vec::new())
        );
        // A map that isn't an object has no limits.
        assert_eq!(
            ids(&choices(
                Some(&declared),
                Some(&json!(null)),
                Some(&json!([1]))
            )),
            ["elevenlabs", "fal", "google", "openai"]
        );
    }

    #[test]
    fn unknown_providers_are_not_the_same_as_none() {
        assert_eq!(choices(None, None, None), Choices::Unknown);
        assert_eq!(
            choices(None, Some(&json!({"openai": 3})), None),
            Choices::Unknown
        );
        assert_eq!(
            choices(Some(&BTreeSet::new()), None, None),
            Choices::NoProviders
        );
        assert_ne!(words::UNKNOWN, words::NONE);
    }

    #[test]
    fn providers_that_would_read_the_same_show_their_ids() {
        // "openai" and "OpenAI" are two ids with one name.
        let declared = served(&["openai", "OpenAI", "google"]);
        let choices = choices(Some(&declared), None, None);
        let names: Vec<&str> = match &choices {
            Choices::Open(providers) => providers.iter().map(|p| p.name.as_str()).collect(),
            other => panic!("expected choices, got {other:?}"),
        };
        assert_eq!(names, ["Google", "OpenAI (OpenAI)", "OpenAI (openai)"]);
    }

    #[test]
    fn a_saved_limit_the_list_no_longer_names_stays_and_is_marked() {
        let declared = served(&["openai", "google"]);
        let map = json!({"openai": 0, "replicate": 12});
        assert_eq!(
            limits(Some(&declared), Some(&map)),
            vec![
                Limit {
                    id: "openai".into(),
                    name: "OpenAI".into(),
                    not_served: false
                },
                Limit {
                    id: "replicate".into(),
                    name: "Replicate".into(),
                    not_served: true
                },
            ]
        );
        // Nothing says a provider has gone while the list is unknown.
        assert!(
            limits(None, Some(&map))
                .iter()
                .all(|limit| !limit.not_served)
        );
        // An empty list marks every saved limit.
        assert!(
            limits(Some(&BTreeSet::new()), Some(&map))
                .iter()
                .all(|limit| limit.not_served)
        );
        // It is never offered for a new limit while it has one.
        assert_eq!(
            ids(&choices(Some(&served(&["replicate"])), Some(&map), None)),
            Vec::<&str>::new()
        );
    }

    #[test]
    fn a_pick_survives_only_while_it_is_still_offered() {
        let declared = served(&["openai", "google"]);
        let before = choices(Some(&declared), None, None);
        assert_eq!(before.keep(Some("google")).as_deref(), Some("google"));
        assert_eq!(before.keep(None), None);
        // The module restarted without Google.
        let after = choices(Some(&served(&["openai"])), None, None);
        assert_eq!(after.keep(Some("google")), None);
        // The link dropped.
        assert_eq!(choices(None, None, None).keep(Some("openai")), None);
        // Another window gave Google a limit.
        let limited = choices(Some(&declared), None, Some(&json!({"google": 5})));
        assert_eq!(limited.keep(Some("google")), None);
        assert_eq!(
            choices(Some(&BTreeSet::new()), None, None).keep(Some("openai")),
            None
        );
    }

    #[test]
    fn only_voice_and_media_s_map_is_the_limits_map() {
        assert!(is_limits("colliculus", MAP));
        assert!(!is_limits("colliculus", "/privacy"));
        assert!(!is_limits("another", MAP));
        assert_ne!(words::ALL_LIMITED, words::NONE);
    }

    #[test]
    fn the_sheet_takes_one_as_its_lowest_limit() {
        assert_eq!(
            below_lowest(&json!(0)).as_deref(),
            Some("Must be at least 1.")
        );
        assert_eq!(
            below_lowest(&json!(-3)).as_deref(),
            Some("Must be at least 1.")
        );
        assert_eq!(below_lowest(&json!(1)), None);
        assert_eq!(below_lowest(&json!(9_007_199_254_740_991_u64)), None);
        // Whatever isn't a whole number is the schema's to refuse.
        assert_eq!(below_lowest(&json!("0")), None);
        assert!(!words::NOTE.contains("Zero"));
    }

    #[test]
    fn the_pinned_schema_declares_the_limits_as_whole_numbers_by_provider() {
        let schema: Value = serde_json::from_slice(include_bytes!(
            "../../../../../fixtures/settings-census/colliculus.schema.json"
        ))
        .unwrap();
        let reply = json!({"module_id": "colliculus", "schema_digest": "census", "schema": schema});
        let schema = decode_schema(&serde_json::to_vec(&reply).unwrap()).unwrap();
        let field = schema
            .fields
            .iter()
            .find(|field| field.pointer == MAP)
            .unwrap();
        let Form::Map(map) = form(field, Position::Row) else {
            panic!("{MAP} is not a map");
        };
        assert_eq!(map.key_pattern, Some(r"^[^\s\p{Cc}]{1,256}$"));
        assert_eq!(map.value.kind, FieldKind::Integer);
        assert_eq!(map.value.title.as_deref(), Some(words::RATE));
        // The service takes zero; the sheet starts above it on purpose.
        assert_eq!(map.value.minimum, Some(0.0));
        assert!(below_lowest(&json!(0)).is_some());
        assert_eq!(map.value.maximum, Some(9_007_199_254_740_991.0));
    }

    /// Voice and Media's schema as one of its builds serves it, from the
    /// pinned bytes of that build's schema.
    fn served_schema(bytes: &[u8]) -> Schema {
        let schema: Value = serde_json::from_slice(bytes).unwrap();
        let reply = json!({"module_id": "colliculus", "schema_digest": "served", "schema": schema});
        decode_schema(&serde_json::to_vec(&reply).unwrap()).unwrap()
    }

    /// The build that serves a cap of at least one request a minute.
    fn caps_from_one() -> Schema {
        served_schema(include_bytes!(
            "../../../../../fixtures/colliculus-provider-caps-ded3341/settings-schema.json"
        ))
    }

    fn limits_field(schema: &Schema) -> &crate::wire::settings::Field {
        schema
            .fields
            .iter()
            .find(|field| field.pointer == MAP)
            .unwrap_or_else(|| panic!("{MAP} is declared"))
    }

    /// The whole schema of the build where a cap starts at one decodes, and
    /// its limits read as the earlier build's did: the same map keyed by
    /// provider id with whole-number values, on the person's own settings
    /// alone. Only the value's lowest bound and its description differ.
    #[test]
    fn the_schema_with_caps_from_one_decodes_whole_and_reads_its_limits_as_before() {
        use crate::panes::settings::editing::allowed_field;
        use crate::wire::settings::Level;

        let schema = caps_from_one();
        let declared = schema.raw["properties"].as_object().unwrap();
        assert_eq!(schema.fields.len(), declared.len(), "every setting decodes");
        let alone: Value = serde_json::from_slice(include_bytes!(
            "../../../../../fixtures/colliculus-provider-caps-ded3341/provider_rate_per_min.json"
        ))
        .unwrap();
        assert_eq!(declared["provider_rate_per_min"], alone);

        let field = limits_field(&schema);
        assert_eq!(field.kind, FieldKind::Object);
        assert_eq!(field.default, Some(json!({})));
        // The module's settings are its user layer's alone, and the map
        // names no layer of its own.
        assert_eq!(schema.raw["x-ck-layers"], json!(["user"]));
        assert!(field.layers.is_empty());
        let entry = allowed_field(&schema, &Level::User, "/provider_rate_per_min/openai")
            .expect("the person's settings take a limit for a provider");
        assert_eq!(entry.kind, FieldKind::Integer);
        let Form::Map(map) = form(field, Position::Row) else {
            panic!("{MAP} is not a map");
        };
        assert_eq!(map.key_pattern, Some(r"^[^\s\p{Cc}]{1,256}$"));
        assert_eq!(map.value.kind, FieldKind::Integer);
        assert_eq!(map.value.title.as_deref(), Some(words::RATE));
        assert_eq!(map.value.minimum, Some(1.0));
        assert_eq!(map.value.maximum, Some(9_007_199_254_740_991.0));

        // The earlier build's map, with only the cap's lowest bound and its
        // description changed, is the map this build serves.
        let earlier = served_schema(include_bytes!(
            "../../../../../fixtures/settings-census/colliculus.schema.json"
        ));
        let mut expected = limits_field(&earlier).clone();
        let cap = expected
            .pattern_properties
            .get_mut(r"^[^\s\p{Cc}]{1,256}$")
            .unwrap();
        assert_eq!(cap.minimum, Some(0.0));
        cap.minimum = Some(1.0);
        cap.description = Some("The cap on requests per minute for this provider.".into());
        assert_eq!(field, &expected);
    }

    /// The sheet keeps its own lowest limit rather than reading the schema's.
    /// Voice and Media now serves the same lowest cap, so the two agree.
    #[test]
    fn the_sheet_s_own_lowest_limit_is_the_served_minimum() {
        let schema = caps_from_one();
        let Form::Map(map) = form(limits_field(&schema), Position::Row) else {
            panic!("{MAP} is not a map");
        };
        assert_eq!(map.value.minimum, Some(LOWEST as f64));
        assert!(below_lowest(&json!(0)).is_some());
        assert_eq!(below_lowest(&json!(1)), None);
    }
}
