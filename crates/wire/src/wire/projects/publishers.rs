//! Read the Catalog service's verified publisher choices.

use std::{collections::HashSet, fmt, marker::PhantomData};

use serde::{Deserialize, Deserializer, de};
use serde_json::{Value, json};
use url::{Host, Url};

use crate::wire::Op;

/// The read of the verified publishers: `catalog.publishable_scopes`, with
/// no parameters, as the recordings send it.
pub const OP: Op = Op::CatalogPublishableScopes;

pub fn params() -> Value {
    json!({})
}

#[derive(Debug, PartialEq, Eq)]
pub enum Publishers {
    Ready(Vec<Publisher>),
    Unavailable { reason: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Publisher {
    pub scope: String,
    pub registry: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    result: Object<Reply>,
}

#[derive(Deserialize)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
enum Reply {
    Ok {
        scopes: Vec<Object<Publisher>>,
        other: Vec<Object<OtherScope>>,
    },
    Unavailable {
        reason: String,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OtherScope {
    scope: String,
    reason: String,
}

// Derived structs also accept positional arrays. Decode only maps so an array
// cannot stand in for a reply or row, while still rejecting duplicate fields.
struct Object<T>(T);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Object<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Read<T>(PhantomData<T>);

        impl<'de, T: Deserialize<'de>> de::Visitor<'de> for Read<T> {
            type Value = Object<T>;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("an object")
            }

            fn visit_map<M: de::MapAccess<'de>>(self, map: M) -> Result<Self::Value, M::Error> {
                T::deserialize(de::value::MapAccessDeserializer::new(map)).map(Object)
            }
        }

        deserializer.deserialize_map(Read(PhantomData))
    }
}

/// Keeps an empty verified list distinct from a service failure or malformed reply.
pub fn decode(bytes: &[u8]) -> Result<Publishers, String> {
    let Object(envelope): Object<Envelope> = serde_json::from_slice(bytes)
        .map_err(|error| format!("unreadable publisher reply: {error}"))?;
    match envelope.result.0 {
        Reply::Ok { scopes, other } => {
            let mut seen = HashSet::new();
            for Object(publisher) in &scopes {
                check_scope(&publisher.scope, &mut seen)?;
                if !valid_registry(&publisher.registry) {
                    return Err("invalid publisher registry".into());
                }
            }
            // A scope cannot be both verified and excluded. Excluded rows never
            // become choices, even if the service adds a new reason for excluding one.
            for Object(row) in &other {
                check_scope(&row.scope, &mut seen)?;
                check_reason(&row.reason)?;
            }
            Ok(Publishers::Ready(
                scopes.into_iter().map(|Object(row)| row).collect(),
            ))
        }
        Reply::Unavailable { reason } => {
            check_reason(&reason)?;
            Ok(Publishers::Unavailable { reason })
        }
    }
}

fn check_scope<'a>(scope: &'a str, seen: &mut HashSet<&'a str>) -> Result<(), String> {
    let Some(name) = scope.strip_prefix('@') else {
        return Err("invalid publisher scope".into());
    };
    if name.is_empty()
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
    {
        return Err("invalid publisher scope".into());
    }
    if !seen.insert(scope) {
        return Err("duplicate publisher scope".into());
    }
    Ok(())
}

fn check_reason(reason: &str) -> Result<(), String> {
    if reason.trim().is_empty() {
        return Err("missing publisher reason".into());
    }
    Ok(())
}

fn valid_registry(registry: &str) -> bool {
    let Some(authority) = registry.strip_prefix("https://") else {
        return false;
    };
    // An origin contains only a scheme and an authority. Reject spellings a
    // forgiving URL parser could silently repair or reinterpret.
    if authority.is_empty()
        || authority.contains(['/', '\\', '?', '#', '@', '%'])
        || authority.ends_with(':')
        || authority
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return false;
    }
    let Ok(url) = Url::parse(registry) else {
        return false;
    };
    let host_without_port = authority.split(':').next().unwrap_or_default();
    match url.host() {
        Some(Host::Domain(host)) => {
            let name = host.strip_suffix('.').unwrap_or(host);
            host.eq_ignore_ascii_case(host_without_port)
                && name.len() <= 253
                && name.split('.').all(|label| {
                    !label.is_empty()
                        && label.len() <= 63
                        && !label.starts_with('-')
                        && !label.ends_with('-')
                        && label
                            .bytes()
                            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
                })
        }
        // The URL parser accepts shortened and non-decimal IPv4 spellings.
        Some(Host::Ipv4(host)) => host.to_string() == host_without_port,
        Some(Host::Ipv6(_)) => true,
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn ready(scopes: Value, other: Value) -> Result<Publishers, String> {
        read(json!({"result": {"state": "ok", "scopes": scopes, "other": other}}))
    }

    fn read(value: Value) -> Result<Publishers, String> {
        decode(&serde_json::to_vec(&value).unwrap())
    }

    fn publisher(scope: &str, registry: &str) -> Publisher {
        Publisher {
            scope: scope.into(),
            registry: registry.into(),
        }
    }

    #[test]
    fn the_recorded_service_offers_only_verified_publisher_names() {
        let rows: Vec<Value> =
            serde_json::from_str(fixture!("catalog-publish-scopes-v1/scopes.json")).unwrap();
        let mut cases = HashSet::new();
        for row in rows {
            let case = row["case"].as_str().unwrap();
            assert!(cases.insert(case.to_owned()));
            assert_eq!(row["method"], "catalog.publishable_scopes");
            assert_eq!(row["method"], OP.name());
            assert_eq!(row["request"], json!({}));
            assert_eq!(row["request"], params());
            let result = read(row["reply"].clone());
            let example = || publisher("@example", "https://registry.example");
            let expected = match case {
                "one-scope" => Publishers::Ready(vec![example()]),
                "two-scopes" => {
                    Publishers::Ready(vec![publisher("@acme", "https://acme.example"), example()])
                }
                "no-scopes" | "key-not-listed" | "scope-unknown" | "not-mapped" => {
                    Publishers::Ready(vec![])
                }
                "vault-down" => Publishers::Unavailable {
                    reason: "vault_unavailable".into(),
                },
                "registry-down" => Publishers::Unavailable {
                    reason: "registry_unreachable".into(),
                },
                "cortexkit-certificate" => {
                    Publishers::Ready(vec![publisher("@cortexkit", "https://acme.example")])
                }
                "agent-route-refused" => {
                    assert_eq!(row["reply"]["code"], "caller_forbidden");
                    assert!(result.is_err());
                    continue;
                }
                _ => panic!("unknown publisher case {case}"),
            };
            assert_eq!(result, Ok(expected), "{case}");
        }
        assert_eq!(cases.len(), 10);
    }

    #[test]
    fn zero_one_and_two_verified_publishers_keep_the_supplied_pairings_and_order() {
        assert_eq!(ready(json!([]), json!([])), Ok(Publishers::Ready(vec![])));
        assert_eq!(
            ready(
                json!([{"scope": "@team-1", "registry": "https://Packages.test:443"}]),
                json!([]),
            ),
            Ok(Publishers::Ready(vec![publisher(
                "@team-1",
                "https://Packages.test:443"
            )])),
        );
        assert_eq!(
            ready(
                json!([
                    {"scope": "@zebra", "registry": "https://[2001:0db8::1]:444"},
                    {"scope": "@aardvark", "registry": "https://packages.test"},
                ]),
                json!([]),
            ),
            Ok(Publishers::Ready(vec![
                publisher("@zebra", "https://[2001:0db8::1]:444"),
                publisher("@aardvark", "https://packages.test"),
            ])),
        );
    }

    #[test]
    fn only_scopes_rows_are_choices() {
        let excluded = json!([
            {"scope": "@excluded-a", "reason": "key_not_listed"},
            {"scope": "@excluded-b", "reason": "scope_unknown"},
            {"scope": "@excluded-c", "reason": "not_mapped"},
            {"scope": "@excluded-d", "reason": "future_exclusion"},
        ]);
        assert_eq!(
            ready(json!([]), excluded.clone()),
            Ok(Publishers::Ready(vec![]))
        );
        assert_eq!(
            ready(
                json!([{"scope": "@verified", "registry": "https://packages.test"}]),
                excluded
            ),
            Ok(Publishers::Ready(vec![publisher(
                "@verified",
                "https://packages.test"
            )])),
        );
    }

    #[test]
    fn unavailable_reasons_survive_including_unknown_ones() {
        for reason in [
            "vault_unavailable",
            "registry_unreachable",
            "future_failure",
        ] {
            assert_eq!(
                read(json!({"result": {"state": "unavailable", "reason": reason}})),
                Ok(Publishers::Unavailable {
                    reason: reason.into()
                }),
            );
        }
    }

    #[test]
    fn rejects_missing_unknown_and_contradictory_envelopes() {
        for reply in [
            json!(null),
            json!({}),
            json!([{"state": "ok", "scopes": [], "other": []}]),
            json!({"state": "ok", "scopes": [], "other": []}),
            json!({"code": "caller_forbidden", "detail": null, "message": "route denied"}),
            json!({"code": "caller_forbidden", "result": {"state": "ok", "scopes": [], "other": []}}),
            json!({"result": null}),
            json!({"result": ["ok", [], []]}),
            json!({"result": {"state": "unknown", "scopes": [], "other": []}}),
            json!({"result": {"scopes": [], "other": []}}),
            json!({"result": {"state": "ok", "other": []}}),
            json!({"result": {"state": "ok", "scopes": []}}),
            json!({"result": {"state": "ok", "scopes": [], "other": [], "reason": "denied"}}),
            json!({"result": {"state": "unavailable", "reason": "denied", "scopes": [], "other": []}}),
            json!({"result": {"state": "unavailable"}}),
            json!({"result": {"state": "unavailable", "reason": null}}),
            json!({"result": {"state": "unavailable", "reason": " \t"}}),
        ] {
            assert!(read(reply.clone()).is_err(), "accepted {reply}");
        }
        for reply in [
            r#"{"result": "#,
            r#"{"result":{"state":"unavailable","reason":"a","reason":"b"}}"#,
            r#"{"result":{"state":"ok","state":"unavailable","scopes":[],"other":[]}}"#,
            r#"{"result":{"state":"ok","scopes":[],"other":[]},"result":null}"#,
        ] {
            assert!(decode(reply.as_bytes()).is_err(), "accepted {reply}");
        }
    }

    #[test]
    fn rejects_malformed_rows_in_either_list() {
        for bad in [
            json!(null),
            json!("@unverified"),
            json!(["@unverified", "https://packages.test"]),
            json!({"scope": "@unverified"}),
            json!({"scope": "@unverified", "registry": 42}),
            json!({"scope": "@unverified", "registry": ""}),
            json!({"scope": "@unverified", "registry": "https://packages.test", "reason": "denied"}),
        ] {
            let first = json!({"scope": "@verified", "registry": "https://packages.test"});
            assert!(
                ready(json!([first, bad]), json!([])).is_err(),
                "accepted {bad}"
            );
        }
        for bad in [
            json!(null),
            json!(["@excluded", "not_mapped"]),
            json!({"scope": "@excluded"}),
            json!({"scope": "@excluded", "reason": " "}),
            json!({"scope": "@excluded", "reason": "not_mapped", "registry": "https://packages.test"}),
        ] {
            assert!(ready(json!([]), json!([bad])).is_err(), "accepted {bad}");
        }
        assert!(ready(json!({}), json!([])).is_err());
        assert!(ready(json!([]), json!(null)).is_err());
    }

    #[test]
    fn rejects_invalid_scope_spelling() {
        for scope in [
            "",
            "@",
            "team",
            "@Team",
            "@te_am",
            "@te.am",
            "@téam",
            "@@team",
            "@team/pkg",
            "@team ",
        ] {
            assert!(
                ready(
                    json!([{"scope": scope, "registry": "https://packages.test"}]),
                    json!([])
                )
                .is_err(),
                "accepted verified scope {scope:?}",
            );
            assert!(
                ready(json!([]), json!([{"scope": scope, "reason": "not_mapped"}])).is_err(),
                "accepted excluded scope {scope:?}",
            );
        }
    }

    #[test]
    fn rejects_duplicate_scopes_within_and_across_lists() {
        let first = json!({"scope": "@team", "registry": "https://packages.test"});
        let alternative = json!({"scope": "@team", "registry": "https://elsewhere.test"});
        let excluded = json!({"scope": "@team", "reason": "not_mapped"});
        for (scopes, other) in [
            (json!([first, first]), json!([])),
            (json!([first, alternative]), json!([])),
            (json!([first]), json!([excluded])),
            (json!([]), json!([excluded, excluded])),
        ] {
            assert_eq!(
                ready(scopes, other),
                Err("duplicate publisher scope".into())
            );
        }
    }

    #[test]
    fn rejects_registries_that_are_not_unambiguous_https_origins() {
        for registry in [
            " ",
            "//packages.test",
            "http://packages.test",
            "https:packages.test",
            "https:///packages.test",
            "https://",
            "https://user@packages.test",
            "https://@packages.test",
            "https://packages.test:password@other.test",
            "https://packages.test\\@other.test",
            "https://%70ackages.test",
            "https://packages.test/",
            "https://packages.test/repository",
            "https://packages.test?x=1",
            "https://packages.test#fragment",
            "https://packages.test:",
            "https://packages.test:65536",
            "https://packages..test",
            "https://0x7f000001",
            "https://127.1",
            " https://packages.test",
            "https://packages.test\n.test",
        ] {
            assert!(
                ready(json!([{"scope": "@team", "registry": registry}]), json!([])).is_err(),
                "accepted {registry:?}",
            );
        }
    }
}
