//! Occipital's display names, shared by every chat regardless of its host.

use std::{
    collections::{BTreeMap, HashSet},
    time::{Duration, Instant},
};

use serde::Deserialize;
use serde_json::{Value, json};
use subc_client_rs::{CallError, SubcConsumer};

use super::{Op, call, call_options, request};

pub use alfonso_chat::model_names::*;

pub const MAX_IDS: usize = 64;
pub const KEEP_FOR: Duration = Duration::from_secs(30 * 60);
pub const RETRY_AFTER: Duration = Duration::from_secs(60);

fn request_ids(ids: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    ids.iter()
        .filter(|id| !id.is_empty() && id.len() <= 256 && seen.insert(id.as_str()))
        .take(MAX_IDS)
        .cloned()
        .collect()
}

/// One bounded batch, keeping the first occurrence of each readable id.
pub fn params(ids: &[String]) -> Value {
    json!({"ids": request_ids(ids)})
}

/// Successes must carry `result`; bare module refusals are errors, not names.
pub fn names(body: &[u8]) -> Result<Names, String> {
    #[derive(Deserialize)]
    struct Answer {
        models: BTreeMap<String, Value>,
    }
    #[derive(Deserialize)]
    struct Refusal {
        code: String,
        message: String,
    }
    if let Ok(refusal) = serde_json::from_slice::<Refusal>(body) {
        return Err(super::read_refusal(
            "occipital",
            "the model names",
            &refusal.code,
            &refusal.message,
            true,
            None,
        ));
    }
    let answer: Answer =
        super::decode(body).map_err(|error| format!("Model names could not be read: {error}"))?;
    answer
        .models
        .into_iter()
        .map(|(id, value)| {
            let name = if value.as_object().is_some_and(|object| object.is_empty()) {
                None
            } else {
                Some(
                    serde_json::from_value(value)
                        .map_err(|error| format!("A model name could not be read: {error}"))?,
                )
            };
            Ok((id, name))
        })
        .collect()
}

pub async fn read(consumer: &SubcConsumer, ids: &[String]) -> Result<Names, String> {
    let params = params(ids);
    if params["ids"].as_array().is_none_or(|ids| ids.is_empty()) {
        return Err("No model ids to read.".into());
    }
    let (target, identity, body) = request(Op::OccipitalModelNames, &params);
    match call(consumer, target, identity, body, call_options()).await {
        Ok(bytes) => names(&bytes),
        Err(CallError::Module(refusal)) => Err(super::read_refusal(
            "occipital",
            "the model names",
            &refusal.code,
            &refusal.message,
            true,
            None,
        )),
        Err(error) => Err(super::out_of_reach("Model names", &error)),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Held {
    name: Option<ModelName>,
    expires: Instant,
}

#[derive(Default, Debug, PartialEq, Eq)]
pub struct ModelNames {
    known: BTreeMap<String, Held>,
    reading: Vec<String>,
    retry_at: Option<Instant>,
}

impl ModelNames {
    /// Answers still within their lifetime, including explicit no-name answers.
    pub fn held(&self, now: Instant) -> Names {
        self.known
            .iter()
            .filter(|(_, held)| now < held.expires)
            .map(|(id, held)| (id.clone(), held.name.clone()))
            .collect()
    }

    /// A read-only check: calling this on every draw must not cause another draw.
    pub fn due(&self, ids: &[String], now: Instant) -> Option<Vec<String>> {
        if !self.reading.is_empty() || self.retry_at.is_some_and(|at| now < at) {
            return None;
        }
        let missing: Vec<String> = ids
            .iter()
            .filter(|id| self.known.get(*id).is_none_or(|held| now >= held.expires))
            .cloned()
            .collect();
        let batch = request_ids(&missing);
        (!batch.is_empty()).then_some(batch)
    }

    /// Starts at most one read, after the driver has found a connection.
    pub fn begin(&mut self, ids: &[String], now: Instant) -> Option<Vec<String>> {
        let batch = self.due(ids, now)?;
        self.reading = batch.clone();
        Some(batch)
    }

    /// Failed or incomplete reads retain prior answers and pause before retrying.
    pub fn apply(&mut self, outcome: Result<Names, String>, now: Instant) {
        let asked = std::mem::take(&mut self.reading);
        if asked.is_empty() {
            return;
        }
        let Ok(mut names) = outcome else {
            self.retry_at = Some(now + RETRY_AFTER);
            return;
        };
        self.known.retain(|_, held| now < held.expires);
        let mut complete = true;
        for id in asked {
            if let Some(name) = names.remove(&id) {
                self.known.insert(
                    id,
                    Held {
                        name,
                        expires: now + KEEP_FOR,
                    },
                );
            } else {
                // An omitted answer makes no claim, unlike an explicit empty object.
                complete = false;
            }
        }
        self.retry_at = (!complete).then_some(now + RETRY_AFTER);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &[u8] =
        include_bytes!("../../../../fixtures/phone-reader-model-names-v1/01-names.json");

    fn sample_ids() -> Vec<String> {
        [
            ("claude-sonnet-4-5", Some("anthropic")),
            ("openai/gpt-6.1-sol:xhigh", Some("openai")),
            ("claude-sonnet-4-5:high", Some("anthropic-platform")),
            ("@cf/cloudflare/clef", Some("cloudflare-workers-ai")),
            ("claude-sonnet-4-5", None),
            ("google/veo-3", Some("poe")),
        ]
        .map(|(model, provider)| id(model, provider))
        .into()
    }

    #[test]
    fn model_names_request_matches_tagged_request() {
        let expected: Value = serde_json::from_slice(include_bytes!(
            "../../../../fixtures/phone-reader-model-names-v1/01-names.request.json"
        ))
        .unwrap();
        let (target, _, body) = request(Op::OccipitalModelNames, &params(&sample_ids()));
        assert_eq!(serde_json::from_slice::<Value>(&body).unwrap(), expected);
        assert_eq!(Op::OccipitalModelNames.module(), "occipital");
        assert_eq!(
            target,
            super::super::RouteTarget::ManagementSurface {
                module_id: "occipital".into()
            }
        );
    }

    #[test]
    fn model_names_tagged_answers_and_refusal_keep_their_meaning() {
        let names = names(SAMPLE).unwrap();
        assert_eq!(names.len(), 6);
        let sonnet = names["anthropic/claude-sonnet-4-5"].as_ref().unwrap();
        assert_eq!(sonnet.name, "Claude Sonnet 4.5 (latest)");
        assert_eq!(sonnet.provider.as_deref(), Some("Anthropic"));
        assert_eq!(sonnet.variant, None);
        let sol = names["openai/gpt-6.1-sol:xhigh"].as_ref().unwrap();
        assert_eq!(sol.name, "GPT-6.1 Sol");
        assert_eq!(sol.provider.as_deref(), Some("OpenAI"));
        assert_eq!(sol.variant.as_deref(), Some("xhigh"));
        let alias = names["anthropic-platform/claude-sonnet-4-5:high"]
            .as_ref()
            .unwrap();
        assert_eq!(alias.name, "Claude Sonnet 4.5 (latest)");
        assert_eq!(alias.provider.as_deref(), Some("Anthropic"));
        assert_eq!(alias.variant.as_deref(), Some("high"));
        let clef = names["cloudflare-workers-ai/@cf/cloudflare/clef"]
            .as_ref()
            .unwrap();
        assert_eq!(clef.name, "Clef");
        assert_eq!(clef.provider, None);
        assert_eq!(clef.variant, None);
        assert_eq!(names["claude-sonnet-4-5"], None);
        assert_eq!(names["poe/google/veo-3"], None);
        let refusal = super::names(include_bytes!(
            "../../../../fixtures/phone-reader-model-names-v1/02-too-many-ids.json"
        ))
        .unwrap_err();
        assert_eq!(refusal, "Chat Views couldn’t give the model names.");
        assert!(
            super::names(
                br#"{"code":"provider_unavailable","message":"Try later","retryable":true}"#
            )
            .is_err()
        );
    }

    #[test]
    fn model_names_require_wrapped_success_and_readable_answers() {
        assert!(names(br#"{"models":{}}"#).is_err());
        for answer in [json!(null), json!(42), json!({"variant":"high"})] {
            assert!(
                names(&serde_json::to_vec(&json!({"result":{"models":{"id":answer}}})).unwrap())
                    .is_err()
            );
        }
    }

    #[test]
    fn model_names_fallback_words_use_names_variants_and_raw_ids() {
        let names = names(SAMPLE).unwrap();
        assert_eq!(
            fallback_words(
                "claude-fable-5-2",
                "anthropic/claude-sonnet-4-5",
                &names,
                sentences::Language::English
            ),
            "Answered by Claude Sonnet 4.5 (latest) instead of claude-fable-5-2"
        );
        assert_eq!(
            fallback_words(
                "anthropic/claude-sonnet-4-5",
                "openai/gpt-6.1-sol:xhigh",
                &names,
                sentences::Language::English,
            ),
            "Answered by GPT-6.1 Sol (xhigh) instead of Claude Sonnet 4.5 (latest)"
        );
        assert_eq!(
            fallback_words(
                "anthropic-platform/claude-sonnet-4-5:high",
                "poe/google/veo-3",
                &names,
                sentences::Language::English,
            ),
            "Answered by poe/google/veo-3 instead of Claude Sonnet 4.5 (latest) (high)"
        );
        assert_eq!(
            fallback_words(
                "claude-sonnet-4-5",
                "provider/unknown",
                &names,
                sentences::Language::English
            ),
            "Answered by provider/unknown instead of claude-sonnet-4-5"
        );
        let held = BTreeMap::from([
            (
                "claude-fable-5-2".into(),
                Some(ModelName {
                    name: "Claude Fable 5.2".into(),
                    provider: None,
                    variant: None,
                }),
            ),
            (
                "claude-opus-4-8".into(),
                Some(ModelName {
                    name: "Claude Opus 4.8".into(),
                    provider: None,
                    variant: None,
                }),
            ),
        ]);
        assert_eq!(
            fallback_words(
                "claude-fable-5-2",
                "claude-opus-4-8",
                &held,
                sentences::Language::English
            ),
            "Answered by Claude Opus 4.8 instead of Claude Fable 5.2"
        );
    }

    #[test]
    fn model_names_hold_names_and_explicit_absences_for_thirty_minutes() {
        let now = Instant::now();
        let ids = sample_ids();
        let mut state = ModelNames::default();
        let unchanged = ModelNames::default();
        assert_eq!(state.due(&ids, now), Some(ids.clone()));
        assert_eq!(state.due(&ids, now), Some(ids.clone()));
        assert_eq!(state, unchanged);
        assert_eq!(state.begin(&ids, now), Some(ids.clone()));
        assert!(state.due(&ids, now).is_none());
        assert!(state.begin(&ids, now).is_none());
        state.apply(names(SAMPLE), now);
        let before_expiry = now + Duration::from_secs(1799);
        assert_eq!(state.held(before_expiry), names(SAMPLE).unwrap());
        assert!(state.due(&ids, before_expiry).is_none());
        let expired = now + Duration::from_secs(1800);
        assert!(state.held(expired).is_empty());
        assert_eq!(state.due(&ids, expired), Some(ids));
    }

    #[test]
    fn model_names_failed_read_waits_and_preserves_held_answers() {
        let now = Instant::now();
        let mut state = ModelNames::default();
        let held_ids = sample_ids();
        state.begin(&held_ids, now).unwrap();
        state.apply(names(SAMPLE), now);
        let missing = vec!["provider/requested".into()];
        state.begin(&missing, now).unwrap();
        state.apply(Err("provider_unavailable".into()), now);
        assert_eq!(state.held(now), names(SAMPLE).unwrap());
        assert!(state.due(&missing, now).is_none());
        assert!(state.due(&missing, now + Duration::from_secs(59)).is_none());
        assert_eq!(
            state.due(&missing, now + Duration::from_secs(60)),
            Some(missing)
        );
    }

    #[test]
    fn model_names_split_and_deduplicate_more_than_sixty_four_ids() {
        let now = Instant::now();
        let mut ids: Vec<String> = (0..130).map(|i| format!("provider/model-{i}")).collect();
        ids.extend(ids.clone());
        let mut state = ModelNames::default();
        let mut batches = Vec::new();
        let mut asked = HashSet::new();
        while state.due(&ids, now).is_some() {
            let batch = state.begin(&ids, now).unwrap();
            let wire_ids = params(&batch)["ids"].as_array().unwrap().clone();
            assert!(!wire_ids.is_empty() && wire_ids.len() <= 64);
            for id in &batch {
                assert!(asked.insert(id.clone()));
            }
            batches.push(batch.len());
            state.apply(Ok(batch.into_iter().map(|id| (id, None)).collect()), now);
        }
        assert_eq!(batches, vec![64, 64, 2]);
        assert_eq!(asked.len(), 130);
        assert_eq!(params(&ids)["ids"].as_array().unwrap().len(), 64);
        assert_eq!(
            params(&["id".into(), "id".into(), "".into(), "x".repeat(257)]),
            json!({"ids":["id"]})
        );
    }

    #[test]
    fn model_names_omitted_answers_retry_but_empty_objects_are_held() {
        let now = Instant::now();
        let ids = vec!["missing".into(), "unnamed".into()];
        let mut state = ModelNames::default();
        state.begin(&ids, now).unwrap();
        state.apply(Ok(BTreeMap::from([("unnamed".into(), None)])), now);
        assert!(state.due(&ids, now).is_none());
        assert_eq!(
            state.due(&ids, now + Duration::from_secs(60)),
            Some(vec!["missing".into()])
        );
    }
}
