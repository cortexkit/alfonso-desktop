//! The window's keys over a session's chat: the ones that arrange a page or
//! step through its panes do nothing to the page underneath, the ones that go
//! somewhere leave the session first, and letters typed in the message box
//! stay in it.

use alfonso_core::menus::PaneAction;
use alfonso_core::views::PageAction;

use super::*;
use crate::holder::pane_key;
use crate::views::Reach;

/// All of a window's page that its layout keys change.
#[derive(Debug, PartialEq)]
struct Page {
    shared: crate::views::Node,
    shown: crate::views::Node,
    zoom: (Option<u64>, Option<u64>),
    layout: bool,
    undo: [bool; 2],
}

fn page(s: &App) -> Page {
    let window = s.windows.first();
    let zoom = s.zoom_of(FIRST);
    Page {
        shared: s.page_of(FIRST).root.clone(),
        shown: s.view_of(FIRST).root.clone(),
        zoom: (zoom.pane, zoom.group),
        layout: window.layout.on,
        undo: [false, true].map(|redo| {
            window
                .pages
                .layouts
                .get(&window.pages.shown)
                .is_some_and(|history| history.can_take(redo))
        }),
    }
}

/// Shows a page of several groups, splits a pane of it and zooms its group,
/// so there is a layout to undo and a zoom to leave, with layout mode as `on`
/// says.
fn arranged(rig: &mut Rig, on: bool) -> Page {
    rig.rt.update(|s, tx| s.open_view("Transcripts", tx));
    settle(&mut rig.rt, 2);
    rig.rt.update(|s, tx| {
        let pane = s.shown_panes(FIRST)[0].0;
        crate::layout_mode::pane_action(s, pane, PaneAction::SplitRight, tx);
        let group = s.focused_group_of(FIRST);
        crate::layout_mode::group_zoom(s, group, tx);
        s.windows.first_mut().layout.on = on;
    });
    settle(&mut rig.rt, 2);
    let page = page(&rig.rt.state);
    assert!(page.undo[0], "nothing to undo");
    assert!(page.zoom.1.is_some(), "no group zoomed");
    assert_eq!(page.layout, on);
    page
}

/// The ids of the pages the title bar shows, in its order.
fn tabs(s: &App) -> Vec<String> {
    s.views()
        .iter()
        .filter(|view| view.reach() == Some(Reach::Tab))
        .map(|view| view.id.clone())
        .collect()
}

#[test]
fn the_page_under_a_session_keeps_its_layout_mode_zoom_tabs_and_undo() {
    for on in [false, true] {
        let (mut rig, a) = listed_with_fonsos();
        let before = arranged(&mut rig, on);
        open_session(&mut rig, &a);
        // From the row the press left the keyboard on, then with nothing
        // focused, where the page's keys would reach it.
        for blurred in [false, true] {
            if blurred {
                blur(&mut rig.rt);
            }
            for key in ["w", "t", "r", "v", "s", "x", "u", "a", "z", "g", "X", "Z"] {
                letter(&mut rig.rt, key);
                assert_eq!(page(&rig.rt.state), before, "{key}, layout mode {on}");
            }
            for shift in [false, true] {
                let mods = Mods { shift, ..PRIMARY };
                press(&mut rig.rt, Key::Command('z'), mods);
                assert_eq!(
                    page(&rig.rt.state),
                    before,
                    "undo, Shift {shift}, layout mode {on}"
                );
            }
        }
        assert!(rig.rt.state.windows.first().dialog.is_none());
        assert!(shown(&rig).is_some(), "the session still shows");
        // Escape does nothing to either; the window's Back key shows the page.
        press(&mut rig.rt, Key::Escape, Mods::default());
        assert!(shown(&rig).is_some(), "Escape left the session");
        assert_eq!(page(&rig.rt.state), before, "Escape, layout mode {on}");
        super::super::entry::history_back(&mut rig.rt);
        settle(&mut rig.rt, 2);
        assert!(!rig.rt.state.covered(FIRST));
        assert_eq!(page(&rig.rt.state), before, "after Back, layout mode {on}");
    }
}

/// A click on a session's chat gives its pane the keyboard, and a sentence
/// typed then is in its message box, as it is after a click in a Fonso's
/// chat; after Escape the letters are the pane's commands.
#[test]
fn a_sentence_typed_after_a_click_on_a_session_is_in_its_box() {
    let (mut rig, a) = listed_with_fonsos();
    open_session(&mut rig, &a);
    let chat = shown(&rig).unwrap();
    let pane = super::super::chat::sheet(&rig.rt);
    let [x, y, w, _] = crate::screen_tests::rect_of(&rig.rt, &pane).unwrap();
    crate::screen_tests::click(&mut rig.rt, [x + w * 0.6, y + 8., 8., 8.]);
    settle(&mut rig.rt, 2);
    assert_eq!(focused(&rig.rt).as_ref(), Some(&pane));
    assert!(!status_words(&rig.rt).iter().any(|words| words == "Panes"));
    let mut typed = String::new();
    for key in ["w", "d", "t", "m", " ", "q", "X", "2"] {
        letter(&mut rig.rt, key);
        typed.push_str(key);
        assert_eq!(box_words(&rig, &chat).as_deref(), Some(typed.as_str()));
    }
    assert_eq!(rig.rt.state.navigated_pane(FIRST), None);
    press(&mut rig.rt, Key::Escape, Mods::default());
    assert!(status_words(&rig.rt).iter().any(|words| words == "Panes"));
    letter(&mut rig.rt, "w");
    assert!(rig.rt.state.navigated_pane(FIRST).is_some());
    assert_eq!(box_words(&rig, &chat).as_deref(), Some(typed.as_str()));
}

#[test]
fn every_letter_typed_over_a_session_lands_in_its_draft() {
    let (mut rig, a) = listed_with_fonsos();
    let before = arranged(&mut rig, true);
    open_session(&mut rig, &a);
    let chat = shown(&rig).unwrap();
    type_words(&mut rig.rt, &chat, "keys: ");
    let mut typed = "keys: ".to_owned();
    for key in [
        "x", "v", "s", "r", "u", "a", "X", "Z", "w", "t", "g", "a", "]", "[",
    ] {
        letter(&mut rig.rt, key);
        typed.push_str(key);
        assert_eq!(box_words(&rig, &chat).as_deref(), Some(typed.as_str()));
        assert_eq!(page(&rig.rt.state), before, "{key}");
    }
    assert_eq!(shown(&rig).as_ref(), Some(&chat), "the session still shows");
    // The box has its own undo on the key that undoes the page's layout.
    press(&mut rig.rt, Key::Command('z'), PRIMARY);
    assert_ne!(box_words(&rig, &chat).as_deref(), Some(typed.as_str()));
    assert_eq!(page(&rig.rt.state), before);
}

#[test]
fn no_key_over_a_session_steps_to_a_pane_of_the_page() {
    let (mut rig, a) = listed_with_fonsos();
    // The panes show their letters as the session opens.
    rig.rt
        .update(|s, _| *s.windows.first_mut().pane_letters = true);
    settle(&mut rig.rt, 2);
    open_session(&mut rig, &a);
    let panes: Vec<String> = rig
        .rt
        .state
        .shown_panes(FIRST)
        .into_iter()
        .map(|(pane, _)| pane_key(pane))
        .collect();
    let on_no_pane = |rig: &Rig, after: &str| {
        let window = rig.rt.state.windows.first();
        assert!(!*window.pane_letters, "letters after {after}");
        assert_eq!(*window.focused_pane, None, "a pane after {after}");
        let at = focused(&rig.rt);
        assert!(
            !panes.iter().any(|pane| Some(pane) == at.as_ref()),
            "{at:?} after {after}"
        );
        assert!(rig.rt.state.covered(FIRST), "{after} left the session");
    };
    blur(&mut rig.rt);
    on_no_pane(&rig, "opening");
    for key in ["a", "g", "a", "s"] {
        letter(&mut rig.rt, key);
        on_no_pane(&rig, key);
        assert_eq!(focused(&rig.rt), None);
    }
    // Tab goes from control to control of what is drawn.
    let mut reached = Vec::new();
    for _ in 0..12 {
        press(&mut rig.rt, Key::Tab, Mods::default());
        on_no_pane(&rig, "Tab");
        reached.extend(focused(&rig.rt));
    }
    reached.dedup();
    assert!(reached.len() > 3, "Tab reached {reached:?}");
}

#[test]
fn a_key_for_a_fonso_leaves_the_session_and_then_acts_as_ever() {
    let next = Mods {
        alt: true,
        ..PRIMARY
    };
    for (key, mods) in [(Key::Command('2'), PRIMARY), (Key::Down, next)] {
        let (mut rig, a) = listed_with_fonsos();
        let agents: Vec<String> = {
            let s = &rig.rt.state;
            let list = &s.windows.first().rail_list;
            crate::rail::order(&s.model, Some(list))
                .into_iter()
                .map(|agent| agent.id.clone())
                .collect()
        };
        // What the key does with no session standing.
        rig.rt.update(|s, tx| s.press_alfonso(&agents[0], tx));
        settle(&mut rig.rt, 3);
        open_session(&mut rig, &a);
        press(&mut rig.rt, key.clone(), mods);
        let s = &rig.rt.state;
        assert_eq!(shown(&rig), None, "{key:?}");
        assert!(s.windows.first().quick_sessions.area.is_none(), "{key:?}");
        assert_eq!(*s.windows.first().focus, agents[1], "{key:?}");
        assert!(s.shown_agents(FIRST).contains(&agents[1].as_str()));
        // Back doesn't return to the session left.
        rig.rt.update(|s, tx| s.go(false, tx));
        settle(&mut rig.rt, 3);
        assert_eq!(shown(&rig), None, "{key:?}");
        assert!(!rig.rt.state.covered(FIRST), "{key:?}");
    }
}

#[test]
fn a_bracket_leaves_the_session_for_the_page_the_ordinary_step_shows() {
    let (mut rig, a) = listed_with_fonsos();
    let tabs = tabs(&rig.rt.state);
    let last = tabs.len() - 1;
    assert!(last > 1, "{tabs:?}");
    for (from, key, to) in [(1, "]", 2), (1, "[", 0), (last, "]", 0), (0, "[", last)] {
        rig.rt.update(|s, tx| s.open_view(&tabs[from], tx));
        settle(&mut rig.rt, 2);
        open_session(&mut rig, &a);
        blur(&mut rig.rt);
        letter(&mut rig.rt, key);
        assert_eq!(shown(&rig), None, "{key} from {from}");
        let pages = &rig.rt.state.windows.first().pages;
        assert_eq!(pages.shown, tabs[to], "{key} from {from}");
    }
}

#[test]
fn a_bracket_with_no_other_page_to_show_leaves_the_session_alone() {
    let (mut rig, a) = listed_with_fonsos();
    for _ in 1..tabs(&rig.rt.state).len() {
        rig.rt
            .update(|s, tx| crate::pages::act(s, PageAction::Close, tx));
        settle(&mut rig.rt, 2);
    }
    let left = tabs(&rig.rt.state);
    assert_eq!(left.len(), 1);
    open_session(&mut rig, &a);
    let chat = shown(&rig);
    blur(&mut rig.rt);
    for key in ["]", "["] {
        letter(&mut rig.rt, key);
        assert_eq!(shown(&rig), chat, "{key}");
        assert_eq!(rig.rt.state.windows.first().pages.shown, left[0]);
    }
}

/// With the keyboard on the session's pane itself, a bracket goes to the
/// next page, as it does from a page's own pane, and does nothing where
/// there is no other.
#[test]
fn a_bracket_from_the_sessions_own_pane_steps_the_page() {
    use super::super::chat::sheet;

    let (mut rig, a) = listed_with_fonsos();
    let tabs = tabs(&rig.rt.state);
    let last = tabs.len() - 1;
    for (from, key, to) in [(1, "]", 2), (last, "]", 0), (0, "[", last)] {
        rig.rt.update(|s, tx| s.open_view(&tabs[from], tx));
        settle(&mut rig.rt, 2);
        open_session(&mut rig, &a);
        let pane = sheet(&rig.rt);
        super::super::focus(&mut rig.rt, &pane);
        assert_eq!(focused(&rig.rt).as_ref(), Some(&pane));
        letter(&mut rig.rt, key);
        assert_eq!(shown(&rig), None, "{key} from {from}");
        let pages = &rig.rt.state.windows.first().pages;
        assert_eq!(pages.shown, tabs[to], "{key} from {from}");
    }

    for _ in 1..tabs.len() {
        rig.rt
            .update(|s, tx| crate::pages::act(s, PageAction::Close, tx));
        settle(&mut rig.rt, 2);
    }
    open_session(&mut rig, &a);
    let (chat, pane) = (shown(&rig), sheet(&rig.rt));
    super::super::focus(&mut rig.rt, &pane);
    for key in ["]", "["] {
        letter(&mut rig.rt, key);
        assert_eq!(shown(&rig), chat, "{key} with no other page");
    }
}

/// A picture on its way to the session keeps going up, and its message then
/// goes, though the person types a bracket meanwhile.
#[test]
fn a_bracket_typed_while_a_file_goes_up_does_not_stop_its_message() {
    use super::super::chat::{settle_gate, writes};
    use crate::source::quick_sessions::chats::{self, send};

    let (mut rig, a) = listed_with_fonsos();
    queue_chat(&a, Runner::ModelRunner, Archive::ChatV2);
    click_row(&mut rig.rt, A, "qs_a");
    let chat = shown(&rig).unwrap();
    rig.until("the chat's details", |rig| {
        rig.host().chats.details(&chat).is_some()
    });
    until_drawn(&mut rig, Runner::ModelRunner.reply());
    // The recording keeps only the picture's size, which its answers name.
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    bytes.resize(Runner::ModelRunner.picture_size(), 0);
    let picture = alfonso_core::attachments::Staged {
        name: "picture.png".into(),
        mime: "image/png".into(),
        bytes: bytes.into(),
    };
    let edited = chat.clone();
    rig.rt.update(move |s, _| {
        let chats = &mut s.data.quick_sessions.chats;
        chats.draft_mut(1, &edited).files.staged = vec![picture];
        chats.edited(1, &edited);
    });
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
    settle_gate(&mut rig.rt);
    let pressed = chat.clone();
    rig.rt.update(move |s, tx| {
        let at = chats::at(s, FIRST, &pressed);
        assert!(send::press_send(s, &at, send::SEND, tx));
    });
    assert!(rig.host().chats.sending(1, &chat), "the upload is on");
    letter(&mut rig.rt, "]");
    assert_eq!(shown(&rig).as_ref(), Some(&chat), "] left the session");
    rig.until("the picture's message sent", |rig| {
        !rig.host().chats.sending(1, &chat)
    });
    let sent = writes(&a);
    let last = sent.last().map(|(method, _, _)| method.as_str());
    assert_eq!(
        (sent.len(), last),
        (4, Some("session.enqueue_user_message"))
    );
}

/// The words of the keys the status bar names, in order.
fn status_words(rt: &Runtime<App>) -> Vec<String> {
    let bar = super::super::element(rt, "status").expect("the status bar");
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.path.starts_with(&bar.path))
        .filter_map(|e| e.text)
        .collect()
}

/// Over a session the bar names the keys of the ordinary Chat pane: none of
/// a pane while the keyboard is elsewhere, and the message box's own while
/// the person types there, less the two that name a Fonso's things. It never
/// names a key of the page underneath.
#[test]
fn the_status_bar_over_a_session_names_the_chats_keys_then_the_windows() {
    let (mut rig, a) = listed_with_fonsos();
    arranged(&mut rig, true);
    assert!(
        status_words(&rig.rt).iter().any(|words| words == "LAYOUT"),
        "{:?}",
        status_words(&rig.rt)
    );
    open_session(&mut rig, &a);
    let chat = shown(&rig).unwrap();
    let named = |rig: &Rig| {
        let words = status_words(&rig.rt);
        [
            "CHAT",
            "Next control",
            "Send",
            "Chat settings",
            "Leave the box",
            "Name a Fonso",
            "Commands",
            "Fonso",
            "LAYOUT",
            "Done",
            "Next pane",
            "Jump to a pane",
        ]
        .into_iter()
        .filter(|named| words.iter().any(|drawn| drawn == named))
        .collect::<Vec<_>>()
    };
    let window = ["Commands", "Fonso"];
    assert_eq!(named(&rig), window, "{:?}", status_words(&rig.rt));
    type_words(&mut rig.rt, &chat, "a draft");
    let typing = [
        "CHAT",
        "Send",
        "Chat settings",
        "Leave the box",
        "Commands",
        "Fonso",
    ];
    assert_eq!(named(&rig), typing, "{:?}", status_words(&rig.rt));
    // On the chat itself, the pane's own keys: a session's messages wait
    // nowhere to be sent sooner, so it has no key for that.
    let pane = super::super::chat::sheet(&rig.rt);
    super::super::focus(&mut rig.rt, &pane);
    let words = status_words(&rig.rt);
    let on = |named: &str| words.iter().any(|words| words == named);
    assert!(
        on("CHAT") && on("Quote") && on("Chat settings"),
        "{words:?}"
    );
    assert!(!on("Send now") && !on("Next pane") && !on("Jump to a pane"));
}

/// On a reader's pane itself the bar names that pane and its own keys, as on
/// a page, and never the message box's.
#[test]
fn the_status_bar_on_a_sessions_reader_names_the_readers_own_keys() {
    use super::super::chat::readers::{arrange, every_reader, pane_of, serve};
    use crate::views::Component;

    let (mut rig, a) = listed_with_fonsos();
    arrange(&mut rig, every_reader());
    serve(&a);
    open_session(&mut rig, &a);
    let map = pane_of(&rig.rt, Component::ContextMap);
    super::super::click_key(&mut rig.rt, &format!("tab-{map}-context map"));
    for component in [Component::ContextMap, Component::StepLog] {
        let pane = pane_key(pane_of(&rig.rt, component));
        super::super::focus(&mut rig.rt, &pane);
        assert_eq!(focused(&rig.rt), Some(pane));
        let words = status_words(&rig.rt);
        assert_eq!(words[0], component.title().to_uppercase(), "{words:?}");
        for (_, does) in component.pane_keys() {
            assert!(words.iter().any(|word| word == does), "{does}: {words:?}");
        }
        for boxes in ["Send", "New line", "Leave the box", "Next pane", "LAYOUT"] {
            assert!(!words.iter().any(|word| word == boxes), "{words:?}");
        }
    }
}

/// Writes pictures of a session's chat with the status bar under it, in a
/// narrow window and a common one, into the folder `SESSIONS_CAPTURE` names.
#[test]
#[ignore = "writes PNGs and needs an off-screen GPU"]
fn capture_the_status_bar_over_a_session() {
    use crate::source::quick_sessions::recorders::row_of;

    let out = std::path::PathBuf::from(
        std::env::var_os("SESSIONS_CAPTURE").expect("set SESSIONS_CAPTURE"),
    );
    std::fs::create_dir_all(&out).unwrap();
    for (width, height) in [(980, 640), (1280, 800)] {
        let mut rig = super::super::chat::connected((width as f32, height as f32));
        let a = rig.pair("fa", A);
        let row = row_of(Runner::ModelRunner.receipt(), A, "Studio", "qs_a");
        a.script.set_rows(vec![row]);
        rig.until("Studio's row listed", |rig| rig.rows(1, A) == ["qs_a"]);
        rig.ready_paired(A, &a);
        open_session(&mut rig, &a);
        rig.rt.pointer_leave();
        settle(&mut rig.rt, 6);
        let pixels = crate::screen_tests::gpu::Pictures::sized(width, height).capture(&mut rig.rt);
        let file = out.join(format!("status-over-a-session-{width}.png"));
        rune::render::write_png(&file, width, height, &pixels).unwrap();
    }
}
