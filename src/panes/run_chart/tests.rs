use rune::{Key, KeyEvent, Mods, Runtime, WheelEvent};

use super::*;
use crate::screen_tests::window_draws::{in_window, two_windows};
use crate::screen_tests::{click, press_return, rect_of, settle, top_of, window_of};

mod side;

const LARGE: (f32, f32) = (1728., 1080.);
const GROUPED: &str =
    include_str!("../../../fixtures/work-graph-v1/grouped-rounds-and-retries.json");

fn setup(size: (f32, f32), graph: &Graph) -> (Runtime<App>, u64) {
    let mut rt = window_of(size);
    rt.update(|s, tx| {
        let (_, pane) = scene::work(s, graph, &graph.title);
        tx.focus(crate::holder::pane_key(pane), false);
    });
    let pane = rt.state.view_of(crate::state::FIRST).root.panes()[0].0;
    settle(&mut rt, 3);
    (rt, pane)
}

fn open_on(graph: &Graph, size: (f32, f32)) -> (Runtime<App>, u64) {
    let (mut rt, pane) = setup(size, graph);
    press(&mut rt, Key::Home);
    press_return(&mut rt, false);
    notice(&mut rt, graph.clone());
    (rt, pane)
}

fn notice(rt: &mut Runtime<App>, graph: Graph) {
    rt.update(|s, _| {
        s.data
            .run_charts
            .first_mut()
            .expect("run dialog opened")
            .notice(graph)
    });
    settle(rt, 2);
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

fn words_key(rt: &mut Runtime<App>, words: &str) {
    press(rt, Key::Text(words.into()));
}

fn focused(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|el| el.focused && el.key.as_deref() == Some(key))
}

fn held(rt: &Runtime<App>) -> &Opened {
    let Some(Dialog::RunChart(opened)) = &*rt.state.windows.first().dialog else {
        panic!("run dialog missing")
    };
    opened
}

fn picked(rt: &Runtime<App>) -> &str {
    &runs(&rt.state, held(rt))
        .unwrap()
        .picked_step()
        .expect("a picked step")
        .id
}

fn view(rt: &Runtime<App>) -> View {
    held(rt).view.get().expect("chart has fit")
}

fn chart(rt: &Runtime<App>) -> [f32; 4] {
    rect_of(rt, map::CHART).expect("chart viewport")
}

fn near(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() <= 1.,
        "actual {actual}, expected {expected}"
    );
}

#[test]
fn return_opens_the_campaign_on_its_first_step_and_escape_returns_focus_to_work() {
    let graph = scene::campaign();
    let (mut rt, pane) = open_on(&graph, LARGE);
    assert_eq!(picked(&rt), graph.nodes[0].id);
    assert!(focused(&rt, map::CHART));
    assert!(top_of(&rt, &rules::head_line(&graph)).is_some());
    press(&mut rt, Key::Escape);
    assert!(rt.state.windows.first().dialog.is_none());
    assert!(focused(&rt, &crate::holder::pane_key(pane)));
    rt.update(|_, tx| tx.blur());
    settle(&mut rt, 1);
    let row = rect_of(&rt, &crate::panes::work::row_key_at(&rt.state, pane, 0)).unwrap();
    click(&mut rt, row);
    assert!(focused(&rt, map::CHART));
    let close = rect_of(&rt, crate::dialog::CLOSE_BUTTON).unwrap();
    click(&mut rt, close);
    assert!(focused(&rt, &crate::holder::pane_key(pane)));
}

#[test]
fn every_pinned_step_and_its_group_are_at_core_coordinates_at_the_view_scale() {
    let graph = scene::decode(GROUPED);
    let (mut rt, _) = open_on(&graph, LARGE);
    words_key(&mut rt, "0");
    let tree = lay_out(&graph.nodes);
    let scale = view(&rt);
    let [left, top, _, _] = chart(&rt);
    let compare = |key: &str, (x, y, w, h): (f32, f32, f32, f32)| {
        let (x, y) = scale.at((x, y));
        let rect = rect_of(&rt, key).unwrap_or_else(|| panic!("missing {key}"));
        for (actual, expected) in
            rect.into_iter()
                .zip([left + x, top + y, w * scale.k, h * scale.k])
        {
            near(actual, expected);
        }
        rect
    };
    for group in &tree.boxes {
        compare(
            &format!("group-box-{}", group.node),
            tree.rect(group.node).unwrap(),
        );
    }
    for card in &tree.cards {
        let rect = compare(
            &format!("step-{}", card.node),
            tree.rect(card.node).unwrap(),
        );
        if let Some(id) = &graph.nodes[card.node].group {
            let group = graph.nodes.iter().position(|node| node.id == *id).unwrap();
            let bounds = rect_of(&rt, &format!("group-box-{group}")).unwrap();
            assert!(rect[0] >= bounds[0] && rect[1] >= bounds[1]);
            assert!(rect[0] + rect[2] <= bounds[0] + bounds[2]);
            assert!(rect[1] + rect[3] <= bounds[1] + bounds[3]);
        }
    }
    assert_eq!(tree.cards.len() + tree.boxes.len(), graph.nodes.len());
}

#[test]
fn arrows_follow_core_and_move_the_map_to_reveal_an_offscreen_pick() {
    let graph = scene::decode(GROUPED);
    let (mut rt, _) = open_on(&graph, (1000., 700.));
    let tree = lay_out(&graph.nodes);
    let mut at = 0;
    let mut moved = false;
    for _ in 0..graph.nodes.len() {
        let Some(next) = tree.towards(at, 0, 1) else {
            break;
        };
        let before = view(&rt);
        press(&mut rt, Key::Down);
        let [_, _, w, h] = chart(&rt);
        assert_eq!(picked(&rt), graph.nodes[next].id);
        assert_eq!(
            view(&rt),
            before.revealing(tree.rect(next).unwrap(), (w, h))
        );
        moved |= view(&rt) != before;
        at = next;
    }
    assert!(moved, "a pick beyond the viewport moved it");
    press(&mut rt, Key::Home);
    assert_eq!(picked(&rt), graph.nodes[0].id);
}

#[test]
fn zoom_keys_step_and_fit_at_core_limits_and_command_wheel_keeps_its_anchor() {
    let graph = scene::campaign();
    let (mut rt, _) = open_on(&graph, LARGE);
    let initial = view(&rt);
    words_key(&mut rt, "+");
    assert!((view(&rt).k - initial.k * rules::STEP).abs() < 0.001);
    words_key(&mut rt, "-");
    assert!((view(&rt).k - initial.k).abs() < 0.001);
    for _ in 0..20 {
        words_key(&mut rt, "=");
    }
    assert_eq!(view(&rt).k, 2.);
    for _ in 0..20 {
        words_key(&mut rt, "-");
    }
    assert_eq!(view(&rt).k, 0.25);
    words_key(&mut rt, "0");
    let [x, y, w, h] = chart(&rt);
    let fitted = View::fit(lay_out(&graph.nodes).bounds, (w, h), false);
    // The element's reported rectangle is snapped; the fit uses its layout size.
    near(view(&rt).x, fitted.x);
    near(view(&rt).y, fitted.y);
    assert!((view(&rt).k - fitted.k).abs() < 0.001);
    let fitted = view(&rt);
    let (px, py) = (w * 0.3, h * 0.4);
    let point = ((px - fitted.x) / fitted.k, (py - fitted.y) / fitted.k);
    rt.wheel_event(WheelEvent::new(0., 20.).at(x + px, y + py).mods(Mods {
        cmd: true,
        ..Mods::default()
    }));
    rt.frame(0.);
    assert!(view(&rt).k > fitted.k);
    let (after_x, after_y) = view(&rt).at(point);
    near(after_x, px);
    near(after_y, py);

    let zoomed = view(&rt);
    rt.magnify_event(rune::MagnifyEvent::new(0.1).at(x + px, y + py));
    rt.frame(0.);
    assert!((view(&rt).k - zoomed.k * 1.1).abs() < 0.001);
    let (after_x, after_y) = view(&rt).at(point);
    near(after_x, px);
    near(after_y, py);

    let before = view(&rt);
    rt.wheel_event(WheelEvent::new(12., 18.).at(x + px, y + py));
    rt.frame(0.);
    near(view(&rt).x, before.x + 12.);
    near(view(&rt).y, before.y + 18.);
    assert_eq!(view(&rt).k, before.k);
}

#[test]
fn dragging_a_step_pans_by_the_pointer_distance_without_picking_but_clicking_picks() {
    let graph = scene::campaign();
    let (mut rt, _) = open_on(&graph, LARGE);
    let key = "step-1";
    let [x, y, w, h] = rect_of(&rt, key).expect("a visible card other than the first");
    let (x, y) = (x + w / 2., y + h / 2.);
    let before = view(&rt);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    rt.pointer_move(x + 54., y + 73.);
    rt.frame(0.);
    rt.pointer_up(x + 54., y + 73.);
    rt.frame(0.);
    assert_eq!(view(&rt), before.dragged((0., 0.), (54., 73.)));
    assert_eq!(
        picked(&rt),
        graph.nodes[0].id,
        "a drag picked a different step"
    );
    let card = rect_of(&rt, key).unwrap();
    click(&mut rt, card);
    assert_eq!(picked(&rt), graph.nodes[1].id);
    assert_eq!(view(&rt), before.dragged((0., 0.), (54., 73.)));
    let card = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some(key))
        .unwrap();
    let p = &rt.state.palette;
    assert_eq!(card.border_color, Some(p.picked_rule));
}

#[test]
fn only_the_picked_session_is_read_and_a_sessionless_step_shows_its_facts() {
    let graph = scene::campaign();
    let (mut rt, _) = open_on(&graph, LARGE);
    rt.update(|s, _| scene::pages(s, &graph));
    settle(&mut rt, 2);
    assert!(held(&rt).session(&rt.state).is_none());
    assert!(top_of(&rt, "State").is_some());
    assert!(top_of(&rt, "Now the tests.").is_none());
    let sessions: Vec<_> = graph
        .nodes
        .iter()
        .enumerate()
        .filter(|(_, node)| node.session.is_some())
        .collect();
    for ((index, node), message) in sessions.iter().zip(["Now the tests.", "synthetic please"]) {
        // Reach the real card, using End and Up when the later session is far below.
        let mut at = graph
            .nodes
            .iter()
            .position(|node| node.id == picked(&rt))
            .unwrap();
        let tree = lay_out(&graph.nodes);
        for _ in 0..graph.nodes.len() {
            if at == *index {
                break;
            }
            let target = tree.rect(*index).unwrap();
            let current = tree.rect(at).unwrap();
            let key = if (current.1 - target.1).abs() <= 1. {
                if current.0 < target.0 {
                    Key::Right
                } else {
                    Key::Left
                }
            } else if current.1 < target.1 {
                Key::Down
            } else {
                Key::Up
            };
            press(&mut rt, key);
            at = graph
                .nodes
                .iter()
                .position(|node| node.id == picked(&rt))
                .unwrap();
        }
        if at != *index {
            rt.update(|s, tx| {
                let opened = opened(s, tx.window_key()).unwrap();
                let v = opened.view.get().unwrap();
                opened.view.set(Some(
                    v.revealing(tree.rect(*index).unwrap(), opened.room.get()),
                ));
                tx.instant();
            });
            settle(&mut rt, 2);
            let rect = rect_of(&rt, &format!("step-{index}")).unwrap();
            click(&mut rt, rect);
        }
        settle(&mut rt, 2);
        assert_eq!(picked(&rt), node.id);
        assert!(top_of(&rt, message).is_some(), "missing {message}");
        let subject = held(&rt).session(&rt.state).unwrap().0;
        assert_eq!(
            rt.state
                .shown_chats(crate::state::FIRST)
                .iter()
                .map(|(subject, _)| subject.key())
                .filter(|key| key.starts_with("chart-step:"))
                .collect::<Vec<_>>(),
            [&subject.key().to_owned()]
        );
        assert!(rt.state.data.outbox.sent.is_empty());
    }
    press(&mut rt, Key::Home);
    settle(&mut rt, 2);
    assert!(held(&rt).session(&rt.state).is_none());
    assert!(top_of(&rt, "State").is_some());
    assert!(top_of(&rt, "synthetic please").is_none());
}

#[test]
fn a_watch_change_redraws_without_resetting_pick_or_view_and_closing_cancels_the_watch() {
    let mut graph = scene::campaign();
    let (mut rt, _) = open_on(&graph, LARGE);
    press(&mut rt, Key::Down);
    words_key(&mut rt, "=");
    let held_view = view(&rt);
    let step = picked(&rt).to_owned();
    let executor = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    let (closed, ended) = tokio::sync::oneshot::channel::<()>();
    let follow = executor.spawn(async move {
        std::future::pending::<()>().await;
        drop(closed);
    });
    rt.update(|s, _| {
        s.data
            .run_charts
            .first_mut()
            .unwrap()
            .hold_test_subscription(follow)
    });
    graph.version.push('2');
    graph
        .nodes
        .iter_mut()
        .find(|node| node.id == step)
        .unwrap()
        .label = "Changed by the run's watch".into();
    notice(&mut rt, graph);
    assert_eq!(picked(&rt), step);
    assert_eq!(view(&rt), held_view);
    assert!(top_of(&rt, "Changed by the run's watch").is_some());
    press(&mut rt, Key::Escape);
    assert!(rt.state.data.run_charts.first().is_none());
    executor.block_on(async {
        let result = tokio::time::timeout(std::time::Duration::from_millis(200), ended).await;
        assert!(
            matches!(result, Ok(Err(_))),
            "the watch task is still alive after the dialog closed"
        );
    });
}

#[test]
fn going_back_after_closing_the_reading_reopens_the_run_dialog() {
    let graph = scene::campaign();
    let (mut rt, _) = open_on(&graph, LARGE);
    press(&mut rt, Key::Escape);
    settle(&mut rt, 2);
    assert!(rt.state.windows.first().dialog.is_none());
    let back = rect_of(&rt, "go-back").unwrap();
    click(&mut rt, back);
    assert_eq!(held(&rt).run, graph.id);
    assert!(focused(&rt, map::CHART));
}

#[test]
fn at_a_thousand_by_seven_hundred_both_sides_fit_at_or_above_core_minimums() {
    let graph = scene::campaign();
    let (mut rt, _) = open_on(&graph, (1000., 700.));
    rt.update(|s, _| s.work_side.layout.transcript = Some(900.));
    settle(&mut rt, 2);
    let [x, y, w, h] = rect_of(&rt, crate::dialog::SURFACE).unwrap();
    assert!(x >= 0. && y >= 0. && x + w <= 1000. && y + h <= 700.);
    assert!(
        chart(&rt)[2] >= rules::CHART_LEAST,
        "the chart is narrower than its least: {:?}",
        chart(&rt)
    );
    assert!(rect_of(&rt, SIDE).unwrap()[2] >= rules::TRANSCRIPT_LEAST);
}

/// Opens the chart of `graph`'s run in the window `which`, with `graph` as
/// what its read answered.
fn read_in(s: &mut App, which: impl Which, graph: &Graph) {
    install(s, which, &graph.id, "agent", &graph.title);
    let chart = opened(s, which).unwrap().chart.clone();
    let read = s.data.run_charts.get_mut(&chart).unwrap();
    read.notice(graph.clone());
}

/// Whether the chart a window shows names `graph`'s run and counts its steps.
fn shows(rt: &Runtime<App>, graph: &Graph) -> bool {
    top_of(rt, &rules::head_line(graph)).is_some()
}

#[test]
fn what_another_window_opens_or_closes_leaves_a_windows_chart_as_it_is() {
    let (first, second) = (scene::campaign(), scene::decode(GROUPED));
    assert_ne!(rules::head_line(&first), rules::head_line(&second));
    let (mut rt, b) = two_windows();
    rt.update(|s, _| read_in(s, crate::state::FIRST, &first));
    settle(&mut rt, 2);
    assert!(shows(&rt, &first));

    // Any other dialog, opened and closed.
    in_window(&mut rt, &b, |s, tx| {
        crate::panes::commands::open(s, tx.window_key());
    });
    settle(&mut rt, 2);
    assert!(shows(&rt, &first), "the list of commands opened elsewhere");
    in_window(&mut rt, &b, |s, tx| s.close_dialog(tx.window_key()));
    settle(&mut rt, 2);
    assert!(shows(&rt, &first), "it closed");

    // The chart of another run, and a pick in it.
    in_window(&mut rt, &b, |s, tx| {
        read_in(s, tx.window_key(), &second);
        map::pick(s, &second.nodes[0].id, tx);
    });
    settle(&mut rt, 2);
    assert!(shows(&rt, &first) && !shows(&rt, &second));
    assert!(runs(&rt.state, held(&rt)).unwrap().step.is_none());
    let other = rt.with_window(&b, |window| {
        settle(window, 2);
        shows(window, &second) && !shows(window, &first)
    });
    assert_eq!(other, Some(true));

    // Closing that window ends its own read alone.
    assert_eq!(rt.state.data.run_charts.openings().count(), 2);
    assert!(rt.request_close_window(&b));
    assert_eq!(rt.state.data.run_charts.openings().count(), 1);
    settle(&mut rt, 2);
    assert!(shows(&rt, &first));
}
