//! How fast a chat's model writes, beside the model in the message box.

use rune::{Key, Runtime};

use super::kept_rows::List;
use super::{focus_message_box, press_key, press_text, rect_of, settle, window_of};
use crate::chat::scenes::speed::answer;
use crate::chat::scenes::{ModelLine, model_line, pane_at};
use crate::source::stats_reads::scene;
use crate::state::App;

fn set(rt: &mut Runtime<App>, speed: f64) {
    rt.update(move |s, _| scene(s, vec![(None, Some(answer(Some(speed))))]));
}

fn chat() -> Runtime<App> {
    let mut rt = window_of((1280., 800.));
    rt.update(|s, _| model_line(s, ModelLine::Named));
    set(&mut rt, 120.4);
    settle(&mut rt, 8);
    rt
}

/// Where `words` are drawn, if they are.
fn drawn(rt: &Runtime<App>, words: &str) -> Option<[f32; 4]> {
    rt.elements()
        .into_iter()
        .find(|el| !el.exiting && el.text.as_deref() == Some(words))
        .map(|el| el.rect)
}

const SPEED: &str = "\u{b7} 120 tok/s";

#[test]
fn the_speed_stands_after_the_model_and_is_no_part_of_its_button() {
    let rt = chat();
    let [left, ..] = drawn(&rt, SPEED).expect("the speed is drawn");
    let [x, _, w, _] = rect_of(&rt, "model").unwrap();
    assert!(left >= x + w, "{left} is inside the model's button");
    let slot = rt
        .elements()
        .into_iter()
        .find(|el| el.label.as_deref() == Some("120 tokens per second"))
        .expect("a screen reader hears it");
    assert!(!slot.focused);
}

#[test]
fn the_speed_goes_before_the_model_is_cut_short() {
    let mut rt = chat();
    let whole = rect_of(&rt, "model").unwrap()[2];
    let mut widths = Vec::new();
    for wide in (320_u16..=700).step_by(20) {
        rt.update(move |s, _| {
            model_line(s, ModelLine::Named);
            pane_at(s, f32::from(wide));
        });
        set(&mut rt, 120.4);
        settle(&mut rt, 8);
        let model = rect_of(&rt, "model").unwrap()[2];
        widths.push((model >= whole - 0.5, drawn(&rt, SPEED).is_some()));
    }
    for (whole, speed) in &widths {
        assert!(*whole || !speed, "cut short beside a speed: {widths:?}");
    }
    // Between a cut model and a line with both there is room for the model
    // alone.
    let alone = widths.iter().position(|it| *it == (true, false));
    let both = widths.iter().position(|it| *it == (true, true));
    assert!(alone.is_some() && alone < both, "{widths:?}");
}

#[test]
fn a_new_speed_builds_no_row_of_the_chat() {
    let mut rt = chat();
    let before = List::Chat.count();
    set(&mut rt, 64.);
    settle(&mut rt, 4);
    assert!(drawn(&rt, "\u{b7} 64 tok/s").is_some());
    assert_eq!(List::Chat.count(), before, "rows of the chat were built");
}

#[test]
fn a_new_speed_leaves_the_cursor_where_the_person_put_it() {
    let mut rt = chat();
    let agent = focus_message_box(&mut rt);
    press_text(&mut rt, "ab");
    press_key(&mut rt, Key::Left);
    let before = rt.state.composer(&agent).unwrap().draft.text.clone();
    set(&mut rt, 64.);
    settle(&mut rt, 4);
    assert!(drawn(&rt, "\u{b7} 64 tok/s").is_some());
    press_text(&mut rt, "x");
    let after = rt.state.composer(&agent).unwrap().draft.text.clone();
    assert_eq!(after.len(), before.len() + 1);
    assert!(after.contains("axb"), "{after:?}");
}
