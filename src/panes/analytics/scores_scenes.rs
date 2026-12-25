//! Offline pictures drawn from Prefrontal's recorded score reports.

use alfonso_core::{
    analytics::{Span, Tab, scores::Difficulty},
    clock::Zone,
    wire::score_report,
};
use serde_json::Value;

use crate::{Scene, pane_alone, state::App, views::Component};

pub(crate) const SCENES: &[Scene] = &[
    ("analytics-scores-together", |s| show(s, Sample::Together)),
    ("analytics-scores-split", |s| show(s, Sample::Split)),
    ("analytics-scores-unknown", |s| show(s, Sample::Unknown)),
    ("analytics-scores-empty", |s| show(s, Sample::Empty)),
    ("analytics-scores-too-long", |s| show(s, Sample::TooLong)),
    ("analytics-scores-refused", |s| show(s, Sample::Refused)),
    ("analytics-scores-narrow", narrow),
    ("analytics-scores-iq", |s| show(s, Sample::Difficulty)),
];

#[derive(Clone, Copy)]
pub(crate) enum Sample {
    Together,
    Split,
    Unknown,
    Empty,
    TooLong,
    Refused,
    Difficulty,
}

impl Sample {
    pub(crate) fn recording(self) -> Value {
        macro_rules! pinned {
            ($name:literal) => {
                include_bytes!(concat!(
                    "../../../fixtures/work-score-report-v1/",
                    $name,
                    ".json"
                ))
            };
        }
        let bytes: &[u8] = match self {
            Self::Together => pinned!("combined"),
            Self::Split => pinned!("split-effort"),
            Self::Unknown => pinned!("unknown-models"),
            Self::Empty => pinned!("empty"),
            Self::TooLong => pinned!("window-refused"),
            Self::Refused => pinned!("route-refused"),
            Self::Difficulty => pinned!("iq-filter"),
        };
        serde_json::from_slice(bytes).expect("a pinned score report recording")
    }
}

pub(crate) fn stage(s: &mut App, recording: &Value) {
    pane_alone(s, Component::Analytics);
    let params = &recording["request"]["params"];
    let at = Zone::Utc.at(params["to_ms"].as_i64().unwrap()).unwrap();
    s.panes.analytics.replay_at = Some(at);
    s.data.analytics.tab = Tab::Scores;
    s.data.analytics.split_score_effort = params["split_effort"].as_bool().unwrap();
    let [low, high] = Difficulty::ANY.bounds();
    let bound = |key: &str, fallback: u8| {
        params[key]
            .as_u64()
            .map_or(fallback, |value| u8::try_from(value).unwrap())
    };
    let difficulty = Difficulty::new(bound("iq_min", low), bound("iq_max", high)).unwrap();
    s.data.analytics.set_score_difficulty(difficulty);
    s.data.analytics.span = if recording["reply"]["code"] == "score_report_window_too_large" {
        Span::Custom {
            first: Zone::Utc
                .at(params["from_ms"].as_i64().unwrap())
                .unwrap()
                .date_naive(),
            last: at.date_naive(),
        }
    } else {
        Span::Today
    };
}

fn show(s: &mut App, sample: Sample) {
    let recording = sample.recording();
    stage(s, &recording);
    let at = super::at(s);
    let reply = serde_json::to_vec(&recording["reply"]).unwrap();
    let held = &mut *s.data.analytics;
    let difficulty = held.score_difficulty();
    held.scores.replay(
        held.span,
        held.split_score_effort,
        difficulty,
        at,
        score_report::report(&reply),
    );
}

pub(crate) fn constrain(s: &mut App) {
    use crate::views::{Axis, Child, Extent, Node};

    let root = s.windows.scene().view.root.clone();
    s.set_shown_root(Node::Split {
        axis: Axis::Row,
        children: vec![
            Child {
                node: root,
                size: Extent::Px(426.),
            },
            Child {
                node: Node::pane(83, Component::Fleet),
                size: Extent::Fr(1.),
            },
        ],
    });
}

fn narrow(s: &mut App) {
    use alfonso_core::wire::model_names::ModelName;

    show(s, Sample::Split);
    constrain(s);
    for (id, name) in [
        (
            "alpha/reader",
            "A scoring model with a name long enough to reach the count",
        ),
        (
            "beta/mason",
            "A worker model with a name long enough to reach the score",
        ),
        ("gamma/small", "Another worker with a long model name"),
    ] {
        s.data.model_names.insert(
            id.into(),
            Some(ModelName {
                name: name.into(),
                provider: None,
                variant: None,
            }),
        );
    }
}
