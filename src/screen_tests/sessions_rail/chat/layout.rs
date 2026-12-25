//! The panes a quick session is drawn in beside its Chat: their tabs, their
//! dividers and their zoom, which are the visit's own and come back with
//! Back, the header that names the session, and how a context map leads to a
//! message in the Chat of its own window.

use alfonso_core::chat_levels::{Detail, Level, Width};
use alfonso_core::views::{Component, Extent, Node, column, row};

use super::super::isolation::listed_with_fonsos;
use super::super::{focus, focused, rect_of};
use super::panes::elsewhere;
use super::readers::{REPLY, arrange, beside, every_reader, pane_of, serve};
use super::*;
use crate::chat::quick::{self, IDENTITY, MORE};
use crate::holder::pane_key;
use crate::views::NodeView as _;

/// The page under the session, which nothing done to the session's panes may
/// touch: its tree, as every window has it and as this one shows it, its
/// zoom, and whether it can undo.
fn page(s: &App) -> impl PartialEq + std::fmt::Debug + use<> {
    let zoom = s.zoom_of(FIRST);
    (
        s.page_of(FIRST).root.clone(),
        s.view_of(FIRST).root.clone(),
        (zoom.pane, zoom.group),
        s.windows.first().pages.gap_drag.is_some(),
    )
}

fn key(rig: &mut Rig, key: Key) {
    rig.rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rig.frames(3);
}

/// The sizes of the children of the visit's split at `path`.
fn sizes(rig: &Rig, path: &str) -> Vec<Extent> {
    let (_, children) = visit(&rig.rt).tree().split_at(path).expect("a split");
    children.iter().map(|child| child.size).collect()
}

/// The middle of the divider after child `at` of the split at `path`.
fn divider(rig: &Rig, path: &str, at: usize) -> (f32, f32) {
    let [x, y, w, h] = rect_of(&rig.rt, &format!("gap-{path}-{at}")).expect("a divider");
    (x + w / 2., y + h / 2.)
}

fn width_of(rig: &Rig, pane: u64) -> f32 {
    rect_of(&rig.rt, &pane_key(pane)).unwrap()[2]
}

#[test]
fn tabs_and_dividers_are_the_visits_own_and_come_back_with_back() {
    let (mut rig, a) = listed_with_fonsos();
    also_listed(&mut rig, &a, 1, second_row());
    arrange(&mut rig, every_reader());
    serve(&a);
    let before = page(&rig.rt.state);
    let first = open(&mut rig, &a, "qs_a");
    rig.frames(3);
    let tabs = pane_of(&rig.rt, Component::ContextMap);
    assert_eq!(tabs, pane(&rig.rt));

    // `t` on the pane itself, and then a press on a tab.
    focus(&mut rig.rt, &pane_key(tabs));
    key(&mut rig, Key::Text("t".into()));
    assert!(visit(&rig.rt).shows(tabs, Component::ContextMap));
    assert_eq!(focused(&rig.rt), Some(pane_key(tabs)));
    click_key(&mut rig.rt, &format!("tab-{tabs}-chat"));
    assert!(visit(&rig.rt).shows(tabs, Component::Chat));
    click_key(&mut rig.rt, &format!("tab-{tabs}-context map"));
    assert!(visit(&rig.rt).shows(tabs, Component::ContextMap));
    assert_eq!(page(&rig.rt.state), before);

    // A divider dragged: the panes take the room, under the visit's own
    // places and not the page's, which has a split at the same path.
    let from = divider(&rig, "v", 0);
    let wide = width_of(&rig, tabs);
    rig.rt.pointer_move(from.0, from.1);
    rig.rt.pointer_down(from.0, from.1);
    rig.rt.pointer_move(from.0 - 120., from.1);
    rig.frames(2);
    let space = visit(&rig.rt).space();
    let window = rig.rt.state.windows.first();
    assert!(window.split_rects.contains_key(&(Some(space), "v".into())));
    assert!(matches!(&*window.gap_hover, Some(((Some(own), _), 0)) if *own == space));
    assert!((wide - width_of(&rig, tabs) - 120.).abs() < 1.5);
    rig.rt.pointer_up(from.0 - 120., from.1);
    rig.frames(3);
    let dragged = sizes(&rig, "v");
    assert!((wide - width_of(&rig, tabs) - 120.).abs() < 1.5);
    assert_eq!(page(&rig.rt.state), before);

    let (at, breakdown) = {
        let visit = visit(&rig.rt);
        (visit.at(), pane_of(&rig.rt, Component::Breakdown))
    };
    rig.rt.update(|s, _| {
        assert!(area::toggle_zoom(s, FIRST, at, breakdown));
    });
    rig.frames(3);
    open(&mut rig, &a, "qs_b");
    rig.frames(3);
    let other = visit(&rig.rt);
    assert_eq!(other.zoomed(), None);
    assert_eq!(sizes(&rig, "v"), [Extent::Fr(2.), Extent::Fr(1.)]);
    assert!(other.shows(other.chat_pane(), Component::Chat));

    queue_chat(&a, Runner::ModelRunner, Archive::ChatV2);
    back(&mut rig.rt);
    rig.frames(3);
    assert_eq!(shown(&rig), Some(first));
    assert_eq!(visit(&rig.rt).zoomed(), Some(breakdown));
    rig.rt.update(|s, _| {
        let at = area::visit(s, FIRST).unwrap().at();
        assert!(area::toggle_zoom(s, FIRST, at, breakdown));
    });
    rig.frames(3);
    assert!(visit(&rig.rt).shows(tabs, Component::ContextMap));
    assert_eq!(sizes(&rig, "v"), dragged);
    back(&mut rig.rt);
    assert_eq!(shown(&rig), None);
    assert_eq!(page(&rig.rt.state), before);
    let window = rig.rt.state.windows.first();
    assert!(window.split_rects.keys().all(|(space, _)| space.is_none()));
}

/// Back puts each pane where it was scrolled to: a list at the row it stood
/// at, and a pane that scrolls whole as far down as it was.
#[test]
fn back_finds_every_pane_scrolled_where_it_was() {
    let (mut rig, a) = listed_with_fonsos();
    also_listed(&mut rig, &a, 1, second_row());
    arrange(
        &mut rig,
        row(vec![
            (Node::pane(43, Component::StepLog), Extent::Fr(1.)),
            (
                column(vec![
                    (Node::pane(40, Component::Chat), Extent::Fr(1.)),
                    (Node::pane(42, Component::Breakdown), Extent::Px(160.)),
                ]),
                Extent::Fr(1.),
            ),
        ]),
    );
    serve(&a);
    queue_chat_with(&a, Runner::ModelRunner, Archive::ChatV2, long);
    click_row(&mut rig.rt, A, "qs_a");
    let first = shown(&rig).unwrap();
    until_drawn(&mut rig, "Reasoning");
    rig.until("the steps drawn", |rig| {
        let log = pane_of(&rig.rt, Component::StepLog);
        element(&rig.rt, &format!("step-log-head-{log}-m37")).is_some()
    });
    rig.frames(3);
    let wheel = |rig: &mut Rig, key: String, by: f32| {
        let [x, y, w, h] = rect_of(&rig.rt, &key).unwrap();
        rig.rt.wheel(x + w / 2., y + h / 2., by);
        rig.frames(4);
    };
    let (log, breakdown) = (
        pane_of(&rig.rt, Component::StepLog),
        pane_of(&rig.rt, Component::Breakdown),
    );
    wheel(&mut rig, format!("step-log-{log}-quick"), 400.);
    wheel(&mut rig, format!("breakdown-scroll-{breakdown}"), -45.);
    let places = |rig: &Rig| {
        let top = |key: String| rect_of(&rig.rt, &key).map(|rect| rect[1].round());
        (
            top(format!("step-log-head-{log}-m15")),
            top(format!("breakdown-legend-{breakdown}-1")),
        )
    };
    let before = places(&rig);
    assert!(before.0.is_some() && before.1.is_some(), "{before:?}");

    open(&mut rig, &a, "qs_b");
    rig.frames(3);
    queue_chat_with(&a, Runner::ModelRunner, Archive::ChatV2, long);
    super::super::entry::history_back(&mut rig.rt);
    rig.frames(5);
    assert_eq!(shown(&rig), Some(first));
    assert_eq!(places(&rig), before);
}

/// Another window's edit of what the session doesn't show, or of the Chat's
/// level on the page, leaves a drag going. One that gives the session other
/// panes, or the dragged split other sizes, ends it with no effect.
#[test]
fn a_drag_goes_on_until_the_sessions_own_panes_change() {
    let Chat { mut rig, .. } = beside(every_reader(), |_| {});
    let chat = pane(&rig.rt);
    let from = divider(&rig, "v", 0);
    let wide = width_of(&rig, chat);
    rig.rt.pointer_move(from.0, from.1);
    rig.rt.pointer_down(from.0, from.1);
    rig.rt.pointer_move(from.0 - 40., from.1);
    rig.frames(2);
    let at = visit(&rig.rt).at();
    elsewhere(&mut rig, |root| {
        assert!(root.set_chat_detail(
            40,
            Detail {
                level: Some(Level::Everything),
                width: Width::default(),
            }
        ));
    });
    rig.rt.update(|s, _| {
        let w2 = s.windows.id(Some("w2")).unwrap();
        let id = s.view_of(w2).id.clone();
        let agent = s.model.agents[1].id.clone();
        s.edit_page(w2, &id, true, |page| {
            let group = page.root.groups()[0].0;
            page.add_group(group, &agent, alfonso_core::views::Axis::Row)
        });
    });
    rig.frames(2);
    assert_eq!(visit(&rig.rt).at(), at, "the session's panes changed");
    rig.rt.pointer_move(from.0 - 100., from.1);
    rig.frames(2);
    assert!((wide - width_of(&rig, chat) - 100.).abs() < 1.5);

    // Now the very split is given other sizes on the page.
    elsewhere(&mut rig, |root| {
        let Node::Split { children, .. } = root else {
            panic!("two groups");
        };
        let Node::Group { root, .. } = &mut children[0].node else {
            panic!("the first group");
        };
        let Node::Split { children, .. } = &mut **root else {
            panic!("its panes");
        };
        children[0].size = Extent::Fr(3.);
    });
    rig.frames(2);
    assert_ne!(visit(&rig.rt).at(), at);
    assert_eq!(visit(&rig.rt).held_gap(), None);
    assert_eq!(sizes(&rig, "v")[0], Extent::Fr(3.));
    rig.rt.pointer_move(from.0 - 200., from.1);
    rig.rt.pointer_up(from.0 - 200., from.1);
    rig.frames(2);
    assert_eq!(sizes(&rig, "v"), [Extent::Fr(3.), Extent::Fr(1.)]);
}

/// The quick panes are laid out, dragged and moved between with the least
/// sizes they are drawn at, which leave room for the header a session's pane
/// must have. The page keeps its own, and so does the window's least size.
#[test]
fn every_measure_of_the_sessions_panes_leaves_their_headers_room() {
    let body = column(vec![
        (
            super::readers::tabbed(41, &[Component::Context, Component::Breakdown]),
            Extent::Px(48.),
        ),
        (Node::pane(40, Component::Chat), Extent::Fr(1.)),
    ]);
    let (mut rig, a) = listed_with_fonsos();
    arrange(&mut rig, body);
    serve(&a);
    let path = "v.g";
    let page_least = rig.rt.state.least_lengths(FIRST, path);
    open(&mut rig, &a, "qs_a");
    rig.frames(3);
    let context = pane_of(&rig.rt, Component::Context);
    let least = rig.rt.state.least_lengths(FIRST, "v");
    assert!(least[0] > page_least[0], "{least:?}, {page_least:?}");
    let places = rig.rt.state.layout_places(FIRST);
    let drawn = rect_of(&rig.rt, &format!("pane-inset-{context}")).unwrap();
    assert!((places.splits["v"][0] - drawn[3]).abs() < 0.5);
    assert!((places.panes[&context].0[3] - least[0]).abs() < 0.5);
    back(&mut rig.rt);
    assert_eq!(rig.rt.state.least_lengths(FIRST, path), page_least);
}

/// The session's name and actions stand in the header of the pane that has
/// its Chat, whichever tab shows, and of the one pane zoomed to. A zoomed
/// pane with room for one row alone still has its header.
#[test]
fn the_pane_that_stands_for_the_session_names_it() {
    let Chat { mut rig, .. } = beside(every_reader(), |_| {});
    let named_in = |rig: &Rig| {
        let inside = |key: &str| {
            let element = element(&rig.rt, key).unwrap_or_else(|| panic!("{key} not drawn"));
            let visit = visit(&rig.rt);
            visit
                .panes()
                .find(|pane| element.path.contains(&format!("/{}/", pane_key(*pane))))
                .unwrap()
        };
        assert_eq!(inside(IDENTITY), inside(MORE));
        inside(IDENTITY)
    };
    let chat = pane(&rig.rt);
    assert_eq!(named_in(&rig), chat);
    click_key(&mut rig.rt, &format!("tab-{chat}-context map"));
    assert_eq!(named_in(&rig), chat);
    for component in [Component::Breakdown, Component::StepLog, Component::Context] {
        let other = pane_of(&rig.rt, component);
        let zoom = |rig: &mut Rig| {
            rig.rt.update(move |s, _| {
                let at = area::visit(s, FIRST).unwrap().at();
                assert!(area::toggle_zoom(s, FIRST, at, other));
            });
            rig.frames(3);
        };
        zoom(&mut rig);
        assert_eq!(named_in(&rig), other, "{component:?}");
        zoom(&mut rig);
        assert_eq!(named_in(&rig), chat);
    }
}

#[test]
fn a_zoomed_strip_draws_with_its_header() {
    let (mut rig, a) = {
        let mut rig = connected((1280., 150.));
        let a = rig.pair("fa", A);
        a.script.set_rows(vec![row_of(
            Runner::ModelRunner.receipt(),
            A,
            "Studio",
            "qs_a",
        )]);
        rig.until("Studio's row listed", |rig| rig.rows(1, A) == ["qs_a"]);
        rig.ready_paired(A, &a);
        (rig, a)
    };
    arrange(&mut rig, every_reader());
    serve(&a);
    queue_chat(&a, Runner::ModelRunner, Archive::ChatV2);
    rig.rt.update(|s, _| {
        assert!(area::open_chat(s, FIRST, &row_key(A, "qs_a")));
    });
    rig.frames(3);
    let context = pane_of(&rig.rt, Component::Context);
    rig.rt.update(move |s, _| {
        let at = area::visit(s, FIRST).unwrap().at();
        assert!(area::toggle_zoom(s, FIRST, at, context));
    });
    rig.frames(3);
    rig.until("the context read", |rig| drawn_text(&rig.rt, "/ 99k"));
    let [_, _, _, high] = rect_of(&rig.rt, &pane_key(context)).unwrap();
    assert!(high < 84., "the pane is {high} high, no strip");
    assert!(element(&rig.rt, IDENTITY).is_some());
    assert!(element(&rig.rt, &format!("context-live-strip-{context}")).is_none());
    assert!(element(&rig.rt, &format!("context-live-scroll-{context}")).is_some());
}

/// A page of `count` messages, the person's and the session's in turn, each
/// long enough that few show at once.
fn long(page: &mut Value) {
    let rows = page["result"]["messages"].as_array().unwrap().clone();
    let messages = (0..40).map(|at| {
        let mut row = rows[at % 2].clone();
        row["ordinal"] = (at + 1).into();
        row["messageId"] = match at {
            38 => "g4a77f6d497a3e1d1.5".into(),
            39 => REPLY.into(),
            at => format!("m{at}").into(),
        };
        row["parts"][0]["text"] = format!("{at} {}", "words ".repeat(80)).into();
        row
    });
    page["result"]["messages"] = messages.collect();
}

/// The Chat and the map in panes of their own.
fn beside_a_map() -> Node {
    row(vec![
        (Node::pane(40, Component::Chat), Extent::Fr(1.)),
        (Node::pane(44, Component::ContextMap), Extent::Fr(1.)),
    ])
}

/// The key of the row of window 1's Chat that has message `id`.
fn row_of_message(rig: &Rig, id: &str) -> Option<String> {
    let pane = pane(&rig.rt);
    let chat = &visit(&rig.rt).shown.chat;
    let subject = crate::chat::subject::Subject::quick(chat);
    let reader = rig.rt.state.chat_of(FIRST, pane, &subject)?;
    Some(reader.row_for(id)?.to_owned())
}

/// How far the row of message `id` stands below the top of the Chat's rows,
/// while it is drawn.
fn below_top(rig: &Rig, id: &str) -> Option<f32> {
    let row = row_of_message(rig, id)?;
    let list = rect_of(&rig.rt, &rows(&rig.rt)).unwrap();
    let under = format!("rows-{}/{row}", pane(&rig.rt));
    let drawn = rig
        .rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.path.contains(&under))?;
    Some(drawn.rect[1] - list[1])
}

#[test]
fn a_map_leads_to_the_message_drawn_and_ends_its_own_zoom() {
    let Chat { mut rig, .. } = beside(beside_a_map(), long);
    let map = pane_of(&rig.rt, Component::ContextMap);
    rig.until("the map drawn", |rig| {
        element(&rig.rt, &format!("context-map-{map}")).is_some()
    });
    let before = page(&rig.rt.state);
    for by_key in [false, true] {
        rig.rt.update(move |s, _| {
            let at = area::visit(s, FIRST).unwrap().at();
            assert!(area::toggle_zoom(s, FIRST, at, map));
        });
        rig.frames(3);
        let target = if by_key { "m4" } else { "m3" };
        let boxed = rig
            .rt
            .elements()
            .into_iter()
            .find(|e| {
                !e.exiting
                    && e.key.as_deref().is_some_and(|key| {
                        key.starts_with(&format!("context-map-box-{map}-"))
                            && key.ends_with(&format!("-{target}"))
                    })
            })
            .expect("a box for the message");
        if by_key {
            let index = boxed
                .key
                .unwrap()
                .split('-')
                .nth(4)
                .unwrap()
                .parse()
                .unwrap();
            focus(&mut rig.rt, &pane_key(map));
            rig.rt
                .update(move |s, _| crate::panes::context_map::pick_for_test(s, map, index));
            key(&mut rig, Key::Enter);
        } else {
            crate::screen_tests::click(&mut rig.rt, boxed.rect);
        }
        rig.frames(5);
        assert_eq!(visit(&rig.rt).zoomed(), None, "by key {by_key}");
        let below = below_top(&rig, target).expect("the message drawn");
        assert!((-4. ..60.).contains(&below), "by key {by_key}: {below}");
    }
    assert_eq!(page(&rig.rt.state), before);
}

/// The same session in two windows: a message in work folded away opens that
/// work in the window that asked, and the other keeps its folds, its panes
/// and its zoom. One the chat's level hides is stood for by the row its turn
/// ends in. One the chat no longer holds only brings the Chat into sight. The
/// session's level stays throughout.
#[test]
fn a_reveal_changes_the_one_window_and_never_the_level() {
    fn worked(page: &mut Value) {
        long(page);
        let rows = page["result"]["messages"].as_array_mut().unwrap();
        // A turn of the person's words, two calls and the answer, and one of
        // a call with what it gave back in a message of its own.
        for at in [3, 4, 13] {
            rows[at]["role"] = "assistant".into();
            rows[at].as_object_mut().unwrap().remove("sentBy");
            rows[at]["parts"] = json!([{
                "type": "tool", "partIndex": 0, "partKey": "0", "tool": "bash",
                "callId": format!("c{at}"), "arguments": "{}", "status": "completed",
            }]);
        }
        rows[14]["role"] = "tool".into();
        rows[14].as_object_mut().unwrap().remove("sentBy");
        rows[14]["parts"] = json!([]);
        rows[14]["text"] = "".into();
        for row in rows.iter_mut().filter(|row| row["role"] == "assistant") {
            row["replyMethod"] = "text".into();
        }
    }
    let Chat { mut rig, chat, .. } = beside(
        row(vec![
            (Node::pane(40, Component::Chat), Extent::Fr(1.)),
            (Node::pane(42, Component::Breakdown), Extent::Fr(1.)),
        ]),
        worked,
    );
    let level = |rig: &Rig| rig.host().chats.level_of(&chat);
    let set = |rig: &mut Rig, level: Level| {
        let chat = chat.clone();
        rig.rt.update(move |s, _| {
            crate::source::quick_sessions::chats::set_level(s, FIRST, &chat, level);
        });
        rig.frames(3);
    };
    rig.rt.update(|s, _| {
        s.open_test_window("w2");
        let w2 = s.windows.id(Some("w2")).unwrap();
        assert!(area::open_chat(s, w2, &row_key(A, "qs_a")));
        let visit = area::visit(s, w2).unwrap();
        let (at, chat) = (visit.at(), visit.chat_pane());
        assert!(area::toggle_zoom(s, w2, at, chat));
    });
    rig.frames(3);
    let subject = crate::chat::subject::Subject::quick(&chat).key().to_owned();
    let other = |rig: &Rig| {
        let s = &rig.rt.state;
        let visit = area::visit(s, Some("w2")).unwrap();
        let reader = s.chat_reader(Some("w2"), visit.chat_pane(), &subject);
        (
            visit.zoomed(),
            visit.tree().clone(),
            reader.map(|reader| reader.fold_choices().len()),
        )
    };
    let reveal = |rig: &mut Rig, message: &'static str| {
        rig.rt.update(move |s, tx| {
            let visit = area::visit(s, FIRST).unwrap();
            let (at, from) = (visit.at(), visit.panes().last().unwrap());
            assert!(quick::reveal(s, at, from, message, tx));
        });
        rig.frames(5);
    };

    set(&mut rig, Level::Work);
    let quiet = other(&rig);
    let folded = |rig: &Rig| {
        let pane = pane(&rig.rt);
        let reader = rig.rt.state.chat_reader(FIRST, pane, &subject).unwrap();
        reader.fold_choices().len()
    };
    assert_eq!(folded(&rig), 0);
    reveal(&mut rig, "m3");
    assert_eq!(folded(&rig), 1, "the work stayed folded");
    let below = below_top(&rig, "m3").expect("the call's own row");
    assert!((-4. ..60.).contains(&below), "{below}");
    assert_eq!(other(&rig), quiet);
    assert_eq!(level(&rig), Level::Work);

    reveal(&mut rig, "m14");
    assert_eq!(folded(&rig), 2, "the call stayed folded");
    let below = below_top(&rig, "m13").expect("the row of the call it answers");
    assert!((-4. ..60.).contains(&below), "{below}");

    set(&mut rig, Level::Conversation);
    assert!(row_of_message(&rig, "m3").is_none(), "the level shows it");
    reveal(&mut rig, "m3");
    let below = below_top(&rig, "m5").expect("the turn's answer");
    assert!((-4. ..60.).contains(&below), "{below}");
    assert_eq!(level(&rig), Level::Conversation);

    let breakdown = pane_of(&rig.rt, Component::Breakdown);
    rig.rt.update(move |s, _| {
        let at = area::visit(s, FIRST).unwrap().at();
        assert!(area::toggle_zoom(s, FIRST, at, breakdown));
    });
    rig.frames(3);
    reveal(&mut rig, "long-gone");
    assert_eq!(visit(&rig.rt).zoomed(), None);
    assert!(row_of_message(&rig, "long-gone").is_none());
    assert_eq!(other(&rig), quiet);
}

/// A map's box for one message is a control of its own: a press begun on it
/// doesn't act on the message that takes its place, and one kept from other
/// panes does nothing.
#[test]
fn a_control_made_for_other_panes_reveals_nothing() {
    let Chat { mut rig, .. } = beside(beside_a_map(), long);
    let map = pane_of(&rig.rt, Component::ContextMap);
    let at = visit(&rig.rt).at();
    elsewhere(&mut rig, |root| {
        let Node::Group { root, .. } = root else {
            panic!("the page is one group");
        };
        let Node::Split { children, .. } = &mut **root else {
            panic!("two panes");
        };
        children[1].size = Extent::Fr(3.);
    });
    rig.frames(2);
    assert_ne!(visit(&rig.rt).at(), at);
    rig.rt.update(move |s, tx| {
        assert!(!quick::reveal(s, at, map, "m3", tx));
    });
}
