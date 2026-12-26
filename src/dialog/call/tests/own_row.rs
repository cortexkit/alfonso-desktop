//! Calls opened from a reply still streaming in, before their stored copies
//! arrive. For commands, what the shell module (AFT) lists for the command
//! decides how it went, including when a detached command is opened after
//! it ended.

use alfonso_chat::list::sample::Sample;
use alfonso_core::wire::shells::{OutputFrame, WatchFrame};
use tokio::sync::mpsc::UnboundedSender;

use super::shells::{send_output, send_watch, watch};
use super::*;
use crate::chat::served;

const SESSION: &str = "ses_ff62ce462ffe6w3gKG1wPcHK6N";
const MESSAGE: &str = "msg_Example000000000000000002";
const CALL: &str = "toolu_Example0000000000COUNTIN";
const TASK: &str = "bash-000000000000001c";
const KEY: &str = "ck_count";
const PIN: &str = "tp1:bash:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb:1";
const COUNT: &str = r#"for i in $(seq 1 30); do echo "count $i"; sleep 1; done"#;
const COUNT_TITLE: &str = "Count to thirty";
const STARTED: u64 = 1_796_748_465_401;
const ENDED: u64 = 1_796_748_495_982;
/// The hand-off AFT gives a foreground command a person's message
/// detached, as the call's result.
const HANDED: &str = "Foreground bash is running in background as bash-000000000000001c. A completion reminder will be delivered automatically.\nDetached because a user message arrived.";

/// The command's row as AFT lists it: the first row of AFT's recorded
/// `shells.watch` sample, with the ids, times and holder of the command
/// that counted to thirty.
fn counting(state: &str) -> Value {
    let capture: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/shells-v1-samples-3/running-watch.json"
    ))
    .unwrap();
    let mut row = capture["reply"][0]["rows"][0].clone();
    for (name, value) in [
        ("task_id", json!(TASK)),
        ("session", json!(SESSION)),
        ("call_id", json!(format!("{MESSAGE}/{CALL}"))),
        (
            "holder",
            json!({"kind":"agent","agent_id":"agent_0c1f7a52"}),
        ),
        ("title", json!(COUNT_TITLE)),
        ("command", json!(COUNT)),
        ("state", json!(state)),
        ("started_at_ms", json!(STARTED)),
    ] {
        row[name] = value;
    }
    if state == "ended" {
        row["revision"] = json!(5);
        row["ended_at_ms"] = json!(ENDED);
        row["exit"] = json!({"code": 0});
        row["end_reason"] = json!("exited");
    }
    row
}

fn listed(rows: Vec<Value>) -> Value {
    json!({"type":"resync","reason":"initial","part":0,"final":true,"rows":rows,"cursor":"watch-1"})
}

fn printed(rt: &Runtime<App>) -> Option<UnboundedSender<OutputFrame>> {
    reads(rt).iter().find_map(|read| match read {
        Recorded::ShellOutput(task, _, send) if task == TASK => Some(send.clone()),
        _ => None,
    })
}

fn asked() -> Message {
    serde_json::from_value(json!({"messageId":"ask","ordinal":6,"role":"user","parts":[
        {"type":"text","text":"Count to thirty, one a second."}
    ]}))
    .unwrap()
}

fn open_streamed_command() -> (Runtime<App>, Sample) {
    let mut rt = window_for_session((900., 700.), asked(), SESSION);
    let mut sample = hold_list(&mut rt);
    let part = json!({"type":"tool","tool":"bash","callId":CALL,"startedAtMs":STARTED,
        "input":{"command":COUNT,"description":COUNT_TITLE}});
    let step = json!({"messageId":MESSAGE,"role":"assistant","parts":[part]});
    hear(&mut rt, &sample.writes(&step));
    let row = format!("row-{}", served::call(MESSAGE, CALL));
    reached(&mut rt, |rt| rect_of(rt, &row).is_some());
    hit(&mut rt, &row);

    // The command shows at once: no whole read of a message not yet stored
    // is coming to wait for.
    reached(&mut rt, |rt| has_text(rt, "COMMAND"));
    assert!(
        !reads(&rt)
            .iter()
            .any(|read| matches!(read, Recorded::Exact(..))),
        "a call not yet stored has no whole read"
    );

    let (_, watch) = watch(&rt).expect("the open call follows its command");
    send_watch(&watch, &listed(vec![counting("running")]));
    reached(&mut rt, |rt| printed(rt).is_some());
    let output = printed(&rt).unwrap();
    send_output(
        &output,
        &json!({"type":"start","task_id":TASK,"ansi":"strip"}),
    );
    send_output(
        &output,
        &json!({"type":"chunk","stream":"stdout","offset":0,"end_offset":8,"text":"count 1\n"}),
    );
    send_output(
        &output,
        &json!({"type":"chunk","stream":"stdout","offset":8,"end_offset":16,"text":"count 2\n"}),
    );
    reached(&mut rt, |rt| {
        has_text(rt, "count 1") && has_text(rt, "count 2")
    });
    (rt, sample)
}

/// Holds the Alfonso's chat with what was asked in it, as a list that a step
/// can be written to.
fn hold_list(rt: &mut Runtime<App>) -> Sample {
    let mut sample = None;
    rt.update(|s, _| {
        let agent = crate::rail::order(&s.model, None)[0].id.clone();
        let key = s.data.chat_of(&agent).unwrap();
        sample = Some(s.data.hold_messages(&key, &[asked()]));
    });
    sample.unwrap()
}

/// The chat's list says what comes next.
fn hear(rt: &mut Runtime<App>, answer: &alfonso_chat::list::shared::Answer) {
    rt.update(|s, _| {
        let agent = crate::rail::order(&s.model, None)[0].id.clone();
        let key = s.data.chat_of(&agent).unwrap();
        s.data.hear_chat_list(&key, answer);
        s.wake_for_poll();
    });
}

/// The entry the dialog holds on to.
fn entry(rt: &Runtime<App>) -> String {
    opened(rt).entry().expect("the call was found").to_owned()
}

#[test]
fn a_running_command_opened_from_the_streaming_reply_shows_its_command_and_printed_lines() {
    let (rt, _) = open_streamed_command();
    assert!(has_text(&rt, "2 lines so far"));
    assert!(has_text(&rt, "COMMAND"));
    assert!(opened(&rt).reads.unstored, "the call is not stored yet");
}

fn exact_reads(rt: &Runtime<App>) -> impl Iterator<Item = &Recorded> {
    reads(rt)
        .iter()
        .filter(|read| matches!(read, Recorded::Exact(..)))
}

fn assert_same_command_dialog(rt: &Runtime<App>, id: &str) {
    assert_eq!(entry(rt), id, "the dialog stepped to another call");
    assert!(opened(rt).pending_step.is_none(), "a step is pending");
    assert_eq!(selected(rt), Tab::View, "the dialog changed tabs");
    assert!(rt.state.windows.first().covered_dialogs.is_empty());
    let elements = rt.elements();
    let count = elements
        .iter()
        .filter(|el| el.key.as_deref() == Some(crate::dialog::SURFACE))
        .count();
    assert_eq!(count, 1, "only the original dialog should be drawn");
    assert_eq!(
        elements
            .iter()
            .find(|el| el.key.as_deref() == Some("call-title") && !el.exiting)
            .and_then(|el| el.text.as_deref()),
        Some(COUNT_TITLE)
    );
    assert!(has_text(rt, "1 of 1"), "the step counter changed");
    for words in [
        "couldn't be read",
        "couldn’t be read",
        "could not be read",
        "did not return",
    ] {
        assert!(!has_text(rt, words), "unexpected read failure: {words}");
    }
}

fn command_head_finished(rt: &Runtime<App>) -> bool {
    rt.elements()
        .iter()
        .any(|el| !el.exiting && el.label.as_deref() == Some("Exit 0"))
}

#[test]
fn a_streamed_command_reads_its_stored_result_without_leaving_the_dialog() {
    const STORED_OUTPUT: &str = "The stored count reached thirty.";
    let (mut rt, mut sample) = open_streamed_command();
    let id = entry(&rt);
    assert_same_command_dialog(&rt, &id);
    assert!(opened(&rt).reads.unstored);
    assert!(exact_reads(&rt).next().is_none());
    assert!(!command_head_finished(&rt));

    // The shell module reports the exit before the chat stores the call.
    let (_, watch) = watch(&rt).expect("the open call's shell watch");
    send_watch(
        &watch,
        &json!({"type":"upsert","row":counting("ended"),"cursor":"watch-2"}),
    );
    reached(&mut rt, |rt| {
        assert_same_command_dialog(rt, &id);
        command_head_finished(rt)
    });
    assert!(opened(&rt).reads.unstored);
    assert!(
        has_text(&rt, "count 2"),
        "the last printed line disappeared"
    );
    assert_eq!(exact_reads(&rt).count(), 0, "no stored message to read yet");

    let row = json!({
        "messageId":MESSAGE,"ordinal":7,"role":"assistant","parts":[
            {"type":"text","text":"Counting finished."},
            {"type":"tool","tool":"bash","callId":CALL,
             "arguments":{"command":COUNT,"description":COUNT_TITLE},
             "outputBytes":8,"startedAtMs":STARTED,"finishedAtMs":ENDED}
        ]
    });
    let mut finished: Message = serde_json::from_value(row.clone()).unwrap();
    hear(&mut rt, &sample.stores(&[row]));
    reached(&mut rt, |rt| {
        assert_same_command_dialog(rt, &id);
        exact_reads(rt).next().is_some()
    });
    let [Recorded::Exact(Request::Exact(_, 7, message), reply)] =
        exact_reads(&rt).collect::<Vec<_>>()[..]
    else {
        panic!("the stored message must start exactly one whole call read");
    };
    assert_eq!(message, MESSAGE);
    assert!(!opened(&rt).reads.unstored);
    assert!(
        has_text(&rt, COUNT),
        "the command disappeared during the read"
    );
    assert!(!has_text(&rt, STORED_OUTPUT));

    let Part::Tool { content, .. } = &mut finished.parts[1] else {
        panic!("the finished message must contain the command");
    };
    *content = Some(format!("{STORED_OUTPUT}\n[task {TASK}]"));
    let exact = ExactMessage {
        message: finished,
        unavailable: None,
    };
    reply.send(Ok(exact.clone())).unwrap();
    reached(&mut rt, |rt| {
        assert_same_command_dialog(rt, &id);
        matches!(opened(rt).reads.exact, Some(ExactRead::Answer(Ok(_))))
    });
    assert!(
        has_text(&rt, STORED_OUTPUT),
        "the whole answer did not replace the live output"
    );
    assert!(command_head_finished(&rt), "the finished head was lost");

    // A shell seen running can trigger one refresh after the promotion read.
    let refresh = exact_reads(&rt).nth(1);
    if let Some(refresh) = refresh {
        let Recorded::Exact(Request::Exact(_, 7, message), reply) = refresh else {
            panic!("the terminal refresh must read the stored message");
        };
        assert_eq!(message, MESSAGE);
        let Some(ExactRead::Answer(Ok(first))) = opened(&rt).reads.exact.clone() else {
            panic!("the first exact read must have answered before the refresh");
        };
        reply.send(Ok(exact)).unwrap();
        reached(&mut rt, |rt| {
            assert_same_command_dialog(rt, &id);
            matches!(&opened(rt).reads.exact, Some(ExactRead::Answer(Ok(answer)))
                if !std::sync::Arc::ptr_eq(answer, &first))
        });
    }

    assert!(has_text(&rt, STORED_OUTPUT));
    assert!(command_head_finished(&rt));
    assert!(!has_text(&rt, "Running"));
    assert!(exact_reads(&rt).count() <= 2, "repeated terminal refresh");
}

/// The ids of the call rows the chat shows, in order.
fn call_rows(rt: &Runtime<App>) -> Vec<String> {
    let agent = &crate::rail::order(&rt.state.model, None)[0].id;
    let reader = rt.state.chat_reader(crate::state::FIRST, 2, agent).unwrap();
    let rows = reader.row_keys().into_iter();
    rows.filter(|row| row.ends_with(":call")).collect()
}

/// The call that `row` opens: its message, its place there and its key.
fn opens(rt: &mut Runtime<App>, row: &str) -> Option<(String, usize, String)> {
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    let chat = rt.state.data.chat_of(&agent).unwrap();
    let entry = alfonso_chat::list::thing::entry_of(row);
    // The chat's messages are put together only for a page that reads them, and
    // none is open here.
    rt.update(|s, _| s.data.tell_chat(&chat, &None));
    let messages = rt.state.data.peek_messages(&chat, None).unwrap();
    let call = messages.calls().find(|call| call.entry == entry)?;
    let Part::Tool { call_id, .. } = call.part else {
        return None;
    };
    let mut parts = call.message.parts.iter();
    let at = parts.position(|part| std::ptr::eq(part, call.part))?;
    let key = call_id.as_deref()?.to_owned();
    Some((call.message.message_id.clone(), at, key))
}

/// Pi streams a reply under an id it makes up and stores it under another.
/// A call opened from the stream, before the rename or after it, stays
/// open on the same call through the save: once stored, its reads name the
/// stored message and the part's index, even with the calls stored in
/// another order than the stream gave them, after parts the stream never
/// showed, and with another message reusing a call's id. Each call's row
/// keeps its id and its place, and opening a row opens its own call.
#[test]
fn a_call_opened_from_the_stream_keeps_its_stored_part_through_a_rename() {
    const LIVE: &str = "live-pi:reply";
    const STORED: &str = "pi:stored";
    const OTHER: &str = "pi:other";
    // Opens the running call from its real row. The list has it under the name
    // the reply began with.
    let open = |rt: &mut Runtime<App>, row: &str| {
        let picked = format!("row-{row}");
        reached(rt, |rt| rect_of(rt, &picked).is_some());
        hit(rt, &picked);
        assert_eq!(opened(rt).id.message, LIVE);
        assert!(opened(rt).reads.unstored);
        entry(rt)
    };
    for after_rename in [false, true] {
        let case = if after_rename {
            "opened after the rename"
        } else {
            "opened before the rename"
        };
        let mut rt = window_for_session((900., 700.), asked(), "ses_pi");
        let mut sample = hold_list(&mut rt);
        let echo = |call: &str, text: &str| {
            json!({"type": "tool", "tool": "echo", "callId": call, "input": {"text": text},
                "startedAtMs": STARTED})
        };
        let words = json!({"type": "text", "text": "Echoing twice."});
        let step = json!({"messageId": LIVE, "role": "assistant",
            "parts": [words, echo("call:first", "one"), echo("second", "two")]});
        hear(&mut rt, &sample.writes(&step));
        reached(&mut rt, |rt| call_rows(rt).len() == 2);
        let rows = call_rows(&rt);
        assert_eq!(
            rows,
            [
                served::call(LIVE, "call:first"),
                served::call(LIVE, "second")
            ],
            "{case}"
        );
        let mut id = (!after_rename).then(|| open(&mut rt, &rows[1]));

        // The runner has renamed its reply, which nobody hears of until it is
        // stored: the row goes on opening the call by the name it began with.
        assert_eq!(
            opens(&mut rt, &rows[1]).map(|it| (it.0, it.2)),
            Some((LIVE.into(), "second".into())),
            "{case}"
        );
        let id = id.get_or_insert_with(|| open(&mut rt, &rows[1])).clone();

        // Stored with no orders: an empty passage first, the calls the
        // other way round, and another message reusing the open call's id.
        let stored = json!({
            "messageId": STORED, "liveID": LIVE, "ordinal": 7, "role": "assistant", "parts": [
                {"type": "text", "text": ""},
                {"type": "text", "text": "Echoing twice."},
                {"type": "tool", "tool": "echo", "status": "completed", "callId": "second",
                 "arguments": {"text": "two"}, "startedAtMs": STARTED, "finishedAtMs": ENDED},
                {"type": "tool", "tool": "echo", "status": "completed", "callId": "call:first",
                 "arguments": {"text": "one"}, "startedAtMs": STARTED, "finishedAtMs": ENDED}
            ]
        });
        let other = json!({
            "messageId": OTHER, "ordinal": 8, "role": "assistant", "parts": [
                {"type": "tool", "tool": "echo", "status": "completed", "callId": "second",
                 "arguments": {"text": "three"}, "startedAtMs": STARTED, "finishedAtMs": ENDED}
            ]
        });
        let rows_stored = [stored, other];
        hear(&mut rt, &sample.stores(&rows_stored));
        reached(&mut rt, |rt| call_rows(rt).len() == 3);
        settle(&mut rt, 3);
        let after = call_rows(&rt);
        assert_eq!(
            after,
            [
                rows[0].clone(),
                rows[1].clone(),
                served::call(OTHER, "second")
            ],
            "{case}: each call keeps its row; the other message's call has its own"
        );
        assert_eq!(
            opens(&mut rt, &after[1]),
            Some((STORED.into(), 2, "second".into())),
            "{case}"
        );
        assert_eq!(
            opens(&mut rt, &after[0]),
            Some((STORED.into(), 1, "call:first".into())),
            "{case}"
        );
        assert_eq!(
            opens(&mut rt, &after[2]),
            Some((OTHER.into(), 0, "second".into())),
            "{case}"
        );

        // The open dialog is the same one, now on the stored part.
        assert_eq!(entry(&rt), id, "{case}: the dialog stepped to another call");
        assert!(rt.state.windows.first().covered_dialogs.is_empty());
        reached(&mut rt, |rt| !opened(rt).reads.unstored);
        // The empty text before the calls has no entry, and still counts.
        let place = CallId {
            message: STORED.into(),
            part: 2,
        };
        assert_eq!(
            opened(&rt).id,
            place,
            "{case}: the open call lost its stored part"
        );
        let read_of = |rt: &Runtime<App>| -> Vec<String> {
            exact_reads(rt)
                .filter_map(|read| match read {
                    Recorded::Exact(Request::Exact(_, _, message), _) => Some(message.clone()),
                    _ => None,
                })
                .collect()
        };
        reached(&mut rt, |rt| read_of(rt).iter().any(|read| read == STORED));
        let read = read_of(&rt);
        assert!(
            read.iter().all(|message| message != LIVE),
            "{case}: a read named the stream's id: {read:?}"
        );
    }
}

#[test]
fn a_streamed_echo_reads_the_stored_result_in_its_open_dialog() {
    let mut rt = window_for_session((900., 700.), asked(), "ses_head");
    let mut sample = hold_list(&mut rt);
    let words = json!({"type": "text", "text": "Calling echo; it runs a while."});
    let echo = json!({"type": "tool", "tool": "echo", "callId": "toolu_long_call",
        "callKey": "msg_long_call/toolu_long_call", "input": {"text": "slow"},
        "startedAtMs": 1794208722966_u64});
    let step = json!({"messageId": "msg_long_call", "role": "assistant", "parts": [words, echo]});
    hear(&mut rt, &sample.writes(&step));
    let row = format!("row-{}", served::call("msg_long_call", "toolu_long_call"));
    reached(&mut rt, |rt| rect_of(rt, &row).is_some());
    hit(&mut rt, &row);
    letter(&mut rt, "2");
    assert!(has_text(&rt, "slow"));
    assert!(opened(&rt).reads.unstored);
    assert!(exact_reads(&rt).next().is_none());
    let id = entry(&rt);

    let row = json!({
        "messageId":"msg_long_call","ordinal":7,"role":"assistant","parts":[
            {"type":"text","text":"Calling echo; it runs a while."},
            {"type":"tool","tool":"echo","status":"completed","callId":"toolu_long_call",
             "callKey":"msg_long_call/toolu_long_call",
             "arguments":{"text":"slow"},"finishedAtMs":1794208725045_u64}
        ]
    });
    let mut finished: Message = serde_json::from_value(row.clone()).unwrap();
    hear(&mut rt, &sample.stores(&[row]));
    reached(&mut rt, |rt| exact_reads(rt).next().is_some());
    let [Recorded::Exact(Request::Exact(_, 7, message), reply)] =
        exact_reads(&rt).collect::<Vec<_>>()[..]
    else {
        panic!("the stored echo must start exactly one whole call read");
    };
    assert_eq!(message, "msg_long_call");
    let Part::Tool { content, .. } = &mut finished.parts[1] else {
        panic!("the finished message must contain the echo call");
    };
    *content = Some("Echo's stored result.".into());
    reply
        .send(Ok(ExactMessage {
            message: finished,
            unavailable: None,
        }))
        .unwrap();
    reached(&mut rt, |rt| has_text(rt, "Echo's stored result."));
    assert_eq!(exact_reads(&rt).count(), 1);
    assert_eq!(entry(&rt), id);
    assert_eq!(selected(&rt), Tab::Raw);
}

/// The call as its runner ended it: failed, with AFT's hand-off as its
/// result, and the display record AFT writes when a command starts, which
/// the hand-off never completed.
fn detached() -> Message {
    serde_json::from_value(
        json!({"messageId":MESSAGE,"ordinal":7,"role":"assistant","parts":[{
            "type":"tool","tool":"bash","status":"error","isError":true,"callId":CALL,"callKey":KEY,
            "schemaPin":PIN,"arguments":{"command":COUNT,"description":"Count to thirty"},
            "input":{"command":COUNT,"description":"Count to thirty"},
            "content":HANDED,"startedAtMs":STARTED,"finishedAtMs":STARTED + 2_000
        }]}),
    )
    .unwrap()
}

fn count_failed(rt: &Runtime<App>) -> usize {
    rt.elements()
        .iter()
        .filter(|el| {
            el.text
                .as_deref()
                .is_some_and(|text| text.contains("Failed"))
        })
        .count()
}

/// Opens the detached call after it ended and answers its reads, up to its
/// command row, which the returned watch lists. Asserts at every frame that
/// the dialog adds no "Failed" to what the chat behind it shows.
fn open_detached() -> (Runtime<App>, usize, UnboundedSender<WatchFrame>) {
    let mut rt = window_for_session((900., 700.), detached(), SESSION);
    // The chat's own row says what the runner said of the call.
    let baseline = count_failed(&rt);
    let written = json!({"command": COUNT, "description": "Count to thirty", "workdir": "/work"});
    let written = json!({"detail": false, "record": written});
    super::record(&mut rt, KEY, written);
    hit(&mut rt, &format!("row-{}", served::call(MESSAGE, CALL)));
    assert_eq!(count_failed(&rt), baseline, "Failed before any read");
    let exact = reads(&rt)
        .iter()
        .find_map(|read| match read {
            Recorded::Exact(Request::Exact(_, 7, id), send) if id == MESSAGE => Some(send.clone()),
            _ => None,
        })
        .expect("the whole read of the call's message");
    exact
        .send(Ok(ExactMessage {
            message: detached(),
            unavailable: None,
        }))
        .unwrap();
    let mut template: Value = serde_json::from_str::<Value>(include_str!(
        "../../../../fixtures/phone-reader-tool-display-v12/04-template.json"
    ))
    .unwrap()["result"]["template"]
        .clone();
    template["profile"] = json!("tool_page");
    let digest = template_digest(&template);
    reached(&mut rt, |rt| {
        assert_eq!(count_failed(rt), baseline, "Failed before the view");
        reads(rt).iter().any(|read| matches!(read, Recorded::Page(Request::Page(Read::Views(pins, _)), _) if pins == &[PIN]))
    });
    for read in reads(&rt) {
        if let Recorded::Page(Request::Page(Read::Views(..)), send) = read {
            send.send(Ok(serde_json::to_vec(&json!({"result":{"views":{PIN: {"provider":"aft","recordSchema":{},"reads":[],"templateRevision":1,"page":digest}}}})).unwrap())).unwrap();
        }
    }
    reached(&mut rt, |rt| {
        assert_eq!(count_failed(rt), baseline, "Failed before the page");
        let is_template =
            |read: &Recorded| matches!(read, Recorded::Page(Request::Page(Read::Template(_)), _));
        reads(rt).iter().any(is_template)
    });
    for read in reads(&rt) {
        let (bytes, send) = match read {
            Recorded::Page(Request::Page(Read::Template(_)), send) => (
                serde_json::to_vec(&json!({"result":{"template":template}})).unwrap(),
                send,
            ),
            _ => continue,
        };
        send.send(Ok(bytes)).unwrap();
    }
    // With its record and its whole result, nothing says the command went
    // to the background: only its row can say how it went, and until the
    // command list answers, the call says neither Failed nor how it ended.
    reached(&mut rt, |rt| {
        assert_eq!(
            count_failed(rt),
            baseline,
            "Failed while the row is awaited"
        );
        has_text(rt, "Detached because a user message arrived.")
            && !has_text(rt, "Running in the background")
            && !opened(rt).reads.reading_page()
    });
    settle(&mut rt, 3);
    assert_eq!(
        count_failed(&rt),
        baseline,
        "Failed while the row is awaited"
    );
    assert!(!has_text(&rt, "Exit"), "an ending before the row said one");
    let (_, watch) = watch(&rt).expect("the open call follows its command's row");
    (rt, baseline, watch)
}

#[test]
fn a_detached_call_opened_after_it_ended_never_reads_failed() {
    let (mut rt, baseline, watch) = open_detached();
    send_watch(&watch, &listed(vec![counting("ended")]));
    reached(&mut rt, |rt| {
        assert_eq!(count_failed(rt), baseline, "Failed once the row arrived");
        has_text(rt, "Exit 0")
    });
    settle(&mut rt, 3);
    assert_eq!(count_failed(&rt), baseline);
    assert!(has_text(&rt, "COMMAND"));
}

#[test]
fn a_detached_call_aft_no_longer_lists_reads_as_its_runner_says() {
    let (mut rt, baseline, watch) = open_detached();
    send_watch(&watch, &listed(Vec::new()));
    reached(&mut rt, |rt| count_failed(rt) > baseline);
    assert!(has_text(&rt, "Failed."), "the runner's word stands");
}
