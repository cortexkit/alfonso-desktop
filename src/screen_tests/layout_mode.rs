use alfonso_core::views::{self, Component};
use rune::{Key, KeyEvent, Mods, Runtime};

use super::{
    App, click, focus_message_box, keyboard_at, press_key, press_text, rect_of, settle, top_of,
    window_of,
};
use crate::{holder::pane_key, views::NodeView};

pub(crate) fn window() -> Runtime<App> {
    window_of((1728., 1080.))
}

fn pane(rt: &Runtime<App>, kind: Component) -> u64 {
    rt.state
        .view_of(crate::state::FIRST)
        .root
        .panes()
        .into_iter()
        .find(|(_, component)| *component == kind)
        .unwrap()
        .0
}

fn focused(rt: &Runtime<App>, pane: u64) {
    assert_eq!(keyboard_at(rt), Some(pane_key(pane)));
}

fn focus(rt: &mut Runtime<App>, pane: u64) {
    rt.update(|_, tx| tx.focus(pane_key(pane), true));
    rt.frame(0.);
    focused(rt, pane);
}

pub(crate) fn letter(rt: &mut Runtime<App>, key: &str) {
    press_key(rt, Key::Text(key.into()));
}

fn modified(rt: &mut Runtime<App>, key: Key, cmd: bool, shift: bool) {
    rt.key(KeyEvent {
        key,
        mods: Mods {
            cmd,
            shift,
            ..Mods::default()
        },
    });
    settle(rt, 3);
}

pub(crate) fn split(rt: &mut Runtime<App>) -> u64 {
    let first = rt.state.view_of(crate::state::FIRST).root.panes()[0].0;
    focus(rt, first);
    letter(rt, "w");
    letter(rt, "v");
    let empty = pane(rt, Component::Empty);
    focused(rt, empty);
    empty
}

pub(crate) fn pick(rt: &mut Runtime<App>, text: &str) {
    press_text(rt, text);
    settle(rt, 3);
    let option = rt
        .elements()
        .into_iter()
        .find(|e| e.role == "option" && e.label.as_deref() == Some(text) && !e.exiting)
        .unwrap_or_else(|| panic!("no option named {text}"));
    click(rt, option.rect);
    settle(rt, 4);
}

#[test]
fn layout_mode_takes_the_panes_key_and_has_three_exit_keys() {
    let mut rt = window();
    letter(&mut rt, "w");
    assert!(
        !rt.state.windows.first().layout.on,
        "the window without a focused pane does not enter"
    );
    let chat = pane(&rt, Component::Chat);
    rt.update(|_, tx| tx.focus(crate::chat::pane::prompt_key(chat), false));
    rt.frame(0.);
    letter(&mut rt, "w");
    assert!(
        !rt.state.windows.first().layout.on,
        "a letter in the composer does not enter"
    );
    let board = pane(&rt, Component::Board);
    focus(&mut rt, board);
    press_key(&mut rt, Key::Home);
    let done = "Real photos for the cakes";
    assert!(top_of(&rt, done).is_none());
    for exit in [Key::Text("w".into()), Key::Escape, Key::Enter] {
        letter(&mut rt, "w");
        assert!(rt.state.windows.first().layout.on);
        assert!(top_of(&rt, "LAYOUT").is_some());
        assert!(top_of(&rt, "New window").is_none());
        assert!(rect_of(&rt, &format!("pane-size-{board}")).is_some());
        letter(&mut rt, "f");
        assert!(
            top_of(&rt, done).is_none(),
            "the Board's f must not reveal its finished work in layout mode"
        );
        press_key(&mut rt, exit);
        assert!(!rt.state.windows.first().layout.on);
        focused(&rt, board);
    }
    letter(&mut rt, "f");
    assert!(
        top_of(&rt, done).is_some(),
        "the same Board key works outside the mode"
    );
}

fn on_page(rt: &mut Runtime<App>, prepare: impl FnOnce(&mut App), kind: Component) -> u64 {
    rt.update(|s, _| {
        prepare(s);
        let root = s.view_of(crate::state::FIRST).root.clone();
        s.show_view_keyed("Focus");
        s.set_shown_root(root);
    });
    settle(rt, 3);
    let pane = pane(rt, kind);
    focus(rt, pane);
    pane
}

#[test]
fn letters_shared_with_layout_keep_their_pane_actions_on_a_page() {
    let mut rt = window();
    let flows = on_page(
        &mut rt,
        |s| {
            crate::live_flows_readings(s);
            s.set_shown_root(views::Node::Pane {
                id: 1,
                component: Component::Flows,
                tabs: vec![Component::Flows, Component::Empty],
                chat_detail: None,
            });
        },
        Component::Flows,
    );
    let before = rt.state.data.flows.tab;
    letter(&mut rt, "t");
    assert_ne!(
        rt.state.data.flows.tab, before,
        "t must switch the Flows place tab, not the pane tab"
    );
    assert_eq!(pane(&rt, Component::Flows), flows);
    letter(&mut rt, "w");
    letter(&mut rt, "t");
    assert_ne!(
        rt.state.data.flows.tab, before,
        "layout mode must keep t away from the pane"
    );
    press_key(&mut rt, Key::Escape);

    on_page(
        &mut rt,
        |s| {
            crate::live_device_approval_readings(s);
            crate::pane_alone(s, Component::DeviceApprovals);
        },
        Component::DeviceApprovals,
    );
    press_key(&mut rt, Key::Down);
    letter(&mut rt, "a");
    assert!(matches!(
        *rt.state.windows.first().dialog,
        Some(crate::dialog::Dialog::DeviceApproval(_))
    ));
    press_key(&mut rt, Key::Escape);

    on_page(
        &mut rt,
        crate::analytics_scenes::live_analytics_scene,
        Component::Analytics,
    );
    let split = rt.state.data.analytics.split();
    letter(&mut rt, "s");
    assert_ne!(rt.state.data.analytics.split(), split);
    letter(&mut rt, "2");
    let columns = rt.state.data.analytics.explore().1;
    letter(&mut rt, "x");
    assert_ne!(rt.state.data.analytics.explore().1, columns);

    on_page(
        &mut rt,
        |s| {
            crate::live_computers_scene(s);
            *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(crate::gate::now(s));
        },
        Component::Computers,
    );
    press_key(&mut rt, Key::Down);
    press_key(&mut rt, Key::Enter);
    assert!(super::labelled(&rt, "Unpair Office Mac").is_some());
    letter(&mut rt, "u");
    assert!(super::labelled(&rt, "Press again to unpair").is_none());
    let unpair = super::labelled(&rt, "Unpair Office Mac").expect("U leaves the button unarmed");
    click(&mut rt, unpair);
    settle(&mut rt, 3);
    assert!(super::labelled(&rt, "Press again to unpair").is_some());

    let reader = on_page(
        &mut rt,
        |s| crate::reader_scene(s, "rv_documents_newer"),
        Component::Reader,
    );
    assert!(rect_of(&rt, &format!("reader-{reader}-version-1")).is_some());
    let since = format!("reader-{reader}-changes-since");
    assert!(rect_of(&rt, &since).is_none());
    letter(&mut rt, "v");
    assert!(rect_of(&rt, &since).is_some());
}

#[test]
fn layout_arrows_and_tab_move_among_the_focus_panes_and_shift_resizes() {
    let mut rt = window();
    let alfonso = pane(&rt, Component::Alfonso);
    let cache = pane(&rt, Component::Cache);
    let chat = pane(&rt, Component::Chat);
    let board = pane(&rt, Component::Board);
    focus(&mut rt, alfonso);
    letter(&mut rt, "w");
    press_key(&mut rt, Key::Right);
    focused(&rt, cache);
    press_key(&mut rt, Key::Down);
    focused(&rt, chat);
    press_key(&mut rt, Key::Left);
    focused(&rt, board);
    press_key(&mut rt, Key::Up);
    focused(&rt, alfonso);
    press_key(&mut rt, Key::Tab);
    focused(&rt, board);
    modified(&mut rt, Key::Tab, false, true);
    focused(&rt, alfonso);
    let before = rect_of(&rt, &pane_key(alfonso)).unwrap()[2];
    modified(&mut rt, Key::Right, false, true);
    assert!((rect_of(&rt, &pane_key(alfonso)).unwrap()[2] - (before + 32.)).abs() < 1.);
    assert!(rt.state.view_of(crate::state::FIRST).customized);
    focused(&rt, alfonso);
}

/// A text field that gets the keyboard ends the mode, so the letters that
/// split and close panes are typed there.
#[test]
fn layout_mode_ends_when_a_text_field_gets_the_keyboard() {
    for by_key in [false, true] {
        let mut rt = window();
        let page = rt.state.view_of(crate::state::FIRST).root.clone();
        let chat = pane(&rt, Component::Chat);
        focus(&mut rt, chat);
        letter(&mut rt, "w");
        assert!(rt.state.windows.first().layout.on);
        let agent = if by_key {
            let (_, agent) = page.pane_subject(chat).unwrap();
            let words = crate::chat::composer::words_key(chat, agent);
            rt.update(|_, tx| tx.focus(words, true));
            agent.to_owned()
        } else {
            focus_message_box(&mut rt)
        };
        settle(&mut rt, 2);
        assert!(!rt.state.windows.first().layout.on, "by key: {by_key}");
        assert!(top_of(&rt, "LAYOUT").is_none(), "the bar names the mode");
        for key in ["f", "i", "x", " ", "i", "t"] {
            letter(&mut rt, key);
        }
        let own = rt.state.chat_editor(crate::state::FIRST, &agent).unwrap();
        assert_eq!(own.editor.draft.after.text, "fix it", "by key: {by_key}");
        assert_eq!(rt.state.view_of(crate::state::FIRST).root, page);
    }
}

#[test]
fn keyboard_selection_leaves_shift_arrows_with_layout_mode() {
    let mut rt = window();
    let chat = pane(&rt, Component::Chat);
    rt.update(|s, _| {
        let agent = s
            .view_of(crate::state::FIRST)
            .root
            .pane_subject(chat)
            .unwrap()
            .1
            .to_owned();
        super::chat_quotes::put_page(s, &agent);
    });
    settle(&mut rt, 3);
    focus(&mut rt, chat);
    letter(&mut rt, "w");
    assert!(rt.state.windows.first().layout.on);
    let reply = rt
        .elements()
        .into_iter()
        .find(|e| {
            e.text
                .as_deref()
                .is_some_and(|text| text.starts_with("Build passed."))
        })
        .expect("the chat reply is visible");
    rt.update(|_, tx| tx.select_text(reply.path, 6..11));
    settle(&mut rt, 3);
    // The cache strip above the chat starts at its least height, so the
    // chat first gives it room (Up) and then takes that room back (Down).
    for (key, axis, direction) in [
        (Key::Right, 2, 1.),
        (Key::Left, 2, -1.),
        (Key::Up, 3, -1.),
        (Key::Down, 3, 1.),
    ] {
        assert_eq!(rt.selection().unwrap().text(), "passe");
        let before = rect_of(&rt, &pane_key(chat)).unwrap()[axis];
        modified(&mut rt, key, false, true);
        let after = rect_of(&rt, &pane_key(chat)).unwrap()[axis];
        assert!(
            (after - before) * direction > 1.,
            "expected a resize in direction {direction}, got {}",
            after - before
        );
    }
    assert_eq!(rt.selection().unwrap().text(), "passe");
}

#[test]
fn layout_split_replacement_close_undo_and_redo_restore_the_tree() {
    let mut rt = window();
    let before = rt.state.view_of(crate::state::FIRST).root.clone();
    let source = before.panes()[0].0;
    let new = split(&mut rt);
    let mut expected = before.clone();
    assert!(expected.split(source, views::Axis::Row, new));
    assert_eq!(rt.state.view_of(crate::state::FIRST).root, expected);
    assert!(rt.state.view_of(crate::state::FIRST).customized);
    assert!(top_of(&rt, "This pane is empty.").is_some());
    letter(&mut rt, "r");
    pick(&mut rt, Component::Timeline.title());
    let picked = rt.state.view_of(crate::state::FIRST).root.clone();
    assert!(expected.set_component(new, Component::Timeline));
    assert_eq!(picked, expected);
    focused(&rt, new);
    letter(&mut rt, "x");
    assert!(expected.close(new));
    assert_eq!(rt.state.view_of(crate::state::FIRST).root, expected);
    focused(&rt, pane(&rt, Component::Board));
    modified(&mut rt, Key::Command('z'), true, false);
    assert_eq!(
        rt.state.view_of(crate::state::FIRST).root,
        picked,
        "undo must restore the pane that closed"
    );
    modified(&mut rt, Key::Command('z'), true, false);
    assert!(
        rt.state
            .view_of(crate::state::FIRST)
            .root
            .panes()
            .contains(&(new, Component::Empty))
    );
    modified(&mut rt, Key::Command('z'), true, false);
    assert_eq!(rt.state.view_of(crate::state::FIRST).root, before);
    assert!(!rt.state.view_of(crate::state::FIRST).customized);
    for _ in 0..3 {
        modified(&mut rt, Key::Command('Z'), true, true);
    }
    assert_eq!(rt.state.view_of(crate::state::FIRST).root, expected);
    assert!(rt.state.view_of(crate::state::FIRST).customized);
}

#[test]
fn layout_joins_a_pane_takes_out_its_tab_and_zooms_without_editing_the_tree() {
    let mut rt = window();
    let alfonso = pane(&rt, Component::Alfonso);
    let cache = pane(&rt, Component::Cache);
    let mut expected = rt.state.view_of(crate::state::FIRST).root.clone();
    focus(&mut rt, alfonso);
    letter(&mut rt, "w");
    letter(&mut rt, "t");
    press_key(&mut rt, Key::Right);
    assert!(expected.join(alfonso, cache));
    assert_eq!(rt.state.view_of(crate::state::FIRST).root, expected);
    focused(&rt, cache);
    assert!(rect_of(&rt, &format!("tabs-{cache}")).is_some());
    letter(&mut rt, "u");
    let out = pane(&rt, Component::Alfonso);
    focused(&rt, out);
    assert!(expected.take_out(cache, Component::Alfonso, views::Axis::Row, out));
    assert_eq!(rt.state.view_of(crate::state::FIRST).root, expected);
    letter(&mut rt, "z");
    assert_eq!(rt.state.zoom().pane, Some(out));
    assert_eq!(
        rt.state.shown_panes(crate::state::FIRST),
        [(out, Component::Alfonso)]
    );
    assert!(rect_of(&rt, &pane_key(cache)).is_none());
    assert_eq!(rt.state.view_of(crate::state::FIRST).root, expected);
    focused(&rt, out);
    letter(&mut rt, "z");
    assert!(rect_of(&rt, &pane_key(cache)).is_some());
    assert_eq!(rt.state.view_of(crate::state::FIRST).root, expected);
}

#[test]
fn layout_adds_zooms_and_removes_a_group_and_leaves_focus_on_a_remaining_chat() {
    let mut rt = window();
    rt.update(|s, _| s.show_page("Transcripts"));
    rt.frame(0.);
    let before = rt.state.view_of(crate::state::FIRST).root.clone();
    let mut page = rt.state.page_of(None).clone();
    let groups = before.groups();
    let first = groups[0].0;
    let start = views::group_focus(&before, first).unwrap();
    let agent = rt
        .state
        .model
        .by_need()
        .into_iter()
        .find(|a| !groups.iter().any(|(_, id)| *id == a.id))
        .unwrap();
    let (id, name) = (agent.id.clone(), agent.name.clone());
    focus(&mut rt, start);
    letter(&mut rt, "w");
    letter(&mut rt, "a");
    pick(&mut rt, &format!("Add {name}"));
    let group = page.add_group(first, &id, views::Axis::Row).unwrap();
    let mut expected = page.root.clone();
    assert_eq!(rt.state.view_of(crate::state::FIRST).root, expected);
    let added = views::group_focus(&expected, group).unwrap();
    focused(&rt, added);
    modified(&mut rt, Key::Text("Z".into()), false, true);
    assert_eq!(rt.state.zoom().group, Some(group));
    assert_eq!(
        rt.state.shown_panes(crate::state::FIRST),
        expected.group_panes(group)
    );
    press_key(&mut rt, Key::Escape);
    assert!(!rt.state.windows.first().layout.on);
    assert_eq!(rt.state.zoom().group, Some(group));
    press_key(&mut rt, Key::Escape);
    assert_eq!(rt.state.zoom().group, None);
    letter(&mut rt, "w");
    modified(&mut rt, Key::Text("X".into()), false, true);
    assert!(views::remove_group(&mut expected, group));
    assert_eq!(rt.state.view_of(crate::state::FIRST).root, expected);
    focused(&rt, start);
}

#[test]
fn a_real_layout_grip_drag_uses_the_release_point_and_clears_the_shade() {
    let mut rt = window();
    let source = pane(&rt, Component::Alfonso);
    let target = pane(&rt, Component::Chat);
    focus(&mut rt, source);
    letter(&mut rt, "w");
    let [x, y, w, h] = rect_of(&rt, &format!("grip-{source}")).unwrap();
    let from = [x + w * 0.45, y + h / 2.];
    let [x, y, w, h] = rect_of(&rt, &pane_key(target)).unwrap();
    let over = [x + w * 0.85, y + h / 2.];
    let up = [x + w / 2., y + h / 2.];
    rt.pointer_move(from[0], from[1]);
    rt.pointer_down(from[0], from[1]);
    rt.pointer_move(over[0], over[1]);
    rt.frame(0.);
    assert!(rect_of(&rt, "pane-drag-chip").is_some());
    assert!(rect_of(&rt, "pane-drop-target").is_some());
    let mut expected = rt.state.view_of(crate::state::FIRST).root.clone();
    assert!(expected.join(source, target));
    rt.pointer_up(up[0], up[1]);
    settle(&mut rt, 3);
    assert_eq!(rt.state.view_of(crate::state::FIRST).root, expected);
    focused(&rt, target);
    assert!(rect_of(&rt, "pane-drop-target").is_none());
    assert!(rect_of(&rt, "pane-drag-chip").is_none());
}

#[test]
fn a_pane_tab_still_drags_into_another_pane() {
    let mut rt = window();
    let source = pane(&rt, Component::Chat);
    let target = pane(&rt, Component::Alfonso);
    let from = rect_of(&rt, &format!("tab-{source}-artifacts")).unwrap();
    let to = rect_of(&rt, &pane_key(target)).unwrap();
    let center = |[x, y, w, h]: [f32; 4]| (x + w / 2., y + h / 2.);
    let (x, y) = center(from);
    let (to_x, to_y) = center(to);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(to_x, to_y);
    rt.frame(0.);
    assert!(rect_of(&rt, "pane-drop-target").is_some());
    rt.pointer_up(to_x, to_y);
    rt.frame(0.);
    let root = &rt.state.view_of(crate::state::FIRST).root;
    assert!(
        !root
            .pane_tabs(source)
            .unwrap()
            .1
            .contains(&Component::Artifacts)
    );
    assert!(
        root.pane_tabs(target)
            .unwrap()
            .1
            .contains(&Component::Artifacts)
    );
    assert!(rect_of(&rt, "pane-drop-target").is_none());
}

#[test]
fn layout_mode_does_not_request_frames_at_rest() {
    let mut rt = window();
    rt.update(|s, _| {
        // The design sample's Alfonsos have asynchronous pictures and chat.
        // Use an empty page and rail to isolate the mode's drawing.
        s.set_shown_root(views::Node::pane(1, Component::Empty));
        s.model.agents.clear();
    });
    rt.frame(0.);
    focus(&mut rt, 1);
    letter(&mut rt, "w");
    settle(&mut rt, 48);
    assert!(rt.state.windows.first().layout.on);
    assert!(!rt.frame(1. / 60.), "an idle layout has no frame due");
}

/// A page with an Alfonso's group holding pane 2 and, beside the group,
/// pane 3 outside any group, each showing what it is given.
fn group_and_outside(rt: &mut Runtime<App>, in_group: Component, outside: Component) {
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    rt.update(move |s, _| {
        let part = |node| views::Child {
            node,
            size: views::Extent::Fr(1.),
        };
        s.set_shown_root(views::Node::Split {
            axis: views::Axis::Row,
            children: vec![
                part(views::Node::Group {
                    id: 1,
                    agent,
                    root: Box::new(views::Node::pane(2, in_group)),
                }),
                part(views::Node::pane(3, outside)),
            ],
        });
    });
    settle(rt, 3);
}

/// What the pane picker lists for pane `pane`, opened with r as an empty
/// pane says, then closed again.
fn offered(rt: &mut Runtime<App>, pane: u64) -> Vec<Component> {
    focus(rt, pane);
    letter(rt, "r");
    let offered = match &*rt.state.windows.first().dialog {
        Some(crate::dialog::Dialog::Commands(list)) => list.offered_components(),
        _ => panic!("r opened no pane picker for pane {pane}"),
    };
    press_key(rt, Key::Escape);
    assert!(rt.state.windows.first().dialog.is_none());
    offered
}

/// A group is the part of a page about one Alfonso, so the picker of a
/// pane in one lists only what is about that Alfonso; the picker of a pane
/// outside any group lists what is about the whole computer.
#[test]
fn a_pane_picker_in_a_group_lists_no_panes_about_the_whole_computer() {
    let mut rt = window();
    group_and_outside(&mut rt, Component::Empty, Component::Empty);
    let computer = [
        Component::Fleet,
        Component::Quotas,
        Component::RoomList,
        Component::Needs,
        Component::Analytics,
    ];
    let in_group = offered(&mut rt, 2);
    for component in [Component::Permissions, Component::Board, Component::Dreamer] {
        assert!(in_group.contains(&component), "{component:?}: {in_group:?}");
    }
    for component in computer {
        assert!(
            !in_group.contains(&component),
            "{component:?}: {in_group:?}"
        );
    }
    let outside = offered(&mut rt, 3);
    for component in computer {
        assert!(outside.contains(&component), "{component:?}: {outside:?}");
    }
    assert!(!outside.contains(&Component::Permissions), "{outside:?}");
}

/// A page saved before the picker kept to a group's Alfonso can hold a
/// pane about the whole computer inside a group. It keeps showing what it
/// showed, here a card for each Alfonso: nothing the person arranged
/// disappears.
#[test]
fn a_saved_pane_about_the_computer_in_a_group_still_draws() {
    let mut rt = window();
    group_and_outside(&mut rt, Component::Fleet, Component::Empty);
    let order = crate::rail::order(&rt.state.model, None);
    let others: Vec<String> = order[1..2].iter().map(|agent| agent.name.clone()).collect();
    let drawn = |rt: &Runtime<App>| {
        rt.elements()
            .into_iter()
            .filter(|e| !e.exiting && e.path.split('/').any(|part| part == "pane-2"))
            .filter_map(|e| e.text)
            .collect::<Vec<_>>()
    };
    for _ in 0..30 {
        if others.iter().all(|name| drawn(&rt).contains(name)) {
            break;
        }
        rt.frame(1. / 60.);
    }
    let words = drawn(&rt);
    assert!(
        others.iter().all(|name| words.contains(name)),
        "the group's pane still shows another Fonso's card: {others:?} in {words:?}"
    );
}

/// Undo, or redo with Shift, as a person presses it: ⌘Z on macOS and
/// Ctrl+Z elsewhere, with the key the system reports beside the shortcut
/// key. A real ⇧⌘Z arrives as a lowercase `z` with Shift held.
fn press_undo(rt: &mut Runtime<App>, redo: bool) {
    rt.key(KeyEvent {
        key: Key::Command('z'),
        mods: Mods {
            cmd: true,
            shift: redo,
            ctrl: !cfg!(target_os = "macos"),
            logo: cfg!(target_os = "macos"),
            alt: false,
        },
    });
    settle(rt, 3);
}

/// Widens the Alfonso pane by one step in layout mode and leaves the mode,
/// as a person resizing a pane does. Returns the page's tree before and
/// after the resize.
fn resize_a_pane(rt: &mut Runtime<App>) -> (views::Node, views::Node) {
    let before = rt.state.view_of(crate::state::FIRST).root.clone();
    let alfonso = pane(rt, Component::Alfonso);
    focus(rt, alfonso);
    letter(rt, "w");
    assert!(rt.state.windows.first().layout.on);
    modified(rt, Key::Right, false, true);
    press_key(rt, Key::Escape);
    assert!(!rt.state.windows.first().layout.on);
    let resized = rt.state.view_of(crate::state::FIRST).root.clone();
    assert_ne!(resized, before, "the resize changed the page's layout");
    (before, resized)
}

fn layout(rt: &Runtime<App>) -> views::Node {
    rt.state.view_of(crate::state::FIRST).root.clone()
}

/// The page's undo on ⌘Z is heard before the focused control. While the
/// chat's message box has the keyboard, ⌘Z and ⇧⌘Z are the box's own: they
/// take back and bring back its typing, and leave a pane resized just
/// before alone, also once the box has nothing left to undo. Out of the
/// box, ⌘Z undoes the resize again.
#[test]
fn undo_in_the_message_box_takes_back_its_typing_and_leaves_the_layout() {
    let mut rt = window();
    let (before, resized) = resize_a_pane(&mut rt);
    let agent = focus_message_box(&mut rt);
    let draft = |rt: &Runtime<App>| rt.state.composer(&agent).unwrap().draft.text.clone();
    press_text(&mut rt, "Hello");
    assert_eq!(draft(&rt), "Hello");

    press_undo(&mut rt, false);
    assert_eq!(draft(&rt), "", "undo took back the typing");
    assert_eq!(layout(&rt), resized, "undo in the box left the resize");
    press_undo(&mut rt, false);
    assert_eq!(draft(&rt), "");
    assert_eq!(
        layout(&rt),
        resized,
        "undo in a box with nothing left to undo left the resize"
    );
    press_undo(&mut rt, true);
    assert_eq!(draft(&rt), "Hello", "redo brought the typing back");
    assert_eq!(layout(&rt), resized, "redo in the box left the layout");

    // Escape leaves the box for its pane, where no text field has the keyboard.
    press_key(&mut rt, Key::Escape);
    let chat = pane(&rt, Component::Chat);
    focused(&rt, chat);
    press_undo(&mut rt, false);
    assert_eq!(layout(&rt), before, "out of the box, undo undid the resize");
    assert_eq!(draft(&rt), "Hello");
}

/// The text a text field keyed `key` shows.
fn field_text(rt: &Runtime<App>, key: &str) -> String {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .and_then(|e| e.text)
        .unwrap_or_else(|| panic!("no text field {key}"))
}

/// The same in a dialog's text field: ⌘Z and ⇧⌘Z take back and bring back
/// what was typed there and leave a pane resized before the dialog opened
/// alone. Once the dialog closes, ⌘Z undoes the resize.
#[test]
fn undo_in_a_dialogs_field_takes_back_its_typing_and_leaves_the_layout() {
    use crate::dialog::rename_page::{FIELD, open};

    let mut rt = window();
    let (before, resized) = resize_a_pane(&mut rt);
    let title = rt.state.view_of(crate::state::FIRST).title().to_owned();
    rt.update(|s, _| open(s, crate::state::FIRST));
    settle(&mut rt, 3);
    assert_eq!(keyboard_at(&rt).as_deref(), Some(FIELD));
    assert_eq!(field_text(&rt, FIELD), title);
    // The old title is selected, so typing replaces it.
    press_text(&mut rt, "My page");
    assert_eq!(field_text(&rt, FIELD), "My page");

    press_undo(&mut rt, false);
    assert_eq!(field_text(&rt, FIELD), title, "undo took back the typing");
    assert_eq!(layout(&rt), resized, "undo in the dialog left the resize");
    press_undo(&mut rt, false);
    assert_eq!(field_text(&rt, FIELD), title);
    assert_eq!(
        layout(&rt),
        resized,
        "undo in a field with nothing left to undo left the resize"
    );
    press_undo(&mut rt, true);
    assert_eq!(
        field_text(&rt, FIELD),
        "My page",
        "redo brought the typing back"
    );
    assert_eq!(layout(&rt), resized, "redo in the dialog left the layout");

    // The new name isn't saved, so closing asks first.
    press_key(&mut rt, Key::Escape);
    settle(&mut rt, 3);
    let discard = rect_of(&rt, crate::dialog::discard::DISCARD).expect("the question");
    super::click(&mut rt, discard);
    settle(&mut rt, 3);
    assert!(rt.state.windows.first().dialog.is_none());
    assert_eq!(rt.state.view_of(crate::state::FIRST).title(), title);
    press_undo(&mut rt, false);
    assert_eq!(
        layout(&rt),
        before,
        "with the dialog closed, undo undid the resize"
    );
}
