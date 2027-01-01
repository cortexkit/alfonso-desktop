use super::*;

const FIELD: &str = "room-search-2";

fn list(size: (f32, f32)) -> Runtime<App> {
    let mut rt = window_of(size);
    rt.update(|s, tx| {
        crate::live_rooms_readings(s);
        crate::pane_alone(s, Component::RoomList);
        tx.focus(pane_key(2), true);
    });
    rt
}

fn search_for(rt: &mut Runtime<App>, text: &str) {
    press(rt, Key::Text("/".into()));
    press(rt, Key::Text(text.into()));
}

#[test]
fn the_room_search_crosses_the_measured_edge_once_in_either_direction() {
    let mut rt = list((900., 700.));
    rt.frame(0.);
    assert!(rect_of(&rt, FIELD).is_none());
    let [_, tail, _, tail_height] = button(&rt, "Show ended rooms").unwrap();
    let [_, top, _, height] = rect_of(&rt, &viewport_key(2)).unwrap();
    let edge = (700. - (top + height - (tail + tail_height + END))).ceil() as i32;
    for heights in [
        (edge - 6..=edge + 6).rev().collect::<Vec<_>>(),
        (edge - 6..=edge + 6).collect(),
    ] {
        for height in heights {
            rt.set_viewport((900., height as f32), 1.);
            rt.frame(0.);
            let shown = height < edge;
            assert_eq!(
                rect_of(&rt, FIELD).is_some(),
                shown,
                "first frame at {height}pt"
            );
            rt.frame(0.);
            assert_eq!(
                rect_of(&rt, FIELD).is_some(),
                shown,
                "next frame at {height}pt"
            );
        }
    }
    let mut short = list((900., 320.));
    short.frame(0.);
    assert!(
        rect_of(&short, FIELD).is_some(),
        "first frame of the short list"
    );
    short.set_viewport((900., 140.), 1.);
    short.frame(0.);
    assert!(rect_of(&short, FIELD).is_none(), "the strip has no field");
}

#[test]
fn the_room_search_keeps_the_open_room_until_return_and_keeps_its_field_while_typing() {
    let mut rt = list((900., 320.));
    rt.frame(0.);
    let picked = |rt: &Runtime<App>| {
        rt.state
            .windows
            .first()
            .panes
            .room_list
            .held()
            .unwrap()
            .to_owned()
    };
    let before = picked(&rt);
    search_for(&mut rt, "n");
    assert_eq!(keyboard_at(&rt).as_deref(), Some(FIELD));
    assert!(!asks_for_a_new_room(&rt));
    press(&mut rt, Key::Escape);
    assert_eq!(keyboard_at(&rt).as_deref(), Some(FIELD));
    press(&mut rt, Key::Text("e".into()));
    assert!(!rt.state.windows.first().panes.room_list.show_ended);
    press(&mut rt, Key::Escape);
    assert_eq!(keyboard_at(&rt).as_deref(), Some(FIELD));
    press(&mut rt, Key::Text("release".into()));
    assert!(top_of(&rt, "CHANNELS · 1").is_some());
    assert!(button(&rt, "Release planning").is_some());
    assert!(button(&rt, "Fleet with agents").is_none());
    assert_eq!(picked(&rt), before);

    rt.set_viewport((900., 700.), 1.);
    rt.frame(0.);
    assert!(
        rect_of(&rt, FIELD).is_some(),
        "one result still keeps the field"
    );
    press(&mut rt, Key::Down);
    assert_eq!(keyboard_at(&rt), Some(pane_key(2)));
    assert_eq!(picked(&rt), before);
    press(&mut rt, Key::Up);
    assert_eq!(keyboard_at(&rt).as_deref(), Some(FIELD));
    press(&mut rt, Key::Enter);
    assert_eq!(picked(&rt), "rm_read_vector_channel");

    press(&mut rt, Key::Text("/".into()));
    press(&mut rt, Key::Escape);
    assert_eq!(keyboard_at(&rt).as_deref(), Some(FIELD));
    assert!(
        rect_of(&rt, FIELD).is_some(),
        "keyboard keeps an empty field"
    );
    press(&mut rt, Key::Escape);
    assert_eq!(keyboard_at(&rt), Some(pane_key(2)));
    assert!(
        rect_of(&rt, FIELD).is_none(),
        "the unfiltered cards now fit"
    );
}

#[test]
fn two_windows_keep_different_room_searches() {
    let (mut rt, other) = crate::test_support::two_windows();
    rt.update(|s, _| crate::room_readings(s));
    let show = |rt: &mut Runtime<App>| {
        rt.set_viewport((1000., 340.), 1.);
        rt.update(|s, tx| {
            s.open_view_keyed("Rooms", tx);
        });
        rt.frame(0.);
        let pane = rt
            .state
            .view_of(rt.window_key())
            .root
            .panes()
            .into_iter()
            .find_map(|(id, component)| (component == Component::RoomList).then_some(id))
            .unwrap();
        rt.update(move |_: &mut App, tx| tx.focus(pane_key(pane), true));
        rt.frame(0.);
    };
    show(&mut rt);
    search_for(&mut rt, "release");
    rt.with_window(&other, |window| {
        show(window);
        search_for(window, "fleet");
        assert!(button(window, "Fleet with agents").is_some());
        assert!(button(window, "Release planning").is_none());
    })
    .unwrap();
    assert!(button(&rt, "Release planning").is_some());
    assert!(button(&rt, "Fleet with agents").is_none());
}

#[test]
fn the_room_search_speaks_its_latest_count_after_typing_stops() {
    use crate::source::screen_reader::played;

    let mut rt = list((900., 320.));
    played::begin_on_its_link(&mut rt);
    rt.frame(0.);
    assert!(crate::test_support::labelled(&rt, "Search rooms").is_some());
    search_for(&mut rt, "fleet");
    rt.frame(0.2);
    assert!(!played::announced(&rt, "2 matching rooms"));
    press(&mut rt, Key::Text(" with".into()));
    rt.frame(0.15);
    assert!(!played::announced(&rt, "2 matching rooms"));
    assert!(!played::announced(&rt, "1 matching room"));
    rt.frame(0.2);
    assert!(played::announced(&rt, "1 matching room"));
}
