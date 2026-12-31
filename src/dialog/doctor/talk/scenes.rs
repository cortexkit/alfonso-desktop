use alfonso_core::doctor::inputs::{AgentInput, ApiKey};
use serde_json::{Value, json};

use crate::state::App;

macro_rules! sample {
    ($name:literal, $stream:literal) => {
        include_str!(concat!(
            "../../../../fixtures/ck-doctor-stream-v1/agent/",
            $name,
            ".",
            $stream,
            ".jsonl"
        ))
    };
}

pub(super) const SETUP: &str = sample!("setup", "stdout");
pub(super) const SIGNIN: &str = sample!("api-key", "stdout");
pub(super) const QUESTION: &str = sample!("question", "stdout");
pub(super) const ERROR: &str = sample!("provider-error", "stdout");
const DECLINED: &str = sample!("consent-declined", "stdout");
const STOP: &str = sample!("stop-late", "stdout");
const SIGNIN_AGAIN: &str = sample!("signin-refused", "stdout");

#[cfg(test)]
pub(crate) const NAMES: &[&str] = &[
    "doctor-talk-setup",
    "doctor-talk-setting-up",
    "doctor-talk-signin",
    "doctor-talk-signin-refused",
    "doctor-talk-consent",
    "doctor-talk-declined",
    "doctor-talk-ready",
    "doctor-talk-answering",
    "doctor-talk-confirming",
    "doctor-talk-answered",
    "doctor-talk-stopped",
    "doctor-talk-error",
    "doctor-talk-signin-again",
    "doctor-talk-ended",
    "doctor-talk-long",
    "doctor-talk-small",
];

pub(crate) fn show(s: &mut App, name: &str) {
    open(
        s,
        if name == "doctor-talk-setup" || name == "doctor-talk-setting-up" {
            "doctor-checking"
        } else {
            "doctor-found"
        },
    );
    match name {
        "doctor-talk-setup" => play(s, SETUP, sample!("setup", "stdin"), &[2, 5], 2),
        "doctor-talk-setting-up" => {
            play(s, SETUP, sample!("setup", "stdin"), &[2, 5], 2);
            assert!(s.doctor_check.agent.historical_input(&AgentInput::Setup));
            // The recording's progress sizes are null, so show made-up sizes
            // without changing the pinned sample.
            line(
                s,
                &event(
                    3,
                    "setup_progress",
                    json!({"done_bytes": 12_000_000, "total_bytes": 48_000_000}),
                ),
            );
        }
        "doctor-talk-signin" => {
            play(s, SIGNIN, sample!("api-key", "stdin"), &[2, 4, 6, 7], 2);
            // The picture demonstrates masking with a made-up field value.
            super::fields::key_edit(s, crate::state::SCENE).replace_text("example-key-for-display");
        }
        "doctor-talk-signin-refused" => {
            play(s, SIGNIN, sample!("api-key", "stdin"), &[2, 4, 6, 7], 3)
        }
        "doctor-talk-consent" => play(s, QUESTION, sample!("question", "stdin"), &[2, 3], 2),
        "doctor-talk-declined" => play(s, DECLINED, sample!("consent-declined", "stdin"), &[2], 3),
        "doctor-talk-ready" => play(s, QUESTION, sample!("question", "stdin"), &[2, 3], 3),
        "doctor-talk-answering" => play(s, QUESTION, sample!("question", "stdin"), &[2, 3], 6),
        "doctor-talk-confirming" => play(s, QUESTION, sample!("question", "stdin"), &[2, 3], 10),
        "doctor-talk-answered" | "doctor-talk-small" => play(
            s,
            QUESTION,
            sample!("question", "stdin"),
            &[2, 3],
            QUESTION.lines().count() - 1,
        ),
        "doctor-talk-stopped" => play(s, STOP, sample!("stop-late", "stdin"), &[2, 3, 4], 7),
        "doctor-talk-error" => play(s, ERROR, sample!("provider-error", "stdin"), &[2, 3], 6),
        "doctor-talk-signin-again" => play(
            s,
            SIGNIN_AGAIN,
            sample!("signin-refused", "stdin"),
            &[2, 3],
            5,
        ),
        "doctor-talk-ended" => play(
            s,
            QUESTION,
            sample!("question", "stdin"),
            &[2, 3],
            QUESTION.lines().count(),
        ),
        "doctor-talk-long" => long(s),
        _ => unreachable!("unknown doctor talk scene {name}"),
    }
    s.doctor_check.take(&mut s.data);
}

pub(super) fn open(s: &mut App, check_scene: &str) {
    s.doctor_check.agent.record_next();
    super::super::scenes::show(s, check_scene);
    if let Some(opened) = super::super::active_mut(s, s.windows.first_id()) {
        opened.tab = 1;
    }
}

pub(super) fn line(s: &mut App, line: &str) {
    // Match the fix's fixture key to the safe finding in the first check.
    // Leave the remaining warning alone: its key already matches the same
    // scene finding. The visible command still shows what the assistant ran.
    let mapped;
    let line = if line.contains("\"vault/fixture\"") {
        mapped = line.replace("\"vault/fixture\"", "\"vault/index.stale\"");
        &mapped
    } else {
        line
    };
    assert!(s.doctor_check.agent.recorded_line(line.as_bytes()));
}

fn play(s: &mut App, stdout: &str, stdin: &str, sent_after: &[usize], through: usize) {
    let mut inputs = stdin.lines();
    for (i, output) in stdout.lines().take(through).enumerate() {
        line(s, output);
        let seq = i + 1;
        if seq < through && sent_after.contains(&seq) {
            let json: Value = serde_json::from_str(inputs.next().unwrap()).unwrap();
            let input = match json["type"].as_str().unwrap() {
                "setup" => AgentInput::Setup,
                "api_key" => AgentInput::ApiKey {
                    provider: json["provider"].as_str().unwrap(),
                    key: ApiKey::new(json["key"].as_str().unwrap().into()),
                },
                "consent" => AgentInput::Consent {
                    accept: json["accept"].as_bool().unwrap(),
                },
                "ask" => AgentInput::Ask {
                    text: json["text"].as_str().unwrap(),
                },
                "stop" => AgentInput::Stop,
                _ => unreachable!("unknown input in pinned sample"),
            };
            assert!(s.doctor_check.agent.historical_input(&input));
        }
    }
}

pub(super) fn event(seq: u64, kind: &str, fields: Value) -> String {
    let mut fields = fields.as_object().unwrap().clone();
    fields.insert("seq".into(), seq.into());
    fields.insert("type".into(), kind.into());
    fields.insert("schema".into(), "ck.doctor.event/v1".into());
    Value::Object(fields).to_string()
}

fn long(s: &mut App) {
    play(s, QUESTION, sample!("question", "stdin"), &[2, 3], 3);
    // Keep the fixture's consent and ready events; make up a longer transcript
    // in memory so the column's wrapping and reading width can be checked.
    let token = "oneunbrokenword".repeat(14)[..200].to_owned();
    assert!(s.doctor_check.agent.historical_input(&AgentInput::Ask {
        text: "Can you explain what the check found, and what I should do next?",
    }));
    let reply = format!(
        "The local check is complete. The next step depends on which part needs attention.\n\n\
         | What the check found | What you can do |\n| --- | --- |\n| Little free space | Review old copies first |\n| Cache couldn’t be read | Check its status |\n\n\
         ```sh\nck doctor\nck module status vault\n```\n\n\
         A long name can still fit inside this column: {token}\n\n\
         The check did not change anything on this computer."
    );
    line(
        s,
        &event(4, "reply_delta", json!({"answer_id": 1, "text": reply})),
    );
    line(s, &event(5, "reply_end", json!({"answer_id": 1})));
    line(s, &event(6, "idle", json!({"answer_id": 1})));
}
