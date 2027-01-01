//! Preview pages use the command recordings without giving a page a live
//! connection, password, writable answer pipe or authorized action.

use alfonso_core::panes::welcome::machine::run::Run;
use alfonso_core::stack::machine::{
    Status,
    stream::{Event, Reader},
};

use super::*;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("machine-copied", copied),
    ("machine-checking", checking),
    ("machine-recovery-words", recovery_words),
    ("machine-wrong-word", wrong_word),
    ("machine-finish-switching", finish),
];

const COPIED: &[u8] = include_bytes!("../../../fixtures/ck-machine-v1/status-copied-closed.json");
const RECOVERY: &str = include_str!("../../../fixtures/ck-machine-v1/recovery-key.jsonl");
const LOCKED: &str = include_str!("../../../fixtures/ck-machine-v1/store-locked.jsonl");

fn copied(s: &mut App) {
    s.pick_theme(alfonso_core::appearance::Theme::Light);
    s.data.machine.preview = Status::read(COPIED);
}

fn checking(s: &mut App) {
    copied(s);
    s.data.machine.run = Some(replay(RECOVERY, 2));
}

fn recovery_words(s: &mut App) {
    copied(s);
    s.data.machine.run = Some(replay(RECOVERY, 3));
}

fn wrong_word(s: &mut App) {
    copied(s);
    s.data.machine.run = Some(replay(RECOVERY, 5));
}

fn finish(s: &mut App) {
    copied(s);
    let start: serde_json::Value = serde_json::from_str(RECOVERY.lines().next().unwrap()).unwrap();
    let mut status = start["status"].clone();
    status["choices"] = start["choices"].clone();
    status["can"] = start["can"].clone();
    s.data.machine.preview = Status::read(&serde_json::to_vec(&status).unwrap());
    s.data.machine.notice = replay(LOCKED, usize::MAX).finish();
}

pub(super) fn replay(recording: &str, count: usize) -> Run {
    let now = std::time::Instant::now();
    let mut reader = Reader::default();
    let mut run = Run::default();
    for line in recording.lines().take(count) {
        if let Some(event) = reader.read(line.as_bytes()) {
            if matches!(event, Event::Phase { .. }) && run.question.is_some() {
                run.answered(false);
            }
            run.event(event, now);
        }
    }
    run.settle(now + std::time::Duration::from_secs(1));
    run
}
