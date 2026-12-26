//! Invented calls that run, for pictures and window tests: a command, and a wait
//! for another one that was left running, in a chat, in a step's card and on
//! their own pages, a while after they began and once they have ended.

use alfonso_core::panes::call_dialog::CallRef;
use alfonso_core::wire::transcript::Key;
use rune::Tx;
use serde_json::{Value, json};

use super::pane_at;
use crate::chat::levels::Level;
use crate::state::App;
use crate::views::Component;

const SECOND: i64 = 1_000;
const MINUTE: i64 = 60 * SECOND;
const SHORT: i64 = 12 * SECOND;
const LONG: i64 = 41 * MINUTE + 5 * SECOND;
/// 16:47:45 on 8 December 2026, in UTC: when the two calls begin.
pub(crate) const BEGAN: i64 = 1_796_748_465_000;
const PANE: u64 = 2;

const TASK: &str = "bash-2f9c41d07be3a123";
/// What the Fonso called the command that the wait is for.
pub(crate) const WAITED_FOR: &str = "Running the eleven tests without my changes";
const COMMAND: &str = "Checking the order page in three browsers";
/// The message with the two calls, and the keys of these.
pub(crate) const STEP: &str = "m3";
pub(crate) const BASH: &str = "ck_check";
pub(crate) const WAIT: &str = "ck_wait";

pub(crate) fn chat() -> Key {
    ("opencode2".into(), "running-calls".into())
}

/// The step with the two calls. They run, or have ended after `took`.
pub(crate) fn step(took: Option<i64>) -> Value {
    let part = |tool: &str, key: &str, input: Value, answer: String| {
        let mut part = json!({"type": "tool", "tool": tool, "callId": key, "callKey": key,
            "arguments": input.to_string(), "input": input, "startedAtMs": BEGAN});
        if let Some(took) = took {
            part["finishedAtMs"] = json!(BEGAN + took);
            part["outputBytes"] = json!(answer.len());
            part["content"] = answer.into();
        }
        part
    };
    let waited = took.unwrap_or_default();
    let check = json!({"command": "npm run check:browsers -- pages/order", "description": COMMAND});
    json!({"messageId": STEP, "ordinal": 3, "role": "assistant", "createdAtMs": BEGAN, "parts": [
        part("bash", BASH, check, "3 browsers, 42 checks, 0 failed\n".into()),
        part("bash_watch", WAIT, json!({"taskId": TASK, "timeoutMs": 3_600_000}), format!(
            "Task {TASK}: completed (exit 0) {}s\nWaited {waited}ms (limit 3600000ms); task exited \
             (completed, exit 0).\n11 passed, 0 failed",
            waited / SECOND
        )),
    ]})
}

/// The chat until then: what the person asked, and the call that began the
/// command the wait is for.
pub(crate) fn before() -> [Value; 2] {
    let input = json!({"command": "git stash && npm test -- orders", "description": WAITED_FOR,
        "background": true});
    [
        json!({"messageId": "m1", "ordinal": 1, "role": "user",
            "createdAtMs": BEGAN - 2 * MINUTE, "parts": [{"type": "text",
            "text": "Eleven tests of the order page fail. Is that from my change?"}]}),
        json!({"messageId": "m2", "ordinal": 2, "role": "assistant",
            "createdAtMs": BEGAN - MINUTE, "parts": [{"type": "tool", "tool": "bash",
            "callId": "ck_begins", "callKey": "ck_begins", "arguments": input.to_string(),
            "input": input, "startedAtMs": BEGAN - MINUTE,
            "finishedAtMs": BEGAN - MINUTE + 1_200, "outputBytes": 120,
            "record": {"phase": "background_started", "outcome": "success", "taskId": TASK}}]}),
    ]
}

/// The whole chat, as a page has it.
pub(crate) fn page(took: Option<i64>) -> Value {
    let [asks, begins] = before();
    let mut page = json!({"messages": [asks, begins, step(took)]});
    if took.is_none() {
        page["activity"] = "busy".into();
        page["lastRun"] = json!({"runId": "r1", "state": "active"});
    }
    page
}

/// The chat of the first Fonso on the rail, alone in the window, `after` its two
/// calls began. `ended`: that is how long they took.
fn show(s: &mut App, after: i64, ended: bool, level: Level) -> Option<String> {
    s.pin_sample_time(BEGAN + after);
    let agent = crate::rail::order(&s.model, None).first()?.id.clone();
    let key = chat();
    let home = json!({"agentId": agent, "activity": "busy",
        "residence": {"harness": key.0, "session": key.1, "state": "active"}});
    let home = serde_json::from_value(home).expect("a Fonso's session");
    s.data.residences.rows.insert(agent.clone(), home);
    // The line at the end counts from when the Fonso began to work.
    if let Some(fonso) = s.model.agents.iter_mut().find(|it| it.id == agent) {
        fonso.since = BEGAN - 2 * MINUTE;
    }
    s.chats.remove(&agent);
    s.show_pane_alone(agent.clone(), Component::Chat);
    s.chat_pick(s.windows.first_id(), &agent, level);
    let page = page(ended.then_some(after));
    crate::panes::step_log::scene::hold(s, &key, &page);
    Some(agent)
}

fn in_step(s: &mut App, after: i64, ended: bool) {
    let Some(agent) = show(s, after, ended, Level::Work) else {
        return;
    };
    let name = s.agent(&agent).map(|agent| agent.name.clone());
    let window = s.windows.first_id();
    let name = name.unwrap_or_default();
    crate::dialog::step::stage(s, window, PANE, chat(), STEP.into(), name);
}

fn on_page(s: &mut App, call: &str, after: i64, ended: bool) {
    if show(s, after, ended, Level::Work).is_none() {
        return;
    }
    let call = CallRef::Key {
        key: call.into(),
        message: None,
    };
    crate::dialog::call::reopen(s, &chat(), &call, &mut Tx::default());
    // A picture reads nothing, so nothing on the page waits for a reply.
    let window = s.windows.first_id();
    if let Some(opened) = crate::dialog::call::active_mut(s, window) {
        opened.reads = Default::default();
        opened.reads.offline = true;
    }
}

fn row(s: &mut App, after: i64, ended: bool, level: Level) {
    show(s, after, ended, level);
}

pub(crate) const SCENES: &[crate::Scene] = &[
    ("running-call-12s", |s| row(s, SHORT, false, Level::Work)),
    ("running-call-12s-ended", |s| {
        row(s, SHORT, true, Level::Work)
    }),
    ("running-call-41m", |s| row(s, LONG, false, Level::Work)),
    ("running-call-41m-ended", |s| {
        row(s, LONG, true, Level::Work)
    }),
    ("running-call-times-12s", |s| {
        row(s, SHORT, false, Level::Everything)
    }),
    ("running-call-times-12s-ended", |s| {
        row(s, SHORT, true, Level::Everything)
    }),
    ("running-call-times-41m", |s| {
        row(s, LONG, false, Level::Everything)
    }),
    ("running-call-times-41m-ended", |s| {
        row(s, LONG, true, Level::Everything)
    }),
    ("running-call-narrow-41m", |s| {
        row(s, LONG, false, Level::Work);
        pane_at(s, 340.);
    }),
    ("running-call-step-12s", |s| in_step(s, SHORT, false)),
    ("running-call-step-12s-ended", |s| in_step(s, SHORT, true)),
    ("running-call-step-41m", |s| in_step(s, LONG, false)),
    ("running-call-step-41m-ended", |s| in_step(s, LONG, true)),
    ("running-call-page-12s", |s| on_page(s, BASH, SHORT, false)),
    ("running-call-page-12s-ended", |s| {
        on_page(s, BASH, SHORT, true)
    }),
    ("running-call-page-41m", |s| on_page(s, BASH, LONG, false)),
    ("running-call-page-41m-ended", |s| {
        on_page(s, BASH, LONG, true)
    }),
    ("running-call-wait-41m", |s| on_page(s, WAIT, LONG, false)),
    ("running-call-wait-41m-ended", |s| {
        on_page(s, WAIT, LONG, true)
    }),
];
