use serde_json::json;

use super::*;
use crate::{
    panes::{
        call_dialog::{CallId, page::Tree, raw},
        call_view::{Body, Opens, choose},
    },
    wire::tool_display::Record,
};

const UNKNOWN: &str = "CloudBank: new reply without a known envelope\nKeep this line as written.";
const ERROR: &str = "The gauge refused a reading: its lid is open.";
const QUEUED: &str = "queued pmid=pm_1234567890abcdef";
const LANE: &str = "[Coastal stations] (ln_1234567890abcdef) Ready for rain.\n  ✓ Calibrate [it_234567890abcdef1]\n  ▶ Record wind [it_234567890abcdef2]";
const POST: &str = "room rm_weather · #weather-notes · channel · active\nyou: FINCH · role=chair · rsvp=accepted · ack_cursor=801 · signal_watermark=801\nposted seq 802\nack next: room_wait(room_id=\"rm_weather\", ack_through=802)\nack folded through: 802 when that wait runs\nmechanics: see room tool help";

fn call(name: &str, input: Value, content: Option<&str>, error: bool) -> transcript::Part {
    let mut fixture =
        json!({"type":"tool", "tool":name, "arguments":input, "startedAtMs":1_700_000_000_000u64});
    if let Some(content) = content {
        fixture["content"] = json!(content);
        fixture["finishedAtMs"] = json!(1_700_000_001_000u64);
        fixture["isError"] = json!(error);
    } else {
        fixture["status"] = json!("running");
    }
    serde_json::from_value(fixture).unwrap()
}

fn select(part: &transcript::Part, record: Option<&Record>, author: Option<&str>) -> Body {
    let raw = raw(
        &CallId {
            message: "weather".into(),
            part: 0,
        },
        part,
        None,
    )
    .unwrap();
    choose(
        &Call {
            zone: crate::clock::Zone::Local,
            part,
            author,
            raw: &raw,
            record,
            detail: None,
            now: 1_700_000_001_000,
            reading_whole: false,
            runs: !crate::panes::call_dialog::has_ended(part),
            counted: false,
            page_reading: false,
            name_of: &|_| None,
        },
        || Some((Tree { blocks: Vec::new() }, Vec::new())),
    )
}

fn built(part: &transcript::Part, record: Option<&Record>) -> View {
    let Body::Built(view) = select(part, record, Some("FINCH")) else {
        panic!("the adapter should build a view for {part:?}");
    };
    super::super::tests::readable::check(part, &view);
    view
}

fn answer(view: &View) -> &Outcome {
    view.head.as_ref().unwrap().outcome.as_ref().unwrap()
}

fn output_is(view: &View, text: &str) -> bool {
    view.parts.iter().any(|part| matches!(part, Part::Output { text: value, format: Format::Literal, .. } if value == text))
}

fn assert_copy(view: &View, wanted: &[&str]) {
    let copy = view.copy_text().unwrap();
    for word in wanted {
        assert!(
            copy.contains(word),
            "missing {word:?} in copied view: {copy}"
        );
    }
}

pub(in crate::panes::call_view) fn cases() -> Vec<(&'static str, Value, &'static str)> {
    vec![
        ("board", json!({"verb":"show", "lane":"coast"}), "coast"),
        (
            "work",
            json!({"action":"run", "title":"Read the gauges", "prompt":"Export the coastal series"}),
            "Export the coastal series",
        ),
        (
            "sidekick",
            json!({"tasks":[{"explore":"Find the coastal series"}]}),
            "Find the coastal series",
        ),
        (
            "ask",
            json!({"action":"create", "question":"Is it raining?"}),
            "Is it raining?",
        ),
        (
            "notify",
            json!({"action":"send", "title":"Rain is due", "severity":"attention", "body":"Close the gauge lid"}),
            "Close the gauge lid",
        ),
        (
            "athena",
            json!({"title":"Winds", "question":"What do the winds say?"}),
            "What do the winds say?",
        ),
        (
            "athena_view",
            json!({"id":"forecast-panel"}),
            "forecast-panel",
        ),
        (
            "review",
            json!({"path":"weather.md", "text":"Use observed time."}),
            "Use observed time.",
        ),
        (
            "peer_send",
            json!({"agent":"WREN", "message":"Is the gauge dry?"}),
            "Is the gauge dry?",
        ),
        (
            "peer_inbox",
            json!({"action":"list", "state":"read"}),
            "read",
        ),
        ("peer_list", json!({"query":"WREN"}), "WREN"),
        ("inbox", json!({"limit":27}), "27"),
        (
            "room",
            json!({"action":"post", "room_id":"rm_weather", "text":"Storm at nine."}),
            "Storm at nine.",
        ),
        ("room_wait", json!({"room_id":"rm_weather"}), "rm_weather"),
        ("knowhow", json!({"query":"clean a gauge"}), "clean a gauge"),
    ]
}

#[test]
fn unfamiliar_prefrontal_replies_stay_verbatim() {
    for (tool, input, asked) in cases() {
        let view = built(&call(tool, input, Some(UNKNOWN), false), None);
        assert!(
            output_is(&view, UNKNOWN),
            "{tool}: unfamiliar reply was not kept verbatim"
        );
        assert_copy(&view, &[asked, UNKNOWN]);
    }
}

#[test]
fn prefrontal_errors_come_first_and_cannot_show_success() {
    for (tool, input, asked) in cases() {
        let view = built(&call(tool, input, Some(ERROR), true), None);
        assert!(
            matches!(&view.parts[0], Part::State { kind: StateKind::Failed, words, .. } if words == ERROR),
            "{tool}: the refusal must come before any facts"
        );
        assert_eq!(
            answer(&view).tone,
            Tone::Danger,
            "{tool}: error shown as success"
        );
        assert_copy(&view, &[asked, ERROR]);
    }
}

#[test]
fn unrelated_tools_keep_their_provider_view() {
    // An unrelated tool can take the same argument shape as a Prefrontal tool.
    let part = call(
        "mcp__archive__recall",
        json!({"query":"clean a gauge"}),
        Some(UNKNOWN),
        false,
    );
    assert!(
        matches!(select(&part, None, None), Body::Page(_, _)),
        "Prefrontal displaced another module’s view"
    );
}

#[test]
fn prefrontal_running_calls_show_the_input_but_do_not_invent_an_answer() {
    for (tool, input, asked) in cases() {
        let view = built(&call(tool, input, None, false), None);
        assert!(
            answer(&view).running,
            "{tool}: lack of a reply was not shown as running"
        );
        assert!(
            matches!(&view.parts[0], Part::State { kind: StateKind::Running, words, .. } if words.starts_with("Running since "))
        );
        assert!(
            !view
                .parts
                .iter()
                .any(|part| matches!(part, Part::Output { .. }))
        );
        assert_copy(&view, &[asked]);
    }
}

#[test]
fn prefrontal_does_not_adapt_shortened_input_even_if_it_is_valid_json() {
    for (tool, input, _) in cases() {
        let mut part = call(tool, input.clone(), Some(UNKNOWN), false);
        if let transcript::Part::Tool {
            arguments_truncated,
            input: bounded,
            input_truncated_fields,
            ..
        } = &mut part
        {
            *arguments_truncated = true;
            *bounded = Some(Box::new(input.as_object().unwrap().clone()));
            input_truncated_fields.push("/description".into());
        }
        assert!(
            matches!(select(&part, None, None), Body::Page(_, _)),
            "{tool}: the provider page must win for shortened input"
        );
    }
}

#[test]
fn board_lane_and_digest_use_rows_and_a_preview_stays_text() {
    let input = json!({"verb":"show", "lane":"coast"});
    let mut part = call("board", input.clone(), Some(LANE), false);
    let shown = built(&part, None);
    assert_eq!(&*answer(&shown).label, "2 items");
    assert!(
        matches!(shown.parts.last(), Some(Part::Rows(rows)) if rows[0].state == Some((Tone::Success, "Done".into())))
    );
    assert_eq!(shown.head.as_ref().unwrap().title, "Coastal stations");
    assert!(
        matches!(shown.parts.first(), Some(Part::State { kind: StateKind::Info, words, .. }) if words == "Ready for rain.")
    );
    assert_copy(&shown, &["Calibrate", "Record wind"]);
    assert!(!shown.copy_text().unwrap().contains("ln_"));
    if let transcript::Part::Tool { output_bytes, .. } = &mut part {
        *output_bytes = Some(9999);
    }
    assert!(output_is(&built(&part, None), LANE));
    let digest = built(
        &call(
            "board",
            json!({"verb":"show", "digest":true}),
            Some("status: Check the clocks\nln_1234567890abcdef Coastal stations"),
            false,
        ),
        None,
    );
    assert!(matches!(digest.parts.last(), Some(Part::Rows(rows)) if rows.len() == 2));
    assert_copy(&digest, &["Check the clocks", "Coastal stations"]);
}

#[test]
fn board_update_uses_input_order_not_the_refusal_order() {
    let input = json!({"verb":"update", "ops":[
        {"op":"item", "item":"23456789", "lane":"ln_1234567890abcdef", "state":"done"},
        {"op":"lane", "lane":{"title":"On the coast", "status":"Cold"}}
    ]});
    let result = "Error: no ops applied\nop 1 refused: No room for a new lane\nop 0 refused: The item is closed";
    let view = built(&call("board", input, Some(result), true), None);
    assert!(
        matches!(&view.parts[0], Part::Table { refusal: Some(reason), .. } if reason.title == "Error: no ops applied")
    );
    assert!(matches!(&view.parts[1], Part::Table { rows, .. }
        if rows[0].name == "Item" && rows[2] == field("Reason", "The item is closed")));
    assert!(matches!(&view.parts[2], Part::Table { rows, .. }
        if rows[0].name == "Lane" && rows[2] == field("Reason", "No room for a new lane")));
    assert_copy(
        &view,
        &[
            "On the coast",
            "No room for a new lane",
            "The item is closed",
        ],
    );
    let input = json!({"verb":"update", "ops":[{"op":"item", "item":"23456789", "lane":"ln_1234567890abcdef", "state":"active"}]});
    let result = "ok: item it_234567890abcdef1 in lane ln_1234567890abcdef set to active\nlane ln_1234567890abcdef items:\n  Sample rain [it_234567890abcdef1]";
    let view = built(&call("board", input.clone(), Some(result), false), None);
    assert_eq!(&*answer(&view).label, "1 applied");
    assert_copy(&view, &["Sample rain", "23456789"]);
    let imprecise = result.replace("set to active", "set to done");
    assert!(output_is(
        &built(&call("board", input, Some(&imprecise), false), None),
        &imprecise
    ));
}

#[test]
fn work_launch_and_settlement_name_the_work_and_keep_its_report() {
    let title = "Compare the coastal gauge";
    let brief = "Compare observed and reported rain. ".repeat(32);
    let result = format!(
        "Created work wi_1234567890abcdef: {title}\nBackground task launched.\n\nStatus: running"
    );
    let record = Record {
        record: Some(
            json!({"workId":"wi_1234567890abcdef","model":"sample/forecast:xhigh","state":"running"}),
        ),
        completion: None,
        detail: false,
    };
    let view = built(
        &call(
            "work",
            json!({"action":"run", "title":title,"prompt":brief,"iq":50}),
            Some(&result),
            false,
        ),
        Some(&record),
    );
    assert_eq!(&*answer(&view).label, "Started");
    assert_eq!(
        view.action.unwrap().opens,
        Opens::Work("wi_1234567890abcdef".into())
    );
    let view = built(
        &call(
            "work",
            json!({"action":"run", "title":title,"prompt":brief,"iq":50}),
            Some(&result),
            false,
        ),
        Some(&record),
    );
    assert!(
        view.parts
            .iter()
            .any(|p| matches!(p, Part::Words { text, fold: Some(_) } if text == &brief))
    );
    assert_copy(
        &view,
        &[&brief, "sample/forecast:xhigh", "The worker started."],
    );
    assert!(view.parts.iter().any(|part| matches!(
        part,
        Part::State {
            kind: StateKind::Running,
            ..
        }
    )));
    let delivered = Record {
        completion: Some(json!({"state":"delivered"})),
        ..record
    };
    let view = built(
        &call(
            "work",
            json!({"action":"run","prompt":brief}),
            Some(&result),
            false,
        ),
        Some(&delivered),
    );
    assert_eq!(answer(&view).label, "Delivered");
    assert!(view.parts.iter().any(|part| matches!(part, Part::State { kind: StateKind::Ended(CompletionMark::Package), words, .. } if words == "The worker delivered its work.")));
    let result = "acceptedRef: refs/alfonso/accepted/bg_1234567890abcdef\naffectedItemIds: wi_1234567890abcdef\nintegration: partially integrated at 1234567\nnotes: Calibrated in rain";
    let view = built(
        &call(
            "work",
            json!({"action":"settle", "id":"wi_1234567890abcdef", "score":"91", "merged_ref":"1234567", "notes":"Calibrated in rain"}),
            Some(result),
            false,
        ),
        None,
    );
    assert_eq!(&*answer(&view).label, "Settled");
    assert_copy(&view, &["91", "1234567", "Calibrated in rain"]);
}

#[test]
fn work_control_variants_keep_asked_and_answered_words() {
    for action in [
        "prompt", "wait", "show", "cancel", "pause", "resume", "reject", "discard",
    ] {
        let input = json!({"action":action, "id":"wi_1234567890abcdef", "prompt":"Try again after the storm", "notes":"Wait for clearer weather"});
        let view = built(&call("work", input, Some(UNKNOWN), false), None);
        assert_eq!(
            view.action.as_ref().unwrap().opens,
            Opens::Work("wi_1234567890abcdef".into())
        );
        assert_copy(
            &view,
            &[
                "Try again after the storm",
                "Wait for clearer weather",
                UNKNOWN,
            ],
        );
    }
    let report = "settle wi_1234567890abcdef (bg_1234567890abcdef) · age 13m · delivery: merged · delivered\n1 shown.";
    let view = built(
        &call(
            "work",
            json!({"action":"list","waiting":true}),
            Some(report),
            false,
        ),
        None,
    );
    assert!(matches!(view.parts.last(), Some(Part::Rows(rows)) if rows.len() == 1));
    assert!(view.action.is_none());
    assert_copy(
        &view,
        &["Only work that waits for review", "delivery: merged"],
    );
}

#[test]
fn ask_renders_simple_and_multi_question_forms() {
    let record = Record {
        record: Some(json!({"askId":"ask_1234567890abcdef"})),
        completion: Some(json!({"state":"answered","option":0})),
        detail: false,
    };
    let simple = json!({"action":"create", "question":"Which gauge should we clean?", "options":["West", "East"], "why_it_matters":"The filters differ.", "attachments":[{"path":"coast.png", "title":"Gauge placement"}]});
    let view = built(&call("ask", simple, Some(UNKNOWN), false), Some(&record));
    assert_eq!(
        view.action.as_ref().unwrap().opens,
        Opens::Ask("ask_1234567890abcdef".into())
    );
    assert_copy(
        &view,
        &[
            "Which gauge should we clean?",
            "Answered: West",
            "1. West",
            "2. East",
            "The filters differ.",
            "coast.png: Gauge placement",
        ],
    );
    let form = json!({"action":"create", "title":"Prepare for rain", "questions":[
        {"id":"q1", "kind":"choice", "title":"Which gauge?", "options":[{"id":"west", "label":"West", "detail":"Closer to shore"}], "recommended":"west"},
        {"id":"q2", "kind":"choice", "title":"When?", "options":[{"id":"dawn", "label":"At sunrise"}]}
    ]});
    let view = built(&call("ask", form, Some(UNKNOWN), false), None);
    assert_copy(
        &view,
        &[
            "Which gauge?",
            "Closer to shore (recommended)",
            "When?",
            "At sunrise",
        ],
    );
}

#[test]
fn ask_account_and_clarification_views_keep_the_named_ask() {
    for (action, text) in [
        (
            "append",
            "ask_1234567890abcdef · clarification appended (2 thread entries).",
        ),
        (
            "update",
            "ask_1234567890abcdef · updated in place (revision 2); same id",
        ),
        (
            "dismiss",
            "ask_1234567890abcdef · dismissed · no longer waiting on the user.",
        ),
        (
            "read",
            "ask_1234567890abcdef · open\nQuestion: Is it raining?",
        ),
    ] {
        let input = json!({"action":action, "id":"ask_1234567890abcdef", "text":"Bring the cover"});
        let view = built(&call("ask", input, Some(text), false), None);
        assert_eq!(
            view.action.as_ref().unwrap().opens,
            Opens::Ask("ask_1234567890abcdef".into())
        );
        assert_copy(
            &view,
            &[
                "Bring the cover",
                if action == "read" {
                    "Is it raining?"
                } else {
                    text
                },
            ],
        );
    }
    let view = built(
        &call(
            "ask",
            json!({"action":"list", "state":"open"}),
            Some(UNKNOWN),
            false,
        ),
        None,
    );
    assert!(view.action.is_none());
    assert_copy(&view, &["open", UNKNOWN]);
}

#[test]
fn sidekick_launch_and_answer_keep_all_task_words() {
    let input = json!({"title":"Check the outdoor gauges", "tasks":[{"review":"rain.md", "root":"/sample"},{"explore":"How is snow counted?"}]});
    let waiting = "Sidekick is still working on this as sk_1234567890abcdef. Its answer arrives by itself as a notice naming sk_1234567890abcdef; to wait for it now, call work(action=\"wait\", id=\"sk_1234567890abcdef\").";
    let view = built(&call("sidekick", input.clone(), Some(waiting), false), None);
    assert!(view.parts.iter().any(
        |p| matches!(p, Part::State { words, .. } if words == "Waiting for the sidekick’s answer.")
    ));
    assert_copy(
        &view,
        &["rain.md", "/sample", "How is snow counted?", waiting],
    );
    let text = format!("## 1. review\n\n{}", "Observe the wind vane. ".repeat(55));
    let view = built(&call("sidekick", input, Some(&text), false), None);
    assert_eq!(answer(&view).label, "Answered");
    assert!(matches!(
        view.parts.last(),
        Some(Part::Words { fold: Some(_), .. })
    ));
    assert_copy(&view, &[&text]);
}

#[test]
fn message_delivery_uses_the_held_caller_and_never_an_empty_party() {
    let part = call(
        "functions.peer_send",
        json!({"agent":"WREN","message":"Storm coming.","urgency":"low"}),
        Some(QUEUED),
        false,
    );
    let view = built(&part, None);
    assert_eq!(&*answer(&view).label, "Sent");
    assert!(
        matches!(&view.parts[0], Part::Parties { from, to, note: Some(note) } if from == "FINCH" && to == &["WREN"] && note.contains("Low urgency"))
    );
    assert!(view.action.is_none());
    let Body::Built(view) = select(&part, None, None) else {
        panic!("no message view without the sender");
    };
    assert!(matches!(&view.parts[0], Part::Facts(facts) if facts[0].text == "WREN"));
    assert_copy(&view, &["WREN", "Storm coming."]);
    let record = Record {
        record: Some(json!({"toAgent":"WREN"})),
        completion: None,
        detail: false,
    };
    let view = built(
        &call(
            "peer_send",
            json!({"reply_to_pmid":"pm_1234567890abcdef","message":"Use the lid."}),
            Some(QUEUED),
            false,
        ),
        Some(&record),
    );
    assert_copy(
        &view,
        &["FINCH to WREN", "Use the lid.", "pm_1234567890abcdef"],
    );
    // A message addressed by agent id names that Alfonso as its recipient,
    // which the window turns into its name, not as an extra raw fact.
    let view = built(
        &call(
            "peer_send",
            json!({"agent_id":"agent_0123456789abcdef","message":"Close the hatch."}),
            Some(QUEUED),
            false,
        ),
        None,
    );
    assert!(
        matches!(&view.parts[0], Part::Parties { from, to, .. } if from == "FINCH" && to == &["agent_0123456789abcdef"])
    );
    assert!(!view.parts.iter().any(|part| matches!(part, Part::Facts(facts) if facts.iter().any(|f| f.label.as_deref() == Some("Recipient")))));
}

#[test]
fn message_inbox_distinguishes_list_empty_and_read() {
    let foot = "Authoritative for peer messages accepted after 2026-08-28; system notices, room invites, and wake digests are not listed here.";
    let text = format!(
        "Inbox read\nPMID\tFROM\tURGENCY\tAGE\tSTATE\tMSG\npm_1234567890abcdef\tFINCH\tlow\t11m ago\tread\tThe river is up\n{foot}"
    );
    let view = built(
        &call(
            "peer_inbox",
            json!({"action":"list", "state":"read"}),
            Some(&text),
            false,
        ),
        None,
    );
    assert!(
        view.parts
            .iter()
            .any(|p| matches!(p, Part::Rows(rows) if rows[0].label == "FINCH"))
    );
    assert_copy(&view, &["The river is up", foot]);
    let text = format!("Inbox unread\nInbox empty.\n{foot}");
    let view = built(
        &call("peer_inbox", json!({"action":"list"}), Some(&text), false),
        None,
    );
    assert_copy(&view, &["Inbox empty."]);
    let text = "pmid=pm_1234567890abcdef from=FINCH · external session_id=ses_weather urgency=medium sent=4m ago state=already-read\n\nThe snow has started.";
    let view = built(
        &call(
            "peer_inbox",
            json!({"action":"read", "pmid":"pm_1234567890abcdef"}),
            Some(text),
            false,
        ),
        None,
    );
    assert!(
        matches!(view.parts.last(), Some(Part::Words { text, .. }) if text == "The snow has started.")
    );
    assert_copy(
        &view,
        &[
            "FINCH",
            "Urgency: Medium",
            "Sent: 4 minutes ago",
            "The snow has started.",
        ],
    );
    assert!(!view.copy_text().unwrap().contains("session_id="));
}

#[test]
fn room_post_and_wait_use_stored_room_and_sequence() {
    let input = json!({"action":"post", "room_id":"rm_weather", "reply_to_seq":801, "text":"Batteries are fresh."});
    let view = built(&call("room", input, Some(POST), false), None);
    assert_eq!(&*answer(&view).label, "Posted");
    assert_eq!(
        view.head.as_ref().unwrap().beside.as_deref(),
        Some("post #802")
    );
    assert!(view.action.is_none());
    assert_copy(
        &view,
        &[
            "FINCH to #weather-notes",
            "answers #801",
            "Batteries are fresh.",
        ],
    );
    let text = "room rm_weather · #weather-notes · channel · active\nyou: FINCH · role=chair\nserved_seq: 802\ntranscript:\n[802] FINCH: Batteries are fresh.";
    let view = built(
        &call(
            "room_wait",
            json!({"room_id":"rm_weather","ack_through":801,"budget_ms":120}),
            Some(text),
            false,
        ),
        None,
    );
    assert_copy(&view, &["FINCH · post #802", "Batteries are fresh."]);
    assert!(!view.copy_text().unwrap().contains("served_seq"));
    let unrecognised = text.replace("[802] FINCH: ", "NEXT ");
    let view = built(
        &call(
            "room_wait",
            json!({"room_id":"rm_weather"}),
            Some(&unrecognised),
            false,
        ),
        None,
    );
    assert!(output_is(&view, &unrecognised));
}

#[test]
fn room_controls_and_skill_reads_do_not_guess_a_reply_format() {
    for action in ["create", "invite", "join", "leave", "mute", "list"] {
        let view = built(
            &call(
                "room",
                json!({"action":action, "room_id":"rm_weather"}),
                Some(UNKNOWN),
                false,
            ),
            None,
        );
        assert!(output_is(&view, UNKNOWN));
        assert!(view.action.is_none());
        assert_copy(&view, &["rm_weather", UNKNOWN]);
    }
    let view = built(
        &call(
            "knowhow",
            json!({"id":"read-a-station"}),
            Some(UNKNOWN),
            false,
        ),
        None,
    );
    assert_copy(&view, &["read-a-station", UNKNOWN]);
}

#[test]
fn notice_uses_its_title_and_reach() {
    let view = built(
        &call(
            "notify",
            json!({"action":"send","title":"Snow at the coast","body":"Cover the northern gauge.","severity":"attention","key":"snow"}),
            Some("Notice 27 sent as attention."),
            false,
        ),
        None,
    );
    assert_eq!(&*answer(&view).label, "Sent");
    assert_copy(
        &view,
        &[
            "Snow at the coast",
            "Attention: reaches your devices",
            "Cover the northern gauge.",
        ],
    );
}

/// A call can name the Alfonso it writes to by id. The parties row shows the
/// name the window knows for that id, and the title and the urgency note say
/// the same name; the id stays only for an Alfonso the window doesn't know.
#[test]
fn a_message_names_its_recipient_as_the_window_does() {
    const SUBC: &str = "agent_0123456789abcdef";
    let part = call(
        "peer_send",
        json!({"agent":SUBC, "urgency":"low", "reply_to_pmid":"pm_1234567890abcdef", "message":"The gauge is dry."}),
        Some(QUEUED),
        false,
    );
    let id = CallId {
        message: "weather".into(),
        part: 0,
    };
    let raw = raw(&id, &part, None).unwrap();
    let view = |known: bool| {
        let names = |id: &str| (known && id == SUBC).then(|| "Stella".to_owned());
        let Body::Built(view) = choose(
            &Call {
                zone: crate::clock::Zone::Local,
                part: &part,
                author: Some("Clio"),
                raw: &raw,
                record: None,
                detail: None,
                now: 1_700_000_001_000,
                reading_whole: false,
                runs: !crate::panes::call_dialog::has_ended(&part),
                counted: false,
                page_reading: false,
                name_of: &names,
            },
            || None,
        ) else {
            panic!("no message view");
        };
        view
    };
    let named = view(true);
    assert_eq!(named.head.as_ref().unwrap().title, "To Stella");
    assert!(
        matches!(&named.parts[0], Part::Parties { from, to, note: Some(note) }
            if from == "Clio" && to == &[SUBC] && note == "Low urgency: waits until Stella is free"),
        "{:?}",
        named.parts[0]
    );
    let unknown = view(false);
    assert_eq!(unknown.head.as_ref().unwrap().title, format!("To {SUBC}"));
}
