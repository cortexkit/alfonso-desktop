use super::*;
use crate::screen_tests::{click, rect_of, settle, top_of, window_of};
use rune::Runtime;

fn window(size: (f32, f32)) -> Runtime<App> {
    let mut rt = window_of(size);
    rt.update(|s, tx| {
        crate::live_context_map_scene(s);
        tx.focus(pane_key(2), false);
    });
    settle(&mut rt, 3);
    rt
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

fn box_rect(rt: &Runtime<App>, box_at: usize) -> [f32; 4] {
    rect_of(rt, &format!("context-map-box-2-{box_at}")).expect("the recorded box is laid out")
}

fn button(rt: &Runtime<App>, label: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|e| e.role == "button" && e.label.as_deref() == Some(label) && !e.exiting)
        .expect("the control has a spoken label")
        .rect
}

#[test]
fn the_live_map_draws_the_recorded_boxes_and_keys_reach_the_largest_first() {
    let mut rt = window((900., 700.));
    let boxes: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| {
            e.key
                .as_deref()
                .is_some_and(|key| key.starts_with("context-map-box-2-"))
                && e.role == "button"
        })
        .collect();
    assert_eq!(boxes.len(), 10, "one box per recorded context part");
    assert!(
        boxes
            .iter()
            .any(|e| e.label.as_deref().is_some_and(|label| {
                label.starts_with("read result · ")
                    && label.contains(", read · gate.log, 700 tokens")
            })),
        "the recorded tool tile has core's spoken label"
    );
    assert!(top_of(&rt, "Point at a box to see what it is.").is_some());
    let legend_left = rect_of(&rt, "context-map-legend-2").unwrap()[0];
    let legend_top_of = |text: &str| {
        rt.elements()
            .into_iter()
            .find(|e| e.rect[0] >= legend_left && e.text.as_deref() == Some(text))
            .expect("the label is in the legend")
            .rect[1]
    };
    assert!(legend_top_of("Reasoning") < legend_top_of("read results"));

    let largest = box_rect(&rt, 5);
    press(&mut rt, Key::Right);
    assert_eq!(rect_of(&rt, "context-map-box-2-5-picked"), Some(largest));
    assert!(top_of(&rt, "Click, or Enter, opens it in the chat.").is_some());
    assert!(rt.elements().into_iter().any(|e| {
        e.text
            .as_deref()
            .is_some_and(|text| text.starts_with("700 tokens · "))
    }));
    press(&mut rt, Key::Right);
    assert_eq!(
        rect_of(&rt, "context-map-box-2-7-picked"),
        Some(box_rect(&rt, 7))
    );
    assert!(rect_of(&rt, "context-map-box-2-5-picked").is_none());
    assert!(rt.elements().into_iter().any(|e| {
        e.text
            .as_deref()
            .is_some_and(|text| text.starts_with("668 tokens · "))
    }));
}

#[test]
fn the_switches_change_the_map_and_only_a_scope_change_clears_the_pick() {
    let mut rt = window((900., 700.));
    press(&mut rt, Key::Home);
    let before = box_rect(&rt, 5);
    let by_kind = button(&rt, "By kind");
    click(&mut rt, by_kind);
    assert_ne!(box_rect(&rt, 5), before, "by kind rearranges the boxes");
    // The click keeps the pick, which the pane goes on naming, but draws no
    // ring on it, as a click draws no focus ring.
    assert!(top_of(&rt, "Click, or Enter, opens it in the chat.").is_some());
    assert!(rect_of(&rt, "context-map-box-2-5-picked").is_none());
    press(&mut rt, Key::Text("b".into()));
    assert_eq!(box_rect(&rt, 5), before);

    let conversation = button(&rt, "Conversation");
    click(&mut rt, conversation);
    assert!(
        top_of(&rt, "System prompt").is_none(),
        "the fixed start is left out"
    );
    assert!(rect_of(&rt, "context-map-box-2-5-picked").is_none());
    assert!(top_of(&rt, "Point at a box to see what it is.").is_some());
    press(&mut rt, Key::Text("c".into()));
    assert_eq!(box_rect(&rt, 5), before);
    assert!(top_of(&rt, "System prompt").is_some());
}

#[test]
fn a_narrow_map_names_a_hovered_box_and_a_press_keeps_the_pick() {
    let mut rt = window((520., 900.));
    assert!(rect_of(&rt, "context-map-legend-2").is_none());
    let tool = box_rect(&rt, 5);
    rt.pointer_move(tool[0] + tool[2] / 2., tool[1] + tool[3] / 2.);
    rt.frame(0.);
    let tool_shown = |rt: &Runtime<App>| {
        rt.elements().into_iter().any(|e| {
            e.text
                .as_deref()
                .is_some_and(|text| text.starts_with("read · gate.log · 700 tokens"))
        })
    };
    assert!(tool_shown(&rt), "the narrow toolbar names the hovered box");
    click(&mut rt, tool);
    rt.pointer_move(10., 10.);
    rt.frame(0.);
    assert_eq!(
        rect_of(&rt, "context-map-box-2-5-picked"),
        None,
        "a click drew the ring on the box it picked"
    );
    assert!(
        tool_shown(&rt),
        "the picked box stays named after the pointer leaves"
    );
}

#[test]
fn live_map_notices_distinguish_no_session_reading_and_a_failed_read() {
    let mut rt = window((520., 900.));
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    let Some(Mapped::Session(name)) = session(&rt.state, &About::Agent(agent.clone())) else {
        panic!("the Fonso has a session")
    };
    rt.update(|s, _| s.data.breakdowns.keep(|_| false));
    rt.frame(0.);
    assert!(top_of(&rt, map::READING).is_some());
    assert!(rect_of(&rt, "context-map-2").is_none());

    rt.update(|s, _| {
        s.data.breakdowns.set_asked(&name);
        s.data.breakdowns.apply(
            &name,
            Err("Context and Memory Manager didn’t answer in time".into()),
        );
    });
    rt.frame(0.);
    assert!(top_of(&rt, "Context and Memory Manager didn’t answer in time").is_some());

    rt.update(|s, _| {
        s.data.residences.rows.remove(&agent);
    });
    rt.frame(0.);
    assert!(top_of(&rt, "This Fonso has no session to read.").is_some());
    assert!(top_of(&rt, map::READING).is_none());
}
