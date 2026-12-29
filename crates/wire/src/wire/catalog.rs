//! A model's limits, and the catalog's model list, from Fusiform's catalog.
//!
//! A chat not yet hosted takes what it may attach from the catalog's
//! `limit.` facts for its model: how many images a request takes, how large
//! each may be and how many document bytes it may carry.
//!
//! Fusiform serves `catalog.get` on its tool provider, to plain local callers
//! as to agents, and keys the reply's row by the provider and model asked for.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::{Duration, Instant};

use serde_json::Value;
use subc_client_rs::{CallError, SubcConsumer};

use super::{Op, Request, call, call_options, request, result_or_bare};

pub mod charge_units;

/// How long a read that failed, rather than one the catalog answered, waits
/// before the model is read again. A fresh computer's catalog answers
/// `unavailable` for about a minute and a half, until its first signed
/// release is applied, so a retry must come back soon after that; one read a
/// minute per shown model is still light while Fusiform stays out of reach.
pub const RETRY_AFTER: Duration = Duration::from_secs(60);

/// The catalog's key for a model: its provider and its id without an effort
/// suffix such as `:xhigh`, which doesn't change its attachment limits.
pub fn key(provider: &str, model: &str) -> (String, String) {
    let model = model.split(':').next().unwrap_or(model);
    (provider.to_string(), model.to_string())
}

/// The params of `catalog.get` for `key`, asking only for the limits.
pub fn params((provider, model): &(String, String)) -> Value {
    serde_json::json!({
        "provider_id": provider,
        "model_id": model,
        "fact_prefixes": ["limit."],
    })
}

/// Whether `error` is the catalog's `no_coverage` refusal: Fusiform has never
/// recorded anything under the provider asked about. That is the catalog's
/// answer (it has no name or prices for that provider), not a failure to
/// reach it, so a read that gets it shows nothing rather than a warning.
pub fn no_coverage(error: &CallError) -> bool {
    matches!(error, CallError::Module(refusal) if refusal.code == "no_coverage")
}

pub fn provider_request(provider_id: &str) -> Request {
    request(
        Op::FusiformCatalogGet,
        &serde_json::json!({"provider_id": provider_id}),
    )
}

/// Asks for `vendor`'s models as a key for a company's AI gateway reaches
/// them. The catalog refuses with [`no_coverage`] while no model of the vendor
/// can be used through a gateway: such a key is then saved for nothing. That
/// refusal is all the reader looks at, so of the models an answer lists only
/// their names are asked for.
pub fn gateway_request(vendor: &str) -> Request {
    request(
        Op::FusiformCatalogGet,
        &serde_json::json!({
            "provider_id": vendor,
            "auth_method": "gateway",
            "fact_prefixes": ["model.name"],
        }),
    )
}

/// A catalog entry's key, and the words Fusiform supplies for finding it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelEntry {
    pub id: String,
    pub name: Option<String>,
    pub provider: String,
    pub retired: bool,
}

#[derive(serde::Deserialize)]
struct ModelFacts {
    #[serde(rename = "model.name")]
    name: Option<String>,
    #[serde(rename = "provider.name")]
    provider: Option<String>,
    /// Absent on most rows. Anything but [`ANNOUNCED`] changes nothing here.
    #[serde(rename = "model.status", default)]
    status: Value,
}

/// The `model.status` of a model whose maker has published it and its prices
/// but that nobody can call yet. It is no choice for a setting.
const ANNOUNCED: &str = "announced";

#[derive(serde::Deserialize)]
struct CatalogPage {
    models: BTreeMap<String, ModelFacts>,
    next_page_token: Option<String>,
    #[serde(default)]
    retired: Vec<Retirement>,
}

#[derive(serde::Deserialize)]
struct Retirement {
    model: String,
}

impl CatalogPage {
    fn entries(self) -> impl Iterator<Item = (String, ModelEntry)> {
        self.models
            .into_iter()
            .filter(|(_, model)| model.status != ANNOUNCED)
            .map(|(id, model)| (id, model.name, model.provider, false))
            .chain(
                self.retired
                    .into_iter()
                    .map(|retired| (retired.model, None, None, true)),
            )
            .filter_map(|(id, name, provider, retired)| {
                let (provider_id, model_id) = id.split_once('/')?;
                if provider_id.is_empty() || model_id.is_empty() {
                    return None;
                }
                let provider = provider
                    .filter(|name| !name.is_empty())
                    .unwrap_or_else(|| provider_id.to_owned());
                Some((
                    id.clone(),
                    ModelEntry {
                        id,
                        provider,
                        name,
                        retired,
                    },
                ))
            })
    }
}

fn page_params(token: Option<&str>) -> Value {
    let mut params = serde_json::json!({"paged": true,
        "fact_prefixes": ["model.name", "model.status", "provider.name"]});
    if let Some(token) = token {
        params["page_token"] = Value::from(token);
    }
    params
}

pub async fn read_model_catalog(consumer: &SubcConsumer) -> Result<Vec<ModelEntry>, String> {
    let mut entries = BTreeMap::new();
    let mut seen = HashSet::new();
    let mut next = None;
    loop {
        let (target, identity, body) =
            request(Op::FusiformCatalogGet, &page_params(next.as_deref()));
        let answer = call(consumer, target, identity, body, call_options())
            .await
            .map_err(|error| super::out_of_reach("fusiform", &error))?;
        let page: CatalogPage = serde_json::from_slice(&answer)
            .map_err(|error| format!("a model catalog page could not be read: {error}"))?;
        next = page.next_page_token.clone();
        entries.extend(page.entries());
        let Some(token) = &next else {
            return Ok(entries.into_values().collect());
        };
        if !seen.insert(token.clone()) {
            return Err("a model catalog page repeated its continuation token".into());
        }
    }
}

/// A provider name is usable only if every model in the reply agrees on it.
pub fn decode_provider_name(body: &[u8]) -> serde_json::Result<Option<String>> {
    #[derive(serde::Deserialize)]
    struct Model {
        #[serde(rename = "provider.name")]
        provider_name: Option<String>,
    }

    #[derive(serde::Deserialize)]
    struct Catalog {
        models: HashMap<String, Model>,
    }

    let reply: Catalog = serde_json::from_value(result_or_bare(body)?)?;
    let mut names = reply.models.into_values().map(|model| model.provider_name);
    let Some(Some(name)) = names.next() else {
        return Ok(None);
    };
    Ok((!name.is_empty() && names.all(|other| other.as_ref() == Some(&name))).then_some(name))
}

/// Attachment facts the model's vendor documents. Missing facts stay unknown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AttachmentLimits {
    pub images_per_request: Option<u64>,
    pub image_bytes: Option<u64>,
    pub image_long_edge_px: Option<u64>,
    pub document_bytes: Option<u64>,
    pub document_bytes_per_request: Option<u64>,
}

/// Limits from one catalog read. A missing model row gives no attachment facts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ModelLimits {
    pub attachments: Option<AttachmentLimits>,
}

/// Decodes the attachment facts from a bare catalog reply.
pub fn limits(body: &[u8], (provider, model): &(String, String)) -> Result<ModelLimits, String> {
    let reply: Value = serde_json::from_slice(body)
        .map_err(|error| format!("a catalog reply this app cannot read: {error}"))?;
    let row = reply
        .get("models")
        .and_then(|models| models.get(format!("{provider}/{model}")));
    let limit = |name: &str| row.and_then(|row| row.get(name)).and_then(Value::as_u64);
    Ok(ModelLimits {
        attachments: row.map(|_| AttachmentLimits {
            images_per_request: limit("limit.images_per_request"),
            image_bytes: limit("limit.image_bytes"),
            image_long_edge_px: longest_image_edge(row),
            document_bytes: limit("limit.document_bytes"),
            document_bytes_per_request: limit("limit.document_bytes_per_request"),
        }),
    })
}

/// Conditional edges count images already in the conversation too. The app
/// cannot count that history reliably, so use the smallest documented edge
/// rather than risk sending an image larger than the current request permits.
fn longest_image_edge(row: Option<&Value>) -> Option<u64> {
    row.and_then(Value::as_object)?
        .iter()
        .filter(|(name, _)| {
            name.as_str() == "limit.image_long_edge_px"
                || name
                    .strip_prefix("limit.image_long_edge_px.above_images.")
                    .is_some_and(|threshold| threshold.parse::<u64>().is_ok())
        })
        .filter_map(|(_, value)| value.as_u64())
        .min()
}

/// Reads `key`'s limits from Fusiform. A refusal (the catalog covers no such
/// model, say) is an answer without limits; a failure to reach Fusiform, or
/// a catalog not ready yet, is an error, read again later.
pub async fn read(consumer: &SubcConsumer, key: &(String, String)) -> Result<ModelLimits, String> {
    let (target, identity, body) = request(Op::FusiformCatalogGet, &params(key));
    match call(consumer, target, identity, body, call_options()).await {
        Ok(bytes) => limits(&bytes, key),
        Err(CallError::Module(refusal)) if refusal_answers(&refusal.code) => {
            Ok(ModelLimits::default())
        }
        Err(error) => Err(super::out_of_reach("fusiform", &error)),
    }
}

/// Whether a refusal of a model's limits is the catalog's answer, kept for as
/// long as the app runs. Two refusals say only that it has no list to answer
/// from now, and keeping one would leave the model without attachment limits
/// until the app restarts: `unavailable`, which a fresh computer's catalog
/// gives until its first signed release is applied, and `catalog_withdrawn`,
/// given while the catalog doesn't trust its list.
fn refusal_answers(code: &str) -> bool {
    !matches!(code, "unavailable" | "catalog_withdrawn")
}

/// Where a model's catalog read stands.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Lookup {
    Reading,
    /// The catalog answered. Kept for as long as the app runs, including
    /// facts it doesn't know, so absent attachment facts cause no second read.
    Answered(ModelLimits),
    /// The read failed at this time; read again after [`RETRY_AFTER`].
    Failed(Instant),
}

/// The attachment facts read so far, by catalog [`key`].
#[derive(Default)]
pub struct Limits {
    known: HashMap<(String, String), Lookup>,
}

impl Limits {
    /// `key`'s attachment facts, once its model row has answered.
    pub fn attachments(&self, key: &(String, String)) -> Option<AttachmentLimits> {
        match self.known.get(key) {
            Some(Lookup::Answered(limits)) => limits.attachments,
            _ => None,
        }
    }

    /// Whether `key` should be read now: never read, or its last read failed
    /// at least [`RETRY_AFTER`] before `now`. Changes nothing, so a view can
    /// ask on every draw.
    pub fn due(&self, key: &(String, String), now: Instant) -> bool {
        match self.known.get(key) {
            None => true,
            Some(Lookup::Failed(at)) => now.saturating_duration_since(*at) >= RETRY_AFTER,
            Some(Lookup::Reading | Lookup::Answered(_)) => false,
        }
    }

    /// Marks `key` as being read.
    pub fn reading(&mut self, key: (String, String)) {
        self.known.insert(key, Lookup::Reading);
    }

    /// Records how `key`'s read ended at `now`: its limits when the
    /// catalog answered, an error when the read failed.
    pub fn read(
        &mut self,
        key: (String, String),
        outcome: Result<ModelLimits, String>,
        now: Instant,
    ) {
        let lookup = match outcome {
            Ok(limits) => Lookup::Answered(limits),
            Err(_) => Lookup::Failed(now),
        };
        self.known.insert(key, lookup);
    }
}

#[cfg(test)]
mod time_windows_tests;

#[cfg(test)]
mod tests {
    use subc_protocol::RouteTarget;

    use super::*;

    #[test]
    fn a_model_that_is_only_announced_is_no_choice() {
        let page: CatalogPage = serde_json::from_value(serde_json::json!({
            "models": {
                "maker/announced": {"model.name": "Announced", "model.status": "announced"},
                "maker/preview": {"model.name": "Preview", "model.status": "preview"},
                "maker/plain": {"model.name": "Plain"},
                "maker/odd": {"model.name": "Odd", "model.status": 3},
            },
            "next_page_token": null,
        }))
        .unwrap();
        let ids: Vec<_> = page.entries().map(|(id, _)| id).collect();
        assert_eq!(ids, ["maker/odd", "maker/plain", "maker/preview"]);
    }

    #[test]
    fn settings_model_catalog_reads_the_pinned_page_and_retirement() {
        let sample: Value =
            serde_json::from_slice(fixture_bytes!("fusiform-catalog/served-payloads.json"))
                .unwrap();
        let page: CatalogPage =
            serde_json::from_value(sample["catalog.get — first provider page"]["response"].clone())
                .unwrap();
        assert_eq!(page_params(None)["paged"], true);
        assert_eq!(
            page_params(page.next_page_token.as_deref())["page_token"],
            "v1-at:0:1000:000-page"
        );
        let entry = page.entries().next().unwrap().1;
        assert_eq!(entry.id, "000-page/m");
        assert_eq!(entry.provider, "Synthetic first provider");
        assert_eq!(entry.name.as_deref(), Some("Synthetic model"));
        assert!(!entry.retired);

        let page: CatalogPage = serde_json::from_value(
            sample["catalog.get — a named read of a retired model"]["response"].clone(),
        )
        .unwrap();
        let entry = page.entries().next().unwrap().1;
        assert_eq!(entry.id, "poe/google/veo-3");
        assert!(entry.retired);
    }

    #[test]
    fn provider_request_matches_the_provider_only_catalog_sample() {
        let fixtures: Value =
            serde_json::from_slice(fixture_bytes!("fusiform-catalog/served-payloads.json"))
                .unwrap();
        let case = &fixtures["catalog.get — a provider served only through curated rows"];
        let (target, _, body) = provider_request("exa");
        assert_eq!(
            target,
            RouteTarget::ToolProvider {
                module_id: "fusiform".into()
            }
        );
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap(),
            case["request"]
        );
        assert_eq!(
            decode_provider_name(&serde_json::to_vec(&case["response"]).unwrap()).unwrap(),
            None
        );

        let response = &fixtures["catalog.get — first provider page"]["response"];
        assert_eq!(
            decode_provider_name(&serde_json::to_vec(response).unwrap())
                .unwrap()
                .as_deref(),
            Some("Synthetic first provider")
        );
    }

    #[test]
    fn the_gateway_request_names_the_vendor_and_the_catalogs_own_word_for_a_gateway() {
        let (target, _, body) = gateway_request("openai");
        assert_eq!(
            target,
            RouteTarget::ToolProvider {
                module_id: "fusiform".into()
            }
        );
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap(),
            serde_json::json!({"name":"catalog.get", "arguments":{
                "provider_id":"openai", "auth_method":"gateway", "fact_prefixes":["model.name"]
            }})
        );
        // The catalog refuses a word for the key's kind that it doesn't know,
        // so the word is held to the one in its recorded read.
        let fixtures: Value =
            serde_json::from_slice(fixture_bytes!("fusiform-catalog/served-payloads.json"))
                .unwrap();
        assert_eq!(
            fixtures["apikey-vs-gateway anthropic"]["request"]["arguments"]["auth_method"],
            "gateway"
        );
    }

    #[test]
    fn provider_name_requires_agreement_and_treats_an_absent_name_as_unknown() {
        let agreeing = br#"{"result":{"models":{"one":{"provider.name":"Name"},"two":{"provider.name":"Name"}}}}"#;
        assert_eq!(
            decode_provider_name(agreeing).unwrap().as_deref(),
            Some("Name")
        );
        for reply in [
            r#"{"models":{"one":{"provider.name":"Name"},"two":{"provider.name":"Different"}}}"#,
            r#"{"models":{"one":{"provider.name":"Name"},"two":{}}}"#,
            r#"{"models":{}}"#,
        ] {
            assert_eq!(decode_provider_name(reply.as_bytes()).unwrap(), None);
        }
        assert!(decode_provider_name(br#"{"result":{"error":{"code":"store_error"}}}"#).is_err());
    }

    /// The reply Fusiform served for `case` in its recorded payloads.
    fn served(case: &str) -> (Vec<u8>, (String, String)) {
        let all: Value =
            serde_json::from_str(fixture!("fusiform-catalog/served-payloads.json")).unwrap();
        let case = &all[case];
        let arguments = &case["request"]["arguments"];
        let key = key(
            arguments["provider_id"].as_str().unwrap(),
            arguments["model_id"].as_str().unwrap(),
        );
        (serde_json::to_vec(&case["response"]).unwrap(), key)
    }

    #[test]
    fn attachment_limits_decode_first_party_bounds_and_are_kept_once_read() {
        let (body, model) = served("catalog.get — first-party attachment bounds");
        let limits = limits(&body, &model).unwrap();
        let expected = AttachmentLimits {
            images_per_request: Some(600),
            image_bytes: Some(7_500_000),
            image_long_edge_px: Some(3000),
            document_bytes: None,
            document_bytes_per_request: None,
        };
        assert_eq!(limits.attachments, Some(expected));
        let mut cache = Limits::default();
        let now = Instant::now();
        assert_eq!(cache.attachments(&model), None);
        cache.reading(model.clone());
        assert_eq!(cache.attachments(&model), None);
        cache.read(model.clone(), Ok(limits), now);
        assert_eq!(cache.attachments(&model), Some(expected));
        assert!(!cache.due(&model, now + RETRY_AFTER * 10));
    }

    #[test]
    fn attachment_limits_decode_both_document_byte_bounds() {
        let (body, model) = served("catalog.get — a per-document byte bound");
        assert_eq!(
            limits(&body, &model).unwrap().attachments,
            Some(AttachmentLimits {
                images_per_request: Some(1500),
                document_bytes: Some(50_000_000),
                document_bytes_per_request: Some(50_000_000),
                ..AttachmentLimits::default()
            })
        );
    }

    #[test]
    fn document_budget_decodes_pinned_catalog_replies() {
        for (body, provider, model, document_bytes, budget) in [
            (
                fixture!("document-budget-v1/openai-gpt-6.2-sol.json"),
                "openai",
                "gpt-6.2-sol",
                Some(50_000_000),
                Some(50_000_000),
            ),
            (
                fixture!("document-budget-v1/openai-gpt-5.4-mini.json"),
                "openai",
                "gpt-5.4-mini",
                None,
                None,
            ),
            (
                fixture!("document-budget-v1/anthropic-claude-opus-5-5.json"),
                "anthropic",
                "claude-opus-5-5",
                None,
                None,
            ),
        ] {
            let facts = limits(body.as_bytes(), &key(provider, model))
                .unwrap()
                .attachments
                .expect("the requested model is in the reply");
            assert_eq!(facts.document_bytes, document_bytes, "{provider}/{model}");
            assert_eq!(
                facts.document_bytes_per_request, budget,
                "{provider}/{model}"
            );
        }
    }

    #[test]
    fn attachment_limits_leave_gateway_and_missing_rows_unknown() {
        let (body, model) = served("catalog.get — a gateway without attachment bounds");
        assert_eq!(
            limits(&body, &model).unwrap().attachments,
            Some(AttachmentLimits::default())
        );
        assert_eq!(
            limits(&body, &key("unknown", "unknown:high"))
                .unwrap()
                .attachments,
            None
        );
    }

    #[test]
    fn attachment_limits_use_the_smallest_base_or_conditional_image_edge() {
        let model = key("anthropic", "conditional-model");
        for (facts, expected) in [
            (
                serde_json::json!({
                    "limit.image_long_edge_px": 8000,
                    "limit.image_long_edge_px.above_images.20": 3000,
                    "limit.image_long_edge_px.above_images.100": 2000,
                }),
                Some(2000),
            ),
            (
                serde_json::json!({
                    "limit.image_long_edge_px": 1000,
                    "limit.image_long_edge_px.above_images.20": 3000,
                }),
                Some(1000),
            ),
            (
                serde_json::json!({"limit.image_long_edge_px.above_images.20": 3000}),
                Some(3000),
            ),
            (
                serde_json::json!({
                    "limit.image_long_edge_px.above_images.20": null,
                    "limit.image_long_edge_px.above_images.100": "2000",
                    "limit.image_long_edge_px.above_images.invalid": 1,
                }),
                None,
            ),
            (serde_json::json!({}), None),
        ] {
            let body = serde_json::to_vec(
                &serde_json::json!({"models": {"anthropic/conditional-model": facts}}),
            )
            .unwrap();
            let decoded = limits(&body, &model).unwrap().attachments.unwrap();
            assert_eq!(decoded.image_long_edge_px, expected);
            assert_eq!(
                crate::attachments::bounds(Some(decoded)).image_long_edge_px,
                expected.unwrap_or(4096) as u32
            );
        }
    }

    /// Every row Fusiform serves decodes, whatever facts it adds: new rates,
    /// new `limit.` facts and curated wire facts sit beside the ones the app
    /// reads and must not stop it finding them.
    #[test]
    fn every_served_catalog_reply_decodes() {
        let all: Value =
            serde_json::from_str(fixture!("fusiform-catalog/served-payloads.json")).unwrap();
        let mut read = 0;
        for (case, served) in all.as_object().unwrap() {
            let arguments = &served["request"]["arguments"];
            if served["request"]["name"] != "catalog.get" || arguments["model_id"].is_null() {
                continue;
            }
            let key = key(
                arguments["provider_id"].as_str().unwrap(),
                arguments["model_id"].as_str().unwrap(),
            );
            let body = serde_json::to_vec(&served["response"]).unwrap();
            if served["response"].get("models").is_some() {
                limits(&body, &key).unwrap_or_else(|e| panic!("{case}: {e}"));
                read += 1;
            }
        }
        assert!(read > 40, "only {read} catalog replies were read");
    }

    #[test]
    fn an_effort_suffix_is_left_out_of_the_key() {
        assert_eq!(
            key("anthropic", "claude-opus-5-5:xhigh"),
            ("anthropic".into(), "claude-opus-5-5".into())
        );
    }

    #[test]
    fn a_catalog_not_ready_yet_is_read_again_and_other_refusals_are_answers() {
        // A fresh install answers `unavailable` until its first release.
        assert!(!refusal_answers("unavailable"));
        // It stops answering from a list it no longer trusts.
        assert!(!refusal_answers("catalog_withdrawn"));
        // The catalog covering no such model is its answer.
        assert!(refusal_answers("not_found"));
        assert!(refusal_answers("no_coverage"));
    }

    #[test]
    fn only_the_no_coverage_refusal_says_the_catalog_has_no_entry() {
        use subc_protocol::ErrorBody;

        let refused = |code: &str| CallError::Module(ErrorBody::new(code, "refused"));
        assert!(no_coverage(&refused("no_coverage")));
        assert!(!no_coverage(&refused("unavailable")));
        assert!(!no_coverage(&refused("bad_request")));
    }

    #[test]
    fn a_failed_read_waits_before_the_model_is_read_again() {
        let mut cache = Limits::default();
        let model = key("anthropic", "claude-opus-5-5");
        let at = Instant::now();
        assert!(cache.due(&model, at));
        cache.reading(model.clone());
        assert!(!cache.due(&model, at));
        cache.read(model.clone(), Err("no daemon".into()), at);
        assert!(!cache.due(&model, at + Duration::from_secs(30)));
        assert!(cache.due(&model, at + RETRY_AFTER));
        // An answer, even one without attachment facts, is kept.
        cache.read(model.clone(), Ok(ModelLimits::default()), at);
        assert!(!cache.due(&model, at + RETRY_AFTER * 10));
        let facts = AttachmentLimits {
            images_per_request: Some(20),
            ..AttachmentLimits::default()
        };
        cache.read(
            model.clone(),
            Ok(ModelLimits {
                attachments: Some(facts),
            }),
            at,
        );
        assert_eq!(cache.attachments(&model), Some(facts));
    }
}
