//! The rail's header and the panels it opens, driven as a person drives
//! them: by pointer on the real controls, and by keyboard. The header's
//! filter mark, the collapsed rail's one button and its menu, and the
//! New menu are here; Filter and sort is in `filter`, what a held press, a
//! second window and the rest of the window keep in `held`, and the ways
//! into the panels from both frames, the command list and the title bar in
//! `entry`.

use alfonso_core::model::Workspace;
use alfonso_core::panes::rail::{Choice, RailList, Sort};
use rune::{ElementInfo, Key, KeyEvent, Mods, Runtime};

use super::{click, rect_of, settle, window_of};
use crate::rail::head::{FILTER_DOT, FILTER_GLYPH, HEAD, LISTS_GLYPH, TITLE_WORDS};
use crate::rail::panel::{FILTER_BUTTON, FIRST_LINE, LISTS_BUTTON, NEW_BUTTON, PANEL};
use crate::rail::{FILTER_SUMMARY, SHOW_ALL};
use crate::state::{App, FIRST};
use crate::ui::scale::RAIL_HEAD;

mod entry;
mod filter;
mod held;
mod rings;
mod scenes;

/// The element keyed `key`, as drawn now.
pub(super) fn element(rt: &Runtime<App>, key: &str) -> Option<ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

/// The element whose key starts `base`, as drawn now: a control whose key
/// ends with a mark of what it was drawn for.
pub(super) fn starting(rt: &Runtime<App>, base: &str) -> Option<ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref().is_some_and(|key| key.starts_with(base)))
}

/// The element holding the keyboard.
pub(super) fn focused(rt: &Runtime<App>) -> Option<ElementInfo> {
    rt.elements().into_iter().find(|e| e.focused && !e.exiting)
}

/// The key of the element holding the keyboard.
pub(super) fn keyboard(rt: &Runtime<App>) -> Option<String> {
    focused(rt).and_then(|e| e.key)
}

/// A key with no modifier, and the frames after it.
pub(super) fn press(rt: &mut Runtime<App>, key: Key) {
    press_with(rt, key, Mods::default());
}

/// Half a second of frames follow the key, so a colour it changed, which
/// Rune eases, has come to rest.
pub(super) fn press_with(rt: &mut Runtime<App>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    settle(rt, 30);
}

/// A click on the element keyed `key`, which must be drawn.
pub(super) fn click_on(rt: &mut Runtime<App>, key: &str) {
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("{key} is drawn"));
    click(rt, rect);
    settle(rt, 2);
}

/// A click on the control whose key starts `base`, which must be drawn.
pub(super) fn click_starting(rt: &mut Runtime<App>, base: &str) {
    let rect = starting(rt, base)
        .unwrap_or_else(|| panic!("{base} is drawn"))
        .rect;
    click(rt, rect);
    settle(rt, 2);
}

/// The row of Filter and sort's tree, or the button that folds one, whose
/// key starts `base`: what it stands for, before the place it stands at.
pub(super) fn tree_row(rt: &Runtime<App>, base: &str) -> Option<ElementInfo> {
    starting(rt, &format!("{base}@"))
}

/// A click on the row or fold button [`tree_row`] finds for `base`.
pub(super) fn click_row(rt: &mut Runtime<App>, base: &str) {
    let rect = tree_row(rt, base)
        .unwrap_or_else(|| panic!("{base} is drawn"))
        .rect;
    click(rt, rect);
    settle(rt, 2);
}

/// Whether a rail panel is open in the first window.
pub(super) fn panel_open(rt: &Runtime<App>) -> bool {
    rt.state.windows.first().rail_panel.is_open()
}

/// The spoken names of the open menu's lines, top to bottom.
pub(super) fn menu_lines(rt: &Runtime<App>) -> Vec<String> {
    let mut lines: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| e.role == "menuitem" && e.path.contains(PANEL) && !e.exiting)
        .collect();
    lines.sort_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
    lines.into_iter().filter_map(|e| e.label).collect()
}

fn workspace(id: &str, name: &str) -> Option<Workspace> {
    Some(Workspace {
        id: id.into(),
        name: name.into(),
    })
}

/// The sample fleet in two workspaces and none: the first two Alfonsos in
/// Alder Studio's project trail-app, the third in its trail-maps,
/// the next three in Birch Lab with no project, and the rest in no
/// workspace.
pub(super) fn placed(s: &mut App) {
    s.model.asks.clear();
    for (at, agent) in s.model.agents.iter_mut().enumerate() {
        agent.pending = Some(0);
        let (space, project) = match at {
            0 | 1 => (
                workspace("alder", "Alder Studio"),
                Some(("desk", "trail-app")),
            ),
            2 => (
                workspace("alder", "Alder Studio"),
                Some(("ios", "trail-maps")),
            ),
            3..=5 => (workspace("birch", "Birch Lab"), None),
            _ => (None, None),
        };
        agent.workspace = space;
        agent.project_id = project.map(|(id, _)| id.to_owned());
        agent.project = project.map_or_else(String::new, |(_, name)| name.to_owned());
    }
}

/// The sample fleet with every Alfonso in the one workspace Solo.
fn solo(s: &mut App) {
    for agent in &mut s.model.agents {
        agent.workspace = workspace("solo", "Solo");
        agent.project_id = None;
        agent.project.clear();
    }
}

/// A window on the sample at a reference size, its fleet laid out by
/// `layout`, its rail open or not.
pub(super) fn rail_window(open: bool, layout: fn(&mut App)) -> Runtime<App> {
    let mut rt = window_of((1280., 800.));
    rt.update(move |s, _| {
        layout(s);
        *s.windows.first_mut().rail_open = open;
    });
    settle(&mut rt, 3);
    rt
}

/// Applies `choices` in the first window, keeping its order.
pub(super) fn choose(rt: &mut Runtime<App>, choices: Vec<Choice>) {
    rt.update(move |s, _| s.windows.first_mut().rail_list.choices = choices);
    settle(rt, 2);
}

/// At the open rail's width, the list switch, Filter and sort, and New stand on one
/// line, at the places and sizes the `RAIL_*` sizes in `ui::scale` give them, with
/// one workspace or none. Applying a filter marks the button without moving
/// the header, the controls or the top of the list.
#[test]
fn the_open_header_keeps_both_lists_filter_and_new_on_one_line() {
    for (layout, choice, named) in [
        (
            (|_: &mut App| {}) as fn(&mut App),
            Choice::NoWorkspace,
            "No workspace",
        ),
        (
            solo as fn(&mut App),
            Choice::Workspace("solo".into()),
            "Solo",
        ),
    ] {
        let mut rt = rail_window(true, layout);
        assert_eq!(rect_of(&rt, HEAD), Some([0., 44., 236., RAIL_HEAD]));
        assert_eq!(rect_of(&rt, "rail-tools"), Some([9., 48., 218., 32.]));
        let title = element(&rt, "rail-show-alfonsos").expect("the first list choice");
        // The splitter addresses the list by key, not by its path under the header.
        let list = element(&rt, "rail-alfonsos").expect("the list below the switch");
        assert_eq!(element(&rt, "rail-fonso-rows").unwrap().role, "listbox");
        assert!(list.rect[1] >= 44. + RAIL_HEAD);
        let filter = element(&rt, FILTER_BUTTON).expect("Filter and sort");
        let new = element(&rt, NEW_BUTTON).expect("New");
        let switch = element(&rt, "rail-list-switch").expect("list switch");
        assert_eq!(switch.rect, [9., 49., 150., 30.]);
        for (key, name, x) in [
            ("rail-show-alfonsos", TITLE_WORDS, 11.),
            ("rail-show-sessions", "Sessions", 84.),
        ] {
            let choice = element(&rt, key).expect("list choice");
            assert_eq!(choice.role, "radio");
            assert_eq!(choice.label.as_deref(), Some(name));
            assert_eq!(choice.rect, [x, 51., 73., 26.]);
            assert!(!choice.disabled);
            let label = rt
                .elements()
                .into_iter()
                .find(|e| !e.exiting && e.path.contains(key) && e.text.as_deref() == Some(name))
                .expect("visible choice name");
            assert!(!label.text_cut);
            assert!(
                label.rect[0] >= x && label.rect[0] + label.rect[2] <= x + 73.,
                "{label:?}"
            );
        }
        assert_eq!(filter.label.as_deref(), Some("Filter and sort"));
        assert_eq!(new.label.as_deref(), Some("New"));
        assert_eq!(filter.rect, [163., 49., 30., 30.]);
        assert_eq!(new.rect, [197., 49., 30., 30.]);
        assert_eq!(new.help.as_deref(), Some("New"));
        assert!((new.rect[0] + new.rect[2] - 227.).abs() < 0.5, "{new:?}");
        assert!((filter.rect[0] + filter.rect[2] + 4. - new.rect[0]).abs() < 0.5);
        assert!(title.rect[0] + title.rect[2] <= filter.rect[0]);
        for rect in [title.rect, filter.rect, new.rect] {
            assert!(rect[1] >= 48. && rect[1] + rect[3] <= 80., "{rect:?}");
        }
        assert!(element(&rt, FILTER_DOT).is_none(), "no filter, no dot");
        let glyph = element(&rt, FILTER_GLYPH).expect("the button's icon");
        assert_eq!(glyph.text_color, Some(rt.state.palette.ink_2));

        choose(&mut rt, vec![choice]);
        assert_eq!(rect_of(&rt, "rail-list-switch"), Some(switch.rect));
        assert_eq!(rect_of(&rt, HEAD), Some([0., 44., 236., RAIL_HEAD]));
        assert_eq!(rect_of(&rt, "rail-tools"), Some([9., 48., 218., 32.]));
        assert_eq!(rect_of(&rt, "rail-alfonsos").unwrap()[1], list.rect[1]);
        let applied = element(&rt, FILTER_BUTTON).expect("Filter and sort");
        let words = format!("Filter and sort. Showing {named}.");
        assert_eq!(applied.label.as_deref(), Some(words.as_str()));
        assert_eq!(applied.help, applied.label);
        assert_eq!(applied.rect, filter.rect);
        assert_eq!(applied.border_color, filter.border_color);
        assert_eq!(applied.fill, filter.fill);
        let dot = element(&rt, FILTER_DOT).expect("an applied filter gets a dot");
        assert_eq!(dot.fill, rt.state.palette.picked_mark, "nobody is hidden");
        let glyph = element(&rt, FILTER_GLYPH).expect("the button's icon");
        assert_eq!(glyph.text_color, Some(rt.state.palette.ink_2));
        assert!(element(&rt, FILTER_SUMMARY).is_none(), "nothing is hidden");
    }
}

/// A screen reader hears the names of up to three known choices. When a
/// choice isn't named anymore, the button describes the count instead.
#[test]
fn the_filter_button_speaks_the_applied_choices() {
    let mut rt = rail_window(true, placed);
    let p = |id: &str| Choice::Project(id.into());
    let w = |id: &str| Choice::Workspace(id.into());
    for (choices, words) in [
        (vec![p("desk")], "trail-app"),
        (vec![p("desk"), p("ios")], "trail-app and trail-maps"),
        (vec![w("alder"), w("birch")], "Alder Studio and Birch Lab"),
        (
            vec![w("alder"), w("birch"), Choice::NoWorkspace],
            "Alder Studio, Birch Lab and No workspace",
        ),
        (
            vec![w("alder"), w("birch"), Choice::NoWorkspace, w("gone")],
            "4 workspaces",
        ),
        (vec![p("desk"), w("birch")], "trail-app and Birch Lab"),
        (
            vec![Choice::NoProject(Some("birch".into()))],
            "Birch Lab / No project",
        ),
        (vec![Choice::NoProject(None)], "No workspace / No project"),
        (vec![w("gone")], "1 selected"),
        // A project chosen inside a workspace chosen whole counts once.
        (vec![w("alder"), p("desk")], "Alder Studio"),
    ] {
        choose(&mut rt, choices.clone());
        let words = format!("Filter and sort. Showing {words}.");
        let tree = rt.accessibility_tree();
        assert!(
            tree.nodes.iter().any(|(_, node)| {
                node.role() == rune::accesskit::Role::Button && node.label() == Some(words.as_str())
            }),
            "{choices:?}: {words}"
        );
    }
}

#[test]
fn the_rail_header_tabs_from_the_list_switch_to_filter_and_new() {
    let mut rt = rail_window(true, placed);
    choose(&mut rt, vec![Choice::Workspace("alder".into())]);
    assert!(rt.accessibility_action("rail-show-alfonsos", rune::accesskit::Action::Focus, None));
    settle(&mut rt, 2);
    for next in ["rail-show-sessions", FILTER_BUTTON, NEW_BUTTON] {
        press(&mut rt, Key::Tab);
        assert_eq!(keyboard(&rt).as_deref(), Some(next));
    }
}

/// Show all is the end of the list's Down stops, reached after the last row.
/// It keeps the order and gives focus back to Filter and sort.
#[test]
fn show_all_after_the_last_row_clears_the_filter_and_returns_focus() {
    let mut rt = window_of((1440., 1080.));
    rt.update(|s, _| {
        placed(s);
        *s.windows.first_mut().rail_open = true;
    });
    rt.update(|s, _| s.windows.first_mut().rail_list.sort = Sort::Project);
    choose(&mut rt, vec![Choice::Project("desk".into())]);
    let button = starting(&rt, SHOW_ALL).expect("Show all");
    assert_eq!(button.label.as_deref(), Some("Show all"));
    assert!(button.path.contains(crate::rail::sight::LIST));
    let row = rt
        .elements()
        .into_iter()
        .filter(|e| e.role == "option" && e.path.contains(crate::rail::sight::LIST) && !e.exiting)
        .max_by(|a, b| a.rect[1].total_cmp(&b.rect[1]))
        .expect("last row");
    assert!(row.rect[1] + row.rect[3] <= button.rect[1]);
    rt.update(|_, tx| tx.focus(row.key.unwrap(), true));
    settle(&mut rt, 2);
    press(&mut rt, Key::Down);
    assert_eq!(keyboard(&rt), button.key);
    press(&mut rt, Key::Text(" ".into()));
    assert_eq!(
        *rt.state.windows.first().rail_list,
        RailList {
            sort: Sort::Project,
            choices: Vec::new()
        }
    );
    assert!(!panel_open(&rt));
    assert!(element(&rt, FILTER_DOT).is_none());
    assert_eq!(keyboard(&rt).as_deref(), Some(FILTER_BUTTON));
    assert_eq!(rect_of(&rt, HEAD).map(|r| r[3]), Some(RAIL_HEAD));
}

/// A long name stays in the spoken label without moving the header controls.
#[test]
fn a_long_name_does_not_move_the_header_and_is_spoken_whole() {
    const LONG: &str = "A workspace with a name far too long for the narrow rail";
    let mut rt = rail_window(true, |s| {
        for agent in &mut s.model.agents {
            agent.workspace = workspace("long", LONG);
        }
    });
    let without = rect_of(&rt, FILTER_BUTTON);
    choose(&mut rt, vec![Choice::Workspace("long".into())]);
    let button = element(&rt, FILTER_BUTTON).unwrap();
    assert_eq!(Some(button.rect), without);
    assert_eq!(
        button.label,
        Some(format!("Filter and sort. Showing {LONG}."))
    );
}

/// Collapsed, the rail's header is one button, named for the list and any
/// filter applied and marked as Filter and sort is while one is; its menu
/// offers Filter and sort, and New, nothing else, with the first line
/// highlighted and no ring after a click; Escape gives the keyboard back
/// to the button.
#[test]
fn the_collapsed_button_offers_only_filter_and_new() {
    let mut rt = rail_window(false, placed);
    assert_eq!(rect_of(&rt, HEAD), Some([0., 44., 64., 40.]));
    let button = element(&rt, LISTS_BUTTON).expect("the list button");
    assert_eq!(button.rect, [7., 48., 50., 32.]);
    assert_eq!(button.label.as_deref(), Some(TITLE_WORDS));
    assert!(element(&rt, FILTER_BUTTON).is_none() && element(&rt, NEW_BUTTON).is_none());
    let glyph = element(&rt, LISTS_GLYPH).expect("its icon");
    assert_eq!(glyph.text_color, Some(rt.state.palette.ink_2));
    assert!(element(&rt, FILTER_DOT).is_none());

    choose(
        &mut rt,
        vec![
            Choice::Project("desk".into()),
            Choice::Project("ios".into()),
        ],
    );
    let button = element(&rt, LISTS_BUTTON).expect("the list button");
    assert_eq!(
        button.label.as_deref(),
        Some("Fonsos. Showing trail-app and trail-maps.")
    );
    let dot = element(&rt, FILTER_DOT).expect("a filter marks the collapsed button");
    assert_eq!(
        dot.fill, rt.state.palette.picked_mark,
        "nobody hidden is waiting"
    );
    let glyph = element(&rt, LISTS_GLYPH).expect("its icon");
    assert_eq!(glyph.text_color, Some(rt.state.palette.ink_2));

    click_on(&mut rt, LISTS_BUTTON);
    assert_eq!(menu_lines(&rt), ["Filter and sort\u{2026}", "New\u{2026}"]);
    assert_eq!(rect_of(&rt, PANEL), Some([69., 47., 206., 80.]));
    let first = focused(&rt).expect("the menu holds the keyboard");
    assert_eq!(first.key.as_deref(), Some(FIRST_LINE));
    assert!(!first.focus_visible, "a click draws no ring");
    press(&mut rt, Key::Escape);
    assert!(!panel_open(&rt));
    assert_eq!(keyboard(&rt).as_deref(), Some(LISTS_BUTTON));

    // Each line opens its own panel in the menu's place, which gives the
    // keyboard back to the collapsed button when it closes.
    click_on(&mut rt, LISTS_BUTTON);
    press(&mut rt, Key::Down);
    assert_eq!(keyboard(&rt).as_deref(), Some("rail-menu-1"), "↓ moves on");
    press(&mut rt, Key::Enter);
    assert!(
        rt.state.windows.first().rail_panel.new_open(),
        "New's menu: open {}, keyboard {:?}",
        panel_open(&rt),
        keyboard(&rt)
    );
    assert_eq!(
        menu_lines(&rt),
        ["Fonso\u{2026}", "Project\u{2026}", "Workspace\u{2026}"]
    );
    assert_eq!(keyboard(&rt).as_deref(), Some(FIRST_LINE));
    press(&mut rt, Key::Escape);
    assert_eq!(keyboard(&rt).as_deref(), Some(LISTS_BUTTON));

    click_on(&mut rt, LISTS_BUTTON);
    click_on(&mut rt, FIRST_LINE);
    assert!(rt.state.windows.first().rail_panel.filtering());
    assert_eq!(
        keyboard(&rt).as_deref(),
        Some(crate::rail::panel::filter::SEARCH)
    );
    press(&mut rt, Key::Escape);
    assert!(!panel_open(&rt));
    assert_eq!(keyboard(&rt).as_deref(), Some(LISTS_BUTTON));
}

/// The New menu stands beside the rail: a heading, Alfonso, a rule, then Project
/// and Workspace, the first highlighted. A press outside closes it and reaches
/// nothing under it; Alfonso opens New Alfonso's first step, with nothing typed and
/// nothing sent; Workspace shows the Projects & Workspaces place.
#[test]
fn the_new_menu_opens_beside_the_rail_and_hands_on_to_new_alfonso() {
    let mut rt = rail_window(true, placed);
    let current = rt.state.current_agent(FIRST).map(str::to_owned);
    click_on(&mut rt, NEW_BUTTON);
    assert_eq!(rect_of(&rt, PANEL), Some([239., 47., 206., 151.]));
    assert_eq!(
        menu_lines(&rt),
        ["Fonso\u{2026}", "Project\u{2026}", "Workspace\u{2026}"]
    );
    let first = focused(&rt).expect("the first line");
    assert_eq!(first.key.as_deref(), Some(FIRST_LINE));
    assert!(!first.focus_visible);
    // A press on another Alfonso's row on the rail only closes the menu.
    let other = crate::rail::order(&rt.state.model, None)
        .into_iter()
        .map(|agent| agent.id.clone())
        .find(|id| Some(id) != current.as_ref())
        .expect("another Fonso");
    click_on(&mut rt, &format!("rail-{other}"));
    assert!(!panel_open(&rt));
    assert_eq!(
        rt.state.current_agent(FIRST).map(str::to_owned),
        current,
        "the press reached nothing under the menu"
    );

    click_on(&mut rt, NEW_BUTTON);
    click_on(&mut rt, FIRST_LINE);
    assert!(!panel_open(&rt));
    assert!(
        crate::panes::commands::new_alfonso::in_steps(rt.state.windows.first().dialog.as_ref()),
        "New Fonso's first step"
    );
    for _ in 0..2 {
        if rt.state.windows.first().dialog.is_some() {
            press(&mut rt, Key::Escape);
        }
    }
    assert!(rt.state.windows.first().dialog.is_none());

    // Workspace… shows the Projects & Workspaces place, where the form
    // that adds a workspace opens.
    click_on(&mut rt, NEW_BUTTON);
    click_on(&mut rt, "rail-menu-2");
    assert!(!panel_open(&rt));
    assert_eq!(
        rt.state.view_of(FIRST).title(),
        alfonso_core::panes::projects::TITLE
    );
}

/// The window's own keys wait while a rail panel is open: the platform's
/// command key with K opens no command list, and the keys that step
/// pages or pick an Alfonso by number do nothing.
#[test]
fn an_open_menu_keeps_the_windows_shortcuts_off() {
    let mut rt = rail_window(true, placed);
    let page = rt.state.view_of(FIRST).id.clone();
    let current = rt.state.current_agent(FIRST).map(str::to_owned);
    click_on(&mut rt, NEW_BUTTON);
    press(&mut rt, Key::Command('k'));
    press(&mut rt, Key::Command('2'));
    press(&mut rt, Key::Text("]".into()));
    assert!(rt.state.windows.first().dialog.is_none(), "no command list");
    assert_eq!(rt.state.view_of(FIRST).id, page);
    assert_eq!(rt.state.current_agent(FIRST).map(str::to_owned), current);
    assert!(panel_open(&rt));
}
