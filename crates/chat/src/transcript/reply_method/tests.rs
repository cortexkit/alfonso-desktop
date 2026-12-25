use super::super::*;
use super::ReplyMethod::{Say, Text, Unknown};
use serde_json::json;

fn pin(set: &str, name: &str) -> Vec<u8> {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures");
    std::fs::read(format!("{root}/phone-reader-{set}/{name}.json")).unwrap()
}

fn recording(name: &str) -> Vec<u8> {
    pin("reply-method-v3", name)
}

fn read(bytes: &[u8]) -> Page {
    let read = page(bytes).unwrap();
    assert!(read.unreadable.is_empty(), "{:?}", read.unreadable);
    read
}

fn row<'a>(rows: &'a [Message], id: &str) -> &'a Message {
    rows.iter().find(|row| row.message_id == id).unwrap()
}

fn message_part(row: &Message) -> &SayMessage {
    let Some(Part::Message(part)) = row.parts.last() else {
        panic!("expected a message part on {}", row.message_id);
    };
    part
}

#[test]
fn imported_chat_ends_without_a_run_id_in_both_page_readers() {
    for (name, simple) in [
        ("12-imported-newest-page", false),
        ("13-imported-simple-page", true),
    ] {
        let page = read(&recording(name));
        assert_eq!(page.messages.len(), 2);
        let reply = row(&page.messages, "m2");
        assert_eq!(reply.reply_method, Unknown);
        assert_eq!(
            reply.parts,
            [Part::Text("Yes, it's in docs/report.md.".into())]
        );
        if !simple {
            let mut held = Transcript::default();
            held.apply(Update::Page(page));
            assert_eq!(held.turn_said("m2"), Some(false));
            assert_eq!(held.turn_end("m2"), TurnEnd::Unknown);
        }
    }
    let tail = read(&pin("simple-v7", "12-no-message-tool"));
    assert_eq!(tail.messages.len(), 5);
    assert_eq!(
        row(&tail.messages, "m1712").parts,
        [Part::Text("Working on it.".into())]
    );
    let mut held = Transcript::default();
    held.apply(Update::Page(read(&recording("14-newest-page-turn-ends"))));
    assert_eq!(held.turn_said("m2"), Some(false));
    assert_eq!(held.turn_said("m6"), Some(true));
    assert_eq!(held.turn_said("m10"), Some(false));
    for id in ["m6", "m10", "m12", "m16"] {
        assert_eq!(held.turn_end(id), TurnEnd::Ended, "{id}");
    }
}

#[test]
fn server_fallback_leaves_only_the_model_reply_and_thinking() {
    for (name, prefix) in [("01-opencode2-page", "anthropic/"), ("02-pi-page", "")] {
        let page = read(&pin("server-fallback-v1", name));
        let [message] = &page.messages[..] else {
            panic!("one assistant message")
        };
        let models = message.model_fallback.as_ref().unwrap();
        assert_eq!(models.requested, format!("{prefix}claude-fable-5-2"));
        assert_eq!(models.answered, format!("{prefix}claude-opus-4-8"));
        assert!(models.reason.is_none());
        assert!(
            matches!(&message.parts[..],[Part::Reasoning {..},Part::Text(reply)] if reply=="Synthetic reply.")
        );
    }
}

#[test]
fn tagged_full_page_records_methods_and_independent_turn_answers() {
    let full = read(&recording("01-newest-page"));
    assert_eq!(full.messages.len(), 16);
    let mut held = Transcript::default();
    held.apply(Update::Page(full.clone()));
    for (id, method) in [("m4", Unknown), ("m12", Text), ("m14", Say), ("m16", Say)] {
        assert_eq!(row(&held.messages, id).reply_method, method, "{id}");
    }
    assert_eq!(
        message_part(row(&held.messages, "m4")).text,
        "Build passed."
    );
    for (id, said) in [("m2", false), ("m6", true), ("m10", false)] {
        assert_eq!(held.turn_said(id), Some(said), "{id}");
        assert_eq!(held.turn_end(id), TurnEnd::Unknown, "{id}");
    }

    let without = read(&recording("04-newest-page-without-opt-in"));
    assert_eq!(without.messages, full.messages);
    let mut fresh = Transcript::default();
    fresh.apply(Update::Page(without));
    assert_eq!(fresh.turn_said("m6"), None);

    let req: Value = serde_json::from_slice(&recording("01-newest-page.request")).unwrap();
    let mut params = req["params"].clone();
    params["limit"] = PAGE.into();
    for flag in [
        "acceptRunning",
        "acceptHeldCopy",
        "acceptOrderedFrames",
        "acceptTurnEnds",
    ] {
        if flag != "acceptOrderedFrames" || crate::transcript::ordered_feed() {
            params[flag] = true.into();
        }
    }
    assert_eq!(
        claim_page_params("broca", "alfonso:head", None, true),
        params
    );
}

#[test]
fn tagged_split_pages_do_not_infer_speech_from_a_different_row() {
    let mut one = Transcript::default();
    one.apply(Update::Page(read(&recording("02-page-split-after-say"))));
    assert_eq!(one.messages.len(), 2);
    assert_eq!(one.messages[0].message_id, "m5");
    assert_eq!(one.turn_said("m6"), Some(true));

    let mut two = Transcript::default();
    two.apply(Update::Page(read(&recording("03-page-split-no-say"))));
    assert_eq!(two.messages.len(), 2);
    let mut earlier = read(&recording("01-newest-page"));
    earlier.messages.truncate(8);
    two.apply(Update::Older(earlier));
    assert_eq!(message_part(row(&two.messages, "m4")).text, "Build passed.");
    assert_eq!(two.turn_said("m6"), Some(true));
    assert_eq!(two.turn_said("m10"), Some(false));
}

#[test]
fn tagged_simple_rule_four_keeps_final_text_without_needing_turn_facts() {
    let mut wire: Value = serde_json::from_slice(&recording("05-simple-page")).unwrap();
    let reported = read(&serde_json::to_vec(&wire).unwrap());
    wire["result"].as_object_mut().unwrap().remove("turnSaid");
    let simple = read(&serde_json::to_vec(&wire).unwrap());
    assert_eq!(simple.messages, reported.messages);
    assert!(simple.version.as_deref().unwrap().ends_with(":simple:4"));
    for (id, words, method) in [
        ("m2", "Yes, it's in docs/report.md.", Unknown),
        ("m10", "Two files changed: a.rs and b.rs.", Unknown),
        ("m12", "Two small files.", Text),
    ] {
        let row = row(&simple.messages, id);
        assert_eq!(row.parts, [Part::Text(words.into())], "{id}");
        assert_eq!(row.reply_method, method, "{id}");
        let recorded = wire["result"]["messages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["messageId"] == id)
            .unwrap();
        assert_eq!(recorded["text"], "");
    }
    assert!(
        !simple
            .messages
            .iter()
            .any(|row| matches!(row.message_id.as_str(), "m6" | "m16"))
    );
    let mut held = Transcript::default();
    held.apply(Update::SimpleOlder(reported));
    assert!(held.messages.is_empty());
    assert_eq!(held.simple.messages, simple.messages);
    assert_eq!(held.turn_said("m2"), None);
    assert_eq!(held.turn_said("m10"), None);
}

#[test]
fn wire_methods_are_lenient_and_only_attribute_assistant_rows() {
    let body = json!({"result":{"messages":[
        {"messageId":"a","role":"assistant","parts":[]},
        {"messageId":"b","role":"assistant","parts":[],"replyMethod":null},
        {"messageId":"c","role":"assistant","parts":[],"replyMethod":"future"},
        {"messageId":"d","role":"assistant","parts":[],"replyMethod":false},
        {"messageId":"e","role":"user","parts":[],"replyMethod":"say"},
        {"messageId":"f","role":"tool","parts":[],"replyMethod":"text"},
    ]}});
    let page = read(&serde_json::to_vec(&body).unwrap());
    assert_eq!(page.messages.len(), 6);
    assert!(page.messages.iter().all(|row| row.reply_method == Unknown));
}

#[test]
fn say_v4_keeps_the_served_part_kind_across_plan_changes_and_exact_reads() {
    let read_say = |name| read(&pin("say-v4", name));
    let recorded = read_say("01-newest-page");
    let without_say = read_say("04-newest-page-plan-without-say");
    let exact = exact_message(&pin("say-v4", "02-exact-read"), "m2").unwrap();
    let row_m2 = row(&recorded.messages, "m2");
    assert_eq!(row_m2.reply_method, Say);
    assert_eq!(row(&without_say.messages, "m2"), row_m2);
    assert_eq!(exact.message.reply_method, Say);
    assert_eq!(message_part(&exact.message), message_part(row_m2));
    assert!(matches!(row(&recorded.messages, "m5").parts.as_slice(),
        [Part::Tool { tool, is_error: Some(true), .. }] if tool == "say"));
    assert!(row(&recorded.messages, "m7").parts.is_empty());

    let unrecorded = read_say("06-newest-page-unknown-method");
    let ordinary_call = row(&unrecorded.messages, "m2");
    assert_eq!(ordinary_call.reply_method, Unknown);
    assert!(matches!(ordinary_call.parts.last(), Some(Part::Tool { tool, .. }) if tool == "say"));
    assert!(matches!(row(&unrecorded.messages, "m7").parts.last(),
        Some(Part::Tool { tool, finished_at_ms: None, .. }) if tool == "say"));

    let with_records = read_say("07-newest-page-with-records");
    let exact = exact_message(&pin("say-v4", "08-exact-read-with-records"), "m2").unwrap();
    let row_m2 = row(&with_records.messages, "m2");
    assert_eq!(row_m2.reply_method, Unknown);
    assert_eq!(exact.message.reply_method, Unknown);
    let said = message_part(row_m2);
    assert_eq!(message_part(&exact.message), said);
    assert_eq!(said.call_key.as_deref(), Some("ck_say"));
    assert!(said.reply_to.as_ref().unwrap().verified);
    assert!(!said.media.is_empty());
    assert!(
        !message_part(row(&with_records.messages, "m8"))
            .reply_to
            .as_ref()
            .unwrap()
            .verified
    );
    assert!(matches!(row(&with_records.messages, "m7").parts.last(),
        Some(Part::Tool { tool, call_key: Some(key), .. }) if tool == "say" && key == "ck_running"));

    for (name, tool) in [
        ("03-details", Some("say")),
        ("05-details-without-say", None),
    ] {
        let details = chat_details(&pin("say-v4", name)).unwrap();
        assert_eq!(details.message_tool.as_deref(), tool);
    }
}

/// Chat Views' `phone-reader-chat-arrival-v3` pages were read with the two
/// turn-fact options, and the language library shows no final plain answer
/// for a recorded reply without them. Desktop's newest and older page reads
/// must ask for every option those recorded reads asked for.
#[test]
fn page_reads_ask_for_the_turn_facts_the_arrival_recordings_were_read_with() {
    let key: Key = ("broca".into(), "alfonso:head".into());
    let asked = [
        ("newest", claim_page_params(&key.0, &key.1, None, true)),
        ("older", older_params(&key, &Before::Ordinal(5))),
    ];
    for case in [
        "text-first",
        "reasoning-first",
        "call-only",
        "call-before-text",
        "final-text-first",
    ] {
        let recorded: Value = serde_json::from_slice(&pin(
            "chat-arrival-v3",
            &format!("{case}-page-ordered.request"),
        ))
        .unwrap();
        assert_eq!(recorded["method"], "session.transcript_page", "{case}");
        let recorded = recorded["params"].as_object().unwrap();
        for flag in ["acceptTurnEnds", "acceptTurnSaid"] {
            assert_eq!(recorded[flag], true, "{case} recorded {flag}");
        }
        for (read, params) in &asked {
            for (name, value) in recorded {
                // Desktop reads longer pages than the recording did, and
                // asks for the ordered feed only while it is switched on.
                let ordered_off =
                    name == "acceptOrderedFrames" && !crate::transcript::ordered_feed();
                if name != "limit" && !ordered_off {
                    assert_eq!(&params[name], value, "{case}: the {read} read's {name}");
                }
            }
        }
    }
}
