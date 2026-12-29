//! A list of transcription models cannot say whether any accepts WAV. Ask
//! Routing to preview a match without selecting an engine or starting a job.

use super::{Audio, CONSUMER, Conn, KIND, MIME, Op, Value, call_options, decode, json};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Availability {
    Ready,
    NoMatch,
    Unknown,
}

fn params(audio: Audio, bias: bool) -> Value {
    let mut request = json!({
        "consumer":CONSUMER, "kind":KIND, "privacy":audio.wire(),
        "requirements":{"format":MIME}
    });
    if bias {
        request["requirements"]["bias"] = true.into();
    }
    request
}

pub async fn preview(conn: &Conn, audio: Audio, bias: bool) -> Availability {
    let Conn::Here(consumer) = conn else {
        return Availability::Unknown;
    };
    let query = params(audio, bias);
    let Ok(bytes) =
        crate::wire::call_routing(consumer, Op::RoutingWhatIf, &query, call_options()).await
    else {
        return Availability::Unknown;
    };
    read(&bytes)
}

fn read(bytes: &[u8]) -> Availability {
    let Ok(value) = decode::<Value>(bytes) else {
        return Availability::Unknown;
    };
    let Some([answer]) = value["results"].as_array().map(Vec::as_slice) else {
        return Availability::Unknown;
    };
    if value["consumer"] != CONSUMER {
        return Availability::Unknown;
    }
    let refusal = &answer["refusal"];
    let detail = &refusal["detail"];
    match answer.get("pick") {
        Some(pick)
            if refusal.is_null()
                && pick["route"].as_str().is_some_and(|s| !s.trim().is_empty()) =>
        {
            Availability::Ready
        }
        Some(Value::Null)
            if ![refusal, detail]
                .iter()
                .any(|r| r["retryable"] == true || r.get("retry_after_ms").is_some()) =>
        {
            match (refusal["code"].as_str(), detail["reason"].as_str()) {
                (Some("no_route"), Some("no_available_model" | "missing_capability"))
                | (Some("no_engine"), _)
                | (Some("pin_unavailable"), Some("not_available")) => Availability::NoMatch,
                _ => Availability::Unknown,
            }
        }
        _ => Availability::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_check_names_the_format_and_privacy_but_never_audio_or_a_provider() {
        for (audio, privacy) in [
            (Audio::StaysHere, "local_only"),
            (Audio::MayLeave, "remote_allowed"),
        ] {
            let mut expected = json!({"consumer":"colliculus.voice_message","kind":"transcribe","privacy":privacy,"requirements":{"format":"audio/wav"}});
            assert_eq!(params(audio, false), expected);
            expected["requirements"]["bias"] = true.into();
            assert_eq!(params(audio, true), expected);
        }
    }

    #[test]
    fn only_a_matching_answer_can_start_the_microphone() {
        let reply = |row: Value| {
            read(
                &serde_json::to_vec(&json!({"result":{"consumer":CONSUMER,"results":[row]}}))
                    .unwrap(),
            )
        };
        assert_eq!(
            reply(json!({"pick":{"route":"local/example"}})),
            Availability::Ready
        );
        let mut no = json!({"code":"no_route","detail":{"reason":"no_available_model"}});
        assert_eq!(
            reply(json!({"pick":null,"refusal":no})),
            Availability::NoMatch
        );
        assert_eq!(reply(json!({"refusal":no})), Availability::Unknown);
        no["detail"]["retry_after_ms"] = 100.into();
        for row in [
            json!({"pick":null,"refusal":no}),
            json!({"pick":null}),
            json!({"pick":{"route":" "}}),
            json!({"pick":{"route":"local/example"},"refusal":no}),
        ] {
            assert_eq!(reply(row), Availability::Unknown);
        }
        assert_eq!(read(br#"{"result":{"consumer":"another","results":[{"pick":{"route":"local/example"}}]}}"#), Availability::Unknown);
        assert_eq!(read(b"{}"), Availability::Unknown);
    }
}
