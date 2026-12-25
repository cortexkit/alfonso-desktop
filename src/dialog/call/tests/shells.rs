use alfonso_core::wire::shells::{self, Offsets, OutputFrame, WatchFrame};
use tokio::sync::mpsc::UnboundedSender;

use super::*;

mod page;

const SESSION: &str = "session-alf";
const TASK: &str = "bash-9123456789abcdef";
const WATCH: &str = include_str!("../../../../fixtures/shells-v1-samples-3/running-watch.json");
const OUTPUT: &str = include_str!("../../../../fixtures/shells-v1-samples-3/running-output.json");
const NOTE: &str = "matching tool result not retained or not yet recorded for bash";

fn message() -> Message {
    serde_json::from_value(json!({"messageId":"dialog-step","ordinal":7,"role":"assistant","parts":[
        {"type":"tool","tool":"mcp__aft__bash","status":"running","callId":"call-bash-9123456789abcdef","arguments":{"command":"cargo build","description":"Build the workspace","timeout":1_800_000}},
        {"type":"tool","tool":"read","status":"completed","arguments":{"path":"README.md"},"content":"Weather records"}
    ]})).unwrap()
}

fn window() -> Runtime<App> {
    window_for_session((900., 700.), message(), SESSION)
}

/// The chat row of `message`'s first call, named by the id the model gave
/// the call.
fn first_row(message: &Message) -> String {
    let call = call_row::of_part(&message.parts[0]).expect("the first call has an id");
    format!("row-{}", call_row::id(&message.message_id, call))
}

fn running_watch() -> Value {
    serde_json::from_str(WATCH).unwrap()
}

fn printed_output() -> Value {
    serde_json::from_str(OUTPUT).unwrap()
}

/// The Alfonso the shared command list last opened a watch for, and the
/// sender that plays that watch's frames back.
pub(super) fn watch(rt: &Runtime<App>) -> Option<(&str, UnboundedSender<WatchFrame>)> {
    watches(rt)
        .last()
        .map(|(agent, send)| (agent.as_str(), send.clone()))
}

fn watches(rt: &Runtime<App>) -> &[(String, UnboundedSender<WatchFrame>)] {
    crate::shown::Shown::peek(&rt.state.data.shells)
        .recorded
        .as_deref()
        .unwrap_or_default()
}

fn output(rt: &Runtime<App>) -> Option<UnboundedSender<OutputFrame>> {
    reads(rt).iter().find_map(|read| match read {
        Recorded::ShellOutput(task, offsets, send) => {
            assert_eq!(task, TASK);
            assert_eq!(*offsets, Offsets::default());
            Some(send.clone())
        }
        _ => None,
    })
}

pub(super) fn send_watch(send: &UnboundedSender<WatchFrame>, frame: &Value) {
    let bytes = serde_json::to_vec(frame).unwrap();
    send.send(shells::watch_frame(&bytes).unwrap()).unwrap();
}

pub(super) fn send_output(send: &UnboundedSender<OutputFrame>, frame: &Value) {
    let bytes = serde_json::to_vec(frame).unwrap();
    send.send(shells::output_frame(&bytes).unwrap()).unwrap();
}

fn start(rt: &mut Runtime<App>) -> (UnboundedSender<WatchFrame>, UnboundedSender<OutputFrame>) {
    start_for(rt, message(), Some(NOTE))
}

fn start_for(
    rt: &mut Runtime<App>,
    message: Message,
    note: Option<&str>,
) -> (UnboundedSender<WatchFrame>, UnboundedSender<OutputFrame>) {
    hit(rt, &first_row(&message));
    let reply = reads(rt)
        .iter()
        .find_map(|read| match read {
            Recorded::Exact(_, reply) => Some(reply),
            _ => None,
        })
        .unwrap();
    reply
        .send(Ok(ExactMessage {
            message,
            unavailable: note.map(str::to_owned),
        }))
        .unwrap();
    reached(rt, |rt| watch(rt).is_some());
    // The open call reads its row from its Alfonso's shared command list,
    // whose one watch covers the Alfonso's workers too.
    let (agent, watch) = watch(rt).unwrap();
    assert_eq!(Some(agent), opened(rt).agent.as_deref());
    assert!(output(rt).is_none(), "output must wait for a matching row");
    send_watch(&watch, &running_watch()["reply"][0]);
    reached(rt, |rt| output(rt).is_some());
    (watch, output(rt).unwrap())
}

#[test]
fn running_shell_watch_draws_its_tasks_recorded_output_and_releases_it_on_close() {
    let mut message = message();
    message.parts[0] = serde_json::from_value(json!({
        "type":"tool", "tool":"mcp__aft__bash_watch", "status":"running", "callId":"wait-call",
        "arguments":{"taskId":TASK,"timeoutMs":120_000}
    }))
    .unwrap();
    let mut rt = window_for_session((900., 700.), message.clone(), SESSION);
    let (watch, send) = start_for(
        &mut rt,
        message,
        Some("matching tool result not retained or not yet recorded for bash_watch"),
    );

    let capture = printed_output();
    for frame in capture[0]["reply"].as_array().unwrap() {
        send_output(&send, frame);
    }
    send_watch(&watch, &running_watch()["reply"][1]);
    for frame in capture[1]["reply"].as_array().unwrap() {
        send_output(&send, frame);
    }
    reached(&mut rt, |rt| {
        has_text(rt, "Starting… ") && has_text(rt, "Still running: ")
    });
    assert!(has_text(&rt, "2 lines so far"));
    assert!(!has_text(&rt, "Waiting for foreground results."));
    assert_eq!(watches(&rt).len(), 1);

    let mut row = running_watch()["reply"][1]["row"].clone();
    row["state"] = json!("ended");
    row["revision"] = json!(3);
    row["end_reason"] = json!("killed");
    send_output(&send, &json!({"type":"end", "row":row}));
    reached(&mut rt, |rt| {
        has_text(rt, "Stopped") && count_exact(rt) == 2
    });
    assert!(has_text(&rt, "Starting… "));

    press(&mut rt, Key::Escape);
    assert!(rt.state.windows.first().dialog.is_none());
    assert!(watch.is_closed() && send.is_closed());
}

#[test]
fn chat_shell_rows_do_not_start_shell_watches() {
    let mut rt = window();
    reached(&mut rt, |rt| rect_of(rt, &first_row(&message())).is_some());
    assert!(
        watch(&rt).is_none(),
        "only the opened call follows shell rows"
    );
}

#[test]
fn running_shell_draws_recorded_output_and_follows_its_end() {
    let mut rt = window();
    let (watch, send) = start(&mut rt);
    reached(&mut rt, |rt| has_text(rt, "Nothing printed yet."));
    letter(&mut rt, "2");
    reached(&mut rt, |rt| {
        has_text(rt, "No result yet: the command is still running.")
    });
    assert!(!has_text(&rt, NOTE));
    letter(&mut rt, "1");

    let captured = printed_output();
    for frame in captured[0]["reply"].as_array().unwrap() {
        send_output(&send, frame);
    }
    reached(&mut rt, |rt| has_text(rt, "Starting… "));
    send_watch(&watch, &running_watch()["reply"][1]);
    for frame in captured[1]["reply"].as_array().unwrap() {
        send_output(&send, frame);
    }
    reached(&mut rt, |rt| has_text(rt, "Still running: "));
    assert!(has_text(&rt, "2 lines so far"));
    assert_eq!(
        reads(&rt)
            .iter()
            .filter(|read| matches!(read, Recorded::ShellOutput(..)))
            .count(),
        1
    );

    let scroller = format!("call-scroll-{:?}-View", opened(&rt).id);
    let tail = "newest report";
    let bulk = format!("\n{}{tail}", "Checking the workspace\n".repeat(32));
    send_output(
        &send,
        &json!({"type":"chunk","stream":"stdout","offset":59,"end_offset":59 + bulk.len(),"text":bulk}),
    );
    reached(&mut rt, |rt| {
        has_text(rt, tail) && rt.scroll_at_bottom(&scroller) == Some(true)
    });
    assert!(
        rt.elements()
            .iter()
            .any(|el| el.visible[3] > 0.
                && el.text.as_deref().is_some_and(|text| text.contains(tail))),
        "the newest printed line must be visible"
    );
}

#[test]
fn ended_shell_keeps_printed_output_until_one_stored_record_read_arrives() {
    let mut rt = window();
    let (watch, send) = start(&mut rt);
    send_output(&send, &printed_output()[0]["reply"][1]);
    reached(&mut rt, |rt| has_text(rt, "Starting… "));
    let mut row = running_watch()["reply"][1]["row"].clone();
    row["state"] = json!("ended");
    row["exit"] = json!({"code": 7});
    row["end_reason"] = json!("exited");
    send_watch(&watch, &json!({"type":"upsert","row":row,"cursor":"end"}));
    reached(&mut rt, |rt| count_exact(rt) == 2 && has_text(rt, "Exit 7"));
    assert!(
        has_text(&rt, "Starting… "),
        "keep the output during the terminal read"
    );

    send_output(&send, &json!({"type":"end", "row":row}));
    settle(&mut rt, 3);
    assert_eq!(
        count_exact(&rt),
        2,
        "the two streams must not refresh the same result twice"
    );
    let reread = reads(&rt)
        .iter()
        .rev()
        .find_map(|read| match read {
            Recorded::Exact(_, reply) => Some(reply),
            _ => None,
        })
        .unwrap();
    let mut finished = message();
    let Part::Tool {
        status, content, ..
    } = &mut finished.parts[0]
    else {
        panic!("expected a shell call");
    };
    *status = Some("completed".into());
    *content = Some(format!("Stored result\n[exit code: 7]\n[task {TASK}]"));
    reread
        .send(Ok(ExactMessage {
            message: finished,
            unavailable: None,
        }))
        .unwrap();
    reached(&mut rt, |rt| {
        has_text(rt, "Stored result") && watch.is_closed() && send.is_closed()
    });
    assert_eq!(count_exact(&rt), 2);
    assert!(!has_text(&rt, "Starting… "));
}

fn count_exact(rt: &Runtime<App>) -> usize {
    reads(rt)
        .iter()
        .filter(|read| matches!(read, Recorded::Exact(..)))
        .count()
}

#[test]
fn a_detached_shell_with_a_kept_launch_result_follows_live_output_until_it_stops() {
    let mut launch = message();
    let Part::Tool {
        status, content, ..
    } = &mut launch.parts[0]
    else {
        panic!("expected a shell call");
    };
    *status = Some("error".into());
    *content = Some(format!(
        "Foreground bash is running in background as {TASK}. A completion reminder will be delivered automatically.\nDetached because a user message arrived."
    ));
    let mut rt = window();
    let (watch, send) = start_for(&mut rt, launch.clone(), None);
    send_output(&send, &printed_output()[0]["reply"][1]);
    reached(&mut rt, |rt| {
        has_text(rt, "Running in the background.") && has_text(rt, "Starting… ")
    });
    assert!(!has_text(&rt, "Failed"));

    let mut row = running_watch()["reply"][1]["row"].clone();
    row["state"] = json!("ended");
    row["end_reason"] = json!("killed");
    send_output(&send, &json!({"type":"end", "row":row}));
    reached(&mut rt, |rt| {
        has_text(rt, "Stopped.") && watch.is_closed() && count_exact(rt) == 2
    });
    let Part::Tool {
        content: Some(text),
        ..
    } = &mut launch.parts[0]
    else {
        panic!("expected a kept launch result");
    };
    text.push_str("\nAFT kills this task at 2026-12-07 16:10:00.000Z.");
    let reread = reads(&rt)
        .iter()
        .rev()
        .find_map(|read| match read {
            Recorded::Exact(_, reply) => Some(reply),
            _ => None,
        })
        .unwrap();
    reread
        .send(Ok(ExactMessage {
            message: launch,
            unavailable: None,
        }))
        .unwrap();
    reached(&mut rt, |rt| has_text(rt, "AFT kills this task at"));
    assert!(has_text(&rt, "Stopped."));
    assert!(has_text(&rt, "Starting… "));
}

#[test]
fn a_shell_without_a_kept_result_does_not_watch_after_its_terminal_read() {
    let mut rt = window();
    let (watch, send) = start(&mut rt);
    send_output(&send, &printed_output()[0]["reply"][1]);
    let mut row = running_watch()["reply"][1]["row"].clone();
    row["state"] = json!("ended");
    row["end_reason"] = json!("killed");
    send_output(&send, &json!({"type":"end", "row":row}));
    reached(&mut rt, |rt| {
        count_exact(rt) == 2 && has_text(rt, "Stopped")
    });
    let reread = reads(&rt)
        .iter()
        .rev()
        .find_map(|read| match read {
            Recorded::Exact(_, reply) => Some(reply),
            _ => None,
        })
        .unwrap();
    reread
        .send(Ok(ExactMessage {
            message: message(),
            unavailable: Some(NOTE.into()),
        }))
        .unwrap();
    reached(&mut rt, |_| watch.is_closed());
    assert!(has_text(&rt, "Starting… "));
    letter(&mut rt, "2");
    reached(&mut rt, |rt| has_text(rt, "This result wasn't kept."));
    assert!(!has_text(&rt, NOTE));
    assert_eq!(count_exact(&rt), 2);
}

#[test]
fn closing_running_shell_dialog_closes_watch_and_output() {
    let mut rt = window();
    let (watch, send) = start(&mut rt);
    press(&mut rt, Key::Escape);
    assert!(rt.state.windows.first().dialog.is_none());
    assert!(
        watch.is_closed(),
        "the closed call dialog left its shell watch open"
    );
    assert!(
        send.is_closed(),
        "the closed call dialog left its output subscription open"
    );
}

#[test]
fn stepping_to_another_call_closes_both_shell_subscriptions() {
    let mut rt = window();
    let (watch, send) = start(&mut rt);
    hit(&mut rt, "call-after");
    assert_eq!(opened(&rt).id.part, 1);
    assert!(watch.is_closed() && send.is_closed());
}

#[test]
fn a_settled_running_shell_dialog_requests_no_frame_at_rest() {
    let mut rt = window();
    let (_, output) = start(&mut rt);
    send_output(&output, &printed_output()[0]["reply"][1]);
    reached(&mut rt, |rt| has_text(rt, "Starting… "));
    settle(&mut rt, 48);
    assert!(
        !rt.frame(1. / 60.),
        "a running shell with no new output asks for no frame"
    );
}

/// One watch serves an Alfonso's Shells pane and an open call of its: the
/// call picks its row from the list the pane shows, and letting either go
/// keeps the watch while the other still wants the Alfonso's commands.
#[test]
fn a_shells_pane_and_an_open_call_share_one_watch_for_their_alfonso() {
    let mut rt = window();
    let (watch, _output) = start(&mut rt);
    assert_eq!(watches(&rt).len(), 1);
    let agent = opened(&rt).agent.clone().unwrap();
    let show = |rt: &mut Runtime<App>, component| {
        let agent = agent.clone();
        rt.update(move |s, _| s.show_pane_alone(agent, component));
        settle(rt, 3);
    };
    show(&mut rt, crate::views::Component::Shells);
    assert_eq!(watches(&rt).len(), 1, "the pane uses the call's watch");
    assert!(!watch.is_closed());
    show(&mut rt, crate::views::Component::Work);
    assert!(
        !watch.is_closed(),
        "the open call still follows its command"
    );
    show(&mut rt, crate::views::Component::Shells);
    assert_eq!(watches(&rt).len(), 1);

    press(&mut rt, Key::Escape);
    assert!(rt.state.windows.first().dialog.is_none());
    settle(&mut rt, 2);
    assert!(!watch.is_closed(), "the pane still shows the commands");
    assert_eq!(watches(&rt).len(), 1);
    show(&mut rt, crate::views::Component::Work);
    assert!(watch.is_closed(), "nothing wants them now");
}

mod stop;
