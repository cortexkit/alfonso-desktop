//! The pane a session's Chat is drawn in: what its menu offers, and what
//! becomes of it, and of a Stop held in it, when another window changes the
//! page the pane was taken from.

use alfonso_core::views::{Component, Node};

use super::super::isolation::listed_with_fonsos;
use super::super::rect_of;
use super::*;
use crate::chat::levels::Width;
use crate::screen_tests::menus;
use crate::source::quick_sessions::area::visit::Source;
use crate::source::quick_sessions::chats::stop::STOP;
use crate::source::quick_sessions::chats::{self, send};

/// A place on the header of the session's pane where no control stands.
fn header(rt: &Runtime<App>) -> [f32; 4] {
    let [x, y, _, _] = rect_of(rt, &sheet(rt)).unwrap();
    [x + 8., y + 12., 0., 0.]
}

/// The page's own zoom, layout and undo, which nothing here may touch.
fn page(s: &App) -> impl PartialEq + std::fmt::Debug + use<> {
    let zoom = s.zoom_of(FIRST);
    (
        s.page_of(FIRST).root.clone(),
        s.view_of(FIRST).root.clone(),
        (zoom.pane, zoom.group),
        s.windows.first().layout.on,
    )
}

#[test]
fn the_panes_menu_zooms_the_session_alone_and_copies_what_is_selected() {
    // The reply is an answer, whose words can be selected.
    let Chat { mut rig, a: _a, .. } = super::replies::opened_with(|page| {
        page["result"]["messages"][1]["replyMethod"] = json!("text");
    });
    until_drawn(&mut rig, Runner::ModelRunner.reply());
    let clipboard = rune::clipboard::memory();
    rig.rt.use_clipboard(&clipboard);
    let pane = super::pane(&rig.rt);
    let before = page(&rig.rt.state);
    assert!(
        element(&rig.rt, &format!("grip-{pane}")).is_none(),
        "a grip"
    );

    let at = header(&rig.rt);
    menus::secondary(&mut rig.rt, at);
    assert_eq!(menus::labels(&rig.rt), ["Zoom"]);
    menus::pick(&mut rig.rt, "Zoom");
    assert_eq!(visit(&rig.rt).zoomed(), Some(pane));
    assert_eq!(page(&rig.rt.state), before);
    let at = header(&rig.rt);
    menus::secondary(&mut rig.rt, at);
    assert_eq!(menus::labels(&rig.rt), [crate::holder::RESTORE]);
    menus::pick(&mut rig.rt, crate::holder::RESTORE);
    assert_eq!(visit(&rig.rt).zoomed(), None);
    assert_eq!(page(&rig.rt.state), before);

    // With words selected, by key first and then from the menu, which lets
    // go of the selection as every pane's does.
    let reply = menus::words(&rig.rt, Runner::ModelRunner.reply());
    let path = reply.path.clone();
    rig.rt.update(move |_, tx| tx.select_text(path, 4..10));
    settle(&mut rig.rt, 2);
    let chosen = rig.rt.selection().unwrap().text().to_owned();
    assert!(Runner::ModelRunner.reply().contains(&chosen) && !chosen.is_empty());
    rig.rt.key(KeyEvent {
        key: Key::Command('c'),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    });
    settle(&mut rig.rt, 2);
    assert_eq!(clipboard.content().unwrap().text(), chosen);
    clipboard.set_text("");
    // On a message, the message's own menu opens; the pane's is its header's.
    let at = header(&rig.rt);
    menus::secondary(&mut rig.rt, at);
    assert_eq!(menus::labels(&rig.rt), ["Copy", "Zoom"]);
    assert!(rig.rt.selection().is_none_or(|held| held.text().is_empty()));
    menus::pick(&mut rig.rt, "Copy");
    assert_eq!(clipboard.content().unwrap().text(), chosen);
    assert_eq!(page(&rig.rt.state), before);
}

/// Another window changes the page both show.
pub(in super::super) fn elsewhere(rig: &mut Rig, edit: impl Fn(&mut Node)) {
    rig.rt.update(|s, _| {
        if s.windows.id(Some("w2")).is_none() {
            s.open_test_window("w2");
        }
        let second = s.windows.id(Some("w2")).unwrap();
        let id = s.view_of(FIRST).id.clone();
        assert_eq!(s.view_of(second).id, id);
        s.edit_page(second, &id, false, |page| {
            page.edit_root(|root| edit(root));
            Some(())
        });
    });
}

/// Changes every pane of `node` with `change`.
fn each_pane(node: &mut Node, change: &impl Fn(&mut Node)) {
    match node {
        Node::Pane { .. } => change(node),
        Node::Split { children, .. } => {
            for child in children {
                each_pane(&mut child.node, change);
            }
        }
        Node::Group { root, .. } => each_pane(root, change),
    }
}

/// Puts a pane numbered anew in place of each one with a chat.
pub(in super::super) fn renew_chats(root: &mut Node) {
    each_pane(root, &|pane| {
        if let Node::Pane {
            id,
            component,
            tabs,
            ..
        } = pane
            && (component.is_chat() || tabs.iter().any(|tab| tab.is_chat()))
        {
            *id += 1_000;
        }
    });
}

/// Takes every chat out of the page, so the session's panes come from the
/// app's default page.
pub(in super::super) fn take_chats_out(root: &mut Node) {
    each_pane(root, &|pane| {
        if let Node::Pane {
            component, tabs, ..
        } = pane
            && (component.is_chat() || tabs.iter().any(|tab| tab.is_chat()))
        {
            (*component, *tabs) = (Component::Board, Vec::new());
        }
    });
}

/// The page's change shows in the page once the session is left, and until
/// then changes nothing of a session whose own pane it didn't touch.
#[test]
fn another_windows_resize_stays_and_leaves_the_session_be() {
    let (mut rig, a) = listed_with_fonsos();
    open(&mut rig, &a, "qs_a");
    let at = visit(&rig.rt).at();
    let before = rig.rt.state.page_of(FIRST).root.clone();
    elsewhere(&mut rig, |root| {
        let Node::Group { root, .. } = root else {
            panic!("the page is one group");
        };
        let Node::Split { children, .. } = &mut **root else {
            panic!("of several panes");
        };
        children[0].size = alfonso_core::views::Extent::Fr(77.);
    });
    let edited = rig.rt.state.page_of(FIRST).root.clone();
    assert_ne!(edited, before);
    rig.frames(3);
    assert_eq!(visit(&rig.rt).at(), at);
    back(&mut rig.rt);
    assert_eq!(rig.rt.state.view_of(FIRST).root, edited);
    assert_eq!(rig.rt.state.page_of(FIRST).root, edited);
}

/// A menu open over a pane that another window's edit replaced closes, and
/// what it would have done does nothing. A message on its way goes on.
#[test]
fn a_menu_over_a_pane_since_replaced_closes_and_the_message_goes_on() {
    let (mut rig, a) = listed_with_fonsos();
    let chat = open(&mut rig, &a, "qs_a");
    super::files::put_recorded_picture(&mut rig, &chat, Runner::ModelRunner);
    rig.frames(2);
    type_words(&mut rig.rt, &chat, "What's on this picture?");
    let (at, pane) = (visit(&rig.rt).at(), super::pane(&rig.rt));
    let spot = header(&rig.rt);
    menus::secondary(&mut rig.rt, spot);
    assert_eq!(menus::labels(&rig.rt), ["Zoom"]);
    a.take_captured();
    for step in [
        "06-upload-begin",
        "07-upload-chunk",
        "08-upload-finish",
        "09-send-picture",
    ] {
        a.script
            .queue_reply(Archive::ChatV2, &Runner::ModelRunner.sample(step));
    }
    super::sends::next_id(&mut rig, "quick-picture");
    settle_gate(&mut rig.rt);
    let pressed = chat.clone();
    rig.rt.update(move |s, tx| {
        let at = chats::at(s, FIRST, &pressed);
        assert!(send::press_send(s, &at, send::SEND, tx));
    });

    elsewhere(&mut rig, renew_chats);
    assert!(
        rig.rt.state.windows.first().menu.is_none(),
        "the menu stayed"
    );
    assert_ne!(visit(&rig.rt).at(), at);
    let now = super::pane(&rig.rt);
    assert_ne!(now, pane);
    rig.rt.update(|s, _| {
        for pane in [pane, now] {
            assert!(!area::toggle_zoom(s, FIRST, at, pane));
        }
    });
    assert_eq!(visit(&rig.rt).zoomed(), None);
    until_accepted(&mut rig, &chat, "the picture's message accepted");
    assert_eq!(writes(&a).len(), 4);
}

/// Another window takes the chat out of the page's group while Stop is held
/// in the session's pane, by pointer or by key. The panes come from the
/// app's default page now, so the pane Stop was pressed in is gone, and
/// neither it nor the one drawn in its place stops the turn. The showing of
/// the session goes on, with its width; its zoom was the old pane's. A fresh
/// hold stops the turn.
#[test]
fn a_stop_held_in_a_pane_since_replaced_stops_nothing_and_a_fresh_one_does() {
    for by_key in [false, true] {
        let (mut rig, a) = listed_with_fonsos();
        let chat = open(&mut rig, &a, "qs_a");
        running(&mut rig, &a, &chat, "run-quick");
        rig.until("Stop offered", |rig| element(&rig.rt, STOP).is_some());
        rig.rt.update(|s, _| {
            let visit = area::visit(s, FIRST).unwrap();
            let (at, pane) = (visit.at(), visit.chat_pane());
            assert!(matches!(visit.source(), Source::Group(_)));
            area::toggle_zoom(s, FIRST, at, pane);
            area::change(s, FIRST, |visit| {
                visit.width = Width::ALL[2];
                true
            });
        });
        // The zoom gives the pane the whole room, and Stop another place.
        rig.frames(2);
        a.take_captured();
        a.script
            .queue_reply(Archive::ChatV1, "model-runner-04-stop");
        super::sends::next_id(&mut rig, "quick-stop");
        in_front(&mut rig.rt);
        settle_gate(&mut rig.rt);
        let enter = KeyEvent {
            key: Key::Enter,
            mods: Mods::default(),
        };
        let middle = |rig: &Rig| {
            let [x, y, w, h] = rect_of(&rig.rt, STOP).expect("Stop drawn");
            (x + w / 2., y + h / 2.)
        };
        let from = middle(&rig);
        if by_key {
            super::super::focus(&mut rig.rt, STOP);
            rig.rt.key(enter.clone());
        } else {
            rig.rt.pointer_down(from.0, from.1);
        }
        for _ in 0..10 {
            rig.rt.frame(0.05);
        }
        let held = |rig: &Rig| chats::stop::progress(&rig.rt.state, FIRST, &chat);
        assert!(held(&rig).is_some(), "by key {by_key}: no hold began");
        let (serial, at) = (visit(&rig.rt).serial(), visit(&rig.rt).at());

        elsewhere(&mut rig, take_chats_out);
        for _ in 0..60 {
            rig.rt.frame(0.05);
        }
        assert!(held(&rig).is_none(), "by key {by_key}: the hold went on");
        if by_key {
            rig.rt.key_up(enter.clone());
        } else {
            rig.rt.pointer_up(from.0, from.1);
        }
        rig.settle();
        assert!(writes(&a).is_empty(), "by key {by_key}: the turn stopped");
        let visit = visit(&rig.rt);
        assert_eq!(visit.source(), Source::Default);
        assert_eq!(visit.serial(), serial);
        assert_ne!(visit.at(), at);
        assert_eq!((visit.zoomed(), visit.width), (None, Width::ALL[2]));

        settle_gate(&mut rig.rt);
        let from = middle(&rig);
        rig.rt.pointer_down(from.0, from.1);
        for _ in 0..40 {
            rig.rt.frame(0.05);
        }
        rig.rt.pointer_up(from.0, from.1);
        rig.until("a fresh hold stopped the turn", |rig| {
            chats::stop::asked(&rig.rt.state, &chat) == Some(&chats::stop::Asking::Done)
        });
        assert_eq!(writes(&a).len(), 1, "by key {by_key}");
    }
}
