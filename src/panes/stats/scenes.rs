//! Pictures of Stats for nerds, small, low and tall, and in a page. Two are
//! the Spending Tracker's recorded samples. What the computers answer in the
//! others is made up to the same shape, as the samples hold no paired
//! computer and no long list of models.

use alfonso_core::views::{Component, Extent, Node, column, row};
use alfonso_core::wire::usage_speed::{Reply, reply};
use serde_json::{Value, json};

use crate::source::stats_reads::scene;
use crate::state::App;

/// One made-up case at every size its pictures are drawn at.
macro_rules! scenes {
    ($($name:literal => $case:path),+ $(,)?) => {
        &[$(
            (concat!("stats-", $name, "-page"), |s| { $case(s); page(s); }),
            (concat!("stats-", $name, "-240x160"), |s| { $case(s); alone(s, [240., 160.]); }),
            (concat!("stats-", $name, "-320x220"), |s| { $case(s); alone(s, [320., 220.]); }),
            (concat!("stats-", $name, "-420x480"), |s| { $case(s); alone(s, [420., 480.]); }),
        )+]
    };
}

pub(crate) const SCENES: &[crate::Scene] = scenes! {
    "one" => one,
    "two" => two,
    "away" => away,
    "start" => start,
    "nothing" => nothing,
    "twelve" => twelve,
    "recorded" => recorded,
    "recorded-start" => recorded_start,
    "unreached" => unreached,
};

/// The models of a busy hour, as ids and speeds.
const MODELS: [(&str, &str, f64); 12] = [
    ("anthropic", "claude-opus-5-6", 866.7),
    ("openai", "gpt-5.8-sol", 310.2),
    ("moonshotai", "kimi-k3.1-pro", 180.1),
    ("google", "gemini-4-neon", 96.4),
    ("anthropic", "claude-sonnet-5-6", 71.),
    ("zai", "glm-6", 44.8),
    ("openai", "gpt-6.2-sol", 31.),
    ("deepseek", "deepseek-v5", 12.6),
    ("xai", "grok-6-fast", 9.4),
    ("mistral", "magistral-3-large", 6.),
    ("qwen", "qwen-5-coder", 3.2),
    ("anthropic", "claude-haiku-5", 0.8),
];

/// A computer's answer: `models` in every window, each window covered as
/// long as `covered` says of its length.
pub(super) fn answer(
    models: &[(&str, &str, f64)],
    uncounted: u64,
    covered: impl Fn(u64) -> u64,
) -> Reply {
    let windows: Vec<Value> = [(60_000, 1.), (300_000, 1.05), (3_600_000, 0.98)]
        .into_iter()
        .map(|(ms, busy)| {
            let covered = covered(ms);
            let speed: f64 = models.iter().map(|(_, _, speed)| speed * busy).sum();
            let steps = if models.is_empty() {
                0
            } else {
                84 * ms / 60_000
            };
            let mut window = json!({
                "window_ms": ms, "covered_ms": covered, "steps": steps,
                "steps_without_output": uncounted,
                "output_tokens": (speed * covered as f64 / 1000.) as u64,
                "input_tokens": steps * 108_333, "cached_input_tokens": steps * 105_952,
                "models": models.iter().map(|(provider, model, speed)| json!({
                    "provider": provider, "model": model, "steps": 7, "output_tokens": 1,
                    "tokens_per_second": speed * busy,
                })).collect::<Vec<_>>(),
            });
            if covered > 0 {
                window["tokens_per_second"] = json!(speed);
            }
            window
        })
        .collect();
    let body =
        json!({"result": {"as_of_ms": 1_797_950_000_000_u64, "live": true, "windows": windows}});
    reply(&serde_json::to_vec(&body).expect("the answer is JSON")).expect("a readable answer")
}

fn whole(ms: u64) -> u64 {
    ms
}

pub(super) fn one(s: &mut App) {
    scene(
        s,
        vec![(
            Some("Ada\u{2019}s MacBook"),
            Some(answer(&MODELS[..3], 1, whole)),
        )],
    );
}

fn two(s: &mut App) {
    let mini = [("anthropic", "claude-opus-5-6", 277.), MODELS[2]];
    scene(
        s,
        vec![
            (
                Some("Ada\u{2019}s MacBook"),
                Some(answer(&MODELS[..2], 1, whole)),
            ),
            (Some("Mac mini"), Some(answer(&mini, 0, whole))),
        ],
    );
}

fn away(s: &mut App) {
    scene(
        s,
        vec![
            (
                Some("Ada\u{2019}s MacBook"),
                Some(answer(&MODELS[..3], 0, whole)),
            ),
            (Some("Mac mini"), None),
        ],
    );
}

fn start(s: &mut App) {
    let covered = |ms: u64| ms.min(24 * 60_000);
    scene(
        s,
        vec![(
            Some("Ada\u{2019}s MacBook"),
            Some(answer(&MODELS[..3], 0, covered)),
        )],
    );
}

fn nothing(s: &mut App) {
    scene(
        s,
        vec![(Some("Ada\u{2019}s MacBook"), Some(answer(&[], 0, whole)))],
    );
}

fn twelve(s: &mut App) {
    scene(
        s,
        vec![(
            Some("Ada\u{2019}s MacBook"),
            Some(answer(&MODELS, 1, whole)),
        )],
    );
}

fn recorded(s: &mut App) {
    sample(
        s,
        include_bytes!("../../../fixtures/usage-speed-v1/reply-busy-hour.json"),
    );
}

fn recorded_start(s: &mut App) {
    sample(
        s,
        include_bytes!("../../../fixtures/usage-speed-v1/reply-just-started.json"),
    );
}

fn sample(s: &mut App, bytes: &[u8]) {
    let answer = reply(bytes).expect("the recorded sample reads");
    scene(s, vec![(Some("Ada\u{2019}s MacBook"), Some(answer))]);
}

fn unreached(s: &mut App) {
    scene(s, vec![(Some("Ada\u{2019}s MacBook"), None)]);
}

/// What a page keeps clear between two panes comes off the first one's size.
const BETWEEN: f32 = 8.;

/// The pane at one size, with empty panes in the rest of the window.
pub(super) fn alone(s: &mut App, [wide, high]: [f32; 2]) {
    *s.windows.scene_mut().rail_open = false;
    let stats = column(vec![
        (Node::pane(2, Component::Stats), Extent::Px(high + BETWEEN)),
        (Node::pane(3, Component::Empty), Extent::Fr(1.)),
    ]);
    s.set_shown_root(row(vec![
        (stats, Extent::Px(wide + BETWEEN)),
        (Node::pane(4, Component::Empty), Extent::Fr(1.)),
    ]));
}

/// The pane at the side of a page about the whole computer.
fn page(s: &mut App) {
    let side = column(vec![
        (Node::pane(2, Component::Stats), Extent::Px(400.)),
        (Node::pane(3, Component::RoomList), Extent::Fr(1.)),
    ]);
    s.set_shown_root(row(vec![
        (Node::pane(4, Component::Fleet), Extent::Fr(1.)),
        (side, Extent::Px(400.)),
    ]));
}
