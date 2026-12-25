use alfonso_core::wire::transcript::{self, Part, Role};
use serde_json::Value;

#[test]
fn the_tool_step_joins_the_call_without_swallowing_the_final_reply() {
    let page = transcript::page(include_bytes!(
        "../../../fixtures/phone-reader-antigravity-v2/01-page.json"
    ))
    .unwrap();
    assert!(page.unreadable.is_empty(), "{:?}", page.unreadable);
    let [prompt, call, tool, answer] = page.messages.as_slice() else {
        panic!("expected the four recorded steps");
    };
    assert_eq!(prompt.role, Role::User);
    // The recording attributes the prompt to a module, not a person.
    // The replies carry completion times too, but the chat shows when
    // each message was written.
    assert_eq!(
        prompt
            .marks
            .sent_by
            .as_ref()
            .map(|sender| sender.module.as_str()),
        Some("prefrontal-core")
    );
    assert_eq!(
        [prompt, call, tool, answer].map(|row| row.created_at_ms),
        [
            1_797_315_799_290,
            1_797_315_799_301,
            1_797_315_799_307,
            1_797_315_799_358
        ]
        .map(Some)
    );
    assert_eq!(call.role, Role::Assistant);
    assert!(
        matches!(call.parts.as_slice(), [Part::Text(words), Part::Tool { tool, output_bytes: Some(14), .. }]
        if words == "I will echo the sample text." && tool == "mcp_thalamus_echo")
    );
    assert_eq!(tool.role, Role::Tool);
    assert!(tool.parts.is_empty());
    assert_eq!(answer.role, Role::Assistant);
    assert!(
        matches!(answer.parts.as_slice(), [Part::Text(words)] if words == "The echo is complete.")
    );
    let model = page.model.unwrap();
    assert_eq!(model.provider, "google");
    assert_eq!(model.model, "antigravity-gemini-4-neon");
    assert_eq!(page.last_run.unwrap().state, "completed");
}

#[test]
fn details_and_exact_reads_stay_on_the_recorded_harness() {
    assert!(transcript::hosted_by_runner("thalamus-harness"));
    let page: Value = serde_json::from_str(include_str!(
        "../../../fixtures/phone-reader-antigravity-v2/01-page.request.json"
    ))
    .unwrap();
    let details: Value = serde_json::from_str(include_str!(
        "../../../fixtures/phone-reader-antigravity-v2/02-details.request.json"
    ))
    .unwrap();
    let key = ("antigravity".to_owned(), "alfonso:head".to_owned());
    let exact = transcript::exact_params(&key, 2);
    let limits = transcript::attachment_details_params(&key);
    for field in ["harness", "session"] {
        assert_eq!(exact[field], page["params"][field]);
        assert_eq!(limits[field], details["params"][field]);
    }
    // The sample didn't request attachment limits. Missing isn't zero.
    let read = transcript::chat_details(include_bytes!(
        "../../../fixtures/phone-reader-antigravity-v2/02-details.json"
    ))
    .unwrap();
    assert!(read.attachments.is_none());
}

/// Antigravity's recording once its runner names its calls
/// (`phone-reader-antigravity-v3`): two turns, each calling the `echo` tool
/// once, the first answered and the second failed.
mod named_calls {
    use alfonso_core::clock::Zone;
    use alfonso_core::panes::call_dialog::{self, CallId, Tone};
    use alfonso_core::step_log::{self, OpenedStep, PartCard};
    use alfonso_core::wire::tool_display;
    use alfonso_core::wire::transcript::{self, Message, Part, Role};
    use serde_json::Value;

    const ANSWERED: &str = "step-1/e36ebbdc-136c-4752-b62e-2fde3cd5fce2";
    const FAILED: &str = "step-5/8ff9ba8c-03bf-4a02-b05c-0f82b24df7c5";
    const PIN: &str = "tp1:echo:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa:1";

    fn sample(name: &str) -> Vec<u8> {
        let path = format!(
            "{}/../../fixtures/phone-reader-antigravity-v3/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        std::fs::read(&path).unwrap_or_else(|error| panic!("{path}: {error}"))
    }

    fn messages() -> Vec<Message> {
        let page = transcript::page(&sample("page.json")).unwrap();
        assert!(page.unreadable.is_empty(), "{:?}", page.unreadable);
        page.messages
    }

    /// The one call `message` holds, with where it sits in the message.
    fn the_call(message: &Message) -> (usize, &Part) {
        let calls: Vec<_> = message
            .parts
            .iter()
            .enumerate()
            .filter(|(_, part)| matches!(part, Part::Tool { .. }))
            .collect();
        assert_eq!(calls.len(), 1, "{}", message.message_id);
        calls[0]
    }

    /// The live tool frames of the recorded watch, by their call key and
    /// phase, as the runner sent them.
    fn live_frames() -> Vec<Value> {
        let notice: Value = serde_json::from_slice(&sample("live-03-watch-notice.json")).unwrap();
        notice["frames"]
            .as_array()
            .unwrap()
            .iter()
            .map(|one| one["frame"].clone())
            .collect()
    }

    #[test]
    fn the_requests_name_the_antigravity_chat() {
        for name in [
            "page.request.json",
            "live-01-session.display_watch.request.json",
        ] {
            let request: Value = serde_json::from_slice(&sample(name)).unwrap();
            assert_eq!(request["params"]["harness"], "antigravity", "{name}");
            assert_eq!(request["params"]["session"], "alfonso:head", "{name}");
        }
    }

    /// Each stored call carries its key, its tool version and its start and
    /// finish times, and its tool card is found by that key and version.
    /// The answered call reads as done and the failed one as failed, each
    /// with its recorded output size.
    #[test]
    fn each_stored_call_carries_its_key_times_and_ending() {
        let messages = messages();
        let roles: Vec<_> = messages.iter().map(|m| m.role.clone()).collect();
        assert_eq!(
            roles,
            [
                Role::User,
                Role::Assistant,
                Role::Tool,
                Role::Assistant,
                Role::User,
                Role::Assistant,
                Role::Tool,
                Role::Assistant
            ]
        );
        for (at, key, started, finished, failed, bytes, outcome, tone) in [
            (
                1,
                ANSWERED,
                1_797_666_691_310,
                1_797_666_691_311,
                None,
                14,
                "Done",
                Tone::Muted,
            ),
            (
                5,
                FAILED,
                1_797_666_691_475,
                1_797_666_691_475,
                Some(true),
                48,
                "Failed",
                Tone::Danger,
            ),
        ] {
            let message = &messages[at];
            let (index, part) = the_call(message);
            let Part::Tool {
                tool,
                call_key,
                schema_pin,
                started_at_ms,
                finished_at_ms,
                is_error,
                output_bytes,
                unanswered,
                ..
            } = part
            else {
                unreachable!()
            };
            assert_eq!(tool, "mcp_thalamus_echo");
            assert_eq!(call_key.as_deref(), Some(key));
            assert_eq!(schema_pin.as_deref(), Some(PIN));
            assert_eq!(*started_at_ms, Some(started), "{key}");
            assert_eq!(*finished_at_ms, Some(finished), "{key}");
            assert_eq!(*is_error, failed, "{key}");
            assert_eq!(*output_bytes, Some(bytes), "{key}");
            assert!(unanswered.is_none(), "{key}");

            let ended = call_dialog::outcome(part).unwrap();
            assert_eq!((ended.label.as_ref(), ended.tone), (outcome, tone), "{key}");
            assert!(!ended.running, "{key}");
            let id = CallId {
                message: message.message_id.clone(),
                part: index,
            };
            assert_eq!(id.find(&messages).map(|(_, found)| found), Some(part));
            let raw = call_dialog::raw(&id, part, None).unwrap();
            assert_eq!(raw.output.bytes, Some(bytes), "{key}");
            assert_eq!(raw.output.size(), format!("{bytes} B"), "{key}");

            // The tool card's lookup goes by the key and the version.
            let card = tool_display::Call::of(part).unwrap();
            assert_eq!(card.key, key);
            assert_eq!(card.pin, PIN);
            assert_eq!(card.finished_at_ms, Some(finished));
            assert_eq!(card.facts["phase"], "answered", "{key}");
            assert_eq!(card.facts["startedAtMs"], started, "{key}");
            assert_eq!(
                card.facts["isError"],
                failed.map_or(Value::Null, Value::Bool)
            );
            assert_eq!(card.facts["outputBytes"], bytes, "{key}");
            // Another message holding the call finds the same call by its key.
            let mut whole = message.clone();
            whole.parts.insert(0, Part::Text("inserted".into()));
            assert_eq!(id.in_whole(part, &whole), Some(part), "{key}");
        }
    }

    /// The live feed's frames carry the same key, version and times as the
    /// page's copy of each call, and the failed call's answer comes live too.
    #[test]
    fn the_live_frames_match_the_page() {
        let messages = messages();
        let frames = live_frames();
        let phases: Vec<_> = frames
            .iter()
            .map(|frame| {
                (
                    frame["callKey"].as_str().unwrap(),
                    frame["phase"].as_str().unwrap(),
                )
            })
            .collect();
        assert_eq!(
            phases,
            [
                (ANSWERED, "running"),
                (ANSWERED, "answered"),
                (FAILED, "running"),
                (FAILED, "answered")
            ]
        );
        for frame in &frames {
            let key = frame["callKey"].as_str().unwrap();
            let message = messages
                .iter()
                .find(|m| m.message_id == frame["messageID"].as_str().unwrap())
                .unwrap();
            let Part::Tool {
                call_key,
                call_id,
                schema_pin,
                started_at_ms,
                finished_at_ms,
                is_error,
                output_bytes,
                ..
            } = the_call(message).1
            else {
                unreachable!()
            };
            assert_eq!(call_key.as_deref(), Some(key));
            assert_eq!(call_id.as_deref(), frame["callId"].as_str());
            assert_eq!(schema_pin.as_deref(), frame["schemaPin"].as_str());
            assert_eq!(*started_at_ms, frame["startedAtMs"].as_u64(), "{key}");
            if frame["phase"] == "answered" {
                assert_eq!(*finished_at_ms, frame["finishedAtMs"].as_u64(), "{key}");
                assert_eq!(*output_bytes, frame["outputBytes"].as_u64(), "{key}");
                assert_eq!(
                    is_error.unwrap_or(false),
                    frame["isError"].as_bool().unwrap_or(false),
                    "{key}"
                );
            } else {
                assert!(frame.get("finishedAtMs").is_none(), "{key}");
            }
        }
    }

    /// The step log lists each written step once, leaving out the empty
    /// tool rows, and opens each call with its time and size, the failed
    /// one marked failed.
    #[test]
    fn the_step_log_shows_each_call_once_with_its_ending() {
        let messages = messages();
        let steps: Vec<_> = step_log::steps_of(&messages)
            .map(|(_, m)| m.message_id.as_str())
            .collect();
        assert_eq!(
            steps,
            ["step-0", "step-1", "step-3", "step-4", "step-5", "step-7"]
        );
        for (at, failed, figures) in [(1, false, "0.00 s · 14 B"), (5, true, "0.00 s · 48 B")] {
            let line = step_log::line(&messages, at, false, None, Zone::default()).unwrap();
            assert_eq!(line.text, "mcp_thalamus_echo");
            assert!(line.opens);
            let Some(OpenedStep::Message(details)) =
                step_log::details(&messages[at], &line, None, None, |_| false)
            else {
                panic!("step {at} doesn't open");
            };
            let calls: Vec<_> = details
                .parts
                .iter()
                .filter_map(|shown| match &shown.card {
                    PartCard::Call(call) => Some((shown.index, call)),
                    _ => None,
                })
                .collect();
            let [(index, call)] = calls.as_slice() else {
                panic!("step {at} shows {} calls", calls.len());
            };
            assert_eq!(*index, 1);
            assert_eq!(call.tool, "mcp_thalamus_echo");
            assert_eq!(call.failed, failed, "step {at}");
            assert_eq!(call.duration_size, figures, "step {at}");
        }
    }
}
