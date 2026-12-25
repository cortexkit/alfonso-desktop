use super::*;
use crate::screen_tests::{rect_of, settle, window_at_scale};
use alfonso_core::wire::context::{Breakdown, Part};
use rune::{Runtime, WheelEvent};

const PANE: u64 = 2;

fn show(rt: &mut Runtime<App>, index: usize, n: usize) {
    let agent = crate::rail::order(&rt.state.model, None)[index].id.clone();
    let session = SessionRef {
        runner: "broca".into(),
        harness: "broca".into(),
        session: format!("chat-{index}"),
    };
    let names = [
        "tool_calls_results",
        "history_summaries",
        "notices",
        "reasoning",
        "tool_definitions",
        "memory",
        "project_docs",
        "system_prompt",
        "notes",
        "history_raw",
        "user_profile",
        "user_messages",
    ];
    let parts = names
        .iter()
        .take(n)
        .enumerate()
        .map(|(i, name)| Part {
            part: (*name).into(),
            tokens: Some((names.len() - i) as u64 * 1000),
            estimate: false,
            count: None,
        })
        .collect();
    let reply = Breakdown {
        managed: true,
        parts,
        unattributed: Some(200),
        total: None,
        window: None,
        items: None,
    };
    rt.update(|s, _| {
        crate::stage_context_breakdown(s, &agent, &session, reply);
        s.show_pane_alone(agent, Component::Breakdown);
    });
    settle(rt, 5);
}

fn card() -> (Runtime<App>, (f32, f32)) {
    let mut rt = window_at_scale((840., 320.), 2.);
    show(&mut rt, 0, 12);
    let [_, _, w, h] = rect_of(&rt, &crate::holder::pane_key(PANE)).unwrap();
    let size = (840. + 729. - w, 320. + 230. - h);
    rt.set_viewport(size, 2.);
    settle(&mut rt, 5);
    (rt, size)
}

fn ends(rt: &Runtime<App>) -> (f32, f32) {
    let [_, y, _, h] = rect_of(rt, &scroll_key(PANE)).unwrap();
    let [_, first, ..] = rect_of(rt, &part_key(PANE, "tool_calls_results")).unwrap();
    let [_, last, _, line] = rect_of(rt, &part_key(PANE, "unattributed")).unwrap();
    (first - y, y + h - last - line)
}

fn wheel_down(rt: &mut Runtime<App>) {
    let [x, y, w, h] = rect_of(rt, &scroll_key(PANE)).unwrap();
    rt.wheel_event(WheelEvent::new(0., -500.).at(x + w / 2., y + h / 2.));
    settle(rt, 5);
}

#[test]
fn a_two_column_legend_that_fits_cannot_scroll_into_blank_space() {
    let (mut rt, _) = card();
    let before = ends(&rt);
    assert!(
        before.0 > 0. && before.1 >= END,
        "legend did not fit: {before:?}"
    );
    let viewport = rect_of(&rt, &scroll_key(PANE)).unwrap();
    wheel_down(&mut rt);
    assert_eq!(ends(&rt), before, "viewport {viewport:?}");
}

#[test]
fn shorter_cards_scroll_to_the_last_row_and_clamp_when_they_fit_again() {
    let (mut rt, size) = card();
    let full = ends(&rt);
    rt.set_viewport((size.0, size.1 - 80.), 2.);
    settle(&mut rt, 5);
    assert!(ends(&rt).1 < 0.);
    wheel_down(&mut rt);
    let short = ends(&rt);
    assert!(short.0 < 0. && (short.1 - END).abs() <= 1., "{short:?}");
    rt.set_viewport(size, 2.);
    settle(&mut rt, 5);
    assert_eq!(ends(&rt), full);
}

#[test]
fn picking_an_alfonso_with_fewer_parts_keeps_the_chart_in_view() {
    let (mut rt, size) = card();
    rt.set_viewport((size.0, size.1 - 80.), 2.);
    settle(&mut rt, 5);
    let top = ends(&rt).0;
    wheel_down(&mut rt);
    assert!(ends(&rt).0 < top);
    show(&mut rt, 1, 5);
    assert_eq!(ends(&rt).0, top);
    assert!(ends(&rt).1 >= END);
}
