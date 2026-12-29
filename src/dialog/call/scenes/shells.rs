//! Pictures of a running command: sample commands and output, fed through the
//! same shell decoders AFT's live replies go through.

use alfonso_core::{
    panes::call_dialog::{CallId, Tab},
    step_log::ExactRead,
    wire::{
        shells::{self, Target},
        transcript::Message,
    },
};
use serde_json::{Value, json};

use super::{Heading, Opened, present};
use crate::{source::call_dialog::shell::Following, state::App};

const WATCH: &str = include_str!("../../../../fixtures/shells-v1-samples-3/running-watch.json");
const OUTPUT: &str = include_str!("../../../../fixtures/shells-v1-samples-3/running-output.json");
const ENDED: &str = include_str!("../../../../fixtures/shells-v1-samples-3/output.json");
const PRINTED: [&str; 2] = [
    "4e19c2d7 Show an order with no pickup time as open, without an error line\nquick checks passed (6 s)\n",
    "linux: tests: 412 passed, 0 failed",
];
const LOCAL: &str = "cd ~/Work/Projects/bakery-orders && git log --oneline -1 && ./scripts/check-all 2>&1 | tail -40";
const REMOTE: &str = r#"set -eo pipefail; ./scripts/photo-sizes; echo "photo-sizes exit: $?"; npx prettier --check src pages && echo FORMAT_OK; npm run lint -- --max-warnings 0 --cache 2>&1 | tail -2; echo "lint exit: ${PIPESTATUS[0]}"; npm test -- --workspace menu order_slip menu_prices rich 2>&1 | grep -E "^Tests:|FAILED|Error:" | head -6; npm test -- --workspace bakery-orders pickup_days cake_photos basket_page slip_page 2>&1 | grep -E "^Tests:|FAILED|Error:" | head -6; set +e; ./scripts/test-without "print the deposit line of a paid order" src/slip/deposit_line.ts "if (order.hasDeposit) {" "if (false) {" --workspace bakery-orders -- slip_with_a_deposit 2>&1 | grep -E "== without|Error:|expected|<Slip|Tests:|PROVED|still passes|passed" | cut -c1-240 | head -12; echo "proof exit: ${PIPESTATUS[0]}""#;

#[derive(Clone, Copy)]
enum Show {
    Running,
    Printing,
    Watching,
    Ended,
    Raw,
    Long,
    /// The command runs on this computer, and the head offers Stop.
    StopReady,
    /// The person's stop is on its way.
    Stopping,
    /// AFT refused the person's stop.
    StopRefused,
    /// The person stopped the command.
    StoppedByYou,
}

pub(crate) fn failed(s: &mut App) {
    super::show(s, "command-failed");
}

pub(crate) fn background(s: &mut App) {
    super::show(s, "command-background");
}

pub(crate) fn held_running(s: &mut App) {
    super::show(s, "command-running");
}

pub(crate) fn running(s: &mut App) {
    show(s, Show::Running);
}
pub(crate) fn printing(s: &mut App) {
    show(s, Show::Printing);
}
pub(crate) fn watching(s: &mut App) {
    show(s, Show::Watching);
}
pub(crate) fn ended(s: &mut App) {
    show(s, Show::Ended);
}
pub(crate) fn raw(s: &mut App) {
    show(s, Show::Raw);
}
pub(crate) fn long(s: &mut App) {
    show(s, Show::Long);
}
pub(crate) fn stop_ready(s: &mut App) {
    show(s, Show::StopReady);
}
pub(crate) fn stopping(s: &mut App) {
    show(s, Show::Stopping);
}
pub(crate) fn stop_refused(s: &mut App) {
    show(s, Show::StopRefused);
}
pub(crate) fn stopped_by_you(s: &mut App) {
    show(s, Show::StoppedByYou);
}

fn show(s: &mut App, show: Show) {
    let remote = matches!(show, Show::Running | Show::Long);
    let ended = matches!(show, Show::Ended);
    let watching = matches!(show, Show::Watching);
    let (task, title, command, folder, runon, timeout, time, age, step, tokens) = if remote {
        (
            "bash-000000000000001a",
            "Linux check of the printed slip with its deposit line, and proof that its test fails without the change",
            REMOTE,
            "/Users/ada/Work/Projects/scratch/bakery-orders-slips",
            Some("linux,8c"),
            50,
            17 * 60 + 18,
            4,
            (11, 16),
            150,
        )
    } else {
        (
            "bash-000000000000001b",
            "Three-browser check of the order page at the new pickup list",
            LOCAL,
            "~/Work/Projects/bakery-orders",
            None,
            90,
            16 * 60 + 20,
            9,
            (3, 4),
            107,
        )
    };
    let long = "LongUnbrokenCommandWord".repeat(16);
    let (title, folder) = if matches!(show, Show::Long) {
        (long.as_str(), long.as_str())
    } else {
        (title, folder)
    };
    let started = time * 60_000;
    let now = started + age * 60_000;
    s.pin_sample_time(now);

    let watch: Value = serde_json::from_str(WATCH).unwrap();
    let output: Value = serde_json::from_str(OUTPUT).unwrap();
    let session = "storyboard-session";
    let call_id = format!("call-{task}");
    let mut follow = Following::new(if watching {
        Target::Task(task.into())
    } else {
        Target::Call {
            session: session.into(),
            message: "storyboard-message".into(),
            call_id: call_id.clone(),
        }
    });
    let mut first = watch["reply"][0].clone();
    let row = &mut first["rows"][0];
    row["task_id"] = json!(task);
    row["session"] = json!(session);
    row["call_id"] = json!(call_id);
    row["title"] = json!(title);
    row["command"] = json!(command);
    row["cwd"] = json!(folder);
    row["kind"] = if remote {
        json!("remote")
    } else {
        json!("background")
    };
    row["started_at_ms"] = json!(started);
    row["last_output_at_ms"] = json!(now);
    row["output_bytes"]["stdout"] = json!(if remote { 0 } else { PRINTED[0].len() + 32 });
    let row = row.clone();
    follow.watch_frame(shells::watch_frame(&encoded(&first)).unwrap());
    let mut start = output[0]["reply"][0].clone();
    start["task_id"] = json!(task);
    follow.output_frame(shells::output_frame(&encoded(&start)).unwrap());
    if !remote {
        let mut end = 0;
        for (index, text) in PRINTED.into_iter().enumerate() {
            let mut chunk = output[index]["reply"][1].clone();
            chunk["offset"] = json!(end);
            end += text.len();
            chunk["end_offset"] = json!(end);
            chunk["text"] = json!(text);
            follow.output_frame(shells::output_frame(&encoded(&chunk)).unwrap());
        }
        let mut update = watch["reply"][1].clone();
        update["row"] = row.clone();
        update["row"]["revision"] = json!(2);
        update["row"]["output_bytes"]["stdout"] = json!(end + 32);
        follow.watch_frame(shells::watch_frame(&encoded(&update)).unwrap());
    }
    let stop = matches!(
        show,
        Show::StopReady | Show::Stopping | Show::StopRefused | Show::StoppedByYou
    );
    if matches!(show, Show::StoppedByYou) {
        let mut update = watch["reply"][1].clone();
        update["row"] = row.clone();
        update["row"]["revision"] = json!(3);
        update["row"]["state"] = json!("ended");
        update["row"]["ended_at_ms"] = json!(now);
        update["row"]["exit"] = json!({"code": 137});
        update["row"]["end_reason"] = json!("killed");
        update["row"]["stopped_by"] = json!("person");
        follow.watch_frame(shells::watch_frame(&encoded(&update)).unwrap());
    }
    let agent = s.model.agents.first().map(|agent| agent.id.clone());
    if stop && let Some(agent) = &agent {
        // The dialog follows the command in its Alfonso's list, as a live
        // one on this computer does; nothing is watched or sent.
        follow.follow_for_picture(agent);
        let module = alfonso_core::panes::shells::module_name(&s.data.module_names);
        let answer = match show {
            Show::Stopping => Some(None),
            Show::StopRefused => {
                let refusal =
                    serde_json::from_value(json!({"code": "invalid_request", "message": "scene"}))
                        .unwrap();
                Some(Some(alfonso_core::panes::shells::stop_outcome(
                    Err(subc_client_rs::CallError::Module(refusal)),
                    &module,
                )))
            }
            _ => None,
        };
        if let Some(answer) = answer {
            crate::shown::Shown::quiet(&mut s.data.shells).hold_recorded_stop(agent, task, answer);
        }
    }
    if ended {
        let terminal: Value = serde_json::from_str(ENDED).unwrap();
        let mut frame = terminal[1]["reply"][3].clone();
        let mut final_row = row;
        for name in ["state", "exit", "end_reason"] {
            final_row[name] = frame["row"][name].clone();
        }
        final_row["revision"] = json!(3);
        final_row["ended_at_ms"] = json!(now);
        final_row["output_bytes"]["stdout"] = json!(PRINTED.concat().len());
        frame["row"] = final_row;
        follow.output_frame(shells::output_frame(&encoded(&frame)).unwrap());
    }

    let mut arguments = json!({"command":command,"description":title,"workdir":folder,"background":true,"timeout":timeout * 60_000});
    if let Some(runon) = runon {
        arguments["runon"] = json!(runon);
    }
    let (tool, call_id, arguments) = if watching {
        (
            "bash_watch",
            "storyboard-wait-call".into(),
            json!({"taskId":task,"timeoutMs":120_000}),
        )
    } else {
        ("bash", call_id, arguments)
    };
    let call_started = if watching { now - 60_000 } else { started };
    let mut message: Message = serde_json::from_value(
        json!({"messageId":"storyboard-call","role":"assistant","parts":[{
            "type":"tool","tool":tool,"callId":call_id,"status":"running","startedAtMs":call_started,
            "arguments":arguments
        }]}),
    )
    .unwrap();
    let part = message.parts[0].clone();
    let mut heading = Heading::of(&part);
    if !watching {
        heading.title = title.into();
    }
    heading.mark.tokens = tokens;
    let mut opened = Opened::new(
        None,
        CallId {
            message: message.message_id.clone(),
            part: 0,
        },
        part,
        heading,
    );
    opened.author = "Clio".into();
    opened.agent = agent;
    opened.scene_step = Some(step);
    opened.tab = Some(if matches!(show, Show::Raw) {
        Tab::Raw
    } else {
        Tab::View
    });
    opened.reads.offline = true;
    let unavailable = if ended {
        if let alfonso_core::wire::transcript::Part::Tool {
            status,
            content,
            finished_at_ms,
            ..
        } = &mut message.parts[0]
        {
            *status = Some("completed".into());
            *content = Some(format!(
                "{}\n[exit code: 0]\n[task {task}]",
                PRINTED.concat()
            ));
            *finished_at_ms = Some(now as u64);
        }
        None
    } else {
        Some(format!(
            "matching tool result not retained or not yet recorded for {tool}"
        ))
    };
    opened.reads.exact = Some(ExactRead::answered(Ok(
        alfonso_core::wire::transcript::ExactMessage {
            message,
            unavailable,
        },
    )));
    if !ended {
        opened.reads.shell = Some(follow);
    }
    present(s, opened);
}

fn encoded(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).expect("recorded shell frame serializes")
}

const COUNT_SESSION: &str = "ses_example_call_view";
const COUNT_MESSAGE: &str = "msg_Example000000000000000002";
const COUNT_CALL: &str = "toolu_Example0000000000COUNTIN";
const COUNT_TASK: &str = "bash-000000000000001c";
const COUNT_KEY: &str = "ck_count";
const COUNT: &str = r#"for i in $(seq 1 30); do echo "count $i"; sleep 1; done"#;
/// 16:47:45.401 on 8 December 2026, in UTC.
const COUNT_STARTED: i64 = 1_796_748_465_401;
const COUNT_PRINTED: [&str; 2] = ["count 1\n", "count 2\n"];
const HANDED: &str = "Foreground bash is running in background as bash-000000000000001c. A completion reminder will be delivered automatically.\nDetached because a user message arrived.";

/// A command that counts to thirty, two seconds in, opened from the reply
/// still streaming in: its command, and the two lines it has printed.
pub(crate) fn streaming(s: &mut App) {
    counting(s, false);
}

/// The same command after a person's message detached it, opened once it
/// ended: the runner said the call failed, AFT's row says it exited 0.
pub(crate) fn detached(s: &mut App) {
    counting(s, true);
}

fn counting(s: &mut App, ended: bool) {
    let now = COUNT_STARTED + if ended { 31_000 } else { 2_500 };
    s.pin_sample_time(now);
    let watch: Value = serde_json::from_str(WATCH).unwrap();
    let mut first = watch["reply"][0].clone();
    let row = &mut first["rows"][0];
    for (name, value) in [
        ("task_id", json!(COUNT_TASK)),
        ("session", json!(COUNT_SESSION)),
        ("call_id", json!(format!("{COUNT_MESSAGE}/{COUNT_CALL}"))),
        (
            "holder",
            json!({"kind":"agent","agent_id":"agent_0c1f7a52"}),
        ),
        ("title", json!("Count to thirty")),
        ("command", json!(COUNT)),
        ("started_at_ms", json!(COUNT_STARTED)),
        ("last_output_at_ms", json!(now)),
    ] {
        row[name] = value;
    }
    if ended {
        row["state"] = json!("ended");
        row["ended_at_ms"] = json!(COUNT_STARTED + 30_581);
        row["exit"] = json!({"code": 0});
        row["end_reason"] = json!("exited");
    }
    let mut follow = Following::new(Target::Call {
        session: COUNT_SESSION.into(),
        message: COUNT_MESSAGE.into(),
        call_id: COUNT_CALL.into(),
    });
    follow.watch_frame(shells::watch_frame(&encoded(&first)).unwrap());
    let mut end = 0;
    for text in COUNT_PRINTED {
        let chunk = json!({"type":"chunk","stream":"stdout","offset":end,"end_offset":end + text.len(),"text":text});
        end += text.len();
        follow.output_frame(shells::output_frame(&encoded(&chunk)).unwrap());
    }

    let arguments = json!({"command":COUNT,"description":"Count to thirty"});
    let part = if ended {
        json!({"type":"tool","tool":"bash","callId":COUNT_CALL,"callKey":COUNT_KEY,
            "status":"error","isError":true,"startedAtMs":COUNT_STARTED,
            "finishedAtMs":COUNT_STARTED + 2_000,"arguments":arguments,"content":HANDED})
    } else {
        // As the display stream holds a call: its input as written so far.
        json!({"type":"tool","tool":"bash","callId":COUNT_CALL,"status":"running",
            "startedAtMs":COUNT_STARTED,"arguments":arguments.to_string(),"argumentsTruncated":true})
    };
    let message: Message = serde_json::from_value(json!({
        "messageId":COUNT_MESSAGE,"role":"assistant","parts":[part]
    }))
    .unwrap();
    let part = message.parts[0].clone();
    let mut heading = Heading::of(&part);
    // Its row in the chat says what the runner said of the call.
    heading.failed = crate::chat::live::stored_failed(&part);
    heading.trailing =
        crate::chat::live::ended_note(None, heading.failed, sentences::Language::English);
    let chat = ("opencode2".to_owned(), COUNT_SESSION.to_owned());
    let mut opened = Opened::new(
        Some(chat.clone()),
        CallId {
            message: COUNT_MESSAGE.into(),
            part: 0,
        },
        part,
        heading,
    );
    opened.author = "Clio".into();
    opened.agent = s.model.agents.first().map(|agent| agent.id.clone());
    opened.scene_step = Some((7, 7));
    opened.tab = Some(Tab::View);
    opened.reads.offline = true;
    if ended {
        // The record AFT wrote when the command started, which the
        // hand-off never completed.
        let records = json!({"result":{"calls":{COUNT_KEY:{"detail":false,"record":{
            "command":COUNT,"description":"Count to thirty","workdir":"/work"
        }}},"loadingWindowMs":5000}});
        opened.reads.display.land_bytes(
            &alfonso_core::wire::tool_display::Read::Records(chat, vec![COUNT_KEY.into()]),
            Ok(&encoded(&records)),
        );
        opened.reads.exact = Some(ExactRead::answered(Ok(
            alfonso_core::wire::transcript::ExactMessage {
                message,
                unavailable: None,
            },
        )));
    }
    opened.reads.shell = Some(follow);
    present(s, opened);
}
