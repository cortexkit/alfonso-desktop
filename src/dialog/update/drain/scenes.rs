//! Draw the update and its question from a stream, without sending anything.

use std::sync::OnceLock;

use serde_json::{Value, json};

use super::{Dialog, Opened, row_key, words_at};
use crate::dialog::update::{scenes::RUN, scenes::run, show_over};
use crate::shown::Shown;
use crate::source::update::describe_drain;
use crate::state::App;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("update-drain-wait", |s| waiting(s, true, true)),
    ("update-drain-question", |s| question(s, true)),
    ("update-drain-question-no-list", |s| question(s, false)),
];

fn stream(list: bool) -> &'static str {
    static LIST: OnceLock<String> = OnceLock::new();
    static UNREPORTED: OnceLock<String> = OnceLock::new();
    (if list { &LIST } else { &UNREPORTED }).get_or_init(|| {
        let mut lines = RUN.lines();
        let start = lines.next().unwrap();
        let mut plan: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
        let parts = plan["parts"].as_array_mut().unwrap();
        parts[0]["name"] = "CortexKit".into();
        parts[1]["component"] = "model-runner".into();
        parts[1]["module_id"] = "model-runner".into();
        parts[1]["name"] = "Model Runner".into();
        parts.swap(1, 2);
        parts[3]["name"] = "Alfonso".into();
        let mut harnesses = parts[2].clone();
        harnesses["component"] = "third-party-harnesses".into();
        harnesses["module_id"] = "third-party-harnesses".into();
        harnesses["name"] = "Third-Party Harnesses".into();
        parts.insert(3, harnesses);
        let mut wait = json!({
            "type": "waiting", "module_id": "model-runner", "part": "model-runner",
            "ends_in_ms": 420_000, "more": 0,
        });
        if list {
            wait["waiting"] = json!([
                {"kind": "chat", "phase": "answer", "since_ms": 360_000},
                {"kind": "chat", "phase": "answer", "since_ms": 40_000},
                {"kind": "worker", "phase": "tool", "since_ms": 120_000},
            ]);
        }
        std::iter::once(start.to_owned()).chain(
            [plan, json!({"type": "phase", "phase": "install", "text": "Installing."}),
                json!({"type": "part", "component": "core", "state": "done", "text": "updated"}),
                json!({"type": "part", "component": "claustrum", "state": "done", "text": "updated"}),
                json!({"type": "part", "component": "model-runner", "state": "working", "text": "restarting", "done_bytes": null, "total_bytes": null}),
                wait,
            ].into_iter().enumerate().map(|(at, mut line)| {
                line["schema"] = "ck.setup.event/v1".into();
                line["seq"] = (at + 2).into();
                line.to_string()
            })
        ).collect::<Vec<_>>().join("\n")
    })
}

pub(in crate::dialog::update) fn waiting(s: &mut App, list: bool, advertises: bool) {
    run(s, stream(list), usize::MAX, None, &[]);
    describe_drain(&mut s.data, advertises);
    s.update_run.script.as_mut().unwrap().drain_answers = Some(Default::default());
    show_over(s, s.windows.first_id());
}

fn question(s: &mut App, list: bool) {
    waiting(s, list, true);
    let run = Shown::peek(&s.data.update).run.as_ref().unwrap();
    let (part, wait) = run
        .state
        .parts
        .iter()
        .find_map(|part| run.drain_for(part).map(|w| (part, w)))
        .unwrap();
    let key = wait.key(run.id().unwrap());
    let title = format!("Restart {} now?", part.plan.name);
    let (_, view) = words_at(s, &key, 0).unwrap();
    let focus = row_key(&key);
    s.cover_with_reader(
        s.windows.first_id(),
        Dialog::RestartPart(Box::new(Opened { key, title, view })),
        Some(focus),
    );
}
