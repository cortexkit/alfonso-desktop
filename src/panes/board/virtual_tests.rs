use super::*;
use crate::holder::pane_key;
use crate::screen_tests::{rect_of, settle, top_of, window_of};
use crate::views::Component;
use rune::Runtime;
use serde_json::Value;

const PANE: u64 = 2;
const VIEWPORT: &str = "board-2";
const ROWS: &str = "board-rows-2";
const LANE_COUNT: usize = 40;
const ITEM_COUNT: usize = 12;
const LAST: usize = LANE_COUNT - 1;

fn lane_id(i: usize) -> String {
    format!("lane-{i:02}")
}

fn title(i: usize) -> String {
    format!("Lane {i:02}")
}

fn item_title(lane: usize, item: usize) -> String {
    format!("Lane {lane:02}, item {item:02}")
}

fn fixture_id(rt: &Runtime<App>) -> String {
    crate::rail::order(&rt.state.model, None)[0].id.clone()
}

fn long_board(size: (f32, f32)) -> Runtime<App> {
    let mut rt = window_of(size);
    let agent = fixture_id(&rt);
    rt.update(move |s, tx| {
        let lanes = (0..LANE_COUNT)
            .map(|i| Lane {
                id: lane_id(i),
                title: title(i),
                status: "Work in progress".into(),
                items: (0..ITEM_COUNT)
                    .map(|j| Item {
                        id: Some(format!("item-{j}")),
                        text: item_title(i, j),
                        state: if j == 0 {
                            ItemState::Done
                        } else {
                            ItemState::Pending
                        },
                        wait: None,
                        eta: None,
                        eta_from_wait: false,
                        follow_up: None,
                    })
                    .collect(),
            })
            .collect();
        s.model.boards.insert(agent.clone(), lanes);
        s.show_pane_alone(agent, Component::Board);
        tx.focus(pane_key(PANE), false);
    });
    settle(&mut rt, 4);
    rt
}

fn board() -> Runtime<App> {
    long_board((1728., 1080.))
}

#[test]
fn a_note_opens_on_demand_and_stays_with_its_item_when_the_board_changes() {
    let mut rt = board();
    let agent = fixture_id(&rt);
    let first = format!("board-note-{PANE}-{agent}-lane-00-item-1");
    let second = format!("board-note-{PANE}-{agent}-lane-00-item-2");
    let mut lanes = rt.state.agent_model(&agent).lanes().unwrap();
    lanes[0].items[1].follow_up = Some("First note".into());
    lanes[0].items[2].follow_up = Some("Second note".into());
    let initial = (agent.clone(), lanes.clone());
    rt.update(move |s, _| {
        s.model.boards.insert(initial.0, initial.1.into());
    });
    settle(&mut rt, 3);
    assert!(top_of(&rt, "First note").is_none());
    assert!(!rt.accessibility_json().to_string().contains("Second note"));
    let at = rect_of(&rt, &first).unwrap();
    crate::screen_tests::click(&mut rt, at);
    settle(&mut rt, 3);
    assert!(top_of(&rt, "First note").is_some());
    assert!(top_of(&rt, "Second note").is_none());
    lanes[0].items.swap(1, 2);
    rt.update(move |s, _| {
        s.model.boards.insert(agent, lanes.into());
    });
    settle(&mut rt, 3);
    assert!(top_of(&rt, "First note").is_some());
    assert!(top_of(&rt, "Second note").is_none());
    rt.update(move |_, tx| tx.focus(second, false));
    settle(&mut rt, 2);
    press(&mut rt, Key::Enter);
    settle(&mut rt, 3);
    assert!(top_of(&rt, "Second note").is_some());
    assert!(top_of(&rt, "First note").is_none());
    press(&mut rt, Key::Enter);
    settle(&mut rt, 3);
    assert!(top_of(&rt, "Second note").is_none());
    assert!(top_of(&rt, &item_title(0, 2)).is_some());
}

fn title_key(i: usize) -> String {
    format!("board-{PANE}-lane-{}", lane_id(i))
}

fn card_key(i: usize) -> String {
    format!("{ROWS}-lane-{}", lane_id(i))
}

fn queue(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
}

fn press(rt: &mut Runtime<App>, key: Key) {
    queue(rt, key);
    rt.frame(0.);
}

fn a11y_at<'a>(node: &'a Value, key: &str) -> Option<&'a Value> {
    if node["key"].as_str() == Some(key) {
        return Some(node);
    }
    node["children"]
        .as_array()?
        .iter()
        .find_map(|child| a11y_at(child, key))
}

fn scroll_top(rt: &Runtime<App>) -> f32 {
    a11y_at(&rt.accessibility_json(), VIEWPORT).unwrap()["scroll"][1]
        .as_f64()
        .unwrap() as f32
}

fn at_scroll_top(rt: &mut Runtime<App>, offset: f32) {
    rt.update_if(|_, tx| {
        tx.scroll_to_y(VIEWPORT, offset);
        false
    });
    rt.frame(0.);
}

fn wheel(rt: &mut Runtime<App>, distance: f32) {
    let [x, y, w, h] = rect_of(rt, VIEWPORT).unwrap();
    rt.wheel(x + w / 2., y + h / 2., distance);
    rt.frame(0.);
}

fn assert_title_in_view(rt: &Runtime<App>, index: usize) -> [f32; 4] {
    let [_, top, _, vh] = rect_of(rt, VIEWPORT).unwrap();
    let rect = rect_of(rt, &title_key(index)).expect("the reached lane's title button is built");
    let [_, y, _, h] = rect;
    assert!(
        y >= top - 0.01 && y + h <= top + vh + 0.01,
        "the reached button is outside the viewport: {rect:?} versus {top}..{}",
        top + vh
    );
    rect
}

fn card_in_view(rt: &Runtime<App>, index: usize) -> [f32; 4] {
    let card = rect_of(rt, &card_key(index)).expect("the reached lane's card is built");
    let [_, top, _, vh] = rect_of(rt, VIEWPORT).unwrap();
    assert!(
        card[1] >= top - 0.01 && card[1] + card[3] <= top + vh + 0.01,
        "the reached card is outside the viewport: {card:?} versus {top}..{}",
        top + vh
    );
    card
}

fn build_bound(viewport_height: f32) -> usize {
    // Each open card has 11 unfinished, single-line items even without its
    // title, progress bar, status or finished-items button.
    let min_height = (ITEM_COUNT - 1) as f32 * (ROW_LINE + 2. * ITEM_Y);
    (viewport_height / (min_height + CARD_GAP)).ceil() as usize + 1
}

#[test]
fn long_board_builds_only_lanes_crossing_the_viewport() {
    let mut rt = board();
    let bound = build_bound(rect_of(&rt, VIEWPORT).unwrap()[3]);
    rt.state.windows.first().panes.board.1.set(0);
    rt.update(|s, _| {
        // Count the lanes a rebuild makes, not the ones a kept pane reuses.
        let _: &mut alfonso_core::model::Model = &mut s.model;
    });
    rt.frame(0.);
    let built = rt.state.windows.first().panes.board.1.get();
    eprintln!("Board built {built} of {LANE_COUNT} lanes; bound {bound}");
    assert!(
        (1..=bound).contains(&built),
        "built {built} lanes, expected 1–{bound}"
    );
}

#[test]
fn board_down_reveals_and_rings_an_unbuilt_lane_in_the_key_frame() {
    let mut rt = board();
    let reached = (0..LANE_COUNT)
        .find(|&i| rect_of(&rt, &title_key(i)).is_none())
        .expect("one of the lanes is below the viewport");
    // Leave the viewport at the top, with the cursor on the last built lane.
    rt.update(|s, _| {
        s.windows
            .first_mut()
            .panes
            .board
            .0
            .entry(PANE)
            .or_default()
            .cursor = Some(reached - 1)
    });
    rt.frame(0.);
    assert!(rect_of(&rt, &title_key(reached)).is_none());
    press(&mut rt, Key::Down);
    let from_unbuilt = card_in_view(&rt, reached);
    assert_eq!(
        rt.state.windows.first().panes.board.0[&PANE].cursor,
        Some(reached)
    );
    let elements = rt.elements();
    let card = elements
        .iter()
        .find(|e| e.key.as_deref() == Some(&title_key(reached)))
        .and_then(|title| title.parent.map(|parent| &elements[parent]))
        .unwrap();
    let agent = rt.state.model.agent(&fixture_id(&rt)).unwrap();
    assert_eq!(
        card.border_color,
        Some(accent(Some(agent), &rt.state.palette).color())
    );

    let mut rt = board();
    let [_, y, _, h] = rect_of(&rt, VIEWPORT).unwrap();
    wheel(&mut rt, -h / 2.);
    let shown = rect_of(&rt, &card_key(reached)).expect("the wheel builds the reached lane");
    assert!(shown[1] < y + h && shown[1] + shown[3] > y + h);
    rt.update(|s, _| {
        s.windows
            .first_mut()
            .panes
            .board
            .0
            .entry(PANE)
            .or_default()
            .cursor = Some(reached - 1)
    });
    rt.frame(0.);
    press(&mut rt, Key::Down);
    let from_built = card_in_view(&rt, reached);
    assert!(
        (from_unbuilt[1] - from_built[1]).abs() < 0.01,
        "Down landed at {from_unbuilt:?} from unbuilt and {from_built:?} from built"
    );
}

#[test]
fn board_end_reveals_the_whole_last_lane_whether_or_not_it_was_built() {
    let mut rt = board();
    assert!(rect_of(&rt, &card_key(LAST)).is_none());
    press(&mut rt, Key::End);
    let from_unbuilt = card_in_view(&rt, LAST);

    let mut rt = board();
    // Mount the last lane without revealing it, then start from just above
    // the bottom so part of the card still needs to be brought into sight.
    rt.update(|_, tx| tx.scroll_into_view_in(VIEWPORT, card_key(LAST)));
    rt.frame(0.);
    let [_, y, _, h] = rect_of(&rt, VIEWPORT).unwrap();
    wheel(&mut rt, from_unbuilt[3] / 2.);
    let shown = rect_of(&rt, &card_key(LAST)).expect("the last lane is still built");
    assert!(shown[1] < y + h && shown[1] + shown[3] > y + h);
    press(&mut rt, Key::End);
    let from_built = card_in_view(&rt, LAST);
    assert!(
        (from_unbuilt[1] - from_built[1]).abs() < 0.01,
        "End landed at {from_unbuilt:?} from unbuilt and {from_built:?} from built"
    );
}

#[test]
fn board_end_shows_the_start_of_a_lane_taller_than_the_viewport() {
    let mut rt = board();
    make_tall(&mut rt, LAST);
    assert!(rect_of(&rt, &card_key(LAST)).is_none());
    press(&mut rt, Key::End);
    assert_tall_start_and_rest(&mut rt, LAST);
}

#[test]
fn board_down_shows_the_start_of_a_built_lane_taller_than_the_viewport() {
    let mut rt = board();
    make_tall(&mut rt, 1);
    let [_, y, _, h] = rect_of(&rt, VIEWPORT).unwrap();
    let card = rect_of(&rt, &card_key(1)).expect("the tall row crosses the viewport");
    assert!(card[1] > y && card[1] + card[3] > y + h);
    press(&mut rt, Key::Home);
    press(&mut rt, Key::Down);
    assert_tall_start_and_rest(&mut rt, 1);
}

fn make_tall(rt: &mut Runtime<App>, index: usize) {
    let agent = fixture_id(rt);
    rt.update(move |s, _| {
        let lane = &mut s.model.boards.get_mut(&agent).unwrap()[index];
        lane.status = "Work in progress\n".repeat(65);
    });
    rt.frame(0.);
}

fn assert_tall_start_and_rest(rt: &mut Runtime<App>, index: usize) {
    let card = rect_of(rt, &card_key(index)).expect("the tall card is built");
    let [_, y, _, h] = rect_of(rt, VIEWPORT).unwrap();
    assert!(card[3] > h, "the card must be taller than the viewport");
    assert!(
        (card[1] - y).abs() < 1.,
        "the tall card's top {} did not align with the viewport's {y}",
        card[1]
    );
    assert_title_in_view(rt, index);
    assert!(
        rt.state.windows.first().panes.board.0[&PANE]
            .reveal
            .is_none()
    );
    let before = scroll_top(rt);
    // Rune may finish settling its paint after the reveal. Neither the
    // follow-up nor any later frame may move the reading position again.
    for _ in 0..3 {
        rt.frame(1. / 60.);
        assert_eq!(scroll_top(rt), before);
    }
    assert_eq!(rt.wake_deadline(), None, "the board is at rest");
    wheel(rt, -80.);
    let after = scroll_top(rt);
    assert!(
        after > before,
        "the wheel must be able to leave the lane's top"
    );
    settle(rt, 3);
    assert_eq!(scroll_top(rt), after);
}

#[test]
fn board_end_then_return_folds_the_last_lane_with_or_without_a_frame_between_keys() {
    for separate_frames in [false, true] {
        let mut rt = board();
        assert!(rect_of(&rt, &title_key(LAST)).is_none());
        queue(&mut rt, Key::End);
        if separate_frames {
            rt.frame(0.);
            assert_title_in_view(&rt, LAST);
            assert!(top_of(&rt, &item_title(LAST, 1)).is_some());
        }
        press(&mut rt, Key::Enter);
        assert_title_in_view(&rt, LAST);
        assert!(top_of(&rt, &item_title(LAST, 1)).is_none());
        assert_eq!(
            rt.state.windows.first().panes.board.0[&PANE].boards[&fixture_id(&rt)]
                .open
                .get(&lane_id(LAST)),
            Some(&false)
        );
        press(&mut rt, Key::Enter);
        assert_title_in_view(&rt, LAST);
        assert!(top_of(&rt, &item_title(LAST, 1)).is_some());
    }
}

#[test]
fn board_finished_key_acts_on_the_unbuilt_lane_reached_by_end() {
    let mut rt = board();
    assert!(rect_of(&rt, &title_key(LAST)).is_none());
    queue(&mut rt, Key::End);
    press(&mut rt, Key::Text(rules::FINISHED_KEY.into()));
    assert_title_in_view(&rt, LAST);
    assert!(top_of(&rt, &item_title(LAST, 0)).is_some());
    press(&mut rt, Key::Text(rules::FINISHED_KEY.into()));
    assert!(top_of(&rt, &item_title(LAST, 0)).is_none());
}

#[test]
fn board_wheel_builds_rows_across_the_viewport_in_the_scroll_frame() {
    let mut rt = board();
    let [x, y, w, h] = rect_of(&rt, VIEWPORT).unwrap();
    let before = scroll_top(&rt);
    rt.wheel(x + w / 2., y + h / 2., -2.5 * h);
    rt.frame(0.);
    let moved = scroll_top(&rt) - before;
    assert!(
        moved > h,
        "wheel moved {moved}, not more than the {h}-point viewport"
    );
    let mut edge = y;
    for card in (0..LANE_COUNT).filter_map(|i| rect_of(&rt, &card_key(i))) {
        if card[1] + card[3] <= y || card[1] >= y + h {
            continue;
        }
        assert!(
            card[1] <= edge + CARD_GAP + 0.01,
            "a blank band of {} points before the card at {}",
            card[1] - edge,
            card[1]
        );
        edge = card[1] + card[3];
    }
    assert!(
        edge >= y + h - CARD_GAP - 0.01,
        "a blank band of {} points at the bottom",
        y + h - edge
    );
}

#[test]
fn measuring_a_far_lane_keeps_the_reading_position() {
    let mut rt = board();
    let [_, top, _, height] = rect_of(&rt, VIEWPORT).unwrap();
    wheel(&mut rt, -2.5 * height);
    let (last, [_, before, _, card_height]) = (0..LANE_COUNT)
        .rev()
        .find_map(|i| rect_of(&rt, &card_key(i)).map(|rect| (i, rect)))
        .unwrap();
    assert!(last + 1 < LAST && last > 0);
    make_tall(&mut rt, last + 1);
    assert!(rect_of(&rt, &card_key(last + 1)).is_none());
    let step = before + card_height - (top + height) + 4.;
    assert!(step > 0. && step < height);
    let offset = scroll_top(&rt);
    at_scroll_top(&mut rt, offset + step);
    let new = rect_of(&rt, &card_key(last + 1)).expect("the next card was measured");
    assert!(new[3] > height);
    let after = rect_of(&rt, &card_key(last)).unwrap()[1];
    assert!(
        (after - (before - step)).abs() < 0.01,
        "reading position {after}, expected {}",
        before - step
    );
}

#[test]
fn board_mounts_only_viewport_rows_through_one_point_scrolls_and_exact_boundaries() {
    let mut rt = board();
    let [_, y, _, h] = rect_of(&rt, VIEWPORT).unwrap();
    let bound = build_bound(h);
    let first = rect_of(&rt, &card_key(0)).unwrap();
    let next = rect_of(&rt, &card_key(1)).unwrap();
    let stride = next[1] - first[1];
    let bottom_boundary = rect_of(&rt, &card_key(2)).unwrap()[1] + stride - y - h;
    // Walk across both viewport edges' boundary cases, even when the
    // boundary is a fraction of a point past a whole-point scroll.
    for offset in (1..=stride.ceil() as u32)
        .map(|step| step as f32)
        .chain([stride, bottom_boundary])
    {
        rt.state.windows.first().panes.board.1.set(0);
        at_scroll_top(&mut rt, offset);
        let scrolled = rt.state.windows.first().panes.board.1.replace(0);
        assert!(
            scrolled <= bound,
            "the scroll built {scrolled} lanes at {offset} pt, expected at most {bound}"
        );
        // A scroll can reuse the current window. Rebuild at the same offset
        // to check that a fresh build also mounts only nearby lanes.
        rt.update(|s, _| {
            let _: &mut alfonso_core::model::Model = &mut s.model;
        });
        rt.frame(0.);
        let built = rt.state.windows.first().panes.board.1.get();
        assert!(
            built <= bound,
            "built {built} lanes at {offset} pt, expected at most {bound}"
        );
        for index in 0..LANE_COUNT {
            let top = y + stride * index as f32 - offset;
            if top < y + h - 0.01 && top + stride > y + 0.01 {
                let rect = rect_of(&rt, &card_key(index))
                    .unwrap_or_else(|| panic!("lane {index} missing at {offset} pt"));
                assert!(
                    (rect[1] - top).abs() < 1.1,
                    "lane {index} at {offset} pt: {rect:?} instead of {top}"
                );
            }
        }
    }
}

#[test]
fn board_screen_reader_gets_list_size_positions_and_built_buttons_only() {
    let rt = board();
    let tree = rt.accessibility_json();
    let list = a11y_at(&tree, ROWS).unwrap();
    assert_eq!(list["role"], "list");
    assert_eq!(list["name"], "Board");
    assert_eq!(list["setSize"], LANE_COUNT);
    let built = list["children"].as_array().unwrap();
    assert!(!built.is_empty());
    for (i, card) in built.iter().enumerate() {
        assert_eq!(card["key"], card_key(i));
        assert_eq!(card["role"], "list-item");
        assert_eq!(card["position"], i + 1);
        let button = a11y_at(card, &title_key(i)).unwrap();
        assert_eq!(button["role"], "button");
        assert_eq!(button["name"], title(i));
    }
    assert!(a11y_at(list, &card_key(LAST)).is_none());
}

#[test]
fn board_tab_stays_on_the_pane_not_its_buttons() {
    let mut rt = board();
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some(&title_key(0)) && e.focusable)
    );
    press(&mut rt, Key::Tab);
    let focused = rt
        .elements()
        .into_iter()
        .find(|e| e.focused)
        .and_then(|e| e.key);
    assert_eq!(focused, Some(pane_key(PANE)));
}

#[test]
fn kept_rows_board() {
    use crate::screen_tests::kept_rows::List;

    let mut rt = board();
    let agent = fixture_id(&rt);
    assert!(rect_of(&rt, &title_key(0)).is_some());
    assert!(rect_of(&rt, &title_key(LAST)).is_none());
    let rows = List::Board.measure(&mut rt, "board", Some(PANE));
    let before = List::Board.count();
    let title = "Revised first lane";
    rt.update(|s, _| s.model.boards.get_mut(&agent).unwrap()[0].title = title.into());
    settle(&mut rt, 4);
    assert!(List::Board.count() > before);
    assert!(top_of(&rt, title).is_some());
    rows.assert_kept();
}
