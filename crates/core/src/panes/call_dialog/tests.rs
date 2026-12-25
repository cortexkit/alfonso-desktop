use serde_json::{Value, json};

use super::*;
use crate::wire::plan_view;
use crate::wire::tool_display::{Call, Read, ToolDisplay};
use crate::wire::transcript::{ExactMessage, Message};

fn message(id: &str, parts: Value) -> Message {
    serde_json::from_value(json!({"messageId":id,"role":"assistant","parts":parts})).unwrap()
}

fn id(message: &str, part: usize) -> CallId {
    CallId {
        message: message.into(),
        part,
    }
}

#[test]
fn call_steps_keep_transcript_order_and_stop_at_the_ends() {
    let messages = [
        message(
            "a",
            json!([{"type":"tool","tool":"edit"},{"type":"text","text":"Words"},{"type":"tool","tool":"bash"}]),
        ),
        message(
            "b",
            json!([{"type":"reasoning","text":"Thought"},{"type":"tool","tool":"read"}]),
        ),
    ];
    let first = position(&messages, &id("a", 0)).unwrap();
    assert_eq!(first.label(), "1 of 3");
    assert_eq!(first.before, None);
    assert_eq!(first.after, Some(id("a", 2)));
    let middle = position(&messages, &id("a", 2)).unwrap();
    assert_eq!(middle.before, Some(id("a", 0)));
    assert_eq!(middle.after, Some(id("b", 1)));
    let last = position(&messages, &id("b", 1)).unwrap();
    assert_eq!(last.before, Some(id("a", 2)));
    assert_eq!(last.after, None);
}

#[test]
fn initial_tab_uses_view_only_when_it_can_be_drawn() {
    assert_eq!(initial_tab(false), Tab::Raw);
    assert_eq!(initial_tab(true), Tab::View);
    assert_eq!(command("1"), Some(Command::Tab(Tab::View)));
    assert_eq!(command("2"), Some(Command::Tab(Tab::Raw)));
    assert_eq!(command("3"), Some(Command::Tab(Tab::Tool)));
}

#[test]
fn a_failed_full_read_keeps_the_bounded_input_until_the_right_call_arrives() {
    let stored = message(
        "a",
        json!([{"type":"tool","tool":"edit","callKey":"c","input":{"path":"pré…"},"inputTruncatedFields":["/path"],"outputBytes":1024}]),
    );
    let part = &stored.parts[0];
    let failed = ExactRead::answered(Err("Chat Views didn't answer in time.".into()));
    let raw_call = raw(&id("a", 0), part, Some(&failed)).unwrap();
    assert!(raw_call.input.shortened);
    assert_eq!(raw_call.input.size(), "Not reported");
    assert_eq!(raw_call.input.value.as_deref(), Some(r#"{"path":"pré…"}"#));
    assert_eq!(raw_call.output.size(), "1.0 KB");
    assert_eq!(raw_call.output.value, None);
    assert_eq!(
        raw_call.notice.as_deref(),
        Some("Chat Views didn't answer in time.")
    );

    let whole = ExactRead::answered(Ok(ExactMessage {
        message: message(
            "a",
            json!([{"type":"tool","tool":"edit","callKey":"other","content":"wrong"},{"type":"tool","tool":"edit","callKey":"c","arguments":"{\"path\":\"préface\"}","content":"right"}]),
        ),
        unavailable: None,
    }));
    let raw_call = raw(&id("a", 0), part, Some(&whole)).unwrap();
    assert!(!raw_call.input.shortened);
    assert_eq!(
        raw_call.input.value.as_deref(),
        Some(r#"{"path":"préface"}"#)
    );
    assert_eq!(raw_call.input.size(), "19 B");
    assert_eq!(raw_call.output.value.as_deref(), Some("right"));
    assert_eq!(raw_call.notice, None);
}

#[test]
fn raw_value_keeps_its_start_and_end_with_the_missing_count_between() {
    let text = (1..=30)
        .map(|n| format!("ligne {n}"))
        .collect::<Vec<_>>()
        .join("\n");
    let laid = LaidOut::new(&text);
    let preview = laid.pieces(false);
    assert!(
        matches!(&preview[..], [Piece::Text(_, head), Piece::Cut(7), Piece::Text(_, tail)]
        if head.starts_with("ligne 1\n") && head.ends_with("ligne 16") && tail.starts_with("ligne 24\n") && tail.ends_with("ligne 30"))
    );
    assert_eq!(laid.pieces(true), [Piece::Text(0..text.len(), &text)]);
}

#[test]
fn json_uses_syntax_ranges_but_plain_text_is_preserved() {
    let json = LaidOut::new(r#"{"clé":"value","count":3,"ready":false}"#);
    assert!(json.text.contains("\n  \"clé\": \"value\""));
    assert!(
        json.colours
            .iter()
            .any(|(r, s)| *s == Syntax::String && &json.text[r.clone()] == "\"value\"")
    );
    let plain = LaidOut::new("word  \n\n");
    assert_eq!(plain.text, "word  \n\n");
    assert!(plain.colours.is_empty());
}

#[test]
fn rows_supply_the_title_and_the_transcript_supplies_the_outcome_and_time() {
    let stored = message(
        "a",
        json!([{"type":"tool","tool":"edit","status":"error","startedAtMs":1500,"finishedAtMs":2590}, {"type":"tool","tool":"edit","unanswered":"denied"}, {"type":"tool","tool":"bash","status":"running","startedAtMs":1}, {"type":"tool","tool":"edit","status":"completed"}]),
    );
    let h = header(
        "The row title",
        "src",
        "Agent",
        &stored.parts[0],
        3000,
        crate::clock::Zone::Local,
    );
    assert_eq!(
        (h.title, h.subtitle, h.author),
        ("The row title", "src", "Agent")
    );
    assert_eq!(h.duration.as_deref(), Some("1.1 s"));
    assert_eq!(h.outcome.unwrap().tone, Tone::Danger);
    assert_eq!(outcome(&stored.parts[1]).unwrap().label, "Refused");
    assert_eq!(
        header(
            "",
            "",
            "",
            &stored.parts[2],
            60001,
            crate::clock::Zone::Local
        )
        .elapsed
        .as_deref(),
        Some("1 min")
    );
    assert_eq!(outcome(&stored.parts[3]).unwrap().label, "Done");
    // The start reads as a time today, and with its day on a later day.
    let started = |now| header("", "", "", &stored.parts[0], now, crate::clock::Zone::Utc).clock;
    assert_eq!(started(3000).as_deref(), Some("00:00"));
    assert_eq!(started(3 * 86_400_000).as_deref(), Some("1 Jan 00:00"));
}

#[test]
fn the_current_plan_words_the_parameter_and_never_invents_a_removed_tool() {
    let plan = plan_view::view(fixture_bytes!(
        "phone-reader-request-context-v1/01-opencode2-in-force.json"
    ))
    .unwrap();
    let first = &plan.tools[0];
    let tools = plan_view::part(&plan, context_parts::Row::ToolDefinitions).unwrap();
    let info = tool(&tools, &first.name).unwrap();
    assert_eq!(info.provider, first.provider.as_deref());
    assert_eq!(
        info.params,
        crate::context_parts::params(&first.input_schema)
    );
    assert!(tool(&tools, "removed_tool").is_none());
}

#[test]
fn the_page_reads_only_its_template_and_its_calls_record_and_detail() {
    let chat = ("opencode2".to_string(), "example".to_string());
    let bytes = fixture_bytes!("phone-reader-tool-display-v12/02-views.json");
    let pin = format!("tp1:edit:{}:1", "e".repeat(64));
    let call = Call {
        key: "opened".into(),
        pin: pin.clone(),
        input: Default::default(),
        truncated_fields: vec![],
        facts: json!({}),
        finished_at_ms: None,
    };
    let mut display = ToolDisplay::default();
    let demand = page::reads(&display, &chat, &call);
    assert_eq!(demand, [Read::Views(vec![pin], Default::default())]);
    assert!(display.landed(&demand[0], Ok(bytes.to_vec())).is_empty());
    let demand = page::reads(&display, &chat, &call);
    assert!(
        matches!(&demand[..], [Read::Template(_), Read::Records(key, calls), Read::Detail(session, detail)]
        if key == &chat && session == &chat && calls == &["opened"] && detail == "opened")
    );
    assert_eq!(
        page::missing("board", Some("Prefrontal")).1,
        "Its input and output are under Raw. Prefrontal writes the view, as it writes the tool."
    );
}
