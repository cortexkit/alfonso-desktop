//! Window tests substitute messages for the child process. The real gate
//! remains in place and the recorded presses cannot start any executable.

use super::*;
use alfonso_core::wire::bot_setup::{self, Line};
use serde_json::Value;

#[derive(Default)]
pub(super) struct Playback {
    pub(super) started: Vec<(String, Vec<String>)>,
    pub(super) reads: Vec<String>,
}

pub(crate) fn record(s: &mut App) {
    s.own_bot.playback = Some(Playback::default());
}

pub(crate) fn starts(s: &App) -> &[(String, Vec<String>)] {
    &s.own_bot.playback.as_ref().unwrap().started
}

pub(crate) fn output(s: &mut App, agent: &str, value: &Value) {
    let Line::Event(event) = bot_setup::line(&serde_json::to_vec(value).unwrap()) else {
        panic!("the stand-in output did not decode");
    };
    send(s, agent, Change::Event(event));
}

pub(crate) fn finish(s: &mut App, agent: &str, terminal: &Value) {
    if let Mode::RetryNotices(slug) = &s.own_bot.runs[agent].mode {
        let mut reader = relay_retry::Reader::default();
        let status = terminal["event"]
            .as_str()
            .map(|event| i32::from(event != "done"));
        if status.is_some() {
            assert!(reader.push(&serde_json::to_vec(terminal).unwrap()));
        }
        let finish = Finished::Notices(reader.finish(slug, Some(status.unwrap_or(1))));
        send(s, agent, Change::End(finish));
        return;
    }
    let reader = bot_setup::run([serde_json::to_vec(terminal).unwrap()], Some(1));
    send(s, agent, Change::End(Finished::Outcome(reader)));
}

pub(crate) fn test_reads(s: &App) -> &[String] {
    &s.own_bot.playback.as_ref().unwrap().reads
}

pub(crate) fn reply(s: &mut App, agent: &str, value: Value) {
    let number = s.own_bot.reads[agent];
    let change = Change::Read(wire::reply(Ok(serde_json::to_vec(&value).unwrap())));
    s.own_bot
        .send
        .send(Arrived {
            agent: agent.into(),
            number,
            change,
        })
        .unwrap();
}

fn send(s: &mut App, agent: &str, change: Change) {
    let number = s.own_bot.runs[agent].number;
    s.own_bot
        .send
        .send(Arrived {
            agent: agent.into(),
            number,
            change,
        })
        .unwrap();
}
