//! Ways into the rail's panels and out of them: the header's controls in
//! both frames the app can draw, the collapsed rail's New handing on to the
//! app's own ways to make an Alfonso, a project or a workspace, the command
//! list's Show [workspace] still narrowing the rail, the title bar's plus
//! still adding a page, and switching to Sessions. Filter and
//! sort reads the Projects registry only while
//! it is open, and keeps the names it read to label what is applied.

use std::sync::{Arc, Mutex};

use alfonso_core::panes::rail::{Choice, RailList, Sort};
use alfonso_core::views::PageInfo as _;
use alfonso_core::wire::Op;
use alfonso_core::wire::projects::Request;
use rune::{Key, Runtime};
use subc_client_rs::CallError;

use super::{
    choose, click_on, click_row, element, keyboard, menu_lines, panel_open, placed, press,
    rail_window, starting, tree_row,
};
use crate::rail::head::{FILTER_DOT, HEAD, LISTS_GLYPH, TITLE_WORDS};
use crate::rail::panel::filter::{APPLY, SEARCH};
use crate::rail::panel::{FILTER_BUTTON, FIRST_LINE, LISTS_BUTTON, NEW_BUTTON, PANEL};
use crate::screen_tests::{click, rect_of, settle};
use crate::state::{App, FIRST, Frame};

/// The lines of the New menu and of the collapsed rail's menu.
const NEW_LINES: [&str; 3] = ["Fonso\u{2026}", "Project\u{2026}", "Workspace\u{2026}"];
const LISTS_LINES: [&str; 2] = ["Filter and sort\u{2026}", "New\u{2026}"];

/// The rail list applied in the first window.
fn applied(rt: &Runtime<App>) -> RailList {
    (*rt.state.windows.first().rail_list).clone()
}

/// A window on the placed sample whose rail is drawn by `frame`, open or
/// not.
fn framed(frame: Frame, open: bool) -> Runtime<App> {
    let mut rt = rail_window(open, placed);
    rt.update(move |s, _| *s.frame = frame);
    settle(&mut rt, 3);
    rt
}

/// The keys of the controls the keyboard can reach inside the element keyed
/// `within`, top to bottom and left to right.
fn controls(rt: &Runtime<App>, within: &str) -> Vec<String> {
    let mut found: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.focusable && e.path.split('/').any(|part| part == within))
        .collect();
    found.sort_by(|a, b| {
        a.rect[1]
            .total_cmp(&b.rect[1])
            .then(a.rect[0].total_cmp(&b.rect[0]))
    });
    found.into_iter().filter_map(|e| e.key).collect()
}

/// With no ready computer, only the list switch mentions Sessions. No menu
/// offers to create one.
fn no_quick_session_entry(rt: &Runtime<App>, when: &str) {
    for e in rt.elements() {
        if e.exiting || !e.path.split('/').any(|part| part == HEAD || part == PANEL) {
            continue;
        }
        let words = [e.label.as_deref(), e.text.as_deref(), e.help.as_deref()];
        assert!(!e.disabled, "{when}: {:?} is disabled", e.key);
        assert_ne!(e.role, "switch", "{when}: {:?} is a switch", e.key);
        if e.path.split('/').any(|part| part == "rail-show-sessions") {
            assert!(e.path.split('/').any(|part| part == HEAD));
            if e.key.as_deref() == Some("rail-show-sessions") {
                assert_eq!(e.focusable, !panel_open(rt), "{when}: Sessions focus");
                assert_eq!(e.label.as_deref(), Some("Sessions"));
            } else {
                assert!(!e.focusable);
                assert_eq!(e.text.as_deref(), Some("Sessions"));
            }
            continue;
        }
        assert!(
            !words
                .iter()
                .flatten()
                .any(|said| said.to_lowercase().contains("session")),
            "{when}: {words:?}"
        );
    }
}

/// Opens the command list, types `command` and runs it with Return.
fn run_command(rt: &mut Runtime<App>, command: &str) {
    press(rt, Key::Command('k'));
    press(rt, Key::Text(command.into()));
    press(rt, Key::Enter);
}

/// The open rail's header opens Filter and sort and the New menu in the
/// app's own frame and in Rune kit's, beside the rail, and Escape gives the
/// keyboard back to the button that opened each; collapsed, both frames
/// draw one button whose menu offers both.
#[test]
fn both_frames_open_the_panels_from_the_rails_header() {
    for frame in [Frame::Own, Frame::Kit] {
        let mut rt = framed(frame, true);
        let head = rect_of(&rt, HEAD).unwrap_or_else(|| panic!("{frame:?}: the header"));

        click_on(&mut rt, FILTER_BUTTON);
        assert!(rt.state.windows.first().rail_panel.filtering(), "{frame:?}");
        assert_eq!(keyboard(&rt).as_deref(), Some(SEARCH), "{frame:?}");
        let panel = rect_of(&rt, PANEL).expect("the panel");
        assert!(
            panel[0] >= head[0] + head[2],
            "{frame:?}: the panel {panel:?} stands beside the rail's header {head:?}"
        );
        press(&mut rt, Key::Escape);
        assert!(!panel_open(&rt), "{frame:?}");
        assert_eq!(keyboard(&rt).as_deref(), Some(FILTER_BUTTON), "{frame:?}");

        click_on(&mut rt, NEW_BUTTON);
        assert_eq!(menu_lines(&rt), NEW_LINES, "{frame:?}");
        assert_eq!(keyboard(&rt).as_deref(), Some(FIRST_LINE), "{frame:?}");
        press(&mut rt, Key::Escape);
        assert!(!panel_open(&rt), "{frame:?}");
        assert_eq!(keyboard(&rt).as_deref(), Some(NEW_BUTTON), "{frame:?}");

        rt.update(|s, _| *s.windows.first_mut().rail_open = false);
        settle(&mut rt, 3);
        assert!(element(&rt, FILTER_BUTTON).is_none(), "{frame:?}");
        click_on(&mut rt, LISTS_BUTTON);
        assert_eq!(menu_lines(&rt), LISTS_LINES, "{frame:?}");
        press(&mut rt, Key::Escape);
        assert_eq!(keyboard(&rt).as_deref(), Some(LISTS_BUTTON), "{frame:?}");
    }
}

/// From the collapsed rail's menu, New opens the New menu, whose lines
/// each hand on to the app's own way to make one, as they do from the open
/// rail: Alfonso to New Alfonso's first step, Project to the question of
/// which workspace while the registry is unread, Workspace to the Projects
/// & Workspaces place. The menu closes first, and the rail list stays as it
/// was.
#[test]
fn new_from_the_collapsed_menu_hands_on_to_each_way_to_make_one() {
    let mut rt = rail_window(false, placed);
    choose(&mut rt, vec![Choice::Workspace("alder".into())]);
    let before = applied(&rt);
    let open_new = |rt: &mut Runtime<App>| {
        click_on(rt, LISTS_BUTTON);
        click_on(rt, "rail-menu-1");
        assert!(rt.state.windows.first().rail_panel.new_open());
        assert_eq!(menu_lines(rt), NEW_LINES);
        assert_eq!(keyboard(rt).as_deref(), Some(FIRST_LINE));
    };
    let close_dialogs = |rt: &mut Runtime<App>| {
        for _ in 0..2 {
            if rt.state.windows.first().dialog.is_some() {
                press(rt, Key::Escape);
            }
        }
        assert!(rt.state.windows.first().dialog.is_none());
    };

    // Alfonso…, by keyboard.
    open_new(&mut rt);
    press(&mut rt, Key::Enter);
    assert!(!panel_open(&rt));
    assert!(
        crate::panes::commands::new_alfonso::in_steps(rt.state.windows.first().dialog.as_ref()),
        "New Fonso's first step"
    );
    close_dialogs(&mut rt);
    assert_eq!(applied(&rt), before);

    // Project…: one workspace chosen whole, but the registry that would
    // confirm it is unread, so the person is asked which.
    open_new(&mut rt);
    click_on(&mut rt, "rail-menu-1");
    assert!(!panel_open(&rt));
    assert!(
        crate::panes::commands::new_project::asks(rt.state.windows.first().dialog.as_ref()),
        "the question of which workspace"
    );
    close_dialogs(&mut rt);
    assert_eq!(applied(&rt), before);

    // Workspace…
    open_new(&mut rt);
    click_on(&mut rt, "rail-menu-2");
    assert!(!panel_open(&rt));
    assert_eq!(
        rt.state.view_of(FIRST).title(),
        alfonso_core::panes::projects::TITLE
    );
    assert_eq!(applied(&rt), before);
}

/// The command list's Show [workspace] and Show every workspace still
/// change the collapsed rail's list, keeping its order: its one button then
/// names the workspace and takes the filter's tint, and loses both again.
#[test]
fn show_a_workspace_from_the_command_list_still_narrows_the_collapsed_rail() {
    let mut rt = rail_window(false, placed);
    rt.update(|s, _| s.windows.first_mut().rail_list.sort = Sort::Name);
    settle(&mut rt, 2);
    run_command(&mut rt, "Show Birch Lab");
    assert_eq!(
        applied(&rt),
        RailList {
            sort: Sort::Name,
            choices: vec![Choice::Workspace("birch".into())],
        }
    );
    let button = element(&rt, LISTS_BUTTON).expect("the list button");
    assert_eq!(button.label.as_deref(), Some("Fonsos. Showing Birch Lab."));
    let glyph = element(&rt, LISTS_GLYPH).expect("its icon");
    assert_eq!(glyph.text_color, Some(rt.state.palette.ink_2));
    assert!(element(&rt, FILTER_DOT).is_some());

    run_command(&mut rt, "Show every workspace");
    assert_eq!(
        applied(&rt),
        RailList {
            sort: Sort::Name,
            choices: Vec::new(),
        }
    );
    let button = element(&rt, LISTS_BUTTON).expect("the list button");
    assert_eq!(button.label.as_deref(), Some(TITLE_WORDS));
    assert!(element(&rt, FILTER_DOT).is_none());
}

fn menu_keeps_arrow(rt: &mut Runtime<App>) {
    for key in controls(rt, PANEL) {
        let [x, y, w, h] = element(rt, &key).unwrap().visible;
        assert!(w > 0. && h > 0., "{key} is not visible");
        rt.pointer_move(x + w / 2., y + h / 2.);
        assert_eq!(rt.cursor(), rune::Cursor::Default, "{key}");
    }
}

/// In both frames, the rail header exposes its controls (the two list choices,
/// Filter and sort and New; collapsed, one button). Switching
/// lists or adding a page leaves the Fonso filter alone.
#[test]
fn rail_header_controls_and_the_title_bars_plus_work_in_both_frames() {
    for frame in [Frame::Own, Frame::Kit] {
        let mut rt = framed(frame, true);
        choose(&mut rt, vec![Choice::Workspace("birch".into())]);
        let open = controls(&rt, HEAD);
        assert_eq!(
            open,
            [
                FILTER_BUTTON,
                NEW_BUTTON,
                "rail-show-alfonsos",
                "rail-show-sessions"
            ],
            "{frame:?}"
        );
        no_quick_session_entry(&rt, &format!("{frame:?} open"));
        let before = applied(&rt);
        let agent = rt.state.current_agent(FIRST).map(str::to_owned);
        click_on(&mut rt, "rail-show-sessions");
        assert!(rt.state.windows.first().quick_sessions.sessions);
        assert_eq!(applied(&rt), before);
        assert_eq!(rt.state.current_agent(FIRST), agent.as_deref());
        assert!(!panel_open(&rt));
        click_on(&mut rt, "rail-show-alfonsos");
        click_on(&mut rt, FILTER_BUTTON);
        no_quick_session_entry(&rt, &format!("{frame:?} Filter and sort"));
        press(&mut rt, Key::Escape);
        click_on(&mut rt, NEW_BUTTON);
        assert_eq!(
            controls(&rt, PANEL),
            ["rail-menu-0", "rail-menu-1", "rail-menu-2"],
            "{frame:?}"
        );
        no_quick_session_entry(&rt, &format!("{frame:?} New"));
        menu_keeps_arrow(&mut rt);
        press(&mut rt, Key::Escape);

        rt.update(|s, _| *s.windows.first_mut().rail_open = false);
        settle(&mut rt, 3);
        assert_eq!(controls(&rt, HEAD), [LISTS_BUTTON], "{frame:?}");
        assert!(element(&rt, "rail-list-switch").is_none());
        no_quick_session_entry(&rt, &format!("{frame:?} collapsed"));
        click_on(&mut rt, LISTS_BUTTON);
        assert_eq!(
            controls(&rt, PANEL),
            ["rail-menu-0", "rail-menu-1"],
            "{frame:?}"
        );
        no_quick_session_entry(&rt, &format!("{frame:?} collapsed menu"));
        menu_keeps_arrow(&mut rt);
        press(&mut rt, Key::Escape);
        assert!(!panel_open(&rt), "{frame:?}");

        let chosen = applied(&rt);
        let pages = |rt: &Runtime<App>| rt.state.views().iter().filter(|v| v.is_page()).count();
        let before = pages(&rt);
        click_on(&mut rt, "new-page");
        let focus = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.role == "option" && e.label.as_deref() == Some("Focus"))
            .unwrap_or_else(|| panic!("{frame:?}: the page templates"));
        click(&mut rt, focus.rect);
        settle(&mut rt, 3);
        assert_eq!(pages(&rt), before + 1, "{frame:?}: a page was added");
        assert_eq!(applied(&rt), chosen, "{frame:?}");
    }
}

/// The picture named workspace-picker shows the rail's Filter and sort
/// open, with the keyboard in its search, where the retired workspace
/// picker used to be shown.
#[test]
fn the_workspace_picker_scene_shows_filter_and_sort() {
    let rt = crate::screen_tests::nothing_touches::scene("workspace-picker", (1280., 800.), None);
    assert!(rt.state.windows.first().rail_panel.filtering());
    assert!(element(&rt, PANEL).is_some());
    assert_eq!(keyboard(&rt).as_deref(), Some(SEARCH));
}

/// The Projects registry's recorded reply: the workspace Studio with its
/// project Atlas, and Field Notes in no workspace. No Alfonso of the sample
/// is in any of them.
fn registry_reply() -> Vec<u8> {
    const SAMPLE: &str = include_str!("../../../fixtures/projects-place-v1/list.json");
    let rows: Vec<serde_json::Value> = serde_json::from_str(SAMPLE).unwrap();
    let list = rows
        .into_iter()
        .find(|row| row["case"] == "list")
        .expect("the recorded list");
    serde_json::to_vec(&list["reply"]).unwrap()
}

/// Nothing reads the Projects registry while Filter and sort is shut.
/// Opening it reads the registry once, and the tree then offers the
/// workspace no Alfonso is in yet. Once that choice is applied and the
/// panel is shut, nothing reads it again, however many frames are drawn;
/// the filter button names the workspace from the registry held in memory, and once
/// no registry is held it can only say "1 selected".
#[test]
fn filter_and_sort_reads_the_registry_only_while_open_and_its_names_label_the_button() {
    let asked: Arc<Mutex<Vec<Op>>> = Arc::default();
    let mut rt = rail_window(true, placed);
    let record = asked.clone();
    rt.update(move |s, _| {
        s.data.projects.calls = Some(Arc::new(
            move |request: Request| -> Result<Vec<u8>, CallError> {
                record.lock().unwrap().push(request.op());
                Ok(registry_reply())
            },
        ));
    });
    settle(&mut rt, 20);
    assert!(
        asked.lock().unwrap().is_empty(),
        "no read while the panel is shut"
    );

    click_on(&mut rt, FILTER_BUTTON);
    let studio = "rail-tick-w-wk-studio";
    for _ in 0..60 {
        if tree_row(&rt, studio).is_some() {
            break;
        }
        rt.frame(1. / 60.);
    }
    assert!(tree_row(&rt, studio).is_some(), "Studio, from the registry");
    assert_eq!(*asked.lock().unwrap(), [Op::ProjectsEnumerate]);
    click_row(&mut rt, studio);
    let apply = starting(&rt, APPLY).expect("Apply");
    click(&mut rt, apply.rect);
    settle(&mut rt, 2);
    assert!(!panel_open(&rt));
    assert_eq!(
        applied(&rt).choices,
        [Choice::Workspace("wk-studio".into())]
    );
    assert_eq!(
        element(&rt, FILTER_BUTTON).and_then(|e| e.label).as_deref(),
        Some("Filter and sort. Showing Studio.")
    );

    settle(&mut rt, 30);
    assert_eq!(
        *asked.lock().unwrap(),
        [Op::ProjectsEnumerate],
        "no read once the panel is shut, and none for each frame drawn"
    );
    assert_eq!(
        element(&rt, FILTER_BUTTON).and_then(|e| e.label).as_deref(),
        Some("Filter and sort. Showing Studio.")
    );

    rt.update(|s, _| s.data.projects.registry = None);
    settle(&mut rt, 2);
    assert_eq!(
        element(&rt, FILTER_BUTTON).and_then(|e| e.label).as_deref(),
        Some("Filter and sort. Showing 1 selected."),
        "without the registry, nothing names the workspace"
    );
}
