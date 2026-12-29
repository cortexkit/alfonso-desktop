use super::*;
use crate::screen_tests::{recessed, rect_of, settle, top_of, window_of};

#[test]
fn join_keeps_the_same_binding_for_posts_but_not_for_a_replaced_view() {
    let mut room = Room {
        id: "first".into(),
        title: "Daily standup".into(),
        mode: "channel".into(),
        state: "active".into(),
        member_count: Some(2),
        can_post: false,
        head_seq: 10,
        updated_at: None,
        unread: None,
        mentions: None,
        hub_fault: None,
    };
    let mut window = Views::default();
    for pane in [1, 2] {
        window
            .views
            .get_mut()
            .insert(pane, View::new(&room.id, false, false));
    }
    let first = window.drawn_join(1, &room);
    let other = window.drawn_join(2, &room);
    room.head_seq += 1;
    room.unread = Some(1);
    assert!(first.action.matches(&room));
    assert!(Rc::ptr_eq(&first, &window.drawn_join(1, &room)));
    assert!(Rc::ptr_eq(&other, &window.drawn_join(2, &room)));

    room.title.push('!');
    assert!(!first.action.matches(&room));
    let renamed = window.drawn_join(1, &room);
    room.title.pop();
    let restored = window.drawn_join(1, &room);
    assert!(first.revision < renamed.revision && renamed.revision < restored.revision);
    assert!(Rc::ptr_eq(&other, &window.drawn_join(2, &room)));

    room.id = "another-room".into();
    window
        .views
        .get_mut()
        .insert(1, View::new(&room.id, false, false));
    assert!(!restored.action.matches(&room));
    let replacement = window.drawn_join(1, &room);
    assert!(replacement.revision > restored.revision);
    let last = replacement.revision;
    drop(replacement);
    assert!(window.drawn_join(1, &room).revision > last);
}

#[test]
fn the_room_window_places_verified_words_in_their_own_block() {
    let mut rt = window_of((900., 700.));
    rt.update(|s, _| {
        crate::live_room_posts_readings(s);
        crate::pane_alone(s, Component::Room);
    });
    settle(&mut rt, 4);
    let pane = rt.state.room_posts_shown(crate::state::FIRST)[0];
    assert!(recessed(&rt, pane));
    assert!(top_of(&rt, "Verified words sample").is_some());
    let [_, y, _, h] = card_of(&rt, "post-6").expect("newest card");
    let [_, box_y, _, _] = rect_of(&rt, "room-composer").expect("message box");
    assert!(
        (box_y - y - h - LAST_GAP).abs() <= 1.,
        "the newest card keeps its gap to the message box"
    );
    let elements = rt.elements();
    assert!(elements.iter().any(|e| {
        e.label.as_deref() == Some("Your answer to: Ship the reviewed patch? · on the phone, quoted by Host: Ship only the reviewed patch.")
            && e.role == "blockquote"
    }));
}

#[test]
fn a_room_window_says_why_it_has_no_posts_without_using_the_previous_room() {
    let mut rt = window_of((900., 700.));
    rt.update(|s, _| crate::pane_alone(s, Component::Room));
    settle(&mut rt, 3);
    assert!(top_of(&rt, rules::READING).is_some());
    rt.update(|s, _| {
        s.data.rooms.failed = Some("Agent Coordination can’t be reached right now.".into());
    });
    settle(&mut rt, 3);
    assert!(top_of(&rt, "Agent Coordination can’t be reached right now.").is_some());
    rt.update(|s, _| {
        s.data.rooms.read = true;
    });
    settle(&mut rt, 3);
    assert!(top_of(&rt, rules::NO_ROOMS).is_some());
    rt.update(|s, _| {
        crate::live_room_posts_readings(s);
        s.sample_picked_room_feed().room = Some("an earlier selection".into());
    });
    settle(&mut rt, 3);
    assert!(top_of(&rt, rules::READING).is_some());
    assert!(top_of(&rt, "Ordinary progress update.").is_none());
    rt.update(|s, _| {
        s.sample_picked_room_feed().room =
            s.windows.first().panes.room_list.held().map(str::to_owned);
        s.sample_picked_room_feed().read =
            Some(Err("Agent Coordination didn’t answer in time.".into()));
    });
    settle(&mut rt, 3);
    assert!(top_of(&rt, "Agent Coordination didn’t answer in time.").is_some());
    assert!(recessed(
        &rt,
        rt.state.room_posts_shown(crate::state::FIRST)[0]
    ));
    rt.update(|s, _| {
        s.sample_picked_room_feed().read = Some(Ok(alfonso_core::wire::rooms::RoomRead {
            events: Vec::new(),
            members: Vec::new(),
            served: 0,
            can_post: true,
        }));
    });
    settle(&mut rt, 3);
    // The room's pane is tall enough for the title and line, which take
    // the place of the one line a short pane says.
    assert!(top_of(&rt, &rules::no_posts().title).is_some());
    assert!(top_of(&rt, rules::NOTHING_POSTED).is_none());
}

fn press(rt: &mut rune::Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 3);
}

fn sample_history(s: &mut App, first: u64, count: u64) {
    use alfonso_core::wire::rooms::Happening;
    let read = s
        .sample_picked_room_feed()
        .read
        .as_mut()
        .unwrap()
        .as_mut()
        .unwrap();
    let example = read.events.last().unwrap().clone();
    read.events = (first..first + count)
        .map(|seq| {
            let mut event = example.clone();
            event.seq = seq;
            event.what = Happening::Post {
                text: format!("Test post number {seq}"),
                reply_to: None,
                urgent: false,
                verified_words: Vec::new(),
            };
            event
        })
        .collect();
    read.served = first + count - 1;
    *s.data.room_rows_version += 1;
}

#[test]
fn a_line_key_moves_the_posts_by_exactly_its_step_as_posts_above_are_first_built() {
    use alfonso_core::wire::rooms::Happening;
    let mut rt = window_of((900., 480.));
    rt.update(|s, _| {
        crate::live_room_posts_readings(s);
        crate::pane_alone(s, Component::Room);
        sample_history(s, 1, 300);
        // Posts of unequal height, so that the list's one estimate is wrong
        // for some of them whatever it is.
        let read = s
            .sample_picked_room_feed()
            .read
            .as_mut()
            .unwrap()
            .as_mut()
            .unwrap();
        for event in read.events.iter_mut().step_by(3) {
            if let Happening::Post { text, .. } = &mut event.what {
                *text = "A longer post that takes several lines in the room. ".repeat(8);
            }
        }
        *s.data.room_rows_version += 1;
    });
    settle(&mut rt, 5);
    let pane = rt.state.room_posts_shown(crate::state::FIRST)[0];
    let (scope, end) = {
        let views = rt.state.windows.first().panes.room_posts.views.borrow();
        let view = &views[&pane];
        (viewport(pane, &view.room), view.position.get())
    };
    assert!(end > 4_000., "the room did not open at its end: {end}");
    // The room opens at its newest post. Go to the middle, where the posts
    // further up were never built, and take the keyboard.
    let middle = scope.clone();
    rt.update(move |_, tx| {
        tx.focus(crate::holder::pane_key(pane), true);
        tx.scroll_to_y(middle, end / 2.);
    });
    settle(&mut rt, 5);
    let [_, top, _, height] = rect_of(&rt, &scope).unwrap();
    let cards = |rt: &rune::Runtime<App>| -> Vec<(String, f32, f32)> {
        rt.elements()
            .into_iter()
            .filter(|element| !element.exiting)
            .filter_map(|element| {
                let key = element.key?;
                key.strip_prefix(&format!("room-card-{pane}-post-"))?
                    .parse::<u64>()
                    .ok()?;
                Some((key, element.rect[1], element.rect[3]))
            })
            .collect()
    };
    let mut fresh = 0;
    for n in 1..=12 {
        let before = cards(&rt);
        // The topmost post in sight is still built one step lower.
        let (key, y, _) = before
            .iter()
            .filter(|(_, y, h)| y + h > top && *y < top + height)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .cloned()
            .expect("a post in sight");
        press(&mut rt, Key::Up);
        let after = cards(&rt);
        let moved = after
            .iter()
            .find(|(k, ..)| *k == key)
            .expect("the post is still built")
            .1
            - y;
        assert!(
            (moved - 60.).abs() < 1.,
            "press {n}: the posts moved {moved} points, the step is 60"
        );
        if after
            .iter()
            .any(|(k, ..)| !before.iter().any(|(b, ..)| b == k))
        {
            fresh += 1;
        }
    }
    assert!(
        fresh >= 5,
        "{fresh} of twelve presses built a post that was not built: too few to show the fault"
    );
}

#[test]
fn each_room_post_host_seeks_without_moving_the_other() {
    use crate::views::{Axis, Child, Extent, Node};
    let mut rt = window_of((1100., 600.));
    let [left, right] = [21, 22];
    rt.update(move |s, _| {
        crate::live_room_posts_readings(s);
        s.set_shown_root(Node::Split {
            axis: Axis::Row,
            children: [left, right]
                .into_iter()
                .map(|id| Child {
                    node: Node::pane(id, Component::Room),
                    size: Extent::Fr(1.),
                })
                .collect(),
        });
        sample_history(s, 1, 40);
    });
    for _ in 0..12 {
        rt.frame(0.);
        if rt.state.room_posts_shown(crate::state::FIRST).len() == 2
            && rt
                .state
                .windows
                .first()
                .panes
                .room_posts
                .views
                .borrow()
                .len()
                >= 2
        {
            break;
        }
    }
    let place = |rt: &rune::Runtime<App>, pane| {
        let views = rt.state.windows.first().panes.room_posts.views.borrow();
        let view = &views[&pane];
        (view.mark.map(|(seq, _)| seq), view.position.get())
    };
    let left_before = place(&rt, left);
    let right_before = place(&rt, right);

    rt.update(move |s, tx| {
        let room = s.picked_room_id(crate::state::FIRST).unwrap().to_owned();
        open_link(s, left, (&room, Default::default()), "#5", tx);
    });
    for _ in 0..12 {
        rt.frame(0.);
        if place(&rt, left).0.is_some() && place(&rt, left).1 != left_before.1 {
            break;
        }
    }
    assert_eq!(place(&rt, left).0, Some(5));
    assert_ne!(place(&rt, left).1, left_before.1);
    assert_eq!(
        place(&rt, right),
        right_before,
        "the other host followed the first host's post link"
    );

    rt.update(move |s, tx| {
        let room = s.picked_room_id(crate::state::FIRST).unwrap().to_owned();
        open_link(s, left, (&room, Default::default()), "#12", tx);
        open_link(s, right, (&room, Default::default()), "#25", tx);
    });
    for _ in 0..12 {
        rt.frame(0.);
        if place(&rt, left).0 == Some(12) && place(&rt, right).0 == Some(25) {
            break;
        }
    }
    assert_eq!(
        place(&rt, left).0,
        Some(12),
        "the second host replaced the first host's pending seek"
    );
    assert_eq!(place(&rt, right).0, Some(25));
}

#[test]
fn room_link_keys_reach_only_visible_posts_and_return_only_follows_a_reached_link() {
    use alfonso_core::wire::rooms::Happening;
    let mut rt = window_of((900., 480.));
    let set_link = |s: &mut App, at: usize, words: &str| {
        let read = s
            .sample_picked_room_feed()
            .read
            .as_mut()
            .unwrap()
            .as_mut()
            .unwrap();
        let Happening::Post { text, .. } = &mut read.events[at].what else {
            panic!("sample post")
        };
        *text = words.into();
        *s.data.room_rows_version += 1;
    };
    rt.update(|s, _| {
        crate::live_room_posts_readings(s);
        crate::pane_alone(s, Component::Room);
        sample_history(s, 1, 40);
        set_link(s, 1, "An older link to #1.");
    });
    settle(&mut rt, 5);
    let pane = rt.state.room_posts_shown(crate::state::FIRST)[0];
    let focus = |rt: &mut rune::Runtime<App>| {
        rt.update(move |_, tx| tx.focus(crate::holder::pane_key(pane), true));
        settle(rt, 3);
    };
    let state = |rt: &rune::Runtime<App>| {
        let views = rt.state.windows.first().panes.room_posts.views.borrow();
        let view = &views[&pane];
        let in_box = rt
            .elements()
            .iter()
            .any(|e| e.focused && e.key.as_deref() == Some("input"));
        (
            view.reached
                .as_ref()
                .map(|(stop, _)| stop.destination.clone()),
            view.mark.map(|(seq, _)| seq),
            in_box,
        )
    };
    let step = |rt: &mut rune::Runtime<App>, shift| {
        rt.key(KeyEvent {
            key: Key::Text(if shift { "F" } else { "f" }.into()),
            mods: Mods {
                shift,
                ..Default::default()
            },
        });
        settle(rt, 3);
    };
    focus(&mut rt);
    step(&mut rt, false);
    assert_eq!(
        state(&rt).0,
        None,
        "a link in a post outside the viewport was reached"
    );
    rt.update(|s, _| set_link(s, 39, "See #1 and #2; #1 again."));
    settle(&mut rt, 5);
    press(&mut rt, Key::Enter);
    assert_eq!(
        state(&rt),
        (None, None, true),
        "Return followed a link that was not reached"
    );

    focus(&mut rt);
    let post = rt
        .elements()
        .into_iter()
        .find(|e| {
            e.text
                .as_deref()
                .is_some_and(|text| text.starts_with("See "))
        })
        .expect("the newest post is visible");
    rt.update(|_, tx| tx.select_text(post.path, 0..3));
    settle(&mut rt, 2);
    for (shift, href) in [(false, "#1"), (false, "#2"), (false, "#1"), (true, "#2")] {
        assert_eq!(rt.selection().unwrap().text(), "See");
        step(&mut rt, shift);
        assert_eq!(state(&rt).0.as_deref(), Some(href));
    }
    press(&mut rt, Key::Escape);
    assert_eq!(state(&rt).0, None);
    step(&mut rt, false);
    let room = rt
        .state
        .picked_room_feed(crate::state::FIRST)
        .room
        .as_deref()
        .unwrap();
    let [x, y, w, h] = rect_of(&rt, &viewport(pane, room)).unwrap();
    let scope = viewport(pane, room);
    let at = rt.state.windows.first().panes.room_posts.views.borrow()[&pane]
        .position
        .get();
    rt.wheel(x + w / 2., y + h / 2., 12.);
    settle(&mut rt, 5);
    assert_ne!(
        rt.state.windows.first().panes.room_posts.views.borrow()[&pane]
            .position
            .get(),
        at,
        "the wheel did not scroll"
    );
    assert_eq!(state(&rt).0, None);
    press(&mut rt, Key::End);
    crate::screen_tests::glide_to_end(&mut rt, &scope);
    step(&mut rt, false);
    press(&mut rt, Key::Enter);
    assert_eq!(state(&rt), (None, Some(1), false));
}

#[test]
fn room_keys_scroll_the_windowed_list_and_older_pages_leave_the_reader_in_place() {
    use crate::screen_tests::click;
    use alfonso_core::wire::rooms::Happening;
    let mut rt = window_of((900., 480.));
    rt.update(|s, _| {
        crate::live_room_posts_readings(s);
        crate::pane_alone(s, Component::Room);
        sample_history(s, 101, 2000);
        let read = s
            .sample_picked_room_feed()
            .read
            .as_mut()
            .unwrap()
            .as_mut()
            .unwrap();
        let Happening::Post { text, .. } = &mut read.events.last_mut().unwrap().what else {
            panic!("post in the sample history");
        };
        *text = "See #101 for the context.".into();
    });
    settle(&mut rt, 5);
    let pane = rt.state.room_posts_shown(crate::state::FIRST)[0];
    assert!(rect_of(&rt, "room-number-2100").is_some());
    assert!(
        rt.elements()
            .iter()
            .filter(|e| e
                .key
                .as_ref()
                .is_some_and(|key| key.starts_with("room-number-")))
            .count()
            < 100
    );
    rt.update(|_, tx| tx.focus(crate::holder::pane_key(pane), true));
    press(&mut rt, Key::Home);
    assert!(rect_of(&rt, "room-earlier").is_some());
    assert!(rect_of(&rt, "room-newest").is_some());
    let scrolled = |rt: &rune::Runtime<App>| {
        rt.state.windows.first().panes.room_posts.views.borrow()[&pane]
            .position
            .get()
    };
    press(&mut rt, Key::PageDown);
    assert!(scrolled(&rt) > 100.);
    let y = scrolled(&rt);
    press(&mut rt, Key::Text("k".into()));
    assert!(scrolled(&rt) < y);

    let visible = rt
        .elements()
        .into_iter()
        .find(|e| {
            e.visible[3] > 1.
                && e.key
                    .as_ref()
                    .is_some_and(|key| key.starts_with("room-number-"))
        })
        .unwrap();
    let key = visible.key.unwrap();
    rt.update(|s, _| {
        let room = s
            .picked_room_feed(crate::state::FIRST)
            .room
            .clone()
            .unwrap();
        let mut older = s
            .picked_room_feed(crate::state::FIRST)
            .read
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .clone();
        older.events.truncate(12);
        for (i, event) in older.events.iter_mut().enumerate() {
            event.seq = 89 + i as u64;
        }
        let (feed, writes) = s.data.sample_room_feed(&room);
        feed.apply_older(
            writes,
            &room,
            Ok(alfonso_core::wire::rooms::DetailRead {
                read: older,
                unreadable: Vec::new(),
                extras: Default::default(),
            }),
        );
        *s.data.room_rows_version += 1;
    });
    settle(&mut rt, 5);
    assert!((rect_of(&rt, &key).unwrap()[1] - visible.rect[1]).abs() <= 1.);
    press(&mut rt, Key::End);
    let scope = viewport(
        pane,
        rt.state
            .picked_room_feed(crate::state::FIRST)
            .room
            .as_deref()
            .unwrap(),
    );
    crate::screen_tests::glide_to_end(&mut rt, &scope);
    assert!(rect_of(&rt, "room-number-2100").is_some());
    assert!(rect_of(&rt, "room-newest").is_none());
    assert!(rect_of(&rt, "room-number-101").is_none());
    let link = rt
        .elements()
        .into_iter()
        .find(|e| e.role == "link" && e.visible[3] > 1. && e.label.as_deref() == Some("#101"))
        .expect("the latest post links to an unmounted row");
    click(&mut rt, link.visible);
    settle(&mut rt, 4);
    assert!(
        rt.elements()
            .into_iter()
            .any(|e| { e.key.as_deref() == Some("room-number-101") && e.visible[3] > 1. }),
        "the jump makes a previously unmounted post visible"
    );
}

/// A read of earlier posts that fails says why under its button. The app's
/// own next try waits; the person's press on the button doesn't.
#[test]
fn earlier_posts_that_cant_be_read_say_why_and_a_press_tries_at_once() {
    use alfonso_core::wire::rooms::DetailRead;

    const WHY: &str = "Agent Coordination can\u{2019}t be reached right now.";
    let mut rt = window_of((900., 480.));
    rt.update(|s, _| {
        crate::live_room_posts_readings(s);
        crate::pane_alone(s, Component::Room);
        sample_history(s, 101, 40);
        s.windows.first_mut().gate.look_only();
    });
    settle(&mut rt, 5);
    let pane = rt.state.room_posts_shown(crate::state::FIRST)[0];
    rt.update(|_, tx| tx.focus(crate::holder::pane_key(pane), true));
    press(&mut rt, Key::Home);
    // Whether the poll would ask for the page now, which `answer` answers.
    let read = |rt: &mut rune::Runtime<App>, answer: Result<DetailRead, String>| {
        let mut asked = false;
        rt.update(|s, _| {
            let feed = s.picked_room_feed(crate::state::FIRST);
            let room = feed.room.clone().unwrap();
            asked = s.data.replay_earlier_room_page(&room, |_| answer);
        });
        settle(rt, 3);
        asked
    };
    assert!(top_of(&rt, WHY).is_none());
    assert!(read(&mut rt, Err(WHY.into())));
    let button = rect_of(&rt, "room-earlier").expect("the button stays");
    assert!(top_of(&rt, WHY).expect("the reason") > button[1]);
    assert!(!read(&mut rt, Err(WHY.into())), "the app itself waits");
    crate::screen_tests::click(&mut rt, button);
    settle(&mut rt, 2);
    let mut page = None;
    rt.update(|s, _| {
        let held = &s.picked_room_feed(crate::state::FIRST).read;
        let mut older = held.as_ref().unwrap().as_ref().unwrap().clone();
        for event in &mut older.events {
            event.seq -= 50;
        }
        page = Some(DetailRead {
            read: older,
            unreadable: Vec::new(),
            extras: Default::default(),
        });
    });
    assert!(read(&mut rt, Ok(page.unwrap())), "the press doesn't");
    assert!(top_of(&rt, WHY).is_none());
}

#[test]
fn room_newest_is_only_above_the_end_and_a_press_keeps_the_rows_and_gate() {
    use crate::screen_tests::{click, kept_rows::List};
    let mut rt = window_of((900., 480.));
    rt.update(|s, _| {
        crate::live_room_posts_readings(s);
        crate::pane_alone(s, Component::Room);
        sample_history(s, 101, 2000);
        s.windows.first_mut().gate.look_only();
    });
    settle(&mut rt, 5);
    let pane = rt.state.room_posts_shown(crate::state::FIRST)[0];
    let scope = viewport(
        pane,
        rt.state
            .picked_room_feed(crate::state::FIRST)
            .room
            .as_deref()
            .unwrap(),
    );
    assert_eq!(rt.scroll_at_bottom(&scope), Some(true));
    assert!(rect_of(&rt, "room-newest").is_none());
    let rows = List::Room.count();
    // Change only the reported state to separate the button from the scroll
    // that can itself bring more virtual rows into view.
    for at_end in [false, true] {
        rt.update(|s, _| {
            note_bottom(s, s.windows.first_id(), pane, at_end);
        });
        settle(&mut rt, 4);
        assert_eq!(rect_of(&rt, "room-newest").is_none(), at_end);
        assert_eq!(List::Room.count(), rows);
    }
    rt.update(|_, tx| tx.scroll_by(scope.clone(), 0., -4.));
    settle(&mut rt, 4);
    assert_eq!(rt.scroll_at_bottom(&scope), Some(false));
    let newest = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some("room-newest"))
        .unwrap();
    assert_eq!(newest.label.as_deref(), Some("Jump to the newest post"));
    assert!(!newest.focusable);
    let _ = crate::gate::take_authorized();
    click(&mut rt, newest.rect);
    crate::screen_tests::glide_to_end(&mut rt, &scope);
    assert_eq!(rt.scroll_at_bottom(&scope), Some(true));
    assert!(rect_of(&rt, "room-newest").is_none());
    assert!(crate::gate::take_authorized().is_empty());
}

#[test]
fn a_new_room_post_leaves_a_detached_reader_in_place_until_end() {
    let mut rt = window_of((900., 480.));
    rt.update(|s, _| {
        crate::live_room_posts_readings(s);
        crate::pane_alone(s, Component::Room);
        sample_history(s, 1, 60);
        s.windows.first_mut().gate.look_only();
    });
    settle(&mut rt, 5);
    let pane = rt.state.room_posts_shown(crate::state::FIRST)[0];
    let scope = viewport(
        pane,
        rt.state
            .picked_room_feed(crate::state::FIRST)
            .room
            .as_deref()
            .unwrap(),
    );
    rt.update(|_, tx| tx.focus(crate::holder::pane_key(pane), true));
    press(&mut rt, Key::Home);
    assert_eq!(rt.scroll_at_bottom(&scope), Some(false));
    let first = rect_of(&rt, "room-number-1").expect("first post");

    rt.update(|s, _| sample_history(s, 1, 61));
    settle(&mut rt, 5);
    assert_eq!(
        rt.scroll_at_bottom(&scope),
        Some(false),
        "arrival repinned the room"
    );
    assert_eq!(
        rect_of(&rt, "room-number-1"),
        Some(first),
        "arrival moved the first post"
    );
    press(&mut rt, Key::End);
    crate::screen_tests::glide_to_end(&mut rt, &scope);
    assert_eq!(rt.scroll_at_bottom(&scope), Some(true));
    assert!(
        rt.elements()
            .iter()
            .any(|el| { el.key.as_deref() == Some("room-number-61") && el.visible[3] > 1. }),
        "End did not show the post that arrived"
    );
}

#[test]
fn folding_and_post_links_follow_the_room_keyboard() {
    use crate::screen_tests::{click, rect_of};
    use alfonso_core::wire::rooms::Happening;
    let mut rt = window_of((900., 700.));
    rt.update(|s, _| {
        crate::live_room_posts_readings(s);
        crate::pane_alone(s, Component::Room);
        let read = s
            .sample_picked_room_feed()
            .read
            .as_mut()
            .unwrap()
            .as_mut()
            .unwrap();
        let Happening::Post { text, .. } = &mut read.events.last_mut().unwrap().what else {
            panic!("fixture post")
        };
        *text = format!(
            "See #4 or #5 for the context.\n\n{}\n\n{}",
            "A longer paragraph. ".repeat(25),
            "One final paragraph. ".repeat(25)
        );
    });
    settle(&mut rt, 4);
    let pane = rt.state.room_posts_shown(crate::state::FIRST)[0];
    let fold = rect_of(&rt, "room-fold-6").expect("a long post has a fold button");
    click(&mut rt, fold);
    settle(&mut rt, 4);
    assert!(top_of(&rt, "Show less").is_some());
    // Escape after the click, so the letters are the room's commands.
    rt.update(|_, tx| tx.focus(crate::holder::pane_key(pane), true));
    press(&mut rt, Key::Escape);
    press(&mut rt, Key::Text("m".into()));
    assert!(rect_of(&rt, "room-fold-6").is_none());
    press(&mut rt, Key::Text("m".into()));
    assert!(rect_of(&rt, "room-fold-6").is_some());
    let visible_link = rt
        .elements()
        .into_iter()
        .find(|e| e.role == "link" && e.visible[3] > 1. && e.label.as_deref() == Some("#4"))
        .expect("the numeric reference is exposed as a link");
    click(&mut rt, visible_link.visible);
    settle(&mut rt, 3);
    assert_eq!(
        rt.state.windows.first().panes.room_posts.views.borrow()[&pane]
            .mark
            .map(|(seq, _)| seq),
        Some(4)
    );
}

#[test]
fn a_room_link_can_be_focused_by_accessibility_and_followed_with_return() {
    use alfonso_core::wire::rooms::Happening;
    use rune::accesskit::{Action, Role};
    let mut rt = window_of((900., 700.));
    rt.update(|s, _| {
        crate::live_room_posts_readings(s);
        crate::pane_alone(s, Component::Room);
        let read = s
            .sample_picked_room_feed()
            .read
            .as_mut()
            .unwrap()
            .as_mut()
            .unwrap();
        let Happening::Post { text, .. } = &mut read.events.last_mut().unwrap().what else {
            panic!("fixture post")
        };
        *text = "See #4 or #5 for the context.".into();
    });
    settle(&mut rt, 4);
    let pane = rt.state.room_posts_shown(crate::state::FIRST)[0];
    let focus_link = |rt: &mut rune::Runtime<App>, label: &str| {
        let tree = rt.accessibility_tree();
        let (id, node) = tree
            .nodes
            .iter()
            .find(|(_, node)| node.role() == Role::Link && node.label() == Some(label))
            .expect("a numbered reference in the accessibility tree");
        assert!(rt.accessibility_action(node.author_id().unwrap(), Action::Focus, None));
        rt.frame(0.);
        assert_eq!(rt.accessibility_tree().focus, *id);
    };
    // Tab moves between panes; a screen reader can still reach the links.
    focus_link(&mut rt, "#5");
    focus_link(&mut rt, "#4");
    press(&mut rt, Key::Enter);
    assert_eq!(
        rt.state.windows.first().panes.room_posts.views.borrow()[&pane]
            .mark
            .map(|(seq, _)| seq),
        Some(4)
    );
}

fn measure_kept_room(caret: bool) {
    use crate::screen_tests::kept_rows::{List, measure_list};

    let mut rt = window_of((900., 700.));
    rt.update(|s, _| {
        s.windows.first_mut().gate.look_only();
        crate::live_room_posts_readings(s);
        crate::pane_alone(s, Component::Room);
        sample_history(s, 1, 300);
    });
    settle(&mut rt, 12);
    let pane = rt.state.room_posts_shown(crate::state::FIRST)[0];
    if caret {
        rt.update(|_, tx| tx.focus(send::box_key(pane), false));
        settle(&mut rt, 12);
    }
    assert_eq!(
        rt.elements().iter().any(|e| e.focused && e.caret.is_some()),
        caret
    );
    assert!(card_of(&rt, "post-300").is_some());
    assert!(card_of(&rt, "post-1").is_none());
    let name = if caret {
        "room with caret"
    } else {
        "room without caret"
    };
    let rows = measure_list(&mut rt, name, Some(pane), Some(List::Room), |_| {
        List::Room.count()
    });
    assert_eq!(
        rt.elements().iter().any(|e| e.focused && e.caret.is_some()),
        caret,
        "unrelated commits did not move the keyboard",
    );
    let before = List::Room.count();
    rt.update(|s, _| sample_history(s, 1, 301));
    settle(&mut rt, 4);
    assert!(List::Room.count() > before);
    assert!(card_of(&rt, "post-301").is_some());
    rows.assert_list_kept();
    if caret {
        rows.assert_rows_kept();
    } else {
        rows.assert_kept();
    }
}

#[test]
fn kept_rows_room_without_a_caret() {
    measure_kept_room(false);
}

#[test]
fn kept_rows_room_with_a_caret() {
    measure_kept_room(true);
}

/// A room post's bare ask id and code-span ask id each open the ask dialog,
/// by the same link path a press elsewhere takes. An ask id the app does
/// not hold opens nothing, as a missing ask opens today.
#[test]
fn room_post_ask_id_links_open_the_ask_they_name() {
    use crate::screen_tests::click;
    use alfonso_core::wire::rooms::Happening;
    const BARE: &str = "ask_1234abcd4e7a3b05";
    const CODE: &str = "ask_0123456789abcdef";
    const MISSING: &str = "ask_0000000000000000";
    let mut rt = window_of((900., 700.));
    rt.update(|s, _| {
        crate::ask_scene(s, crate::AskScene::Plain);
        // The held asks take minted ids, as Prefrontal gives asks.
        let mut code = s.model.asks.last().expect("the sample ask").clone();
        s.model.asks.last_mut().expect("the sample ask").id = BARE.into();
        code.id = CODE.into();
        s.model.asks.push(code);
        s.close_dialog(crate::state::FIRST);
        crate::live_room_posts_readings(s);
        crate::pane_alone(s, Component::Room);
        sample_history(s, 1, 3);
        let read = s
            .sample_picked_room_feed()
            .read
            .as_mut()
            .unwrap()
            .as_mut()
            .unwrap();
        let Happening::Post { text, .. } = &mut read.events.last_mut().unwrap().what else {
            panic!("a post in the sample history");
        };
        *text = format!("See {BARE} for the map, and `{CODE}` for the notes.");
    });
    settle(&mut rt, 4);
    let pane = rt.state.room_posts_shown(crate::state::FIRST)[0];
    let opened = |rt: &rune::Runtime<App>| match &*rt.state.windows.first().dialog {
        Some(crate::dialog::Dialog::Ask(opened)) => Some(opened.id.clone()),
        _ => None,
    };
    // A press on an ask the app doesn't hold opens nothing.
    rt.update(move |s, tx| {
        let room = s.picked_room_id(crate::state::FIRST).unwrap().to_owned();
        open_link(s, pane, (&room, Default::default()), MISSING, tx);
    });
    settle(&mut rt, 3);
    assert_eq!(opened(&rt), None, "a missing ask opens nothing");
    // A press on each id opens the ask it names.
    for id in [BARE, CODE] {
        let rect = rt
            .elements()
            .into_iter()
            .filter(|e| {
                e.role == "link"
                    && e.visible[3] > 0.
                    && e.label.as_deref().is_some_and(|label| label.contains(id))
            })
            .map(|e| e.visible)
            .collect::<Vec<_>>();
        assert_eq!(rect.len(), 1, "the id {id} draws as one link");
        click(&mut rt, rect[0]);
        settle(&mut rt, 3);
        assert_eq!(opened(&rt).as_deref(), Some(id));
        rt.update(|s, _| s.close_dialog(crate::state::FIRST));
        settle(&mut rt, 3);
    }
    assert_eq!(opened(&rt), None);
    // A post naming no id stays as written.
    assert_eq!(
        rules::linked_text(
            "The northern trail is clear as far as the old overlook.",
            None,
            4
        ),
        "The northern trail is clear as far as the old overlook."
    );
}
