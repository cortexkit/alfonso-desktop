//! Two windows on the shared pages. A window's picks and tabs are its own;
//! a page command or layout edit in one window leaves every window's own
//! data right before the other draws again. Each check here runs with no
//! frame or event of the other window between the change and the check.

use alfonso_core::history::{History, Place};
use alfonso_core::menus::RailGroupAction;
use alfonso_core::views::{Component, LayoutSnapshot, PageAction, PageDrag};
use rune::{Key, KeyEvent, Mods, Runtime, Tx};

use super::window_of;
use crate::state::{App, GapDrag};
use crate::views::NodeView as _;

/// The first window, as a handler running in it names it.
const A: Option<&str> = None;
/// The second window's key.
const B: &str = "b";

fn two() -> Runtime<App> {
    let mut rt = window_of((1440., 900.));
    rt.update(|s, _| s.open_test_window(B));
    rt
}

/// Runs `act` as a handler of window B.
fn in_b(rt: &mut Runtime<App>, act: impl FnOnce(&mut App, &mut Tx)) {
    rt.set_window_key(Some(B));
    rt.update(act);
    rt.set_window_key(None);
}

fn agents(s: &App) -> Vec<String> {
    s.model
        .agents
        .iter()
        .map(|agent| agent.id.clone())
        .collect()
}

/// The Alfonso group `group` shows in a window.
fn shows(s: &App, key: Option<&str>, group: u64) -> String {
    s.view_of(key)
        .root
        .group_subjects()
        .into_iter()
        .find(|(id, _)| *id == group)
        .map(|(_, agent)| agent.to_string())
        .unwrap_or_default()
}

/// The Alfonso the shared page holds for group `group`.
fn held(s: &App, page: &str, group: u64) -> String {
    s.pages
        .get(page)
        .unwrap()
        .root
        .groups()
        .into_iter()
        .find(|(id, _)| *id == group)
        .map(|(_, agent)| agent)
        .unwrap_or_default()
}

/// The tab pane `pane` shows in a window.
fn tab(s: &App, key: Option<&str>, pane: u64) -> Component {
    s.view_of(key).root.pane_tabs(pane).unwrap().0
}

/// The views a window's Back reaches, newest first. This spends the history.
fn back_views(s: &mut App, key: Option<&str>) -> Vec<String> {
    let mut here = Place {
        view: s.view_of(key).id.clone(),
        groups: Vec::new(),
        tabs: Vec::new(),
        focus: String::new(),
        dialogs: Vec::new(),
        settings: None,
        analytics: None,
    };
    let history: &mut History = &mut s.windows.get_mut(key).pages.history;
    let mut seen = Vec::new();
    while let Some(to) = history.back(here) {
        seen.push(to.view.clone());
        here = to;
    }
    seen
}

fn undo(s: &mut App, tx: &mut Tx) {
    let undo = KeyEvent {
        key: Key::Command('z'),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    };
    assert!(crate::layout_mode::key(s, &undo, tx));
}

fn can_undo(s: &App, key: Option<&str>, page: &str) -> bool {
    s.windows
        .get(key)
        .pages
        .layouts
        .get(page)
        .is_some_and(|history| history.can_take(false))
}

/// The Focus page's one group and its tabbed pane, and an Alfonso other
/// than the one the group holds.
fn focus_page(s: &App) -> (u64, u64, String) {
    let root = &s.pages.get("Focus").unwrap().root;
    let group = root.groups()[0].0;
    let pane = root
        .panes()
        .into_iter()
        .find(|(pane, _)| !root.tabs_of(*pane).is_empty())
        .unwrap()
        .0;
    let other = agents(s)
        .into_iter()
        .find(|agent| *agent != held(s, "Focus", group))
        .unwrap();
    (group, pane, other)
}

#[test]
fn a_pick_or_a_tab_changes_only_the_window_that_made_it_never_the_page() {
    let mut rt = two();
    let (group, pane, other) = focus_page(&rt.state);
    let default = held(&rt.state, "Focus", group);
    rt.update(|s, _| assert!(s.pick_agent(A, group, &other)));
    in_b(&mut rt, |s, tx| {
        assert!(s.next_pane_tab(tx.window_key(), pane))
    });
    let s = &mut rt.state;
    assert_eq!(held(s, "Focus", group), default, "a pick wrote the page");
    assert_eq!(
        s.pages
            .get("Focus")
            .unwrap()
            .root
            .pane_tabs(pane)
            .unwrap()
            .0,
        Component::Chat,
        "a tab wrote the page"
    );
    assert_eq!(
        (shows(s, A, group), shows(s, Some(B), group)),
        (other.clone(), default)
    );
    assert_eq!(tab(s, A, pane), Component::Chat);
    assert_ne!(tab(s, Some(B), pane), Component::Chat);
    // What a window does follows what it shows: a pane of the group
    // taking A's keyboard puts A's pick in focus.
    s.pane_focus(A, pane, true);
    assert_eq!(*s.windows.get(A).focus, other);
}

#[test]
fn closing_a_page_in_one_window_moves_the_other_off_it_at_once() {
    let mut rt = two();
    rt.update(|s, _| {
        s.note_place();
        s.show_view("Transcripts");
        s.note_place();
        let group = s.view_of(crate::state::FIRST).root.groups()[0].0;
        let other = agents(s).pop().unwrap();
        s.pick_agent(A, group, &other);
        let pane = s.view_of(crate::state::FIRST).root.group_panes(group)[0].0;
        s.pane_focus(A, pane, true);
    });
    in_b(&mut rt, |s, tx| {
        s.open_view("Transcripts", tx);
        crate::pages::act(s, PageAction::Close, tx);
    });
    let s = &mut rt.state;
    assert!(s.pages.get("Transcripts").is_none());
    let a = s.windows.get(A);
    assert_eq!(
        a.pages.shown, "Focus",
        "A went to the closed page's neighbour"
    );
    assert_eq!(a.view.id, "Focus", "A's copy of its page followed");
    assert!(a.pages.choices.get("Transcripts").is_none());
    assert_eq!(*a.focused_pane, None);
    assert!(a.blur_due, "A gives the keyboard back on its next frame");
    assert!(!back_views(s, A).contains(&"Transcripts".to_string()));
}

#[test]
fn a_page_closed_under_an_open_rename_closes_it_and_reopen_brings_back_each_windows_choices() {
    let mut rt = two();
    let (group, pane, other) = focus_page(&rt.state);
    rt.update(|s, _| {
        s.pick_agent(A, group, &other);
        s.show_tab(A, pane, Component::Artifacts);
        crate::dialog::rename_page::open(s, crate::state::FIRST);
    });
    assert!(rt.state.windows.get(A).dialog.is_some());
    in_b(&mut rt, |s, tx| crate::pages::act(s, PageAction::Close, tx));
    let s = &rt.state;
    assert!(
        s.windows.get(A).dialog.is_none(),
        "the Rename of a closed page closed"
    );
    assert_eq!(s.windows.get(A).pages.shown, "Transcripts");
    in_b(&mut rt, |s, tx| {
        crate::pages::act(s, PageAction::Reopen, tx)
    });
    let s = &mut rt.state;
    assert_eq!(s.views()[0].id, "Focus", "Reopen gives the page its own id");
    assert_eq!(
        s.windows.get(A).pages.shown,
        "Transcripts",
        "only B moved to it"
    );
    s.show_view("Focus");
    assert_eq!(shows(s, A, group), other);
    assert_eq!(tab(s, A, pane), Component::Artifacts);
    assert_eq!(shows(s, Some(B), group), held(s, "Focus", group));
    assert_eq!(tab(s, Some(B), pane), Component::Chat);
}

#[test]
fn a_duplicate_carries_only_the_duplicating_windows_picks_and_tabs() {
    let mut rt = two();
    let (group, pane, other) = focus_page(&rt.state);
    rt.update(|s, tx| {
        s.pick_agent(A, group, &other);
        s.show_tab(A, pane, Component::Artifacts);
        crate::pages::act(s, PageAction::Duplicate, tx);
    });
    let s = &mut rt.state;
    let copy = s.view_of(crate::state::FIRST).id.clone();
    assert_ne!(copy, "Focus");
    assert_eq!(
        (shows(s, A, group), tab(s, A, pane)),
        (other, Component::Artifacts)
    );
    assert_eq!(
        held(s, &copy, group),
        held(s, "Focus", group),
        "nothing was written to the copy"
    );
    s.show_view_in(Some(B), &copy);
    assert_eq!(shows(s, Some(B), group), held(s, "Focus", group));
    assert_eq!(tab(s, Some(B), pane), Component::Chat);
}

#[test]
fn reset_takes_the_resetting_windows_alfonsos_and_clears_every_windows_choices() {
    let mut rt = two();
    let (group, pane, other) = focus_page(&rt.state);
    rt.update(|s, _| {
        s.pick_agent(A, group, &other);
        s.show_tab(A, pane, Component::Work);
    });
    in_b(&mut rt, |s, tx| {
        s.show_tab(tx.window_key(), pane, Component::Work);
        crate::layout_mode::pane_action(s, pane, alfonso_core::menus::PaneAction::SplitRight, tx);
    });
    assert!(can_undo(&rt.state, Some(B), "Focus"));
    let split = rt.state.page_of(A).root.clone();
    rt.update(|s, tx| crate::pages::act(s, PageAction::Reset, tx));
    let s = &rt.state;
    assert_eq!(
        held(s, "Focus", group),
        other,
        "the Reset filled from A's pick"
    );
    for key in [A, Some(B)] {
        assert_eq!(s.view_of(key).id, "Focus", "both windows stay on the page");
        assert_eq!(shows(s, key, group), other);
        assert_eq!(
            tab(s, key, pane),
            Component::Chat,
            "both are on the default tab"
        );
        assert!(
            s.windows
                .get(key)
                .pages
                .choices
                .get("Focus")
                .is_none_or(|choices| { choices.picks.is_empty() && choices.tabs.is_empty() })
        );
    }
    assert!(
        !can_undo(s, Some(B), "Focus"),
        "B's undo would put back a whole layout"
    );
    assert!(can_undo(s, A, "Focus"));
    rt.update(undo);
    let s = &rt.state;
    assert_eq!(
        s.page_of(A).root.shape(),
        split.shape(),
        "A's undo put the split back"
    );
    assert_eq!(
        shows(s, A, group),
        other,
        "a surviving group keeps what A shows now"
    );
}

#[test]
fn a_reset_that_keeps_the_shape_records_no_undo_and_clears_no_window() {
    let mut rt = two();
    let (_, pane, _) = focus_page(&rt.state);
    in_b(&mut rt, |s, tx| {
        crate::layout_mode::pane_action(s, pane, alfonso_core::menus::PaneAction::SplitRight, tx);
        undo(s, tx);
    });
    let redo = |s: &App| {
        s.windows
            .get(Some(B))
            .pages
            .layouts
            .get("Focus")
            .is_some_and(|history| history.can_take(true))
    };
    assert!(redo(&rt.state));
    rt.update(|s, tx| crate::pages::act(s, PageAction::Reset, tx));
    assert!(!can_undo(&rt.state, A, "Focus"));
    assert!(redo(&rt.state), "B's redo stays");
}

#[test]
fn reordering_keeps_every_window_on_its_page_and_ends_the_others_title_drag() {
    let mut rt = two();
    rt.update(|s, _| {
        s.note_place();
        s.show_view("Transcripts");
        s.note_place();
        s.windows.first_mut().pages.title_drag = Some(());
    });
    in_b(&mut rt, |s, tx| {
        crate::pages::act(s, PageAction::MoveRight, tx)
    });
    let s = &mut rt.state;
    assert_eq!(s.views()[1].id, "Focus", "B moved its page");
    let a = s.windows.get(A);
    assert_eq!(a.pages.shown, "Transcripts");
    assert!(
        a.pages.title_drag.is_none(),
        "A's drag of a title tab ended"
    );
    assert_eq!(
        back_views(s, A),
        ["Focus"],
        "Back still reaches the moved page"
    );
}

#[test]
fn a_page_closed_in_another_window_leaves_back_while_a_moved_one_stays() {
    let mut rt = two();
    rt.update(|s, _| {
        s.note_place();
        s.show_view("Transcripts");
        s.note_place();
    });
    in_b(&mut rt, |s, tx| crate::pages::act(s, PageAction::Close, tx));
    let s = &mut rt.state;
    assert_eq!(s.windows.get(A).pages.shown, "Transcripts");
    assert!(
        back_views(s, A).is_empty(),
        "Back does not visit the closed page"
    );
}

#[test]
fn removing_a_group_from_one_window_lets_go_of_it_in_the_other() {
    let mut rt = two();
    let mut group = 0;
    rt.update(|s, _| {
        s.show_view("Transcripts");
        group = s.view_of(crate::state::FIRST).root.groups()[1].0;
        let pane = s.view_of(crate::state::FIRST).root.group_panes(group)[0].0;
        s.pane_focus(A, pane, true);
        let other = agents(s).pop().unwrap();
        s.pick_agent(A, group, &other);
        let page = s.view_of(crate::state::FIRST).id.clone();
        let zoom = s
            .windows
            .first_mut()
            .pages
            .zooms
            .entry(page.clone())
            .or_default();
        zoom.group = Some(group);
        let menu = crate::menu::Opened::new("pane".into(), "Pane commands", Vec::new());
        *s.windows.first_mut().menu = Some(menu.bound_to(page, Some(pane)));
    });
    in_b(&mut rt, |s, tx| {
        s.show_view_in(tx.window_key(), "Transcripts");
        crate::layout_mode::remove_group(s, group, tx);
    });
    let s = &rt.state;
    assert!(s.page_of(A).root.find(group).is_none());
    let a = s.windows.get(A);
    assert_eq!(a.pages.shown, "Transcripts");
    assert_eq!(*a.focused_pane, None);
    assert!(a.blur_due);
    assert_eq!(s.zoom().group, None);
    assert!(!a.pages.last_group.values().any(|kept| *kept == group));
    assert!(
        a.pages
            .choices
            .get("Transcripts")
            .is_none_or(|choices| !choices.picks.contains_key(&group))
    );
    assert!(a.menu.is_none(), "the menu for the removed pane closed");
}

#[test]
fn a_tab_whose_component_left_the_pane_falls_back_to_the_pages_tab() {
    let mut rt = two();
    let (_, pane, _) = focus_page(&rt.state);
    rt.update(|s, _| assert!(s.show_tab(A, pane, Component::Work)));
    in_b(&mut rt, |s, tx| {
        crate::layout_mode::replace(s, pane, Component::Board, tx)
    });
    let s = &rt.state;
    assert_eq!(
        s.view_of(A)
            .root
            .panes()
            .iter()
            .find(|(id, _)| *id == pane)
            .unwrap()
            .1,
        Component::Board
    );
    assert!(
        s.windows
            .get(A)
            .pages
            .choices
            .get("Focus")
            .is_none_or(|choices| choices.tabs.is_empty())
    );
}

#[test]
fn a_shape_change_ends_the_other_windows_undo_and_drags_but_a_level_change_does_not() {
    let mut rt = two();
    let (group, pane, other) = focus_page(&rt.state);
    rt.update(|s, tx| {
        crate::layout_mode::pane_action(s, pane, alfonso_core::menus::PaneAction::SplitRight, tx);
        let before = LayoutSnapshot::new(s.page_of(A));
        s.windows.first_mut().pages.gap_drag = Some(PageDrag {
            page: "Focus".into(),
            drag: GapDrag {
                path: "root".into(),
                at: 0,
                sizes: Vec::new(),
                least: Vec::new(),
                before,
            },
        });
    });
    let level = crate::chat::levels::Detail {
        level: Some(crate::chat::levels::Level::Everything),
        ..Default::default()
    };
    in_b(&mut rt, |s, tx| {
        s.edit_page(tx.window_key(), "Focus", false, |page| {
            page.edit_root(|root| root.set_chat_detail(pane, level))
                .then_some(())
        });
    });
    assert!(
        can_undo(&rt.state, A, "Focus"),
        "a level change is no reshape"
    );
    assert!(rt.state.windows.get(A).pages.gap_drag.is_some());
    rt.update(undo);
    let s = &rt.state;
    assert_eq!(
        s.page_of(A).root.chat_detail(pane),
        Some(level),
        "B's level stays"
    );
    rt.update(|s, tx| {
        crate::layout_mode::pane_action(s, pane, alfonso_core::menus::PaneAction::SplitRight, tx);
        let before = LayoutSnapshot::new(s.page_of(A));
        s.windows.first_mut().pages.gap_drag = Some(PageDrag {
            page: "Focus".into(),
            drag: GapDrag {
                path: "root".into(),
                at: 0,
                sizes: Vec::new(),
                least: Vec::new(),
                before,
            },
        });
    });
    // A group added with every leaf kept is still a new shape.
    in_b(&mut rt, |s, tx| {
        crate::layout_mode::add_group(s, &other, tx)
    });
    let s = &rt.state;
    assert!(!can_undo(s, A, "Focus"), "A's undo would erase B's group");
    assert!(
        s.windows.get(A).pages.gap_drag.is_none(),
        "A's gap drag ended"
    );
    let groups = s.page_of(A).root.groups();
    assert_eq!(
        (groups.len(), groups[1].1.as_str()),
        (2, other.as_str()),
        "B's group stays"
    );
    assert_eq!(groups[0].0, group);
}

#[test]
fn undo_after_another_window_reshaped_the_page_off_screen_keeps_that_edit() {
    let mut rt = two();
    let (_, pane, _) = focus_page(&rt.state);
    rt.update(|s, tx| {
        crate::layout_mode::pane_action(s, pane, alfonso_core::menus::PaneAction::SplitRight, tx);
        s.open_view("Fleet", tx);
    });
    in_b(&mut rt, |s, tx| {
        crate::layout_mode::pane_action(s, pane, alfonso_core::menus::PaneAction::SplitDown, tx);
    });
    let edited = rt.state.page_of(Some(B)).root.clone();
    rt.update(|s, tx| {
        s.open_view("Focus", tx);
        undo(s, tx);
    });
    assert_eq!(rt.state.page_of(A).root, edited);
}

#[test]
fn the_rail_group_row_follows_the_invoking_windows_alfonsos() {
    let mut rt = two();
    let (group, _, other) = focus_page(&rt.state);
    let default = held(&rt.state, "Focus", group);
    rt.update(|s, _| assert!(s.pick_agent(A, group, &other)));
    let s = &rt.state;
    let row = crate::layout_mode::rail_group(s, A, &other).unwrap();
    assert_eq!(
        (row.page.as_str(), row.action),
        ("Focus", RailGroupAction::Remove(group))
    );
    let row = crate::layout_mode::rail_group(s, A, &default).unwrap();
    assert_eq!(row.action, RailGroupAction::Add);
    rt.update(|s, tx| crate::layout_mode::act_on_rail_group(s, &default, &row, tx));
    let groups = rt.state.page_of(A).root.groups();
    assert_eq!(groups.len(), 2);
    let added = groups[1].0;
    assert_eq!(groups[1].1, default, "the new group holds the named Fonso");
    assert_eq!(
        (
            shows(&rt.state, Some(B), group),
            shows(&rt.state, Some(B), added)
        ),
        (default.clone(), default.clone())
    );
    let row = crate::layout_mode::rail_group(&rt.state, Some(B), &default).unwrap();
    assert_eq!(
        row.action,
        RailGroupAction::Remove(group),
        "B removes the first in reading order"
    );
    in_b(&mut rt, |s, tx| {
        crate::layout_mode::act_on_rail_group(s, &default, &row, tx)
    });
    let s = &rt.state;
    assert_eq!(
        s.page_of(A)
            .root
            .groups()
            .into_iter()
            .map(|(id, _)| id)
            .collect::<Vec<_>>(),
        [added]
    );
}

#[test]
fn a_rail_group_row_keeps_its_page_by_id_and_takes_nothing_once_it_is_gone() {
    let mut rt = two();
    let (group, _, other) = focus_page(&rt.state);
    rt.update(|s, _| s.show_view("Fleet"));
    let row = crate::layout_mode::rail_group(&rt.state, A, &other).unwrap();
    assert_eq!(
        (row.page.as_str(), row.action),
        ("Focus", RailGroupAction::Add)
    );
    in_b(&mut rt, |s, tx| {
        s.open_view("Focus", tx);
        crate::pages::act(s, PageAction::MoveRight, tx);
    });
    rt.update(|s, tx| crate::layout_mode::act_on_rail_group(s, &other, &row, tx));
    let s = &rt.state;
    assert_eq!(
        s.view_of(crate::state::FIRST).id,
        "Focus",
        "A opened the page the row was bound to"
    );
    assert_eq!(s.pages.get("Focus").unwrap().root.groups().len(), 2);
    // Removing the group just added, after B has left it the page's only one.
    let added = s.pages.get("Focus").unwrap().root.groups()[1].0;
    let row = crate::layout_mode::rail_group(s, A, &other).unwrap();
    assert_eq!(row.action, RailGroupAction::Remove(added));
    in_b(&mut rt, |s, tx| {
        crate::layout_mode::remove_group(s, group, tx)
    });
    let before = rt.state.pages.get("Focus").unwrap().root.clone();
    rt.update(|s, tx| crate::layout_mode::act_on_rail_group(s, &other, &row, tx));
    assert_eq!(
        rt.state.pages.get("Focus").unwrap().root,
        before,
        "an only group stays"
    );
    // A page closed under the row: its choice writes nothing.
    let row = crate::layout_mode::rail_group(&rt.state, A, &other).unwrap();
    in_b(&mut rt, |s, tx| {
        s.open_view("Focus", tx);
        crate::pages::act(s, PageAction::Close, tx);
    });
    let views: Vec<_> = rt
        .state
        .views()
        .iter()
        .map(|view| view.root.clone())
        .collect();
    rt.update(|s, tx| crate::layout_mode::act_on_rail_group(s, &other, &row, tx));
    let after: Vec<_> = rt
        .state
        .views()
        .iter()
        .map(|view| view.root.clone())
        .collect();
    assert_eq!(after, views);
}

#[test]
fn with_no_tab_page_holding_a_group_the_rail_has_no_group_row() {
    let mut rt = window_of((1440., 900.));
    let agent = agents(&rt.state)[0].clone();
    rt.update(|s, tx| {
        for page in ["Focus", "Transcripts"] {
            s.open_view(page, tx);
            crate::pages::act(s, PageAction::Close, tx);
        }
    });
    assert!(crate::layout_mode::rail_group(&rt.state, A, &agent).is_none());
}

#[test]
fn a_listed_fleet_without_a_picked_alfonso_drops_the_pick_for_good() {
    use alfonso_core::wire::fleet::IdentityUpdate;
    let mut rt = two();
    let (group, _, other) = focus_page(&rt.state);
    rt.update(|s, _| {
        s.pick_agent(A, group, &other);
        s.data
            .apply_fleet_identity(IdentityUpdate::Listed(Vec::new()));
        s.follow_fleet();
    });
    let picks = |s: &App| {
        s.windows
            .get(A)
            .pages
            .choices
            .get("Focus")
            .is_some_and(|choices| !choices.picks.is_empty())
    };
    assert!(
        !picks(&rt.state),
        "a complete list without the Fonso drops the pick"
    );
}

/// One Settings review shared by two windows. The window that begins a
/// review owns it: only that window sees its plan, approves or cancels it,
/// and its leaving or closing ends it unsent. Another window on the same
/// draft finds it locked and says why; on another draft it may edit but not
/// review. The settings driver's requests are recorded, never sent, and
/// every plan reply is Subconscious's pinned `plan-edit.json`, read as a
/// live reply is.
mod settings_review {
    use std::time::Instant;

    use alfonso_core::gate::{Gate, Operation};
    use alfonso_core::panes::settings::levels::{Half, Read};
    use alfonso_core::panes::settings::review::{ApplyAnswer, PlanId};
    use alfonso_core::panes::settings::{Page, words};
    use alfonso_core::wire::Link;
    use alfonso_core::wire::settings::{
        DraftKey, EditAction, Level, Show, WatchEvent, decode_schema, decode_watch,
    };
    use rune::{Env, Runtime, Tx};
    use serde_json::{Value, json};
    use subc_client_rs::ConfigPlanView;

    use crate::placement::WindowFile;
    use crate::screen_tests::{click, rect_of, settle, top_of};
    use crate::source::settings_reads::{
        Driver, Request, plan_answer, take_level_apply, take_level_plan, take_schema, take_shows,
        take_watch,
    };
    use crate::state::{App, OPTIONS, Options};
    use crate::views::Component;

    /// The module of the pinned plan, and another with the same settings.
    const MODULE: &str = "demo";
    const OTHER: &str = "spare";
    /// The controls the Settings page draws for the review.
    const REVIEW: &str = "settings-review-edits";
    const DISCARD: &str = "settings-discard";
    const APPROVE: &str = "settings-approve";
    const CARD: &str = "settings-review-card";

    fn pinned() -> Value {
        serde_json::from_slice(include_bytes!(
            "../../fixtures/config-settings-v1/plan-edit.json"
        ))
        .unwrap()
    }

    /// The person's settings of `module` at Everywhere.
    fn key(module: &str) -> DraftKey {
        DraftKey::new(module, Level::User)
    }

    /// The pinned plan's digest, which Approve authorizes.
    fn digest() -> String {
        pinned()["reply"]["view"]["digest"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    /// What a press of Approve on the pinned plan's card authorizes.
    fn approval() -> Operation {
        Operation {
            kind: "config.apply",
            target: digest(),
            choice: "Approve".into(),
        }
    }

    /// One half of `read`'s answer as `plan-edit.json`'s exchange read the
    /// person's settings: their own file sets `/limit` to 1, over the
    /// default of 1, at generation 0.
    fn show(read: &Read, half: Half) -> Show {
        let target = read.target(half);
        let (source, layers) = match half {
            Half::Shown => ("user", json!([{"layer": "user", "document": {"limit": 1}}])),
            Half::Above => ("default", json!([])),
        };
        serde_json::from_value(json!({
            "module_id": read.key().module_id, "project_id": target.project_id,
            "through": target.through, "base_generation": 0,
            "effective": {"limit": 1}, "sources": {"/limit": source},
            "layers": layers, "stamped": false, "pending_plan": null
        }))
        .unwrap()
    }

    /// A settings watch resync listing both modules, adopted and managed
    /// here, at generation 0, from a Subconscious with `stamped: false`,
    /// as the pinned exchange was made.
    fn resync() -> WatchEvent {
        let rows: Vec<Value> = [MODULE, OTHER]
            .iter()
            .map(|module| {
                json!({"module_id": module, "status": "adopted", "gated": true,
                       "approved_generation": 0, "active_generation": 0})
            })
            .collect();
        let watch = json!({"op": "config.watch", "event": "resync", "stamped": false,
                           "modules": rows});
        decode_watch(&serde_json::to_vec(&watch).unwrap())
            .unwrap()
            .unwrap()
    }

    /// Two windows on Settings over the design sample, A the main window
    /// and B one opened beside it, each with its gate settled.
    struct Two {
        rt: Runtime<App>,
        b: String,
        /// Requests already looked through for reads to answer.
        seen: usize,
    }

    impl Two {
        /// A and B on the module pages `a` and `b`, their reads answered.
        fn on(a: &str, b: &str) -> Self {
            let _ = OPTIONS.set(Options {
                sample: true,
                ..Options::default()
            });
            crate::windows::let_tests_open_windows();
            let file = WindowFile::chosen(None, Vec::new());
            let app = crate::placement::start(crate::app(), file, &[], false);
            let mut rt = app.headless_runtime((1728., 1080.), Env::new(false, 1.));
            rt.set_wheel_glide(false);
            rt.frame(0.);
            let exchange = pinned();
            let previous =
                &exchange["reply"]["view"]["plan"]["changeset"]["apply_plan"]["previous"];
            let declared =
                previous["{\"Declaration\":\"demo\"}"]["value"]["value"]["value"]["schema"].clone();
            let page = a.to_owned();
            rt.update(move |s, tx| {
                s.settings_reads.calls = Some(Vec::new());
                s.settings_reads.now = Some(Instant::now());
                s.settings_waiting.calls = Some(Vec::new());
                *s.data.link = Link::Connected {
                    modules: 5,
                    ready: 5,
                };
                take_watch(&mut s.data, resync());
                for module in [MODULE, OTHER] {
                    let schema = json!({"module_id": module, "schema_digest": "recorded",
                                        "schema": declared});
                    let schema = decode_schema(&serde_json::to_vec(&schema).unwrap()).unwrap();
                    take_schema(&mut s.data, module.into(), Ok(schema));
                }
                s.open_view_keyed(crate::views::SETTINGS_PLACE, tx);
                s.windows.get_mut(tx.window_key()).panes.settings.page = Page::Module(page);
            });
            rt.update(crate::windows::new_window);
            let keys = rt.shared_window_keys();
            assert_eq!(keys.len(), 1, "one window beside A");
            let b_key = keys[0].to_owned();
            let page = b.to_owned();
            let key = b_key.clone();
            rt.update(move |s, _| {
                s.windows.get_mut(Some(key.as_str())).panes.settings.page = Page::Module(page);
                let now = crate::gate::now(s);
                for window in s.windows.iter_mut() {
                    *window.gate = Gate::settled(now);
                }
            });
            let mut two = Self {
                rt,
                b: b_key,
                seen: 0,
            };
            assert!(
                two.rt
                    .state
                    .shown_panes(Some(two.b.as_str()))
                    .iter()
                    .any(|(_, part)| *part == Component::Settings),
                "B opens on Settings as A shows it"
            );
            two.draw_a();
            two.draw_b();
            two.answer_reads();
            two.draw_a();
            two.draw_b();
            two.seen = two.calls().len();
            crate::gate::take_authorized();
            crate::gate::take_attempted();
            two
        }

        fn calls(&self) -> &[Request] {
            self.rt.state.settings_reads.calls.as_deref().unwrap()
        }

        /// Frames of A, which run its poll and draw its page.
        fn draw_a(&mut self) {
            settle(&mut self.rt, 3);
        }

        /// Frames of B, which run its poll and draw its page.
        fn draw_b(&mut self) {
            let b = self.b.clone();
            self.rt.with_window(&b, |window| settle(window, 3));
        }

        /// Draws both windows, in the order `b_first` names.
        fn draw(&mut self, b_first: bool) {
            if b_first {
                self.draw_b();
                self.draw_a();
            } else {
                self.draw_a();
                self.draw_b();
            }
        }

        /// Runs `act` as a handler of window B.
        fn in_b<R>(&mut self, act: impl FnOnce(&mut App, &mut Tx) -> R) -> R {
            let b = self.b.clone();
            self.rt
                .with_window(&b, |window| {
                    let mut out = None;
                    window.update(|s, tx| out = Some(act(s, tx)));
                    out.expect("the handler ran")
                })
                .expect("B is open")
        }

        /// Answers each level read asked for since the last answer, as the
        /// pinned exchange read the settings.
        fn answer_reads(&mut self) {
            let reads: Vec<Read> = self.calls()[self.seen..]
                .iter()
                .filter_map(|call| match call {
                    Request::Shows(read) => Some(read.clone()),
                    _ => None,
                })
                .collect();
            self.seen = self.calls().len();
            for read in reads {
                let (shown, above) = (show(&read, Half::Shown), show(&read, Half::Above));
                self.rt
                    .update(move |s, _| take_shows(&mut s.data, &read, Some(shown), Some(above)));
            }
        }

        /// Holds `/limit` at `value` in `module`'s draft, as a press in A,
        /// or in B when `in_b`.
        fn stage(&mut self, in_b: bool, module: &str, value: i64) {
            let key = key(module);
            let act = move |s: &mut App, tx: &mut Tx| {
                crate::panes::settings::stage(
                    s,
                    tx.window_key(),
                    &key,
                    "/limit",
                    EditAction::Set(json!(value)),
                );
            };
            if in_b {
                self.in_b(act);
            } else {
                self.rt.update(act);
            }
        }

        fn held(&self, module: &str) -> Option<Value> {
            let draft = self.rt.state.data.settings.drafts.get(&key(module))?;
            draft.held().iter().find_map(|edit| match &edit.action {
                EditAction::Set(value) => Some(value.clone()),
                _ => None,
            })
        }

        /// Presses the drawn Review in A.
        fn review_in_a(&mut self) -> PlanId {
            let before = self.calls().len();
            let review = rect_of(&self.rt, REVIEW).expect("A draws Review");
            click(&mut self.rt, review);
            self.planned(before)
        }

        /// Presses the drawn Review in B.
        fn review_in_b(&mut self) -> PlanId {
            let before = self.calls().len();
            let b = self.b.clone();
            self.rt.with_window(&b, |window| {
                let review = rect_of(window, REVIEW).expect("B draws Review");
                click(window, review);
            });
            self.planned(before)
        }

        /// The one plan request sent since `before`.
        fn planned(&self, before: usize) -> PlanId {
            let sent: Vec<&PlanId> = self.calls()[before..]
                .iter()
                .filter_map(|call| match call {
                    Request::LevelPlan { id, .. } => Some(id),
                    _ => None,
                })
                .collect();
            let [id] = sent.as_slice() else {
                panic!("one plan request, not {sent:?}");
            };
            (*id).clone()
        }

        /// Delivers the pinned plan reply to the request `id`.
        fn answer(&mut self, id: &PlanId) {
            let view: ConfigPlanView =
                serde_json::from_value(pinned()["reply"]["view"].clone()).unwrap();
            let answer = plan_answer(Ok(view));
            let id = id.clone();
            self.rt
                .update(move |s, _| take_level_plan(&mut s.data, &id, answer));
        }

        /// The review the card A draws is for, and what its Approve
        /// authorizes.
        fn card_in_a(&self) -> Option<(PlanId, Operation)> {
            let data = &self.rt.state.data;
            let owner = Driver::owner(&self.rt.state, crate::state::FIRST);
            let card = Driver::level_review(data).card(
                &data.settings,
                Driver::level_reads(data),
                &key(MODULE),
                owner,
            )?;
            let approve = card.approve?;
            assert_eq!(approve.plan, card.id, "Approve and Cancel name one review");
            Some((approve.plan, approve.operation))
        }

        /// Whether window B draws `words`.
        fn b_shows(&mut self, words: &str) -> bool {
            let b = self.b.clone();
            self.rt
                .with_window(&b, |window| top_of(window, words).is_some())
                .unwrap()
        }

        /// Whether window B draws an element keyed `key`.
        fn b_draws(&mut self, key: &str) -> bool {
            let b = self.b.clone();
            self.rt
                .with_window(&b, |window| rect_of(window, key).is_some())
                .unwrap()
        }

        /// Whether the control `key` B draws can be pressed.
        fn b_enabled(&mut self, key: &str) -> bool {
            let b = self.b.clone();
            let key = key.to_owned();
            self.rt
                .with_window(&b, move |window| {
                    window.elements().into_iter().any(|element| {
                        element.key.as_deref() == Some(key.as_str())
                            && !element.exiting
                            && element.focusable
                    })
                })
                .unwrap()
        }

        fn a_enabled(&self, key: &str) -> bool {
            self.rt.elements().into_iter().any(|element| {
                element.key.as_deref() == Some(key) && !element.exiting && element.focusable
            })
        }

        /// The digest of each `config.plan_discard` sent since the windows
        /// were ready.
        fn discards(&self) -> Vec<String> {
            self.calls()
                .iter()
                .filter_map(|call| match call {
                    Request::Discard(digest) => Some(digest.clone()),
                    _ => None,
                })
                .collect()
        }

        /// The digest of each `config.apply` sent.
        fn applies(&self) -> Vec<String> {
            self.calls()
                .iter()
                .filter_map(|call| match call {
                    Request::LevelApply { operation, .. } => Some(operation.target.clone()),
                    _ => None,
                })
                .collect()
        }

        fn plans(&self) -> usize {
            self.calls()
                .iter()
                .filter(|call| matches!(call, Request::LevelPlan { .. }))
                .count()
        }

        /// The review being made or shown, if its approval isn't out.
        fn unsent(&self) -> Option<PlanId> {
            Driver::level_review(&self.rt.state.data).unsent().cloned()
        }

        fn locked(&self, module: &str) -> bool {
            Driver::level_review(&self.rt.state.data).locked(&key(module))
        }

        /// Presses the Approve A draws, and checks one approval of the
        /// pinned plan went out, authorized once at A's gate.
        fn approve_in_a(&mut self) {
            let before = self.applies().len();
            let approve = rect_of(&self.rt, APPROVE).expect("A draws Approve");
            click(&mut self.rt, approve);
            assert_eq!(
                self.applies()[before..],
                [digest()],
                "one approval goes out"
            );
            assert_eq!(crate::gate::take_authorized(), [approval()]);
        }
    }

    /// The Settings pane window `which` shows.
    fn settings_pane(s: &App, which: Option<&str>) -> u64 {
        s.view_of(which)
            .root
            .panes()
            .into_iter()
            .find_map(|(pane, part)| (part == Component::Settings).then_some(pane))
            .expect("the window shows Settings")
    }

    /// The review B's card is drawn for, and what its Approve authorizes.
    fn card_in_b(two: &Two) -> Option<(PlanId, Operation)> {
        let data = &two.rt.state.data;
        let owner = Driver::owner(&two.rt.state, Some(two.b.as_str()));
        let approve = Driver::level_review(data)
            .card(
                &data.settings,
                Driver::level_reads(data),
                &key(MODULE),
                owner,
            )?
            .approve?;
        Some((approve.plan, approve.operation))
    }

    #[test]
    fn an_owner_becoming_look_only_releases_its_unsent_review_without_borrowing_a_gate() {
        for answered in [false, true] {
            let mut two = Two::on(MODULE, MODULE);
            two.stage(true, MODULE, 4);
            two.draw_b();
            let old = two.review_in_b();
            if answered {
                two.answer(&old);
                two.draw_b();
                assert!(card_in_b(&two).is_some());
            }
            two.in_b(|s, tx| s.windows.get_mut(tx.window_key()).gate.look_only());
            two.draw(false);
            assert_eq!(two.unsent(), None);
            assert_eq!(two.held(MODULE), Some(json!(4)));
            assert!(two.a_enabled(REVIEW));
            let fresh = two.review_in_a();
            if !answered {
                two.answer(&old);
                two.draw(false);
                assert!(two.card_in_a().is_none());
            }
            two.answer(&fresh);
            two.draw(true);
            assert!(two.discards().is_empty());
            assert!(two.applies().is_empty());
            two.approve_in_a();
            assert_eq!(two.applies(), [digest()]);
        }
    }

    #[test]
    fn a_queued_approval_after_navigation_is_rejected_before_the_next_poll() {
        let mut two = Two::on(MODULE, MODULE);
        two.stage(false, MODULE, 4);
        two.draw_a();
        let id = two.review_in_a();
        two.answer(&id);
        two.draw_a();
        let (plan, operation) = two.card_in_a().unwrap();
        two.rt.update(move |s, tx| {
            let pane = settings_pane(s, tx.window_key());
            crate::panes::settings::go(s, pane, Page::Appearance, tx);
            Driver::approve_level(s, &plan, APPROVE, operation, tx);
        });
        assert!(two.applies().is_empty());
        assert!(crate::gate::take_attempted().is_empty());
        two.draw_a();
        assert_eq!(two.held(MODULE), Some(json!(4)));
        assert_eq!(two.discards(), [digest()]);
    }

    #[test]
    fn a_queued_discard_after_navigation_keeps_the_draft() {
        let mut two = Two::on(MODULE, MODULE);
        two.stage(false, MODULE, 4);
        two.draw_a();
        two.rt.update(|s, tx| {
            let pane = settings_pane(s, tx.window_key());
            crate::panes::settings::go(s, pane, Page::Appearance, tx);
            Driver::discard_draft(s, tx.window_key(), &key(MODULE));
        });
        assert_eq!(two.held(MODULE), Some(json!(4)));
        assert_eq!(two.plans(), 0);
    }

    #[test]
    fn a_refusal_without_a_plan_leaves_a_fresh_review_available() {
        use alfonso_core::panes::settings::review::PlanAnswer;
        let mut two = Two::on(MODULE, MODULE);
        two.stage(false, MODULE, 4);
        two.draw_a();
        let id = two.review_in_a();
        two.rt.update(|s, _| {
            take_level_plan(
                &mut s.data,
                &id,
                PlanAnswer::Refused("Try again".to_owned()),
            );
        });
        two.draw(false);
        assert!(two.card_in_a().is_none());
        assert_eq!(two.held(MODULE), Some(json!(4)));
        assert_eq!(
            Driver::level_review(&two.rt.state.data).notice(&key(MODULE)),
            Some("Try again")
        );
        assert!(two.a_enabled(REVIEW));
        let fresh = two.review_in_a();
        two.answer(&fresh);
        two.draw_a();
        two.approve_in_a();
        assert_eq!(two.plans(), 2);
    }

    /// A and B on the same draft: the review A begins is A's alone, in
    /// either order the windows draw in. B sees the draft locked and why,
    /// can't edit, discard or review it, never draws the card, and its
    /// draws and polls give nothing back; A's fresh Approve goes out once.
    #[test]
    fn a_review_belongs_to_its_window_on_the_same_draft_in_either_draw_order() {
        for b_first in [false, true] {
            let mut two = Two::on(MODULE, MODULE);
            two.stage(false, MODULE, 4);
            two.draw(b_first);
            let id = two.review_in_a();
            assert_eq!(id.owner, Driver::owner(&two.rt.state, crate::state::FIRST));
            two.draw(b_first);
            assert!(two.b_shows(words::REVIEWED_ELSEWHERE), "B says why");
            assert!(!two.b_enabled(REVIEW), "B's Review is unavailable");
            assert!(!two.b_enabled(DISCARD), "B's Discard is unavailable");
            two.stage(true, MODULE, 5);
            assert_eq!(two.held(MODULE), Some(json!(4)), "B's edit is refused");
            assert_eq!(two.unsent(), Some(id.clone()));

            two.answer(&id);
            two.draw(b_first);
            assert!(rect_of(&two.rt, CARD).is_some(), "A shows its card");
            assert!(!two.b_draws(CARD), "B never shows A's card");
            assert!(two.b_shows(words::REVIEWED_ELSEWHERE));
            assert_eq!(two.card_in_a().map(|(plan, _)| plan), Some(id));
            assert!(two.discards().is_empty(), "B's draws gave nothing back");

            two.approve_in_a();
            two.draw(b_first);
            assert!(two.discards().is_empty());
            assert_eq!(two.plans(), 1);
            assert!(two.locked(MODULE), "the sent draft is locked");
            assert!(!two.b_enabled(REVIEW));
        }
    }

    /// A and B on different drafts: while A's review stands, B edits and
    /// may discard its own draft, but can't begin a review beside A's, and
    /// says why. Nothing B does reaches A's review, in either draw order.
    #[test]
    fn another_window_edits_its_own_draft_but_no_second_review_begins_in_either_draw_order() {
        for b_first in [false, true] {
            let mut two = Two::on(MODULE, OTHER);
            two.stage(false, MODULE, 4);
            two.stage(true, OTHER, 6);
            two.draw(b_first);
            let id = two.review_in_a();
            two.draw(b_first);
            two.stage(true, OTHER, 7);
            assert_eq!(two.held(OTHER), Some(json!(7)), "B still edits its draft");
            two.draw(b_first);
            assert!(two.b_shows(words::REVIEW_ELSEWHERE_FIRST), "B says why");
            assert!(!two.b_enabled(REVIEW), "B's Review is unavailable");
            assert!(
                two.b_enabled(DISCARD),
                "B's Discard of its own draft is not"
            );
            let plans = two.plans();
            two.in_b(|s, tx| Driver::review_level(s, tx.window_key(), &key(OTHER)));
            assert_eq!(two.plans(), plans, "no second review begins");

            two.answer(&id);
            two.draw(b_first);
            assert!(rect_of(&two.rt, CARD).is_some());
            assert!(!two.b_draws(CARD));
            assert_eq!(two.unsent(), Some(id));
            two.approve_in_a();
            assert!(two.in_b(|s, tx| Driver::discard_draft(s, tx.window_key(), &key(OTHER))));
            two.draw(b_first);
            assert_eq!(two.held(OTHER), None);
            assert!(two.locked(MODULE), "B's discard left A's sent draft alone");
            assert!(two.discards().is_empty());
        }
    }

    /// B leaving the draft leaves A's review alone; A leaving it ends A's
    /// review unsent and keeps the draft. The reply that comes after is
    /// given back once and shows nowhere, and A's fresh Review on its
    /// return is approved once.
    #[test]
    fn the_owner_leaving_ends_only_its_unsent_review_and_a_late_reply_goes_back_once() {
        let mut two = Two::on(MODULE, MODULE);
        two.stage(false, MODULE, 4);
        two.draw_a();
        let id = two.review_in_a();
        two.in_b(|s, tx| {
            let pane = settings_pane(s, tx.window_key());
            crate::panes::settings::go(s, pane, Page::Appearance, tx);
        });
        two.draw_b();
        two.draw_a();
        assert_eq!(two.unsent(), Some(id.clone()), "B's leaving ends nothing");

        two.rt.update(|s, tx| {
            let pane = settings_pane(s, tx.window_key());
            crate::panes::settings::go(s, pane, Page::Appearance, tx);
        });
        two.draw_a();
        assert_eq!(two.unsent(), None, "A's leaving ends its review");
        assert_eq!(two.held(MODULE), Some(json!(4)), "the draft stays");
        two.answer(&id);
        two.draw_b();
        two.draw_a();
        assert_eq!(two.discards(), [digest()], "the late plan goes back once");
        assert!(two.card_in_a().is_none());

        two.rt.update(|s, tx| {
            let pane = settings_pane(s, tx.window_key());
            crate::panes::settings::go(s, pane, Page::Module(MODULE.into()), tx);
        });
        two.draw_a();
        two.answer_reads();
        two.draw_a();
        let fresh = two.review_in_a();
        assert_ne!(fresh, id);
        two.answer(&fresh);
        two.draw_a();
        two.approve_in_a();
        assert_eq!(two.discards(), [digest()], "nothing more goes back");
    }

    /// B begins the review and closes before sending: its review ends, the
    /// draft stays, and the late reply goes back once. A, which showed the
    /// draft locked meanwhile, then reviews and approves it once.
    #[test]
    fn the_owner_closing_before_sending_ends_its_review_and_leaves_the_draft() {
        let mut two = Two::on(MODULE, MODULE);
        two.stage(true, MODULE, 4);
        two.draw_b();
        let id = two.review_in_b();
        assert_eq!(id.owner, Driver::owner(&two.rt.state, Some(two.b.as_str())));
        two.draw_a();
        assert!(top_of(&two.rt, words::REVIEWED_ELSEWHERE).is_some());
        assert!(!two.a_enabled(REVIEW));

        let b = two.b.clone();
        assert!(two.rt.request_close_window(&b));
        two.draw_a();
        assert_eq!(two.unsent(), None, "B's review ended with it");
        assert_eq!(two.held(MODULE), Some(json!(4)), "the draft stays");
        two.answer(&id);
        two.draw_a();
        assert_eq!(two.discards(), [digest()], "the late plan goes back once");
        assert!(two.card_in_a().is_none());

        let fresh = two.review_in_a();
        two.answer(&fresh);
        two.draw_a();
        two.approve_in_a();
        assert_eq!(two.discards(), [digest()]);
    }

    /// B reviews the draft and cancels; A reviews it again and Subconscious
    /// names the same plan. Presses B kept from its own earlier card, and
    /// presses from B naming A's review, approve and close nothing; A's
    /// fresh Approve goes out once, and only B's own plan was given back.
    #[test]
    fn presses_from_another_window_never_reach_a_later_review_of_the_same_plan() {
        let mut two = Two::on(MODULE, MODULE);
        two.stage(false, MODULE, 4);
        two.draw_b();
        let first = two.review_in_b();
        two.answer(&first);
        two.draw_b();
        let stale = card_in_b(&two).expect("B shows its card");
        assert_eq!(stale.0, first);
        let cancel = first.clone();
        two.in_b(move |s, tx| Driver::cancel_level(s, &cancel, tx));
        two.draw_b();
        assert_eq!(two.discards(), [digest()]);

        two.draw_a();
        let second = two.review_in_a();
        two.answer(&second);
        two.draw_a();
        two.draw_b();
        let (plan, operation) = two.card_in_a().expect("A shows its card");
        assert_eq!(plan, second);
        assert_eq!(operation, stale.1, "the same plan, by its digest");
        let presses = [stale.0.clone(), second.clone()];
        two.in_b(move |s, tx| {
            for plan in &presses {
                Driver::approve_level(s, plan, APPROVE, operation.clone(), tx);
                Driver::cancel_level(s, plan, tx);
            }
        });
        two.draw_b();
        two.draw_a();
        assert!(two.applies().is_empty(), "no approval went out");
        assert!(
            crate::gate::take_attempted().is_empty(),
            "no press reached a gate"
        );
        assert_eq!(two.unsent(), Some(second.clone()), "A's review stands");
        assert_eq!(two.discards(), [digest()], "A's plan wasn't given back");
        two.approve_in_a();
        assert_eq!(two.plans(), 2);
    }

    /// A Cancel left from an earlier card, in the owner's own window and
    /// for a plan with the same digest, neither closes nor gives back the
    /// newer review, which A then approves once.
    #[test]
    fn a_cancel_from_an_earlier_card_leaves_the_newer_review_usable() {
        let mut two = Two::on(MODULE, OTHER);
        two.stage(false, MODULE, 4);
        two.draw_a();
        let first = two.review_in_a();
        two.answer(&first);
        two.draw_a();
        let (earlier, _) = two.card_in_a().expect("A shows its card");
        let cancel = rect_of(&two.rt, "settings-cancel").expect("A draws Cancel");
        click(&mut two.rt, cancel);
        two.draw_a();
        assert_eq!(two.unsent(), None);
        assert_eq!(two.discards(), [digest()]);

        let second = two.review_in_a();
        two.answer(&second);
        two.draw_a();
        two.rt
            .update(move |s, tx| Driver::cancel_level(s, &earlier, tx));
        two.draw_a();
        two.draw_b();
        assert_eq!(
            two.unsent(),
            Some(second.clone()),
            "the newer review stands"
        );
        assert_eq!(two.card_in_a().map(|(plan, _)| plan), Some(second));
        assert_eq!(two.discards(), [digest()], "its plan isn't given back");
        two.approve_in_a();
        assert_eq!(two.plans(), 2);
        assert_eq!(two.applies(), [digest()]);
    }

    /// The owner changing the shared draft withdraws its review, whether
    /// shown or still being made: each plan goes back once, a press queued
    /// on the withdrawn card sends nothing, and B, which sees the change,
    /// may review the draft now.
    #[test]
    fn an_edit_to_the_shared_draft_withdraws_the_review_its_late_reply_and_a_queued_press() {
        let mut two = Two::on(MODULE, MODULE);
        two.stage(false, MODULE, 4);
        two.draw_a();
        let first = two.review_in_a();
        two.answer(&first);
        two.draw_a();
        let queued = two.card_in_a().expect("A shows its card");
        two.stage(false, MODULE, 5);
        two.draw_a();
        two.draw_b();
        assert_eq!(two.unsent(), None, "the edit withdrew the review");
        assert_eq!(two.held(MODULE), Some(json!(5)), "B sees the change");
        assert_eq!(two.discards(), [digest()]);
        two.rt.update(move |s, tx| {
            Driver::approve_level(s, &queued.0, APPROVE, queued.1, tx);
        });
        assert!(two.applies().is_empty(), "the queued press sends nothing");
        assert!(crate::gate::take_attempted().is_empty());
        assert!(two.b_enabled(REVIEW), "B may review the changed draft");

        let second = two.review_in_a();
        two.stage(false, MODULE, 6);
        two.draw_a();
        assert_eq!(two.unsent(), None);
        two.answer(&second);
        two.draw_a();
        two.draw_b();
        assert_eq!(
            two.discards(),
            [digest(), digest()],
            "the late plan goes back once"
        );
        assert!(two.card_in_a().is_none());
        assert!(two.applies().is_empty());
    }

    /// B approves and closes with the approval out, and its answer is lost:
    /// the draft stays locked in A until a fresh read settles it, A's edits
    /// and Review wait, and nothing is sent again.
    #[test]
    fn a_lost_approval_stays_locked_after_its_window_closes_and_is_never_sent_again() {
        let mut two = Two::on(MODULE, MODULE);
        two.stage(true, MODULE, 4);
        two.draw_b();
        let id = two.review_in_b();
        two.answer(&id);
        two.draw_b();
        let (plan, operation) = card_in_b(&two).expect("B shows its card");
        two.in_b(move |s, tx| Driver::approve_level(s, &plan, APPROVE, operation, tx));
        assert_eq!(two.applies(), [digest()]);
        let sent = two
            .calls()
            .iter()
            .find_map(|call| match call {
                Request::LevelApply { id, .. } => Some(id.clone()),
                _ => None,
            })
            .unwrap();

        let b = two.b.clone();
        assert!(two.rt.request_close_window(&b));
        two.draw_a();
        assert!(two.locked(MODULE), "locked in A though B is gone");
        assert!(!two.a_enabled(REVIEW));
        two.stage(false, MODULE, 5);
        assert_eq!(two.held(MODULE), Some(json!(4)), "A's edit waits");

        two.rt
            .update(move |s, _| take_level_apply(&mut s.data, &sent, ApplyAnswer::Lost));
        two.draw_a();
        assert!(two.locked(MODULE), "a lost answer settles nothing");
        two.answer_reads();
        two.draw_a();
        assert!(!two.locked(MODULE), "the fresh read settles it");
        assert_eq!(two.applies(), [digest()], "nothing is sent again");
        assert!(two.discards().is_empty());
        assert_eq!(two.plans(), 1);
    }

    /// B only looks, beside A, which is idle: B's presses ask for nothing.
    /// A's own plan given back is sent once, never taken by B's polls.
    /// When A closes, only its demand goes: B's level is still read.
    #[test]
    fn a_window_that_only_looks_asks_for_nothing_and_takes_nothing_of_the_trusted_window() {
        let mut two = Two::on(MODULE, OTHER);
        two.stage(true, OTHER, 6);
        assert!(two.in_b(|s, tx| Driver::discard_draft(s, tx.window_key(), &key(OTHER))));
        two.stage(true, OTHER, 6);
        two.in_b(|s, tx| s.windows.get_mut(tx.window_key()).gate.look_only());
        two.draw_b();
        two.in_b(|s, tx| Driver::review_level(s, tx.window_key(), &key(OTHER)));
        two.draw_b();
        two.draw_a();
        assert_eq!(two.plans(), 0, "B's Review asked for nothing");
        assert!(two.applies().is_empty() && two.discards().is_empty());

        two.stage(false, MODULE, 4);
        two.draw_a();
        let id = two.review_in_a();
        two.answer(&id);
        two.draw_a();
        let cancel = rect_of(&two.rt, "settings-cancel").expect("A draws Cancel");
        click(&mut two.rt, cancel);
        two.draw_b();
        two.draw_a();
        assert_eq!(two.discards(), [digest()], "A's plan goes back once");

        assert!(!two.b_enabled(DISCARD));
        two.stage(true, OTHER, 8);
        assert!(!two.in_b(|s, tx| Driver::discard_draft(s, tx.window_key(), &key(OTHER))));
        assert_eq!(two.held(OTHER), Some(json!(6)));
        let mut discarded = false;
        two.rt.update(|s, tx| {
            discarded = Driver::discard_draft(s, tx.window_key(), &key(MODULE));
        });
        assert!(discarded);
        two.rt.update(crate::placement::close_or_quit);
        two.draw_b();
        let before = two.calls().len();
        two.seen = before;
        two.in_b(|s, _| take_watch(&mut s.data, resync()));
        two.draw_b();
        let read: Vec<&DraftKey> = two.calls()[before..]
            .iter()
            .filter_map(|call| match call {
                Request::Shows(read) => Some(read.key()),
                _ => None,
            })
            .collect();
        assert_eq!(read, [&key(OTHER)], "only B's level is read");
        assert!(two.applies().is_empty());
        assert_eq!(two.discards(), [digest()]);
    }
}
