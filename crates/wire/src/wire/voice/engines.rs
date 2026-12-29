//! Readiness for the models in the voice message setting. The module lists
//! engines for other tasks too; a live call is not a transcription test.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::{Value, json};
use subc_client_rs::SubcConsumer;

use crate::wire::{Op, call, call_options, decode, request};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Ready,
    NeedsKey,
    SignInAgain,
    NotInstalled,
    Downloadable,
    Unavailable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Engines {
    models: BTreeMap<String, State>,
    automatic: Option<String>,
}

impl Engines {
    pub fn state(&self, value: &str) -> Option<State> {
        self.models.get(value).copied()
    }

    /// When no local model is preferred, Routing chooses at recording time.
    pub fn automatic(&self) -> Option<&str> {
        self.automatic.as_deref()
    }

    /// `not_installed` can mean the local engine itself is missing. Only
    /// its own catalog can confirm a download that can run here and its size.
    pub fn with_local_models(mut self, models: &[crate::wire::speech_models::Model]) -> Self {
        use crate::wire::speech_models::Install;
        for (value, state) in &mut self.models {
            let Some(id) = value.strip_prefix("local/") else {
                continue;
            };
            let mut matching = models.iter().filter(|row| row.id == id);
            if *state == State::NotInstalled
                && let (Some(row), None) = (matching.next(), matching.next())
                && matches!(row.install_state, Install::NotInstalled | Install::Stale)
                && row.runs()
                && row.size().is_some()
                && row.download_job_id.is_none()
            {
                *state = State::Downloadable;
            }
        }
        self
    }
}

#[derive(Deserialize)]
struct Reply {
    automatic: Option<String>,
    engines: Vec<Value>,
}

#[derive(Deserialize)]
struct Engine {
    kind: String,
    provider: String,
    model: String,
    local: bool,
    state: String,
}

pub fn from_reply(body: &[u8]) -> Result<Engines, serde_json::Error> {
    let reply: Reply = decode(body)?;
    let mut models = BTreeMap::new();
    for (index, row) in reply.engines.into_iter().enumerate() {
        let Ok(engine) = serde_json::from_value::<Engine>(row) else {
            crate::log_line!("voice: unreadable engine at row {index}");
            continue;
        };
        if engine.kind != super::KIND {
            continue;
        }
        if engine.local != (engine.provider == "local")
            || engine.provider.is_empty()
            || engine.provider.contains('/')
            || engine.model.is_empty()
        {
            crate::log_line!("voice: inconsistent engine at row {index}");
            continue;
        }
        let state = match engine.state.as_str() {
            "ready" => State::Ready,
            "needs_key" if !engine.local => State::NeedsKey,
            "sign_in_again" if !engine.local => State::SignInAgain,
            "not_installed" if engine.local => State::NotInstalled,
            _ => State::Unavailable,
        };
        // Two readings of the same model cannot establish a single remedy.
        models
            .entry(format!("{}/{}", engine.provider, engine.model))
            .and_modify(|previous| *previous = State::Unavailable)
            .or_insert(state);
    }
    let automatic = reply
        .automatic
        .filter(|name| name.starts_with("local/") && models.get(name) == Some(&State::Ready));
    Ok(Engines { models, automatic })
}

pub async fn read(consumer: &SubcConsumer) -> Option<Engines> {
    let (target, identity, body) = request(Op::ColliculusEngines, &json!({}));
    let bytes = call(consumer, target, identity, body, call_options())
        .await
        .ok()?;
    let list = from_reply(&bytes).ok()?;
    if list
        .models
        .values()
        .any(|state| *state == State::NotInstalled)
        && let Ok(models) = crate::wire::speech_models::read(consumer).await
    {
        return Some(list.with_local_models(&models));
    }
    Some(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIXED: &[u8] = include_bytes!("../../../../../fixtures/engines-read-v1/mixed.json");
    const NO_LOCAL: &[u8] =
        include_bytes!("../../../../../fixtures/engines-read-v1/no_local_engine.json");
    const REFUSED: &[u8] =
        include_bytes!("../../../../../fixtures/engines-read-v1/refused_plain_direct.json");

    #[test]
    fn the_local_read_has_no_recording_or_chat() {
        let op = Op::ColliculusEngines;
        assert_eq!(op.module(), "colliculus");
        assert_eq!(op.far_module(), None);
        let (_, _, bytes) = request(op, &json!({}));
        assert_eq!(
            serde_json::from_slice::<Value>(&bytes).unwrap(),
            json!({"method":"colliculus.engines", "params":{}})
        );
        assert!(from_reply(REFUSED).is_err());
        assert!(
            from_reply(
                br#"{"code":"unknown_agent","detail":{"causes":[{"code":"fonso_has_no_chat"}]}}"#
            )
            .is_err()
        );
    }

    #[test]
    fn no_other_state_establishes_a_missing_key_or_a_download() {
        let mut reply: Value = serde_json::from_slice(MIXED).unwrap();
        for state in [
            "keys_unread",
            "key_not_accepted",
            "switched_off",
            "no_price",
            "withdrawn",
            "catalog_unavailable",
            "cant_run",
            "check_failed",
            "not_answering",
            "unknown",
        ] {
            let rows = reply["result"]["engines"].as_array_mut().unwrap();
            for row in rows {
                row["state"] = json!(state);
            }
            let list = from_reply(&serde_json::to_vec(&reply).unwrap()).unwrap();
            assert_eq!(list.automatic(), None, "{state}");
            assert_eq!(list.models.len(), 4);
            assert!(
                list.models.values().all(|s| *s == State::Unavailable),
                "{state}"
            );
        }
    }

    #[test]
    fn automatic_is_reported_only_for_a_ready_local_model() {
        let list = from_reply(MIXED).unwrap();
        assert_eq!(list.automatic(), Some("local/qwen3-asr-1.7b"));
        assert_eq!(
            list.state("local/parakeet-tdt-0.6b-v3"),
            Some(State::NotInstalled)
        );
        assert_eq!(
            list.state("google/gemini-4-hydrogen"),
            Some(State::NeedsKey)
        );
        assert_eq!(
            list.state("openai/gpt-transcribe"),
            Some(State::SignInAgain)
        );
        assert_eq!(list.state("openai-platform/gpt-transcribe"), None);
        let list = from_reply(NO_LOCAL).unwrap();
        assert_eq!(list.automatic(), None);
        assert_eq!(
            list.state("local/qwen3-asr-1.7b"),
            Some(State::NotInstalled)
        );
    }

    #[test]
    fn unrelated_rows_cannot_prove_readiness_or_a_remedy() {
        let mut reply: Value = serde_json::from_slice(MIXED).unwrap();
        let rows = reply["result"]["engines"].as_array_mut().unwrap();
        rows[0]["kind"] = json!("realtime");
        rows[1]["state"] = json!("future_kind");
        rows.push(rows[2].clone());
        rows.push(json!({}));
        let list = from_reply(&serde_json::to_vec(&reply).unwrap()).unwrap();
        assert_eq!(list.automatic(), None);
        assert_eq!(list.state("google/gemini-4-hydrogen"), None);
        assert_eq!(list.state("local/qwen3-asr-1.7b"), Some(State::Unavailable));
        assert_eq!(
            list.state("local/parakeet-tdt-0.6b-v3"),
            Some(State::Unavailable)
        );
        assert_eq!(
            list.state("openai/gpt-transcribe"),
            Some(State::SignInAgain)
        );
    }
}
