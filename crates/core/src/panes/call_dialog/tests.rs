use serde_json::{Value, json};

use super::*;
use crate::wire::plan_view;
use crate::wire::tool_display::{Call, Read, ToolDisplay, entry_records};
use crate::wire::transcript::{ExactMessage, Message};
use alfonso_chat::list::sample::Sample;
use alfonso_chat::list::shared::{Held, Taken};
use alfonso_chat::list::shown::Place;

fn message(id: &str, parts: Value) -> Message {
    serde_json::from_value(json!({"messageId":id,"role":"assistant","parts":parts})).unwrap()
}

fn id(message: &str, part: usize) -> CallId {
    CallId {
        message: message.into(),
        part,
    }
}

/// A page of stored messages, read as the chat's list, and what is above it.
pub(crate) fn listed(page: Value) -> Messages {
    let mut held = Held::new();
    let opened = held.opened(&Sample::of_page(&page).opening());
    assert_eq!(opened, Taken::Done);
    let mut messages = Messages::default();
    messages.take(&held, 1, Place::End);
    messages
}

fn row(id: &str, parts: Value) -> Value {
    json!({"messageId":id,"role":"assistant","parts":parts})
}

#[test]
fn call_steps_keep_transcript_order_and_stop_at_the_ends() {
    let tool = |id: &str| json!({"type":"tool","tool":"read","callId":id,"finishedAtMs":1});
    let words = |kind: &str| json!({"type":kind,"text":"Words"});
    let page = |older: bool| {
        json!({"nextBeforeOrdinal": older.then_some(1), "messages": [
            row("a", json!([tool("one"), words("text"), tool("two")])),
            row("b", json!([words("reasoning"), tool("three")])),
        ]})
    };
    let messages = listed(page(false));
    let calls: Vec<String> = messages.calls().map(|it| it.entry.to_owned()).collect();
    let [one, two, three] = [0, 1, 2].map(|at| Some(calls[at].clone()));
    let at = |entry: &Option<String>| Position::of(&messages, entry.as_ref().unwrap()).unwrap();
    assert_eq!(at(&one).label(), "1 of 3");
    assert_eq!((at(&one).before, at(&one).after), (None, two.clone()));
    assert_eq!(
        (at(&two).before, at(&two).after),
        (one.clone(), three.clone())
    );
    assert_eq!((at(&three).before, at(&three).after), (two, None));
    assert!(
        !at(&one).reads_on && !at(&three).reads_on,
        "the chat is whole"
    );
    assert_eq!(Position::of(&messages, "a"), None);

    let messages = listed(page(true));
    let reads_on = |entry: &str| Position::of(&messages, entry).unwrap().reads_on;
    assert_eq!(
        [0, 1, 2].map(|at| reads_on(&calls[at])),
        [true, false, false]
    );
}

/// AFT keeps a call's key as the runner gave it, `<message id>/<tool call id>`
/// for one, or as the bare id of the call. Either finds the call, and the first
/// only in its own message.
#[test]
fn a_call_is_found_by_its_entry_and_by_either_form_of_its_key() {
    let tool = |id: &str| json!({"type":"tool","tool":"bash","callId":id,"finishedAtMs":1});
    let keyed =
        json!({"type":"tool","tool":"bash","callId":"k","callKey":"run:11","finishedAtMs":1});
    let messages = listed(json!({"messages": [
        row("msg-a", json!([tool("read-1"), tool("twice")])),
        row("msg-b", json!([tool("other"), tool("toolu_1"), tool("twice"), keyed])),
    ]}));
    let found = |key: &str, message: Option<&str>| {
        let (key, message) = (key.to_owned(), message.map(str::to_owned));
        let entry = find(&messages, &CallRef::Key { key, message })?;
        assert_eq!(find(&messages, &CallRef::Entry(entry.into())), Some(entry));
        let call = messages.call(entry)?;
        let Part::Tool { call_id, .. } = call.part else {
            panic!("{call:?}");
        };
        Some((call.message.message_id.as_str(), call_id.as_deref()?))
    };
    assert_eq!(found("toolu_1", None), Some(("msg-b", "toolu_1")));
    assert_eq!(found("msg-b/toolu_1", None), Some(("msg-b", "toolu_1")));
    assert_eq!(found("msg-a/toolu_1", None), None);
    assert_eq!(found("toolu_2", None), None);
    assert_eq!(found("run:11", None), Some(("msg-b", "k")));
    // The bare id of two calls names one only with its message.
    assert_eq!(found("twice", None), None);
    assert_eq!(found("twice", Some("msg-b")), Some(("msg-b", "twice")));
    // A runner can have stored the message under another name since.
    assert_eq!(found("toolu_1", Some("live-1")), Some(("msg-b", "toolu_1")));
    assert_eq!(find(&messages, &CallRef::Entry("msg-b".into())), None);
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
    assert_eq!(raw_call.output.size(), "1 KB");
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

/// A stored call that the person stopped carries an error for the model beside
/// its reason. Its page and its row say that it was stopped, not that it failed.
#[test]
fn a_stopped_call_is_no_failure() {
    use alfonso_chat::rows::{ending, items::Trailing};
    let stored = message(
        "a",
        json!([{"type":"tool","tool":"bash","unanswered":"cancelled","isError":true,"status":"error"}]),
    );
    let call = &stored.parts[0];
    let said = outcome(call, false).unwrap();
    assert_eq!((said.label.as_ref(), said.tone), ("Stopped", Tone::Muted));
    assert!(!ending::stored_failed(call));
    let Some(Trailing::Text(note)) =
        ending::ended_note(Some("cancelled"), true, sentences::Language::English)
    else {
        panic!("its row says nothing");
    };
    assert_eq!(note.text, "Stopped");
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
        (&stored.parts[0], false),
        3000,
        crate::clock::Zone::Local,
    );
    assert_eq!(
        (h.title, h.subtitle, h.author),
        ("The row title", "src", "Agent")
    );
    assert_eq!(h.duration.as_deref(), Some("1.1 s"));
    assert_eq!(h.outcome.unwrap().tone, Tone::Danger);
    assert_eq!(outcome(&stored.parts[1], false).unwrap().label, "Refused");
    // The part of a call that runs can say so, but only the list decides.
    assert_eq!(outcome(&stored.parts[2], true).unwrap().label, "Running");
    assert_eq!(outcome(&stored.parts[2], false), None);
    assert!(has_ended(&stored.parts[0]) && !has_ended(&stored.parts[2]));
    assert_eq!(
        header(
            "",
            "",
            "",
            (&stored.parts[2], true),
            60001,
            crate::clock::Zone::Local
        )
        .elapsed
        .as_deref(),
        Some("1 m 00 s")
    );
    assert_eq!(outcome(&stored.parts[3], false).unwrap().label, "Done");
    // The start reads as a time today, and with its day on a later day.
    let started = |now| {
        let part = (&stored.parts[0], false);
        header("", "", "", part, now, crate::clock::Zone::Utc).clock
    };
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
fn the_page_reads_only_its_template_and_the_detail_its_call_has() {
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
    assert!(matches!(&demand[..], [Read::Template(_)]), "{demand:?}");
    // The call's entry in the chat's list says that there is a detail.
    let content = json!({"detail": true, "record": {"outcome": "success"}});
    let recorded = entry_records(content.as_object().unwrap()).unwrap();
    display.land_entry(&chat, "opened", recorded);
    let demand = page::reads(&display, &chat, &call);
    assert!(
        matches!(&demand[..], [Read::Template(_), Read::Detail(session, detail)]
        if session == &chat && detail == "opened"),
        "{demand:?}"
    );
    assert_eq!(
        page::missing("board", Some("Prefrontal")).1,
        "Its input and output are under Raw. Prefrontal writes the view, as it writes the tool."
    );
}
