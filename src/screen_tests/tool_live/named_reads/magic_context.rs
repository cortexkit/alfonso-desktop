//! Real Chat Views replies for Magic Context. Reopening a call must retain
//! the stored text even if a current memory or note is no longer available.

use super::*;

fn mc_recording(name: &str) -> Vec<u8> {
    fixture("phone-reader-mc-tool-views-v1", name)
}

fn with_stored_reply(chat: &ChatKey, stored: &Message, key: &str) -> String {
    let file = format!("07-call-{key}");
    let request = json_of(&mc_recording(&format!("{file}.request")));
    assert_eq!(request["method"], "session.transcript_page");
    assert_eq!(request["params"]["harness"], "broca");
    let ordinal = stored.ordinal.unwrap();
    let mut sent = transcript::exact_params(chat, ordinal);
    assert_eq!(chat.0, "broca");
    assert_eq!(sent["messageOrdinal"], ordinal);
    // Broca is the default when the app omits the harness.
    sent["harness"] = json!("broca");
    assert_eq!(sent, request["params"]);
    let body = mc_recording(&file);
    assert!(
        transcript::exact_message(&body, "different-id", sentences::Language::English).is_err()
    );
    let exact =
        transcript::exact_message(&body, &stored.message_id, sentences::Language::English).unwrap();
    assert_eq!(exact.message.ordinal, Some(ordinal));
    assert!(exact.unavailable.is_none());
    let [
        Part::Tool {
            call_key: Some(actual),
            content: Some(text),
            output_bytes: Some(size),
            finished_at_ms: Some(_),
            is_error,
            schema_pin: Some(pin),
            ..
        },
    ] = exact.message.parts.as_slice()
    else {
        panic!("missing stored reply: {key}")
    };
    assert_eq!(actual.as_str(), key);
    assert_eq!(is_error.unwrap_or(false), key.ends_with("-red"));
    let record = json_of(&body);
    let part = &record["result"]["messages"][0]["parts"][0];
    assert!(part.get("phase").is_none());
    assert_eq!(pin.as_str(), part["schemaPin"].as_str().unwrap());
    assert_eq!(text, part["content"].as_str().unwrap());
    assert_eq!(*size, text.len() as u64);
    text.clone()
}

#[test]
fn every_recorded_call_reopens_by_its_own_message() {
    let page = transcript::page_messages(&mc_recording("01-page"));
    let chat = ("broca".into(), "alfonso:head".into());
    let mut seen = std::collections::BTreeSet::new();
    for msg in &page {
        for part in &msg.parts {
            let Part::Tool {
                call_key: Some(key),
                ..
            } = part
            else {
                continue;
            };
            let text = with_stored_reply(&chat, msg, key);
            assert!(seen.insert(key.as_str()));
            assert!(!text.is_empty());
            if key.as_str() == "ctx_expand-0-green" {
                assert_eq!(
                    text,
                    "Message 120: **Earlier work**\nMessage 121: Menu draft\n[... tool output cut ...]"
                );
            }
        }
    }
    assert!(seen.contains("ctx_expand-0-green"));
    assert_eq!(seen.len(), 14);
}

/// Serve only the selected call, with the search call as its neighbour.
/// A read for the wrong message must not be satisfied by these replies.
fn recorded_page(call: &str) -> Runtime<App> {
    let page = transcript::page_messages(&mc_recording("01-page"));
    let pick = |name: &str| {
        page.iter()
            .find(|msg| {
                msg.parts
                    .iter()
                    .any(|part| matches!(part, Part::Tool {call_key: Some(k), ..} if k == name))
            })
            .unwrap()
            .clone()
    };
    let first = pick(call);
    let id = first.message_id.clone();
    let ordinal = first.ordinal.unwrap();
    let pin = match first.parts.as_slice() {
        [
            Part::Tool {
                schema_pin: Some(pin),
                ..
            },
        ] => pin.clone(),
        _ => panic!("expected one pinned {call}"),
    };
    let exact = mc_recording(&format!("07-call-{call}"));
    let mut views = json_of(&mc_recording("02-views"));
    let recorded = json_of(&mc_recording("03-records"))["result"]["calls"][call].clone();
    views["result"]["views"]
        .as_object_mut()
        .unwrap()
        .retain(|p, _| *p == pin);
    let digest = views["result"]["views"][&pin]["page"]
        .as_str()
        .unwrap()
        .to_string();
    let tool = call.split_once('-').unwrap().0;
    let template = mc_recording(&format!("06-template-{tool}-page-1"));
    let detail = mc_recording(&format!("04-detail-{call}"));
    let mut rt = crate::screen_tests::window_of((1280., 800.));
    let mut chat = None;
    rt.update(|s, _| {
        let held = hold_messages(s, [first, pick("ctx_search-0-green")]);
        s.data.record_call(&held, call, recorded);
        chat = Some(held);
    });
    let chat = chat.unwrap();
    settle(&mut rt, 2);
    open(&mut rt, &chat, &id);
    reached(
        &mut rt,
        "the exact stored reply and the declared reads",
        |rt| {
            for req in rt.state.data.call_dialog_calls.as_deref().unwrap() {
                match req {
                    Recorded::Exact(Request::Exact(key, at, message), tx) if message == &id => {
                        assert_eq!((*at, key), (ordinal, &chat));
                        let _ = tx.send(Ok(transcript::exact_message(
                            &exact,
                            message,
                            sentences::Language::English,
                        )
                        .unwrap()));
                    }
                    Recorded::Page(Request::Page(read), tx) => {
                        let body = match read {
                            Read::Views(pins, _) if pins.contains(&pin) => {
                                serde_json::to_vec(&views).unwrap()
                            }
                            Read::Template(sha) if *sha == digest => template.clone(),
                            Read::Detail(key, name) if *key == chat && name == call => {
                                detail.clone()
                            }
                            _ => continue,
                        };
                        let _ = tx.send(Ok(body));
                    }
                    _ => {}
                }
            }
            let reads = opened_reads(rt);
            reads.exact_message().is_some()
                && reads.display.kept_template(&digest).is_some()
                && named_count(rt) > 0
        },
    );
    settle(&mut rt, 6);
    rt
}

#[test]
fn mc_drawn_pages_read_only_the_selected_message_and_keep_the_stored_result() {
    for (call, read, text, missing, stored) in [
        (
            "ctx_memory-0-green",
            "memories",
            "Current memory text.",
            "Item 8 is not available now.",
            "Merged the stored memories.",
        ),
        (
            "ctx_note-0-green",
            "notes",
            "Current note text.",
            "Item 10 is not available now.",
            "The stored note reply.",
        ),
        (
            "ctx_note-1-green",
            "notes",
            "Current note text.",
            "Item 10 is not available now.",
            "The stored note reply.",
        ),
    ] {
        let mut rt = recorded_page(call);
        let file = format!("05-read-{call}-{read}");
        assert_eq!(named_count(&rt), 1, "{call}");
        assert_eq!(
            *named(&rt)[0].0,
            json_of(&mc_recording(&format!("{file}.request")))["params"]
        );
        assert!(reply(&rt, Ok(mc_recording(&file))));
        reached(&mut rt, call, |rt| {
            shows(rt, text) && shows(rt, missing) && shows(rt, stored)
        });
        assert_eq!(named_count(&rt), 1);
    }
}
