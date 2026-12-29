use super::*;
use alfonso_core::views::{Component, Node};
use rune::{ElementInfo, PhysicalInput};

pub(crate) fn secondary(rt: &mut Runtime<App>, [x, y, w, h]: [f32; 4]) {
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(rt, 3);
}

pub(crate) fn labels(rt: &Runtime<App>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| e.role == "menuitem" && !e.exiting)
        .filter_map(|e| e.label)
        .collect()
}

pub(crate) fn pick(rt: &mut Runtime<App>, label: &str) {
    let item = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.role == "menuitem" && e.label.as_deref() == Some(label))
        .unwrap_or_else(|| panic!("no menu item {label:?}; got {:?}", labels(rt)));
    click(rt, item.rect);
    settle(rt, 3);
}

pub(crate) fn dismiss(rt: &mut Runtime<App>, escape: bool) {
    assert!(rect_of(rt, crate::menu::SURFACE).is_some());
    if escape {
        press_key(rt, Key::Escape);
    } else {
        click(rt, [4., 4., 0., 0.]);
    }
    settle(rt, 3);
    assert!(rect_of(rt, crate::menu::SURFACE).is_none());
}

pub(crate) fn words(rt: &Runtime<App>, words: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.text.as_deref() == Some(words) && !e.exiting)
        .unwrap_or_else(|| panic!("no rendered text {words:?}"))
}

fn pane_header(rt: &Runtime<App>, pane: u64) -> [f32; 4] {
    let [x, y, _, _] = rect_of(rt, &pane_key(pane)).unwrap();
    [x + 8., y + 12., 0., 0.]
}

fn rail_window() -> (Runtime<App>, String, String) {
    let mut rt = window_of((1728., 1080.));
    let agent = rt
        .state
        .model
        .agents
        .iter()
        .find(|a| {
            !rt.state
                .view_of(crate::state::FIRST)
                .root
                .group_subjects()
                .iter()
                .any(|(_, shown)| *shown == a.id)
        })
        .unwrap();
    let (id, name) = (agent.id.clone(), agent.name.clone());
    rt.update(|s, _| {
        s.data.residences.rows.insert(
            id.clone(),
            serde_json::from_value(serde_json::json!({
                "agentId": id,
                "residence": {"harness": "opencode2", "state": "active", "session": "menu-test"},
                "activity": "busy",
            }))
            .unwrap(),
        );
    });
    settle(&mut rt, 3);
    (rt, id, name)
}

#[test]
fn rail_menu_orders_commands_and_toggles_the_same_group_as_shortcut_click() {
    let (mut rt, id, name) = rail_window();
    let rail = format!("rail-{id}");
    let add = format!("Add {name} to this page as a group");
    let remove = format!("Remove {name}’s group from this page");
    let show = format!("Show {name}");
    let stop = format!("Stop everything {name} started…");
    let before = rt.state.view_of(crate::state::FIRST).root.clone();
    let hit = rect_of(&rt, &rail).unwrap();
    secondary(&mut rt, hit);
    assert_eq!(
        labels(&rt),
        [
            show.as_str(),
            "Open in a new window",
            "Details…",
            add.as_str(),
            "Do not disturb for…",
            "Sleep for…",
            stop.as_str()
        ]
    );
    pick(&mut rt, &add);
    let added = rt.state.view_of(crate::state::FIRST).root.clone();
    assert!(added.group_subjects().iter().any(|(_, shown)| *shown == id));
    let hit = rect_of(&rt, &rail).unwrap();
    secondary(&mut rt, hit);
    assert_eq!(
        labels(&rt),
        [
            show.as_str(),
            "Open in a new window",
            "Details…",
            remove.as_str(),
            "Do not disturb for…",
            "Sleep for…",
            stop.as_str()
        ]
    );
    pick(&mut rt, &remove);
    assert_eq!(
        rt.state.view_of(crate::state::FIRST).root.group_subjects(),
        before.group_subjects()
    );
    let hit = rect_of(&rt, &rail).unwrap();
    rt.physical_input(PhysicalInput::Modifiers(Mods {
        cmd: true,
        ctrl: !cfg!(target_os = "macos"),
        logo: cfg!(target_os = "macos"),
        ..Mods::default()
    }));
    click(&mut rt, hit);
    rt.physical_input(PhysicalInput::Modifiers(Mods::default()));
    // The group comes back under an id the removed one never had.
    let agents = |root: &crate::views::Node| -> Vec<String> {
        root.groups().into_iter().map(|(_, agent)| agent).collect()
    };
    assert_eq!(
        agents(&rt.state.view_of(crate::state::FIRST).root),
        agents(&added)
    );
}

#[test]
fn the_rail_menu_without_a_home_session_has_only_the_holds_separator() {
    let (mut rt, id, name) = rail_window();
    rt.update(|s, _| {
        s.data.residences.rows.remove(&id);
        assert!(s.data.chat_of(&id).is_none());
    });
    settle(&mut rt, 3);
    let hit = rect_of(&rt, &format!("rail-{id}")).unwrap();
    secondary(&mut rt, hit);
    assert_eq!(
        labels(&rt),
        [
            format!("Show {name}"),
            "Open in a new window".to_owned(),
            "Details…".into(),
            format!("Add {name} to this page as a group"),
            "Do not disturb for…".into(),
            "Sleep for…".into(),
        ]
    );
    assert_eq!(
        rt.state
            .windows
            .first()
            .menu
            .as_ref()
            .unwrap()
            .separator_positions(),
        &[4],
    );
}

#[test]
fn pane_menu_splits_the_clicked_pane_not_the_focused_pane() {
    let mut rt = window_of((1728., 1080.));
    let before = rt.state.view_of(crate::state::FIRST).root.panes();
    let (first, next) = (before[0].0, before[1].0);
    rt.update(|_, tx| tx.focus(pane_key(next), false));
    settle(&mut rt, 3);
    assert_eq!(keyboard_at(&rt), Some(pane_key(next)));
    let hit = pane_header(&rt, first);
    secondary(&mut rt, hit);
    assert_eq!(
        labels(&rt),
        [
            "Split right",
            "Split down",
            "Show something else here…",
            "Zoom",
            "Close this pane"
        ]
    );
    pick(&mut rt, "Split right");
    let after = rt.state.view_of(crate::state::FIRST).root.panes();
    assert_eq!(&after[..1], &before[..1]);
    assert_eq!(&after[2..], &before[1..]);
    assert_eq!(after[1].1, Component::Empty);
    assert_eq!(keyboard_at(&rt), Some(pane_key(after[1].0)));
    let [x, y, w, _] = rect_of(&rt, &pane_key(first)).unwrap();
    let empty = rect_of(&rt, &pane_key(after[1].0)).unwrap();
    assert!(empty[0] >= x + w && (empty[1] - y).abs() < 1.);
}

#[test]
fn a_tabbed_pane_offers_take_out_but_a_fixed_pane_offers_no_layout_commands() {
    let mut rt = window_of((1728., 1080.));
    let chat = rt
        .state
        .view_of(crate::state::FIRST)
        .root
        .panes()
        .into_iter()
        .find(|(_, part)| part.is_chat())
        .unwrap()
        .0;
    let hit = pane_header(&rt, chat);
    secondary(&mut rt, hit);
    assert!(labels(&rt).iter().any(|label| label == "Take this tab out"));
    press_key(&mut rt, Key::Escape);
    rt.update(|s, _| s.show_view_keyed("Rooms"));
    settle(&mut rt, 3);
    let hit = pane_header(&rt, 2);
    secondary(&mut rt, hit);
    assert!(labels(&rt).is_empty());
    assert!(rect_of(&rt, crate::menu::SURFACE).is_none());
}

#[test]
fn pane_copy_is_offered_only_with_words_selected_and_copies_them_exactly() {
    let (mut rt, agent) = chat_quotes::chat_window((1100., 900.));
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    let hit = pane_header(&rt, 2);
    secondary(&mut rt, hit);
    assert!(!labels(&rt).iter().any(|label| label == "Copy"));
    press_key(&mut rt, Key::Escape);
    let message = words(&rt, "Did the build pass?");
    let rail = format!("rail-{agent}");
    let previous = rail.clone();
    rt.update(move |_, tx| {
        tx.focus(previous, false);
        tx.select_text(message.path, 3..14);
    });
    settle(&mut rt, 2);
    secondary(&mut rt, hit);
    assert_eq!(labels(&rt)[0], "Copy");
    pick(&mut rt, "Copy");
    assert_eq!(clipboard.content().unwrap().text(), " the build ");
    assert_eq!(keyboard_at(&rt).as_deref(), Some(rail.as_str()));
}

#[test]
fn quote_message_quotes_the_clicked_message_instead_of_the_newest_reply() {
    let (mut rt, agent) = chat_quotes::chat_window((1100., 900.));
    let message = words(&rt, "Did the build pass?");
    secondary(&mut rt, message.rect);
    assert_eq!(labels(&rt), ["Copy message", "Quote message"]);
    pick(&mut rt, "Quote message");
    assert_eq!(
        rt.state.composer(&agent).unwrap().draft.quotes[0].quote,
        "Did the build pass?"
    );
    let composer = crate::chat::composer::words_key(2, &agent);
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.focused && e.path.contains(&composer))
    );
}

#[test]
fn escape_and_pressing_outside_close_the_pane_menu_and_restore_previous_focus() {
    let mut rt = window_of((1728., 1080.));
    let panes = rt.state.view_of(crate::state::FIRST).root.panes();
    for escape in [true, false] {
        rt.update(|_, tx| tx.focus(pane_key(panes[1].0), false));
        settle(&mut rt, 3);
        let hit = pane_header(&rt, panes[0].0);
        secondary(&mut rt, hit);
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.focused && e.role == "menuitem")
        );
        dismiss(&mut rt, escape);
        assert_eq!(keyboard_at(&rt), Some(pane_key(panes[1].0)));
    }
}

#[test]
fn rail_tab_and_message_menus_dismiss_with_their_own_focus_targets() {
    let (mut rt, id, _) = rail_window();
    let pane = rt.state.view_of(crate::state::FIRST).root.panes()[0].0;
    for escape in [true, false] {
        rt.update(|_, tx| tx.focus(pane_key(pane), false));
        settle(&mut rt, 3);
        let hit = rect_of(&rt, &format!("rail-{id}")).unwrap();
        secondary(&mut rt, hit);
        dismiss(&mut rt, escape);
        assert_eq!(keyboard_at(&rt), Some(pane_key(pane)));
    }
    for escape in [true, false] {
        let hit = rect_of(&rt, "view-Fleet").unwrap();
        secondary(&mut rt, hit);
        dismiss(&mut rt, escape);
        assert_eq!(keyboard_at(&rt).as_deref(), Some("view-Fleet"));
    }
    let (mut rt, agent) = chat_quotes::chat_window((1100., 900.));
    let rail = format!("rail-{agent}");
    rt.update(|_, tx| tx.focus(&rail, false));
    settle(&mut rt, 3);
    for escape in [true, false] {
        let hit = words(&rt, "Did the build pass?").rect;
        secondary(&mut rt, hit);
        dismiss(&mut rt, escape);
        assert_eq!(keyboard_at(&rt).as_deref(), Some(rail.as_str()));
    }
}

#[test]
fn a_context_menu_at_the_bottom_right_stays_inside_the_window() {
    let (width, height) = (1100., 900.);
    let mut rt = window_of((width, height));
    rt.update(|s, _| s.set_shown_root(Node::pane(1, Component::Empty)));
    settle(&mut rt, 3);
    let [x, y, w, h] = rect_of(&rt, &pane_key(1)).unwrap();
    let (px, py) = (x + w - 5., y + h - 5.);
    secondary(&mut rt, [px, py, 0., 0.]);
    let [x, y, w, h] = rect_of(&rt, crate::menu::SURFACE).expect("the pane opened its menu");
    assert!(x >= 0. && y >= 0. && x + w <= width && y + h <= height);
    assert!(
        x < px && y < py,
        "the menu must clamp left and flip up: {:?}",
        [x, y, w, h]
    );
}

#[test]
fn a_script_can_pick_stop_everything_but_cannot_send_even_with_the_dialogs_hold() {
    let (mut rt, id, name) = rail_window();
    rt.update(|s, _| {
        let chat = s.data.chat_of(&id).unwrap();
        let mut page = crate::chat::scenes::running_page();
        page["sender"]["stopAll"] = true.into();
        crate::chat::scenes::hold_page(s, &chat, &page);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.windows.first_mut().gate.look_only();
        s.data.agent_dialogs.calls = Some(Box::new(|op, _| {
            panic!("a menu or confirmation sent {op:?}")
        }));
    });
    settle(&mut rt, 3);
    let hit = rect_of(&rt, &format!("rail-{id}")).unwrap();
    secondary(&mut rt, hit);
    pick(&mut rt, &format!("Stop everything {name} started…"));
    assert!(matches!(
        *rt.state.windows.first().dialog,
        Some(crate::dialog::Dialog::StopEverything(_))
    ));
    let [x, y, w, h] =
        rect_of(&rt, crate::dialog::stop_everything::BUTTON).expect("stop confirmation");
    rt.pointer_down(x + w / 2., y + h / 2.);
    settle(&mut rt, 210);
    rt.pointer_up(x + w / 2., y + h / 2.);
    settle(&mut rt, 3);
    assert!(rt.state.windows.first().gate.looks_only());
}

#[test]
fn neither_the_resting_window_nor_an_open_context_menu_requests_a_frame() {
    let mut rt = window();
    rt.update(|s, _| {
        s.set_shown_root(Node::pane(1, Component::Empty));
        s.model.agents.clear();
    });
    settle(&mut rt, 48);
    assert_eq!(rt.wake_deadline(), None);
    assert!(!rt.frame(1. / 60.), "resting window");
    let hit = pane_header(&rt, 1);
    secondary(&mut rt, hit);
    assert!(rect_of(&rt, crate::menu::SURFACE).is_some());
    settle(&mut rt, 48);
    assert_eq!(rt.wake_deadline(), None);
    assert!(!rt.frame(1. / 60.), "resting menu");
}

#[test]
fn look_only_chat_menu_copy_leaves_the_clipboard_alone() {
    let (mut rt, _) = chat_quotes::chat_window((1100., 900.));
    let clipboard = rune::clipboard::memory();
    clipboard.set_text("unchanged");
    rt.use_clipboard(&clipboard);
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    let message = words(&rt, "Did the build pass?");
    secondary(&mut rt, message.rect);
    assert_eq!(labels(&rt), ["Copy message", "Quote message"]);
    pick(&mut rt, "Copy message");
    assert_eq!(
        clipboard.content().unwrap().text(),
        "unchanged",
        "the look-only window replaced the clipboard"
    );
}

#[test]
fn writable_chat_menu_copy_copies_the_message() {
    let (mut rt, _) = chat_quotes::chat_window((1100., 900.));
    let clipboard = rune::clipboard::memory();
    clipboard.set_text("stale");
    rt.use_clipboard(&clipboard);
    let message = words(&rt, "Did the build pass?");
    secondary(&mut rt, message.rect);
    assert_eq!(labels(&rt), ["Copy message", "Quote message"]);
    pick(&mut rt, "Copy message");
    assert_eq!(
        clipboard.content().unwrap().text(),
        "Did the build pass?",
        "the person's own window did not copy the message"
    );
}

#[test]
fn a_menu_item_runs_once_with_the_pointer_press_that_picks_it() {
    use std::{cell::RefCell, rc::Rc};

    let mut rt = window_of((900., 700.));
    let calls = Rc::new(RefCell::new(Vec::new()));
    let picked = calls.clone();
    rt.update(move |s, tx| {
        let rows = [alfonso_core::menus::Row::Command(())];
        crate::menu::Opened::from_rows_at([80., 100.], "Commands", rows, |()| {
            let picked = picked.clone();
            crate::menu::Item::action("Pick", move |s, tx| {
                assert!(
                    s.windows.get(tx.window_key()).menu.is_none(),
                    "the menu must close before the command runs"
                );
                let at = tx
                    .press_point()
                    .expect("the pick has its own pointer press");
                picked.borrow_mut().push([at.window_x, at.window_y]);
            })
        })
        .unwrap()
        .show(s, tx);
    });
    settle(&mut rt, 3);
    assert!(calls.borrow().is_empty());
    let [x, y, w, h] = rect_of(&rt, "menu-item-0").unwrap();
    let [x, y] = [x + w / 2., y + h / 2.];
    rt.pointer_down(x, y);
    settle(&mut rt, 3);
    assert!(
        calls.borrow().is_empty(),
        "a held press is not a completed click"
    );
    rt.pointer_up(x, y);
    rt.frame(0.);
    assert_eq!(&*calls.borrow(), &[[x, y]], "a pick runs on its click");
    settle(&mut rt, 3);
    assert_eq!(
        &*calls.borrow(),
        &[[x, y]],
        "later frames must not pick again"
    );
}

#[test]
fn escape_from_a_key_opened_menu_returns_focus_to_its_opener() {
    let (mut rt, agent, _) = rail_window();
    let rail = format!("rail-{agent}");
    rt.update(|_, tx| tx.focus(&rail, true));
    settle(&mut rt, 3);
    press_key(&mut rt, Key::ContextMenu);
    assert!(rect_of(&rt, crate::menu::SURFACE).is_some());
    press_key(&mut rt, Key::Escape);
    assert!(rect_of(&rt, crate::menu::SURFACE).is_none());
    assert_eq!(keyboard_at(&rt), Some(rail));
}

/// Rune lets a lone Alt press and F10 open a kit menu bar on Windows and
/// Linux. The app has no menu bar, and Alt belongs to its own keys (Alt with
/// Return interrupts a running reply), so neither may move the keyboard,
/// open a menu or change what the window shows. A `rune_kit::Menubar`
/// added later needs `alt_activation(false)`, or this fails.
#[test]
fn a_lone_alt_or_f10_opens_nothing_and_leaves_the_keyboard_where_it_was() {
    use rune::{Modifier, PhysicalKeyCode};

    type Drawn = Vec<(
        Option<String>,
        String,
        Option<String>,
        Option<String>,
        [f32; 4],
    )>;
    // What a person can find in the window: every element with a key or
    // with words. Unkeyed containers without words are left out: in this
    // window one of them moves on later frames while no key is pressed.
    fn drawn(rt: &Runtime<App>) -> Drawn {
        rt.elements()
            .into_iter()
            .filter(|e| !e.exiting && (e.key.is_some() || e.label.is_some() || e.text.is_some()))
            .map(|e| (e.key, e.role.to_string(), e.label, e.text, e.rect))
            .collect()
    }
    fn changes(before: &Drawn, after: &Drawn) -> String {
        let gone: Vec<_> = before.iter().filter(|e| !after.contains(e)).collect();
        let came: Vec<_> = after.iter().filter(|e| !before.contains(e)).collect();
        if gone.is_empty() && came.is_empty() {
            String::new()
        } else {
            format!("gone {gone:?}, came {came:?}")
        }
    }
    let (mut rt, agent, _) = rail_window();
    let rail = format!("rail-{agent}");
    rt.update(|_, tx| tx.focus(&rail, true));
    settle(&mut rt, 3);
    let before = drawn(&rt);
    settle(&mut rt, 15);
    assert_eq!(
        changes(&before, &drawn(&rt)),
        "",
        "the window changes with no key"
    );
    let alt = Mods {
        alt: true,
        ..Mods::default()
    };
    // As a keyboard sends it: the key itself, pressed and let go.
    for (mods, pressed) in [(alt, true), (Mods::default(), false)] {
        rt.physical_input(PhysicalInput::Modifiers(mods));
        rt.physical_input(PhysicalInput::Key {
            key: PhysicalKeyCode::AltLeft,
            mods,
            pressed,
            repeat: false,
            text: None,
            consumed_mods: Mods::default(),
        });
        settle(&mut rt, 3);
        assert_eq!(
            changes(&before, &drawn(&rt)),
            "",
            "the window changed on Alt's key (pressed: {pressed})"
        );
    }
    // As a script or an assistive tool sends it: the key's own event.
    for (mods, pressed) in [(alt, true), (Mods::default(), false)] {
        rt.key(KeyEvent {
            key: Key::Modifier {
                modifier: Modifier::AltLeft,
                pressed,
            },
            mods,
        });
        settle(&mut rt, 3);
        assert_eq!(
            changes(&before, &drawn(&rt)),
            "",
            "the window changed on Alt's event (pressed: {pressed})"
        );
    }
    press_key(&mut rt, Key::Function(10));
    settle(&mut rt, 3);
    assert!(
        rect_of(&rt, crate::menu::SURFACE).is_none(),
        "a menu opened"
    );
    assert_eq!(keyboard_at(&rt), Some(rail), "the keyboard moved");
    assert_eq!(
        changes(&before, &drawn(&rt)),
        "",
        "the window changed on F10"
    );
}

#[test]
fn sleep_menu_wraps_its_long_note_without_clipping_either_sentence() {
    let (width, height) = (390., 700.);
    let mut rt = window_of((width, height));
    let name = "North Garden".repeat(15);
    rt.update(|s, tx| {
        let agent = &mut s.model.agents[0];
        let id = agent.id.clone();
        agent.name.clone_from(&name);
        crate::shell::rail_hold_times(s, &id, alfonso_core::dnd::HoldKind::Sleep, [50., 70.], tx);
    });
    settle(&mut rt, 3);
    let long = words(
        &rt,
        &format!("{name} ends its turn and gets nothing until it wakes."),
    );
    let short = words(&rt, "Sending it a message wakes it.");
    assert!(long.rect[3] > 2. * short.rect[3], "the note did not wrap");
    for note in [&long, &short] {
        let [x, y, w, h] = note.rect;
        assert!(note.wrap && !note.text_cut);
        assert!(x >= 0. && y >= 0. && x + w <= width && y + h <= height);
        assert_eq!(
            note.visible, note.rect,
            "the note is clipped: {:?}",
            note.text
        );
    }
    assert!(long.rect[1] + long.rect[3] <= short.rect[1] + 0.5);
}

#[test]
fn the_menu_paints_the_floating_panel_ground() {
    let mut rt = window_of((900., 700.));
    let pane = rt.state.view_of(crate::state::FIRST).root.panes()[0].0;
    let hit = pane_header(&rt, pane);
    secondary(&mut rt, hit);
    let surface = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.role == "menu")
        .expect("the pane's menu is drawn");
    assert_eq!(
        surface.fill, rt.state.palette.raised,
        "the menu must use the floating panel ground"
    );
}

/// The menu row that holds the keyboard, by its spoken label. A list of
/// choices draws its rows as radio items.
fn highlighted(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting && e.role.starts_with("menuitem"))
        .and_then(|e| e.label)
}

/// A list of choices opened with the current one highlighted starts the
/// arrows there; with nothing chosen yet, it starts on the first row.
#[test]
fn a_menu_of_choices_opens_on_the_checked_row_or_else_the_first() {
    for (checked, expected) in [(Some(2), "Third"), (None, "First")] {
        let mut rt = window_of((900., 700.));
        rt.update(move |s, tx| {
            let rows = ["First", "Second", "Third"].map(alfonso_core::menus::Row::Command);
            crate::menu::Opened::from_rows_at([200., 200.], "Choices", rows, |label| {
                crate::menu::Item::action(label, |_, _| {})
            })
            .expect("the menu has rows")
            .checked(checked)
            .highlight_checked()
            .show(s, tx);
        });
        settle(&mut rt, 4);
        let rows: Vec<String> = rt
            .elements()
            .into_iter()
            .filter(|e| !e.exiting && e.role.starts_with("menuitem"))
            .filter_map(|e| e.label)
            .collect();
        assert_eq!(rows, ["First", "Second", "Third"]);
        assert_eq!(highlighted(&rt).as_deref(), Some(expected), "{checked:?}");
    }
}
