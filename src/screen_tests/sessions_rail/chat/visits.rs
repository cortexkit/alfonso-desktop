//! What a window keeps of each showing of a session, and the ways out of
//! one: Back finds a session as it was left, a fresh showing starts clean,
//! and nothing of the page underneath changes meanwhile.

use super::super::entry::history_back;
use super::super::focused;
use super::super::isolation::listed_with_fonsos;
use super::*;
use crate::chat::levels::Width;
use crate::holder::pane_key;
use crate::source::quick_sessions::area::Showing;
use crate::source::quick_sessions::chats::{self, send};

/// Studio's two sessions listed, neither shown.
fn two() -> (Rig, Arc<Recorder>) {
    let (mut rig, a) = listed(Runner::ModelRunner);
    also_listed(&mut rig, &a, 1, second_row());
    (rig, a)
}

/// Widens the shown Chat's column and zooms its pane, as the person can.
fn arrange(rig: &mut Rig) {
    rig.rt.update(|s, _| {
        let visit = area::visit(s, FIRST).unwrap();
        let (at, pane) = (visit.at(), visit.chat_pane());
        assert!(area::toggle_zoom(s, FIRST, at, pane));
        area::change(s, FIRST, |visit| {
            visit.width = Width::ALL[2];
            true
        });
    });
    rig.frames(2);
}

/// Whether the shown visit has its Chat's column widened and its pane
/// zoomed, as [`arrange`] leaves them. A fresh one has neither.
fn arranged(rig: &Rig) -> bool {
    let visit = visit(&rig.rt);
    let zoomed = visit.zoomed() == Some(visit.chat_pane());
    assert_eq!(
        zoomed,
        visit.width == Width::ALL[2],
        "one without the other"
    );
    assert!(zoomed || (visit.zoomed().is_none() && visit.width == Width::default()));
    zoomed
}

/// Whether the keyboard is in window 1's message box over `chat`.
fn typing(rig: &Rig, chat: &QuickChatKey) -> bool {
    let field = field(&rig.rt, chat);
    let mut inside = false;
    let elements = rig.rt.elements();
    for e in elements.iter().filter(|e| e.focused) {
        inside |= e.path.contains(&field);
    }
    inside
}

/// Back, to a session whose chat the recordings answer again.
fn back_to(rig: &mut Rig, a: &Recorder, chat: &QuickChatKey) {
    queue_chat(a, Runner::ModelRunner, Archive::ChatV2);
    back(&mut rig.rt);
    assert_eq!(shown(rig).as_ref(), Some(chat));
    until_followed(rig, chat);
}

#[test]
fn back_finds_a_session_as_it_was_left_and_a_fresh_showing_starts_clean() {
    let (mut rig, a) = two();
    let first = open(&mut rig, &a, "qs_a");
    let serial = visit(&rig.rt).serial();
    arrange(&mut rig);
    type_words(&mut rig.rt, &first, "to the first");

    let second = open(&mut rig, &a, "qs_b");
    assert_ne!(first, second);
    assert_ne!(visit(&rig.rt).serial(), serial);
    assert!(!arranged(&rig), "the second session took the first's");
    type_words(&mut rig.rt, &second, "to the second");

    // Back: the first, as it was left, with its own words and the keyboard
    // in its message box again.
    back_to(&mut rig, &a, &first);
    assert_eq!(visit(&rig.rt).serial(), serial);
    assert!(arranged(&rig));
    assert_eq!(box_words(&rig, &first).as_deref(), Some("to the first"));
    assert_eq!(box_words(&rig, &second).as_deref(), Some("to the second"));
    assert!(typing(&rig, &first));

    // Left from the chat itself, the keyboard comes back to the chat.
    let pane = sheet(&rig.rt);
    super::super::focus(&mut rig.rt, &pane);
    open(&mut rig, &a, "qs_b");
    back_to(&mut rig, &a, &first);
    assert_eq!(focused(&rig.rt), Some(pane));

    // The first again from the list, over the second: a showing of its own,
    // which starts clean though the same session waits behind it.
    let field = field(&rig.rt, &first);
    super::super::focus(&mut rig.rt, &field);
    open(&mut rig, &a, "qs_b");
    assert_eq!(open(&mut rig, &a, "qs_a"), first);
    assert!(!typing(&rig, &first), "it took the keyboard");
    let fresh = visit(&rig.rt).serial();
    assert_ne!(fresh, serial);
    assert!(!arranged(&rig));
    assert_eq!(box_words(&rig, &first).as_deref(), Some("to the first"));
    back_to(&mut rig, &a, &second);
    assert!(!arranged(&rig));
    back_to(&mut rig, &a, &first);
    assert_eq!(visit(&rig.rt).serial(), serial);
    assert!(arranged(&rig));
}

#[test]
fn choosing_the_session_shown_keeps_it_as_it_is() {
    let (mut rig, a) = two();
    open(&mut rig, &a, "qs_a");
    arrange(&mut rig);
    let (serial, at) = (visit(&rig.rt).serial(), visit(&rig.rt).at());
    click_row(&mut rig.rt, A, "qs_a");
    rig.frames(3);
    assert_eq!((visit(&rig.rt).serial(), visit(&rig.rt).at()), (serial, at));
    assert!(arranged(&rig));
    back(&mut rig.rt);
    assert_eq!(shown(&rig), None, "a step for the same session was kept");
}

#[test]
fn another_page_drops_the_sessions_showing_and_every_step_before_it() {
    let (mut rig, a) = two();
    open(&mut rig, &a, "qs_b");
    open(&mut rig, &a, "qs_a");
    arrange(&mut rig);
    let page = rig.rt.state.view_of(FIRST).id.clone();
    rig.rt.update(|s, tx| s.open_view("Fleet", tx));
    settle(&mut rig.rt, 3);
    assert_eq!(shown(&rig), None);
    rig.rt.update(|s, tx| s.open_view(&page, tx));
    settle(&mut rig.rt, 3);
    assert_eq!(shown(&rig), None, "coming back to the page");
    open(&mut rig, &a, "qs_a");
    assert!(!arranged(&rig));
    back(&mut rig.rt);
    assert_eq!(shown(&rig), None, "a step from before the other page");
}

/// Everything of window 1's page a session over it could disturb.
fn page(s: &App) -> impl PartialEq + std::fmt::Debug + use<> {
    let window = s.windows.first();
    let zoom = s.zoom_of(FIRST);
    (
        window.pages.shown.clone(),
        (*window.focus).clone(),
        window.pages.last_group.clone(),
        s.view_of(FIRST).root.clone(),
        s.page_of(FIRST).root.clone(),
        (zoom.pane, zoom.group),
    )
}

/// From a pane of the page, a form, then a session over it: Back goes
/// through each of them, and the page is as it was, with the keyboard in the
/// pane it was in. While the session has the keyboard, in its pane or its
/// message box, the page is told of neither.
#[test]
fn back_passes_the_form_and_shows_the_page_exactly_as_it_was() {
    let (mut rig, a) = listed_with_fonsos();
    let pane = pane_key(rig.rt.state.shown_panes(FIRST)[1].0);
    super::super::focus(&mut rig.rt, &pane);
    let before = page(&rig.rt.state);
    rig.rt.update(crate::rail::quick_area::start);
    settle(&mut rig.rt, 3);
    let Some(Showing::Form(form)) = area::showing(&rig.rt.state, FIRST) else {
        panic!("no form");
    };

    let chat = open(&mut rig, &a, "qs_a");
    let sheet = sheet(&rig.rt);
    super::super::focus(&mut rig.rt, &sheet);
    assert_eq!(visit(&rig.rt).focused(), Some(super::pane(&rig.rt)));
    assert_eq!(*rig.rt.state.windows.first().focused_pane, None);
    assert_eq!(page(&rig.rt.state), before);
    type_words(&mut rig.rt, &chat, "hello");
    assert_eq!(*rig.rt.state.windows.first().focused_pane, None);
    assert_eq!(page(&rig.rt.state), before);

    back(&mut rig.rt);
    assert_eq!(
        area::showing(&rig.rt.state, FIRST),
        Some(Showing::Form(form))
    );
    history_back(&mut rig.rt);
    settle(&mut rig.rt, 3);
    assert_eq!(area::showing(&rig.rt.state, FIRST), None);
    assert_eq!(page(&rig.rt.state), before);
    assert_eq!(focused(&rig.rt), Some(pane));
}

/// The window's Forward key, as each system has it.
fn history_forward(rt: &mut Runtime<App>) {
    let mac = cfg!(target_os = "macos");
    rt.key(KeyEvent {
        key: if mac { Key::Command(']') } else { Key::Right },
        mods: Mods {
            cmd: mac,
            logo: mac,
            alt: !mac,
            ..Mods::default()
        },
    });
    settle(rt, 3);
}

/// There is nothing forward of a session, though the page under it has a
/// step forward of its own.
#[test]
fn forward_does_nothing_over_a_session() {
    let (mut rig, a) = listed(Runner::ModelRunner);
    let page = rig.rt.state.view_of(FIRST).id.clone();
    rig.rt.update(|s, tx| s.open_view("Fleet", tx));
    rig.rt.update(|s, tx| s.go(false, tx));
    settle(&mut rig.rt, 3);
    assert_eq!(rig.rt.state.view_of(FIRST).id, page);
    let chat = open(&mut rig, &a, "qs_a");
    let at = visit(&rig.rt).at();
    for in_box in [true, false] {
        if in_box {
            type_words(&mut rig.rt, &chat, "words");
        } else {
            rig.rt.update(|_, tx| tx.blur());
            settle(&mut rig.rt, 2);
        }
        history_forward(&mut rig.rt);
        assert_eq!(visit(&rig.rt).at(), at, "in the box: {in_box}");
        assert_eq!(rig.rt.state.view_of(FIRST).id, page);
    }
}

/// Escape leaves the message box for the chat, and from there nothing: the
/// session stays, and so does a message whose picture is still going up.
#[test]
fn escape_twice_from_the_message_box_leaves_the_session_and_its_message_be() {
    let Chat {
        mut rig, a, chat, ..
    } = opened(Runner::ModelRunner, Archive::ChatV2);
    super::files::put_recorded_picture(&mut rig, &chat, Runner::ModelRunner);
    rig.frames(2);
    type_words(&mut rig.rt, &chat, "What's on this picture?");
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
    for escape in ["the message box", "the chat"] {
        rig.rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        rig.frames(1);
        assert_eq!(shown(&rig).as_ref(), Some(&chat), "Escape from {escape}");
    }
    assert_eq!(focused(&rig.rt), Some(sheet(&rig.rt)));
    until_accepted(&mut rig, &chat, "the picture's message accepted");
    assert_eq!(writes(&a).len(), 4);
}

/// A window at rest on a session draws nothing: neither its pane, its header
/// nor its message box asks for another frame. While the window is live, the
/// next thing due is the model's clock, once a minute, and when it moves the
/// session's computer is asked for nothing.
#[test]
fn a_session_at_rest_draws_no_frame_and_asks_its_computer_for_nothing() {
    let Chat { mut rig, a, .. } = opened(Runner::ModelRunner, Archive::ChatV2);
    rig.rt.pointer_leave();
    rig.rt.update(|_, tx| tx.blur());
    rig.settle();
    let sent = a.script.sent();
    a.take_captured();
    rig.rt.update(|s, _| {
        s.model.now += 60_000;
        s.wake_for_poll();
    });
    rig.settle();
    assert_eq!(chat_requests(&a), Vec::<String>::new());
    assert_eq!(a.script.sent(), sent, "its list was read again");

    draws_no_frame(&mut rig);
}
