use super::*;

use crate::{
    panes::analytics::scores_scenes::{self, Sample},
    screen_tests::{click, labelled, rect_of, settle, top_of, window_of},
};
use alfonso_core::wire::model_names::ModelName;
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

fn staged(size: (f32, f32), sample: Sample) -> (Runtime<App>, Instant) {
    let mut rt = window_of(size);
    rt.update(|s, _| {
        scores_scenes::stage(s, &sample.recording());
        s.model.source = Source::Live;
        for (id, name) in [
            ("alpha/reader", "Reader"),
            ("beta/mason", "Mason"),
            ("gamma/small", "Small"),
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
    });
    settle(&mut rt, 2);
    (rt, Instant::now())
}

/// Answers the scheduled read from a recording; no test window opens a route.
fn replay(rt: &mut Runtime<App>, reply: Sample, clock: Instant) -> Option<Value> {
    let shown = Demand::visible(&rt.state, crate::state::FIRST);
    let mut sent = None;
    rt.update(|s, _| {
        let at = crate::panes::analytics::at(s);
        if let Some(ask) = shown
            .begin(Shown::quiet(&mut s.data.analytics), at, "UTC", clock)
            .scores
        {
            sent = Some(serde_json::from_slice(&ask.request.body()).unwrap());
            let reply = serde_json::to_vec(&reply.recording()["reply"]).unwrap();
            Shown::apply(&mut s.data.analytics, |held| {
                held.scores.apply(ask, score_report::report(&reply))
            });
        }
    });
    sent
}

fn until(rt: &mut Runtime<App>, words: &str) -> f32 {
    for _ in 0..60 {
        if let Some(y) = top_of(rt, words) {
            return y;
        }
        settle(rt, 1);
    }
    panic!("the score pane did not show {words:?}");
}

fn pane(rt: &Runtime<App>) -> u64 {
    rt.state
        .shown_panes(crate::state::FIRST)
        .into_iter()
        .find(|(_, component)| *component == Component::Analytics)
        .unwrap()
        .0
}

fn key(rt: &mut Runtime<App>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    rt.frame(0.);
}

fn focused(rt: &Runtime<App>) -> String {
    rt.elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting)
        .and_then(|e| e.key)
        .expect("a keyed control has focus")
}

#[test]
fn scores_window_shows_recorded_table_at_rest_and_effort_key_reads_split() {
    let (mut rt, clock) = staged((1400., 1000.), Sample::Together);
    assert!(top_of(&rt, "Who scored whom").is_none());
    assert!(top_of(&rt, "No delivered work was scored in these dates.").is_none());
    let tab = rect_of(&rt, &format!("analytics-{}-tab-4", pane(&rt))).unwrap();
    click(&mut rt, tab);
    let combined = replay(&mut rt, Sample::Together, clock).unwrap();
    assert_eq!(
        combined,
        json!({"method":"work.score_report","params":{"from_ms":0,"to_ms":300,"split_effort":false}})
    );
    until(&mut rt, "Who scored whom");
    assert!(top_of(&rt, "4 scores").is_some());
    assert!(top_of(&rt, "Scored by Reader").is_some());
    assert!(top_of(&rt, "Mason").is_some());
    assert!(top_of(&rt, "70").is_some());
    assert!(top_of(&rt, "—").is_some());
    assert!(top_of(&rt, "100").is_some());
    assert!(top_of(&rt, spend::DRILL_HINT).is_none());
    settle(&mut rt, 48);
    assert!(
        !rt.frame(1. / 60.),
        "reading scores must not keep drawing frames"
    );
    let version = Shown::version(&rt.state.data.analytics);
    assert_eq!(replay(&mut rt, Sample::Together, clock), None);
    let refresh = clock + analytics::REREAD;
    assert!(replay(&mut rt, Sample::Together, refresh).is_some());
    assert_eq!(
        Shown::version(&rt.state.data.analytics),
        version,
        "no due read and an identical refresh must both leave the pane kept"
    );

    rt.key(KeyEvent {
        key: Key::Text("e".into()),
        mods: Mods::default(),
    });
    until(&mut rt, "Reading…");
    let split = replay(&mut rt, Sample::Split, refresh).unwrap();
    assert_eq!(
        split,
        json!({"method":"work.score_report","params":{"from_ms":0,"to_ms":300,"split_effort":true}})
    );
    until(&mut rt, "Scored by Reader · high");
    assert!(top_of(&rt, "Mason · low").is_some());
    assert!(top_of(&rt, "Scored by Reader · medium").is_some());
    assert!(
        labelled(&rt, "Together").is_some(),
        "the choice is reachable as a window control"
    );
}

#[test]
fn scores_window_tabs_to_each_difficulty_handle_and_steps_the_request() {
    let (mut rt, clock) = staged((1400., 1000.), Sample::Together);
    let pane = pane(&rt);
    let tab = rect_of(&rt, &format!("analytics-{pane}-tab-4")).unwrap();
    click(&mut rt, tab);
    replay(&mut rt, Sample::Together, clock).unwrap();
    until(&mut rt, "Any");

    assert!(labelled(&rt, "Lowest difficulty").is_some());
    assert!(labelled(&rt, "Highest difficulty").is_some());
    key(&mut rt, Key::Tab, Mods::default());
    assert_eq!(focused(&rt), format!("analytics-{pane}-scores-iq-low"));
    key(&mut rt, Key::Right, Mods::default());
    until(&mut rt, "5–100");
    let lower = replay(&mut rt, Sample::Difficulty, clock).unwrap();
    assert_eq!(
        lower,
        json!({
            "method": "work.score_report",
            "params": {"from_ms": 0, "to_ms": 300, "split_effort": false, "iq_min": 5, "iq_max": 100},
        })
    );
    let table_y = until(&mut rt, "Who scored whom");
    let note_y = until(
        &mut rt,
        "Showing tasks launched at difficulty in this range. 1 scored task has no recorded difficulty and is left out.",
    );
    assert!(note_y > table_y);

    key(&mut rt, Key::Tab, Mods::default());
    assert_eq!(focused(&rt), format!("analytics-{pane}-scores-iq-high"));
    key(&mut rt, Key::Left, Mods::default());
    until(&mut rt, "5–95");
    let upper = replay(&mut rt, Sample::Difficulty, clock).unwrap();
    assert_eq!(upper["params"]["iq_min"], 5);
    assert_eq!(upper["params"]["iq_max"], 95);

    let reverse = Mods {
        shift: true,
        ..Mods::default()
    };
    key(&mut rt, Key::Tab, reverse);
    assert_eq!(focused(&rt), format!("analytics-{pane}-scores-iq-low"));
    key(&mut rt, Key::Tab, reverse);
    assert_eq!(focused(&rt), crate::holder::pane_key(pane));
}

#[test]
fn scores_window_previews_difficulty_drag_without_reading_until_release() {
    let (mut rt, clock) = staged((1400., 1000.), Sample::Together);
    replay(&mut rt, Sample::Together, clock).unwrap();
    until(&mut rt, "Any");
    for knob in ["low-knob", "high-knob"] {
        let [x, y, w, h] = rect_of(&rt, knob).unwrap();
        rt.pointer_move(x + w / 2., y + h / 2.);
        assert_eq!(rt.cursor(), rune::Cursor::Pointer, "{knob} takes a drag");
    }

    let [x, y, w, h] = rect_of(&rt, "low-knob").unwrap();
    let (start, y) = (x + w / 2., y + h / 2.);
    let next = start + 40.;
    rt.pointer_move(start, y);
    rt.pointer_down(start, y);
    rt.pointer_move(next, y);
    until(&mut rt, "20–100");
    assert_eq!(replay(&mut rt, Sample::Difficulty, clock), None);

    rt.pointer_up(next, y);
    settle(&mut rt, 1);
    let narrowed = replay(&mut rt, Sample::Difficulty, clock).unwrap();
    assert_eq!(narrowed["params"]["iq_min"], 20);
    assert_eq!(narrowed["params"]["iq_max"], 100);
    assert_eq!(replay(&mut rt, Sample::Difficulty, clock), None);
}

#[test]
fn scores_window_draws_unknown_scorer_last() {
    let (mut rt, clock) = staged((900., 700.), Sample::Unknown);
    replay(&mut rt, Sample::Unknown, clock).unwrap();
    let known = until(&mut rt, "Scored by Reader · high");
    let unknown = until(&mut rt, "Scored by Unknown");
    assert!(
        known < unknown,
        "Unknown scorer must be below every known scorer"
    );
    assert!(top_of(&rt, "Unknown").is_some());
    assert!(top_of(&rt, "1 score").is_some());
    assert!(
        top_of(
            &rt,
            "1 score was given before scorers were recorded and can’t be traced to a model."
        )
        .is_some()
    );
}

#[test]
fn scores_window_shows_empty_only_after_the_recorded_read() {
    let (mut rt, clock) = staged((900., 700.), Sample::Empty);
    let empty = "No delivered work was scored in these dates.";
    assert!(top_of(&rt, empty).is_none());
    replay(&mut rt, Sample::Empty, clock).unwrap();
    until(&mut rt, empty);
    assert!(top_of(&rt, "Who scored whom").is_none());
}

#[test]
fn scores_window_does_not_send_a_request_over_366_days() {
    let (mut rt, clock) = staged((900., 700.), Sample::TooLong);
    until(
        &mut rt,
        "Scores cover at most 366 days. Pick a shorter range.",
    );
    assert_eq!(
        replay(&mut rt, Sample::TooLong, clock),
        None,
        "no score request may leave the app for this range"
    );
    assert!(top_of(&rt, "Who scored whom").is_none());
}

#[test]
fn scores_window_uses_app_words_for_a_refused_read() {
    let (mut rt, clock) = staged((900., 700.), Sample::Refused);
    replay(&mut rt, Sample::Refused, clock).unwrap();
    until(
        &mut rt,
        "This computer didn’t let this app read the scores.",
    );
    let refused = Sample::Refused.recording();
    assert!(top_of(&rt, refused["reply"]["message"].as_str().unwrap()).is_none());
    assert!(top_of(&rt, "Who scored whom").is_none());
}

#[test]
fn scores_window_drops_spread_and_bounds_before_the_numbers_that_stay() {
    let (mut rt, clock) = staged((900., 700.), Sample::Split);
    rt.update(|s, _| scores_scenes::constrain(s));
    settle(&mut rt, 2);
    replay(&mut rt, Sample::Split, clock).unwrap();
    until(&mut rt, "Who scored whom");
    settle(&mut rt, 3);
    for words in ["Scores", "Median", "80"] {
        assert!(
            top_of(&rt, words).is_some(),
            "{words} stays in the narrow pane"
        );
    }
    for words in ["100", "Low", "High"] {
        assert!(
            top_of(&rt, words).is_none(),
            "{words} gives way before Scores and Median"
        );
    }
}
