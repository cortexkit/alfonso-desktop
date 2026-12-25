//! Pictures of an Alfonso's Shells pane, drawn from rows shaped as AFT's
//! shell watch sends them, through the same decoder. Nothing is watched,
//! and no stop is sent: a picture of Stop holds the answer it shows as if
//! AFT had given it.

use alfonso_core::model::Work;
use alfonso_core::panes::shells::{self as rules, Tab};
use alfonso_core::wire::shells;
use serde_json::{Value, json};
use subc_client_rs::CallError;

use crate::shown::Shown;
use crate::state::App;
use crate::views::Component;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("shells-pane", |s| show(s, Tab::Own, true)),
    ("shells-pane-workers", |s| show(s, Tab::Workers, true)),
    ("shells-pane-empty", |s| show(s, Tab::Own, false)),
    // With script/input/shells-stop-hover.json, which puts the pointer on
    // the newest running row.
    ("shells-stop-hover", |s| show(s, Tab::Own, true)),
    ("shells-stop-picked", picked),
    // With script/input/shells-stop-holding-hover.json, as the hover scene.
    ("shells-stop-holding-hover", holding),
    ("shells-stop-stopping", |s| stopping(s, PRINT, None)),
    ("shells-stop-pending-server", |s| {
        stopping(s, MAC_BUILD, Some(Answer::Reply("stop_pending", None)))
    }),
    ("shells-stop-stopped", |s| {
        stopping(
            s,
            PRINT,
            Some(Answer::Reply("stopped", Some(("killed", Some(137))))),
        )
    }),
    ("shells-stop-unconfirmed", |s| {
        stopping(
            s,
            PRINT,
            Some(Answer::Reply("stop_unconfirmed", Some(("lost", None)))),
        )
    }),
    ("shells-stop-not-found", |s| {
        stopping(s, PRINT, Some(Answer::Reply("not_found", None)))
    }),
    ("shells-stop-refused", |s| {
        stopping(s, PRINT, Some(Answer::Refused("operator_carrier_required")))
    }),
];

/// The newest running row: a command on this computer.
const PRINT: &str = "bash-scene-2";
/// A running build on the build server `mac-build-2`.
const MAC_BUILD: &str = "bash-scene-1";

/// The pane `show_pane_alone` gives the one pane it shows.
const PANE: u64 = 2;

const MINUTE: i64 = 60_000;

/// A row as AFT lists it. `ago` is how long before now the command started,
/// `ended` how long before now it ended, with its exit code.
struct Command<'a> {
    title: &'a str,
    command: &'a str,
    worker: Option<&'a str>,
    host: Option<Option<&'a str>>,
    ago: i64,
    ended: Option<(i64, i64)>,
}

fn rows(now: i64, session: &str, agent: &str) -> Vec<Value> {
    let commands = [
        Command {
            title: "Linux check of the pickup-day change",
            command: "cargo test --locked -p bakery-orders --release -- pickup_days order_pages::birthday",
            worker: None,
            host: Some(None),
            ago: 19 * MINUTE,
            ended: None,
        },
        Command {
            title: "Build the Mac till app with cake photos",
            command: "cargo build --locked --release --bin counter-till --features cake-photos",
            worker: None,
            host: Some(Some("mac-build-2")),
            ago: 12 * MINUTE,
            ended: None,
        },
        Command {
            title: "Print a number every second for 90 seconds",
            command: "for i in $(seq 1 90); do echo $i; sleep 1; done",
            worker: None,
            host: None,
            ago: 41_000,
            ended: None,
        },
        Command {
            title: "Install the new page beside the old order page",
            command: "scripts/install-test-page.sh ~/Work/Projects/scratch/bakery-orders-cake-photos-build",
            worker: None,
            host: None,
            ago: 9 * MINUTE,
            ended: Some((3 * MINUTE, 0)),
        },
        Command {
            title: "Linux check of the saved order slips and their older pages, on both printers at once",
            command: "cargo test --locked --release -p bakery-kitchen -- slip_pages order",
            worker: Some("bg_cache"),
            host: Some(None),
            ago: 4 * MINUTE,
            ended: None,
        },
        Command {
            title: "Clippy with photos",
            command: "cargo clippy --locked --all-targets --features cake-photos -- -D warnings",
            worker: Some("bg_across"),
            host: Some(Some("linux-2")),
            ago: 20 * MINUTE,
            ended: Some((11 * MINUTE, 101)),
        },
        Command {
            title: "",
            command: "cargo fmt --check",
            worker: Some("bg_across"),
            host: None,
            ago: 31 * MINUTE,
            ended: Some((31 * MINUTE - 4_000, 0)),
        },
    ];
    commands
        .iter()
        .enumerate()
        .map(|(at, command)| {
            let started = now - command.ago;
            let holder = match command.worker {
                None => json!({"kind": "agent", "agent_id": agent}),
                Some(run) => json!({
                    "kind": "worker", "agent_id": agent,
                    "scope_ref": format!("scope:{run}"), "execution_id": run
                }),
            };
            let mut row = json!({
                "task_id": format!("bash-scene-{at}"),
                "revision": 1,
                "holder": holder,
                "session": command.worker.unwrap_or(session),
                "call_id": format!("call-scene-{at}"),
                "title": (!command.title.is_empty()).then_some(command.title),
                "command": command.command,
                "kind": if command.host.is_some() { "remote" } else { "background" },
                "state": "running",
                "started_at_ms": started,
                "output_bytes": {"stdout": 0, "stderr": 0}
            });
            if let Some(host) = command.host {
                row["remote"] =
                    json!({"job_id": format!("job-scene-{at}"), "host": host, "phase": "running"});
            }
            if let Some((ago, code)) = command.ended {
                row["state"] = json!("ended");
                row["ended_at_ms"] = json!(now - ago);
                row["exit"] = json!({"code": code});
                row["end_reason"] = json!("exited");
            }
            row
        })
        .collect()
}

/// The delegated work the scene's workers run in, as Prefrontal lists it.
fn work() -> Vec<Work> {
    serde_json::from_value(json!([
        {"type": "mason", "title": "Kitchen list: old slips", "state": "running",
         "at": null, "model": null, "note": null,
         "executions": [{"session": "bg_cache", "executionId": "bg_cache",
                         "run_ids": [], "runner": "broca", "harness":"broca"}],
         "session":{"runner":"broca","harness":"broca","session":"bg_cache"}},
        {"type": "mason", "title": "Across shops: orders and refunds, then the price reads on every till",
         "state": "running", "at": null, "model": null, "note": null,
         "executions": [{"session": "bg_across", "executionId": "bg_across",
                         "run_ids": [], "runner": "broca", "harness":"broca"}],
         "session":{"runner":"broca","harness":"broca","session":"bg_across"}}
    ]))
    .expect("scene work decodes")
}

/// The newest running row, reached with the arrows while the pane holds
/// the keyboard.
fn picked(s: &mut App) {
    show(s, Tab::Own, true);
    s.windows.scene_mut().panes.shells.pick(PANE, Tab::Own, 0);
    *s.windows.scene_mut().status_scene_focus = Some(PANE);
}

/// Stop on the pointed row, held for most of its time.
fn holding(s: &mut App) {
    show(s, Tab::Own, true);
    s.windows.scene_mut().panes.shells.preview(PRINT, 0.6);
}

/// What the scene's stop was answered with.
enum Answer {
    /// AFT's answer: its result, and how the row ended, when it did, with
    /// its end reason and exit code.
    Reply(&'static str, Option<(&'static str, Option<i64>)>),
    /// AFT refused the stop with this code.
    Refused(&'static str),
}

/// The person's stop of `task`, still on its way, or answered.
fn stopping(s: &mut App, task: &str, answer: Option<Answer>) {
    show(s, Tab::Own, true);
    let agent = s.windows.scene().focus.clone();
    let now = s.model.now;
    let module = rules::module_name(&s.data.module_names);
    let answer = answer.map(|answer| match answer {
        Answer::Reply(result, end) => {
            let mut row = rows(now, &session(s, &agent), &agent)
                .into_iter()
                .find(|row| row["task_id"] == task)
                .expect("the scene lists the row it stops");
            row["revision"] = json!(2);
            if let Some((reason, exit)) = end {
                row["state"] = json!("ended");
                row["ended_at_ms"] = json!(now - 5_000);
                row["end_reason"] = json!(reason);
                row["stopped_by"] = json!("person");
                if let Some(code) = exit {
                    row["exit"] = json!({"code": code});
                }
            }
            let mut answer = json!({"result": result});
            if result != "not_found" {
                answer["row"] = row;
            }
            let body =
                serde_json::to_vec(&json!({"result": answer})).expect("scene answer encodes");
            rules::stop_outcome(Ok(body), &module)
        }
        Answer::Refused(code) => {
            let refusal = serde_json::from_value(json!({"code": code, "message": "scene"}))
                .expect("scene refusal decodes");
            rules::stop_outcome(Err(CallError::Module(refusal)), &module)
        }
    });
    Shown::quiet(&mut s.data.shells).hold_recorded_stop(&agent, task, answer);
}

/// The chat the scene's Alfonso's own commands ran in.
fn session(s: &App, agent: &str) -> String {
    s.data
        .chat_of(agent)
        .map_or_else(|| "session-scene".to_owned(), |(_, session)| session)
}

fn show(s: &mut App, tab: Tab, any: bool) {
    let agent = s.windows.scene().focus.clone();
    let now = s.model.now;
    let session = session(s, &agent);
    let listed = if any {
        rows(now, &session, &agent)
    } else {
        Vec::new()
    };
    let frame =
        json!({"type": "resync", "part": 0, "final": true, "rows": listed, "cursor": "scene"});
    let frame = shells::watch_frame(&serde_json::to_vec(&frame).expect("scene frame encodes"))
        .expect("scene frame decodes");
    Shown::quiet(&mut s.data.shells).hold_recorded(&agent, [frame]);
    s.model
        .work
        .entry(agent.clone())
        .or_default()
        .extend(work());
    s.show_pane_alone(agent, Component::Shells);
    s.windows.scene_mut().panes.shells.show(PANE, tab);
}
