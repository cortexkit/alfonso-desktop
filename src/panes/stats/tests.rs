use rune::Runtime;
use serde_json::Value;

use super::scenes::{alone, answer, one};
use super::*;
use crate::screen_tests::{pane_cells::builds_of, rect_of, settle, top_of, window_of};
use crate::source::stats_reads::scene;

const PANE: u64 = 2;

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

fn drawn(size: [f32; 2]) -> Runtime<App> {
    let mut rt = window_of((1280., 800.));
    rt.update(move |s, _| {
        one(s);
        alone(s, size);
    });
    settle(&mut rt, 6);
    rt
}

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    top_of(rt, words).is_some()
}

#[test]
fn a_small_pane_shows_the_averages_and_a_tall_one_what_they_are_made_of() {
    let small = drawn([240., 160.]);
    assert!(shows(&small, "Last 5 minutes") && shows(&small, "1,357 tok/s"));
    assert!(!shows(&small, "Claude Opus 5.6"));
    assert!(rect_of(&small, &choice_key(PANE)).is_none());

    let tall = drawn([420., 480.]);
    assert!(shows(&tall, "Claude Opus 5.6") && shows(&tall, "867 tok/s"));
    assert!(shows(&tall, "84, 1 without a count"));
    assert!(shows(&tall, "9.1M tokens, 98% from the cache"));
    assert!(rect_of(&tall, &choice_key(PANE)).is_some());
}

/// Whatever its size, everything the pane draws ends inside it.
#[test]
fn nothing_is_cut_at_the_panes_edge() {
    let mut rt = drawn([240., 120.]);
    for wide in [240., 300., 320., 420.] {
        for high in (120_u16..500).step_by(20) {
            rt.update(move |s, _| alone(s, [wide, f32::from(high)]));
            settle(&mut rt, 3);
            let [x, y, w, h] = rect_of(&rt, &crate::holder::pane_key(PANE)).unwrap();
            for el in rt.elements() {
                let Some(words) = el.text.as_deref() else {
                    continue;
                };
                let [left, top, width, height] = el.rect;
                if left < x || left >= x + w || top < y || top >= y + h {
                    continue;
                }
                assert!(
                    left + width <= x + w + 0.5 && top + height <= y + h + 0.5,
                    "{words:?} at {:?} leaves the pane of {wide} by {high}",
                    el.rect
                );
            }
        }
    }
}

#[test]
fn the_arrow_keys_pick_the_window_of_time_and_each_window_keeps_its_own() {
    let mut rt = drawn([420., 480.]);
    rt.update(|s, _| s.open_test_window("b"));
    rt.update(|_, tx| tx.focus(crate::holder::pane_key(PANE), false));
    settle(&mut rt, 4);
    let picked = |rt: &Runtime<App>| rt.state.windows.first().panes.stats.span;
    assert_eq!(picked(&rt), Span::Minute);
    press(&mut rt, Key::Right);
    press(&mut rt, Key::Right);
    press(&mut rt, Key::Right);
    settle(&mut rt, 4);
    assert_eq!(picked(&rt), Span::Hour);
    assert!(shows(&rt, "849 tok/s"), "the hour's models show");
    press(&mut rt, Key::Left);
    assert_eq!(picked(&rt), Span::FiveMinutes);
    assert_eq!(
        rt.state.windows.get(Some("b")).panes.stats.span,
        Span::Minute
    );
}

#[test]
fn an_answer_that_changes_no_shown_word_builds_nothing() {
    let mut rt = drawn([420., 480.]);
    let answered = |models: &'static [(&str, &str, f64)]| {
        move |s: &mut App| {
            let answer = answer(models, 1, |ms| ms);
            scene(s, vec![(Some("Ada\u{2019}s MacBook"), Some(answer))]);
        }
    };
    let mut after = |change: Box<dyn FnOnce(&mut App)>| {
        let before = builds_of(PANE);
        rt.update(move |s, _| change(s));
        rt.invalidate();
        rt.frame(0.);
        builds_of(PANE) - before
    };
    // As the scene's first answer, but for less than a word shows.
    let same = answered(&[
        ("anthropic", "claude-opus-5-6", 866.9),
        ("openai", "gpt-5.8-sol", 310.1),
        ("moonshotai", "kimi-k3.1-pro", 180.),
    ]);
    assert_eq!(after(Box::new(same)), 0);
    let faster = answered(&[("anthropic", "claude-opus-5-6", 2000.)]);
    assert_eq!(after(Box::new(faster)), 1);
}

#[test]
fn a_screen_reader_hears_each_line_whole_and_no_announcement() {
    fn find<'a>(node: &'a Value, key: &str) -> Option<&'a Value> {
        if node["key"].as_str() == Some(key) {
            return Some(node);
        }
        node["children"]
            .as_array()?
            .iter()
            .find_map(|child| find(child, key))
    }
    let rt = drawn([420., 480.]);
    let tree = rt.accessibility_json();
    let pane = find(&tree, &crate::holder::pane_key(PANE))
        .expect("the pane is in the tree")
        .to_string();
    for words in [
        "Last minute: 1,357 tokens per second",
        "Claude Opus 5.6: 867 tokens per second",
        rules::SPAN_CHOICE,
    ] {
        assert!(pane.contains(words), "{words} in {pane}");
    }
    // A live region would read itself out at every answer.
    assert!(!pane.contains("\"live\""), "{pane}");
}
