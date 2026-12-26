//! Two windows on one shared page each keep their own place in its panes: a
//! cursor moved, a lane folded, a room scrolled or folded, a room picked or
//! a Settings row picked in one window leaves the other window's where it
//! was, and each window draws its own.

use rune::{ElementInfo, Key, KeyEvent, Mods, Runtime};

use super::{A, drawn_in, drawn_in_a, has_key, in_window, two_windows};
use crate::screen_tests::{click, rect_of, settle};
use crate::state::App;
use crate::views::Component;

/// The pane each test shows alone on the page.
const PANE: u64 = 2;

fn plain(key: Key) -> KeyEvent {
    KeyEvent {
        key,
        mods: Mods::default(),
    }
}

/// Whether the element keyed `key` is drawn expanded, where it says.
fn expanded(drawn: &[ElementInfo], key: &str) -> Option<bool> {
    drawn
        .iter()
        .find(|element| !element.exiting && element.key.as_deref() == Some(key))
        .and_then(|element| element.expanded)
}

/// Sets up the page window A shows with `show`, then shows the same shared
/// page in window `b`.
fn same_page(rt: &mut Runtime<App>, b: &str, show: impl FnOnce(&mut App)) {
    rt.update(|s, _| show(s));
    let page = rt.state.windows.get(A).pages.shown.clone();
    in_window(rt, b, |s, tx| s.open_view(&page, tx));
    assert_eq!(
        rt.state.windows.get(Some(b)).pages.shown,
        page,
        "B shows A's page"
    );
}

#[test]
fn a_board_cursor_or_fold_in_one_window_leaves_the_other_windows_board_as_it_was() {
    let (mut rt, b) = two_windows();
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    let shown = agent.clone();
    same_page(&mut rt, &b, move |s| {
        s.show_pane_alone(shown, Component::Board)
    });
    let in_a = drawn_in_a(&mut rt);
    let in_b = drawn_in(&mut rt, &b);
    // A lane whose head both windows draw, folded or open alike.
    let head = |lane: &str| format!("board-{PANE}-lane-{lane}");
    let lane = rt
        .state
        .agent_model(&agent)
        .lanes()
        .expect("the sample's board")
        .iter()
        .map(|lane| lane.id.clone())
        .find(|lane| {
            let head = head(lane);
            expanded(&in_a, &head).is_some() && expanded(&in_a, &head) == expanded(&in_b, &head)
        })
        .expect("a lane both windows draw alike");
    let head = head(&lane);
    let was = expanded(&in_a, &head).expect("A draws the lane's head");
    let board = |rt: &Runtime<App>, which: Option<&str>| {
        let board = &rt.state.windows.get(which).panes.board;
        (board.cursor(PANE), board.lane_choice(PANE, &agent, &lane))
    };
    let down = plain(Key::Down);

    let key_agent = agent.clone();
    in_window(&mut rt, &b, |s, tx| {
        crate::panes::board::key(s, PANE, &key_agent, &down, tx);
    });
    assert_eq!(board(&rt, Some(b.as_str())).0, Some(0), "B's cursor moved");
    assert_eq!(board(&rt, A).0, None, "A's cursor stayed where it was");
    for _ in 0..2 {
        rt.update(|s, tx| {
            crate::panes::board::key(s, PANE, &agent, &down, tx);
        });
    }
    assert_eq!(board(&rt, A).0, Some(1), "A's cursor moved twice");
    assert_eq!(
        board(&rt, Some(b.as_str())).0,
        Some(0),
        "B's cursor kept its place"
    );

    // B folds or opens the lane: only B's board draws it so.
    rt.with_window(&b, |window| {
        let rect = rect_of(window, &head).expect("B draws the lane's head");
        click(window, rect);
        settle(window, 3);
    })
    .expect("window B is open");
    assert_eq!(
        board(&rt, Some(b.as_str())).1,
        Some(!was),
        "B turned the lane over"
    );
    assert_eq!(board(&rt, A).1, None, "A's lane keeps its own fold");
    let in_b = drawn_in(&mut rt, &b);
    let in_a = drawn_in_a(&mut rt);
    assert_eq!(
        expanded(&in_b, &head),
        Some(!was),
        "B draws the lane turned over"
    );
    assert_eq!(
        expanded(&in_a, &head),
        Some(was),
        "A draws the lane as it was"
    );
}

/// However many windows are open, each reads the room it shows, and a room
/// opened in a dialog over one of them is read as well. A window that turns
/// to another page keeps what it read of its room and stops watching it.
#[test]
fn three_windows_each_read_their_own_room_and_one_a_fourth_in_a_dialog() {
    let (mut rt, b) = two_windows();
    rt.key(super::shortcut('n'));
    settle(&mut rt, 2);
    let c = rt
        .shared_window_keys()
        .iter()
        .map(|key| key.to_string())
        .find(|key| *key != b)
        .expect("a third window");
    same_page(&mut rt, &b, |s| {
        crate::room_newest_sample(s);
        // Rooms are followed only for live data.
        s.model.source = alfonso_core::model::Source::Live;
    });
    let page = rt.state.windows.get(A).pages.shown.clone();
    in_window(&mut rt, &c, |s, tx| s.open_view(&page, tx));
    let names = ["rm_first", "rm_second", "rm_third", "rm_fourth"];
    rt.update(|s, _| {
        let sample = s.data.rooms.rows.values().next().unwrap().clone();
        for name in names {
            let mut room = sample.clone();
            room.id = name.into();
            room.title = format!("Room {name}");
            s.data.rooms.rows.insert(name.into(), room);
        }
        crate::panes::room_list::pick(s, A, names[0].into());
    });
    for (window, room) in [(&b, names[1]), (&c, names[2])] {
        in_window(&mut rt, window, |s, tx| {
            crate::panes::room_list::pick(s, tx.window_key(), room.into());
        });
    }
    let all = |rt: &mut Runtime<App>| {
        settle(rt, 3);
        let refused = |rt: &Runtime<App>| {
            crate::screen_tests::top_of(rt, alfonso_core::panes::room::UNREADABLE_ROOM).is_some()
        };
        assert!(!refused(rt), "the first window's room");
        for window in [&b, &c] {
            rt.with_window(window, |window| {
                settle(window, 3);
                assert!(!refused(window), "another window's room");
            })
            .expect("the window is open");
        }
    };
    let watched = |rt: &Runtime<App>| names.map(|room| rt.state.data.watches_room(room));
    all(&mut rt);
    assert_eq!(watched(&rt), [true, true, true, false]);

    in_window(&mut rt, &c, |s, tx| {
        crate::dialog::room::open(s, names[3], None, None, None, tx);
    });
    all(&mut rt);
    assert_eq!(watched(&rt), [true; 4]);

    rt.update(|s, _| s.show_view_keyed("Fleet"));
    all(&mut rt);
    assert_eq!(watched(&rt), [false, true, true, true]);
}

#[test]
fn a_room_scrolled_folded_or_picked_in_one_window_stays_as_it_was_in_the_other() {
    let (mut rt, b) = two_windows();
    same_page(&mut rt, &b, crate::room_newest_sample);
    let room = rt
        .state
        .picked_room_id(A)
        .expect("A shows the sample room")
        .to_owned();
    let picked = room.clone();
    in_window(&mut rt, &b, |s, tx| {
        crate::panes::room_list::pick(s, tx.window_key(), picked);
    });
    let in_a = drawn_in_a(&mut rt);
    let in_b = drawn_in(&mut rt, &b);
    assert!(
        has_key(&in_a, "room-composer") && has_key(&in_b, "room-composer"),
        "both windows draw the room"
    );
    let view = |rt: &Runtime<App>, which: Option<&str>| {
        crate::panes::room_posts::view_in(&rt.state, which, PANE).expect("the room's view")
    };
    let (a_end, _) = view(&rt, A);
    let (b_end, _) = view(&rt, Some(b.as_str()));
    assert!(
        a_end > 100. && b_end > 100.,
        "both windows open the room at its newest post: {a_end}, {b_end}"
    );

    // B unfolds every post and goes to the oldest.
    for key in [Key::Text("m".into()), Key::Home] {
        let event = plain(key);
        in_window(&mut rt, &b, |s, tx| {
            crate::panes::room_posts::key(s, PANE, &event, tx);
        });
    }
    drawn_in(&mut rt, &b);
    drawn_in_a(&mut rt);
    let (b_at, b_all) = view(&rt, Some(b.as_str()));
    let (a_at, a_all) = view(&rt, A);
    assert!(b_all, "B unfolded every post");
    assert!(!a_all, "A's posts keep their folds");
    assert!(b_at < 1., "B scrolled to its oldest post: {b_at}");
    assert_eq!(a_at, a_end, "A stays at its newest post");

    // B picks another room; A keeps its own.
    let other = rt
        .state
        .data
        .rooms
        .rows
        .keys()
        .find(|id| **id != room)
        .expect("a second room in the sample")
        .clone();
    let picked = other.clone();
    in_window(&mut rt, &b, |s, tx| {
        crate::panes::room_list::pick(s, tx.window_key(), picked);
    });
    assert_eq!(
        rt.state.picked_room_id(Some(b.as_str())),
        Some(other.as_str())
    );
    assert_eq!(
        rt.state.picked_room_id(A),
        Some(room.as_str()),
        "A still shows the room it picked"
    );
}

/// Even when both windows visit the same module, each keeps its own row.
#[test]
fn a_settings_row_picked_in_one_window_leaves_the_others_as_it_was() {
    use crate::panes::settings::{Scene, scene};

    let (mut rt, b) = two_windows();
    same_page(&mut rt, &b, |s| scene(s, Scene::ManyFields));
    let pane = rt
        .state
        .view_of(A)
        .root
        .panes()
        .into_iter()
        .find_map(|(id, part)| (part == Component::Settings).then_some(id))
        .expect("a Settings pane");
    let form = format!("settings-form-{pane}-aft");
    assert!(has_key(&drawn_in_a(&mut rt), &form), "A draws the form");
    // Both windows show Settings, but A's visit does not navigate B.
    assert!(!has_key(&drawn_in(&mut rt, &b), &form));
    let page = rt.state.windows.get(A).panes.settings.page.clone();
    in_window(&mut rt, &b, |s, tx| {
        crate::panes::settings::go(s, pane, page, tx);
    });
    assert!(has_key(&drawn_in(&mut rt, &b), &form), "B draws the form");
    let settings = |rt: &Runtime<App>, which: Option<&str>| {
        rt.state.windows.get(which).panes.settings.picked_row()
    };
    let focus = |window: &mut Runtime<App>| {
        window.update(|_, tx| tx.focus(crate::holder::pane_key(pane), false));
        settle(window, 3);
    };
    let press = |window: &mut Runtime<App>, event: KeyEvent| {
        window.key(event);
        settle(window, 3);
    };

    focus(&mut rt);
    press(&mut rt, plain(Key::Down));
    press(&mut rt, plain(Key::Down));
    assert_eq!(settings(&rt, A), Some(1), "A picked its second row");
    assert_eq!(settings(&rt, Some(b.as_str())), None, "B picked nothing");

    rt.with_window(&b, |window| {
        focus(window);
        press(window, plain(Key::Down));
    })
    .expect("window B is open");
    assert_eq!(
        settings(&rt, Some(b.as_str())),
        Some(0),
        "B picked its first row"
    );
    assert_eq!(settings(&rt, A), Some(1), "A's row stayed picked");
}
