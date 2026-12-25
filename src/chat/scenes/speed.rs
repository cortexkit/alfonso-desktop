//! Pictures of how fast a chat's model writes, beside the model in the
//! message box: where there is room for it, and where there isn't. The
//! speeds are the Spending Tracker's recorded sample, whose invented model is
//! given the ids of the sample chat's.

use alfonso_core::wire::usage_speed::{Reply, reply};
use serde_json::{Value, json};

use super::{ModelLine, model_line, pane_at};
use crate::source::stats_reads::scene;
use crate::state::App;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("chat-model-speed", |s| {
        model_line(s, ModelLine::Named);
        recorded(s);
    }),
    ("chat-model-speed-narrow", |s| {
        model_line(s, ModelLine::Named);
        recorded(s);
        pane_at(s, NARROW);
    }),
];

/// A chat pane wide enough for the whole model and not for its speed.
const NARROW: f32 = 420.;

fn recorded(s: &mut App) {
    let answer = answer(None);
    scene(s, vec![(None, Some(answer))]);
}

/// The recorded answer about the sample chat's model, which writes at
/// `speed` when one is given.
pub(crate) fn answer(speed: Option<f64>) -> Reply {
    let mut sample: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/usage-speed-v1/reply-busy-hour.json"
    ))
    .expect("the recorded sample");
    for window in sample["result"]["windows"].as_array_mut().expect("windows") {
        let row = &mut window["models"][0];
        row["provider"] = json!("anthropic");
        row["model"] = json!("claude-sonnet-4-5");
        if let Some(speed) = speed {
            row["answer_tokens_per_second"] = json!(speed);
        }
    }
    reply(&serde_json::to_vec(&sample).expect("the sample is JSON")).expect("a readable answer")
}
