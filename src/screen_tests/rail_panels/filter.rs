//! Filter and sort, by pointer and by keyboard: its order, its search and
//! its tree of workspaces and projects, all drafts until Apply.

use alfonso_core::panes::rail::{Choice, RailList, Sort};
use alfonso_core::wire::projects::Listing;
use rune::accesskit::Action;
use rune::{Key, Mods, Runtime};

use super::{
    choose, click_on, click_row, click_starting, element, focused, keyboard, panel_open, placed,
    press, press_with, rail_window, starting, tree_row,
};
use crate::rail::head::FILTER_DOT;
use crate::rail::panel::filter::{APPLY, CANCEL, CLEAR, NONE_FOUND, SEARCH, TREE, draft_of};
use crate::rail::panel::{FILTER_BUTTON, NEW_BUTTON, PANEL};
use crate::screen_tests::{click, rect_of, settle, window_of};
use crate::state::{App, FIRST};

/// The spoken names of the tree's rows in sight, top to bottom.
fn rows(rt: &Runtime<App>) -> Vec<String> {
    let mut rows: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| e.role == "treeitem" && e.path.contains(TREE) && !e.exiting)
        .collect();
    rows.sort_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
    rows.into_iter().filter_map(|e| e.label).collect()
}

/// What the panel's foot says.
fn foot(rt: &Runtime<App>) -> String {
    element(rt, "rail-filter-foot")
        .and_then(|e| e.text)
        .expect("the panel's foot")
}

/// The draft open in the first window.
fn draft(rt: &Runtime<App>) -> RailList {
    draft_of(&rt.state, FIRST).expect("Filter and sort is open")
}

fn applied(rt: &Runtime<App>) -> RailList {
    (*rt.state.windows.first().rail_list).clone()
}

/// A colour's hue in whole hundredths. Rune eases a colour that changes,
/// so a colour is told by its hue, not by how far in it has come.
fn hue(color: rune::Color) -> [f32; 3] {
    [color.r, color.g, color.b].map(|c| (c * 100.).round())
}

/// The spoken name of the tree's row the keyboard reached: the one row
/// filled, which is ringed while keys lead. None when no row is reached.
fn reached(rt: &Runtime<App>) -> Option<String> {
    let rows: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| e.role == "treeitem" && !e.exiting && e.fill.a > 0.)
        .collect();
    let ring = hue(rt.state.palette.control_ring);
    assert!(
        rows.len() <= 1
            && rows.iter().all(|e| {
                hue(e.fill) == hue(rt.state.palette.sheet_2)
                    && e.border_color.is_some_and(|rule| hue(rule) == ring)
            }),
        "one reached row, ringed: {:?}",
        rows.iter()
            .map(|e| (e.label.clone(), e.fill, e.border_color))
            .collect::<Vec<_>>()
    );
    rows.first().and_then(|e| e.label.clone())
}

fn types(rt: &mut Runtime<App>, words: &str) {
    for letter in words.chars() {
        press(rt, Key::Text(letter.to_string()));
    }
}

fn project(id: &str) -> Choice {
    Choice::Project(id.into())
}

/// By pointer: the panel opens beside the rail, with the keyboard in its search and
/// no ring; the tree lists the workspaces by name, the buckets last; each tick and
/// the order are drafts, counted at the foot, until Apply puts them in place at
/// once, names them on the button and gives the keyboard back to Filter and sort.
#[test]
fn a_pointer_drafts_choices_and_an_order_until_apply() {
    let mut rt = rail_window(true, placed);
    click_on(&mut rt, FILTER_BUTTON);
    assert!(panel_open(&rt));
    let rect = rect_of(&rt, PANEL).expect("the panel");
    assert_eq!(&rect[..3], &[239., 47., 304.]);
    assert_eq!(rect[3], 483. - 5. * 29., "four rows of the tree");
    let search = focused(&rt).expect("the search holds the keyboard");
    assert_eq!(search.key.as_deref(), Some(SEARCH));
    assert!(!search.focus_visible, "a click draws no ring");
    assert_eq!(
        rect_of(&rt, SEARCH).map(|r| r[1] + r[3] <= 201.),
        Some(true)
    );
    assert_eq!(
        rows(&rt),
        [
            "All workspaces",
            "Alder Studio",
            "Birch Lab",
            "No workspace"
        ]
    );
    assert_eq!(foot(&rt), "All workspaces");
    assert!(starting(&rt, CLEAR).is_none(), "nothing to clear");

    click_row(&mut rt, "rail-fold-w-alder");
    assert_eq!(
        rows(&rt),
        [
            "All workspaces",
            "Alder Studio",
            "trail-app, in Alder Studio",
            "trail-maps, in Alder Studio",
            "Birch Lab",
            "No workspace"
        ]
    );
    assert_eq!(foot(&rt), "All workspaces", "a fold changes no count");
    click_row(&mut rt, "rail-tick-p-desk");
    assert_eq!(draft(&rt).choices, [project("desk")]);
    assert_eq!(foot(&rt), "1 selected");
    click_row(&mut rt, "rail-tick-p-ios");
    click_on(&mut rt, "rail-sort-Name");
    assert_eq!(
        draft(&rt),
        RailList {
            sort: Sort::Name,
            choices: vec![project("desk"), project("ios")]
        }
    );
    assert_eq!(foot(&rt), "2 selected");
    assert!(applied(&rt).is_all(), "nothing is applied yet");
    assert_eq!(applied(&rt).sort, Sort::Asks);
    assert!(element(&rt, FILTER_DOT).is_none());

    let apply = starting(&rt, APPLY).expect("Apply");
    click(&mut rt, apply.rect);
    settle(&mut rt, 2);
    assert!(!panel_open(&rt));
    assert_eq!(
        applied(&rt),
        RailList {
            sort: Sort::Name,
            choices: vec![project("desk"), project("ios")]
        }
    );
    assert_eq!(
        element(&rt, FILTER_BUTTON).and_then(|e| e.label).as_deref(),
        Some("Filter and sort. Showing trail-app and trail-maps.")
    );
    assert_eq!(keyboard(&rt).as_deref(), Some(FILTER_BUTTON));
    // It opens again on what is applied, the partly chosen workspace open.
    click_on(&mut rt, FILTER_BUTTON);
    assert_eq!(draft(&rt), applied(&rt));
    assert!(rows(&rt).contains(&"trail-maps, in Alder Studio".to_owned()));
    assert_eq!(foot(&rt), "2 selected");
}

/// Cancel, Escape and a press outside each drop what the panel changed;
/// the outside press reaches nothing under it.
#[test]
fn cancel_escape_and_a_press_outside_drop_the_draft() {
    for how in ["Cancel", "Escape", "outside"] {
        let mut rt = rail_window(true, placed);
        click_on(&mut rt, FILTER_BUTTON);
        click_row(&mut rt, "rail-tick-w-birch");
        click_on(&mut rt, "rail-sort-Project");
        assert_eq!(
            draft(&rt),
            RailList {
                sort: Sort::Project,
                choices: vec![Choice::Workspace("birch".into())]
            }
        );
        match how {
            "Cancel" => click_on(&mut rt, CANCEL),
            "Escape" => press(&mut rt, Key::Escape),
            _ => click_on(&mut rt, NEW_BUTTON),
        }
        assert!(!panel_open(&rt), "{how}");
        assert_eq!(applied(&rt), RailList::default(), "{how}");
        if how == "outside" {
            assert!(
                !rt.state.windows.first().rail_panel.new_open(),
                "the press didn't reach New"
            );
        } else {
            assert_eq!(keyboard(&rt).as_deref(), Some(FILTER_BUTTON), "{how}");
        }
    }
}

/// The panel's Clear filters is a draft too, and keeps the order; it shows
/// only while something is chosen.
#[test]
fn clear_filters_in_the_panel_waits_for_apply_and_keeps_the_order() {
    let mut rt = rail_window(true, placed);
    rt.update(|s, _| s.windows.first_mut().rail_list.sort = Sort::Project);
    choose(&mut rt, vec![Choice::Workspace("birch".into())]);
    click_on(&mut rt, FILTER_BUTTON);
    let clear = starting(&rt, CLEAR).expect("Clear filters");
    click(&mut rt, clear.rect);
    settle(&mut rt, 2);
    assert_eq!(
        draft(&rt),
        RailList {
            sort: Sort::Project,
            choices: Vec::new()
        }
    );
    assert_eq!(foot(&rt), "All workspaces");
    assert!(starting(&rt, CLEAR).is_none());
    assert_eq!(applied(&rt).choices, [Choice::Workspace("birch".into())]);
    click_starting(&mut rt, APPLY);
    settle(&mut rt, 2);
    assert_eq!(
        applied(&rt),
        RailList {
            sort: Sort::Project,
            choices: Vec::new()
        }
    );
}

/// A search hides rows and changes no count: it shows a workspace with the
/// projects it finds, or says nothing matches with no row left, All
/// workspaces included, and every choice kept. A press on a workspace
/// found by one of its projects takes in the others too.
#[test]
fn a_search_hides_rows_keeps_the_counts_and_says_when_nothing_matches() {
    let mut rt = rail_window(true, placed);
    choose(
        &mut rt,
        vec![project("desk"), Choice::Workspace("birch".into())],
    );
    click_on(&mut rt, FILTER_BUTTON);
    assert_eq!(foot(&rt), "2 selected");
    types(&mut rt, "map");
    assert_eq!(rows(&rt), ["Alder Studio", "trail-maps, in Alder Studio"]);
    assert_eq!(foot(&rt), "2 selected");
    types(&mut rt, "zzz");
    assert!(rows(&rt).is_empty());
    let none = element(&rt, "rail-filter-none").expect("the words");
    assert_eq!(none.label.as_deref(), Some(NONE_FOUND));
    assert_eq!(foot(&rt), "2 selected");
    assert_eq!(draft(&rt).choices.len(), 2, "a miss keeps the choices");
    for _ in 0..3 {
        press(&mut rt, Key::Backspace);
    }
    // Alder Studio is partly chosen; ticking it takes in every project,
    // the one the search hides too.
    click_row(&mut rt, "rail-tick-w-alder");
    assert_eq!(
        draft(&rt).choices,
        [
            Choice::Workspace("birch".into()),
            Choice::Workspace("alder".into())
        ]
    );
    assert_eq!(foot(&rt), "2 selected");
    for _ in 0..3 {
        press(&mut rt, Key::Backspace);
    }
    assert_eq!(rows(&rt)[0], "All workspaces");
}

/// With no workspace, the tree holds All workspaces and No workspace; with
/// one, All workspaces and that one.
#[test]
fn one_workspace_or_none_still_gives_a_tree_to_pick_from() {
    let mut rt = rail_window(true, |_| {});
    click_on(&mut rt, FILTER_BUTTON);
    assert_eq!(rows(&rt), ["All workspaces", "No workspace"]);
    click_row(&mut rt, "rail-tick-nw");
    click_starting(&mut rt, APPLY);
    settle(&mut rt, 2);
    assert_eq!(applied(&rt).choices, [Choice::NoWorkspace]);

    let mut rt = rail_window(true, |s| {
        for agent in &mut s.model.agents {
            agent.workspace = Some(alfonso_core::model::Workspace {
                id: "solo".into(),
                name: "Solo".into(),
            });
        }
    });
    click_on(&mut rt, FILTER_BUTTON);
    assert_eq!(rows(&rt), ["All workspaces", "Solo"]);
}

/// Two workspaces with the same long name stand in id order, each cut to
/// fit and spoken whole, and a tick takes in only its own.
#[test]
fn long_duplicate_names_stay_apart_by_id() {
    const NAME: &str = "A studio with a name much too long for any narrow tree";
    let mut rt = rail_window(true, |s| {
        for (at, agent) in s.model.agents.iter_mut().enumerate() {
            let id = if at % 2 == 0 { "s2" } else { "s1" };
            agent.workspace = Some(alfonso_core::model::Workspace {
                id: id.into(),
                name: NAME.into(),
            });
            agent.project_id = Some(format!("{id}-p"));
            agent.project = NAME.into();
        }
    });
    click_on(&mut rt, FILTER_BUTTON);
    assert_eq!(rows(&rt), ["All workspaces", NAME, NAME]);
    let tops = |rt: &Runtime<App>, key: &str| tree_row(rt, key).expect(key).rect[1];
    assert!(tops(&rt, "rail-tick-w-s1") < tops(&rt, "rail-tick-w-s2"));
    let cut = rt
        .elements()
        .into_iter()
        .filter(|e| e.text.as_deref() == Some(NAME) && e.path.contains(TREE))
        .all(|e| e.text_cut);
    assert!(cut, "the names give way");
    click_row(&mut rt, "rail-fold-w-s2");
    let spoken = format!("{NAME}, in {NAME}");
    assert_eq!(rows(&rt)[3], spoken);
    click_row(&mut rt, "rail-tick-p-s2-p");
    assert_eq!(draft(&rt).choices, [project("s2-p")]);
    click_starting(&mut rt, APPLY);
    settle(&mut rt, 2);
    assert_eq!(
        element(&rt, FILTER_BUTTON).and_then(|e| e.label),
        Some(format!(
            "Filter and sort. Showing {NAME}. 2 hidden Fonsos wait for you."
        ))
    );
}

/// By keyboard: Space on Filter and sort opens it with the keyboard in the
/// search, ringed; typing there never reaches the window's own keys; ↓
/// enters the tree, where the arrows move and fold, Space ticks, and
/// Return applies; Tab steps through the controls; Escape closes and gives
/// the keyboard back.
#[test]
fn the_keyboard_reaches_every_control_and_applies_with_return() {
    let mut rt = rail_window(true, placed);
    let page = rt.state.view_of(FIRST).id.clone();
    assert!(rt.accessibility_action(FILTER_BUTTON, Action::Focus, None));
    rt.frame(0.);
    press(&mut rt, Key::Text(" ".into()));
    assert!(panel_open(&rt));
    let search = focused(&rt).expect("the search");
    assert_eq!(search.key.as_deref(), Some(SEARCH));
    // Words a page or a pane would take as shortcuts stay in the search.
    types(&mut rt, "g]");
    assert!(!*rt.state.windows.first().pane_letters);
    assert_eq!(rt.state.view_of(FIRST).id, page);
    assert_eq!(
        rt.state.windows.first().rail_panel.search_words(),
        "g]",
        "typed into the search"
    );
    press(&mut rt, Key::Backspace);
    press(&mut rt, Key::Backspace);

    press(&mut rt, Key::Down);
    assert_eq!(keyboard(&rt).as_deref(), Some(TREE));
    assert_eq!(
        crate::rail::panel::filter::tree_keys_of(&rt.state, FIRST),
        Some(true),
        "the tree knows it holds the keyboard; rows {:?}",
        rt.elements()
            .into_iter()
            .filter(|e| e.role == "treeitem" && !e.exiting)
            .map(|e| (e.label, e.fill, e.border_color))
            .collect::<Vec<_>>()
    );
    assert_eq!(reached(&rt).as_deref(), Some("All workspaces"));
    press(&mut rt, Key::Down);
    assert_eq!(reached(&rt).as_deref(), Some("Alder Studio"));
    press(&mut rt, Key::Right);
    assert_eq!(rows(&rt).len(), 6, "Alder Studio's projects show");
    press(&mut rt, Key::Right);
    assert_eq!(reached(&rt).as_deref(), Some("trail-app, in Alder Studio"));
    press(&mut rt, Key::Text(" ".into()));
    assert_eq!(draft(&rt).choices, [project("desk")]);
    press(&mut rt, Key::Left);
    assert_eq!(reached(&rt).as_deref(), Some("Alder Studio"));
    press(&mut rt, Key::Left);
    assert_eq!(rows(&rt).len(), 4, "folded again");
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Text(" ".into()));
    assert_eq!(
        draft(&rt).choices,
        [project("desk"), Choice::Workspace("birch".into())]
    );

    // Tab steps on to Cancel and Apply, then round to the order and on to
    // Clear filters and the search.
    press(&mut rt, Key::Tab);
    assert_eq!(keyboard(&rt).as_deref(), Some(CANCEL));
    press(&mut rt, Key::Tab);
    assert!(keyboard(&rt).is_some_and(|key| key.starts_with(APPLY)));
    press(&mut rt, Key::Tab);
    assert_eq!(keyboard(&rt).as_deref(), Some("rail-sort-Most asks"));
    press(&mut rt, Key::Right);
    assert_eq!(keyboard(&rt).as_deref(), Some("rail-sort-Name"));
    press(&mut rt, Key::Text(" ".into()));
    assert_eq!(draft(&rt).sort, Sort::Name);
    press(&mut rt, Key::Tab);
    assert!(keyboard(&rt).is_some_and(|key| key.starts_with(CLEAR)));
    press(&mut rt, Key::Tab);
    assert_eq!(keyboard(&rt).as_deref(), Some(SEARCH));
    press_with(
        &mut rt,
        Key::Tab,
        Mods {
            shift: true,
            ..Mods::default()
        },
    );
    assert!(keyboard(&rt).is_some_and(|key| key.starts_with(CLEAR)));
    press(&mut rt, Key::Tab);
    press(&mut rt, Key::Tab);
    assert_eq!(keyboard(&rt).as_deref(), Some(TREE));

    press(&mut rt, Key::Enter);
    assert!(!panel_open(&rt));
    assert_eq!(
        applied(&rt),
        RailList {
            sort: Sort::Name,
            choices: vec![project("desk"), Choice::Workspace("birch".into())]
        }
    );
    let back = focused(&rt).expect("the keyboard is back");
    assert_eq!(back.key.as_deref(), Some(FILTER_BUTTON));
    assert!(back.focus_visible, "keys brought it back, so it shows");

    press(&mut rt, Key::Text(" ".into()));
    assert!(panel_open(&rt));
    press(&mut rt, Key::Escape);
    assert!(!panel_open(&rt));
    assert_eq!(keyboard(&rt).as_deref(), Some(FILTER_BUTTON));
}

/// A tree longer than nine rows scrolls inside the panel, every project
/// reachable, with the search above it and Apply below it in sight, in a
/// tall window and in a short one.
#[test]
fn a_long_tree_scrolls_and_keeps_apply_in_sight() {
    let listing: Listing = serde_json::from_value(serde_json::json!({
        "workspaces": [{"workspaceId": "big", "name": "Big"}],
        "projects": (0..40).map(|at| serde_json::json!({
            "projectId": format!("p{at:02}"),
            "name": format!("project {at:02}"),
            "workspaceId": "big",
        })).collect::<Vec<_>>(),
    }))
    .expect("a registry list");
    for height in [800., 480.] {
        let mut rt = window_of((1280., height));
        let held = listing.clone();
        rt.update(move |s, _| s.data.projects.registry = Some(held));
        settle(&mut rt, 2);
        click_on(&mut rt, FILTER_BUTTON);
        click_row(&mut rt, "rail-fold-w-big");
        let tree = rect_of(&rt, TREE).expect("the tree");
        assert!(tree[3] <= 9. * 29. + 0.5, "{height}: {tree:?}");
        let apply = starting(&rt, APPLY).expect("Apply").rect;
        assert!(
            apply[1] + apply[3] <= height,
            "{height}: Apply at {apply:?}"
        );
        assert!(rect_of(&rt, SEARCH).is_some());
        // The last project, just above No workspace, is reached by the
        // keyboard and scrolled to.
        click_on(&mut rt, SEARCH);
        press(&mut rt, Key::Down);
        press(&mut rt, Key::End);
        press(&mut rt, Key::Up);
        let last = tree_row(&rt, "rail-tick-p-p39")
            .map(|e| e.rect)
            .expect("the last project");
        let tree = rect_of(&rt, TREE).expect("the tree");
        assert!(
            last[1] >= tree[1] - 0.5 && last[1] + last[3] <= tree[1] + tree[3] + 0.5,
            "{height}: {last:?} in {tree:?}"
        );
        press(&mut rt, Key::Text(" ".into()));
        assert_eq!(draft(&rt).choices, [project("p39")]);
    }
}

#[test]
fn the_first_search_result_is_also_reached_by_id() {
    let mut rt = rail_window(true, placed);
    click_on(&mut rt, FILTER_BUTTON);
    types(&mut rt, "studio");
    press(&mut rt, Key::Down);
    assert_eq!(keyboard(&rt).as_deref(), Some(TREE));
    assert_eq!(reached(&rt).as_deref(), Some("Alder Studio"));
    rt.update(|s, _| {
        for agent in &mut s.model.agents[..3] {
            let workspace = agent.workspace.as_mut().unwrap();
            workspace.id = "another".into();
            workspace.name = "Another Studio".into();
        }
    });
    settle(&mut rt, 30);
    assert_eq!(rows(&rt)[0], "Another Studio");
    press(&mut rt, Key::Text(" ".into()));
    assert!(draft(&rt).is_all(), "Space selected a new first result");
    assert!(reached(&rt).is_none());
    press(&mut rt, Key::Home);
    press(&mut rt, Key::Text(" ".into()));
    assert_eq!(draft(&rt).choices, [Choice::Workspace("another".into())]);
}

/// A new search starts the keyboard at the top of what it finds. A row the
/// keyboard reached that a refresh takes away leaves no row reached, and
/// Space then ticks nothing, until ↑ reaches the last row of what is left;
/// a search typed after that starts at the top again.
#[test]
fn a_new_search_starts_at_the_top_and_a_row_that_went_waits_for_an_arrow() {
    let mut rt = rail_window(true, placed);
    click_on(&mut rt, FILTER_BUTTON);
    types(&mut rt, "trail");
    assert_eq!(
        rows(&rt),
        [
            "Alder Studio",
            "trail-app, in Alder Studio",
            "trail-maps, in Alder Studio"
        ]
    );
    press(&mut rt, Key::Down);
    assert_eq!(keyboard(&rt).as_deref(), Some(TREE));
    assert_eq!(reached(&rt).as_deref(), Some("Alder Studio"));
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Down);
    assert_eq!(reached(&rt).as_deref(), Some("trail-maps, in Alder Studio"));

    // A refresh of the fleet places no Alfonso in trail-maps any more.
    rt.update(|s, _| {
        let agent = &mut s.model.agents[2];
        agent.project_id = None;
        agent.project.clear();
    });
    settle(&mut rt, 30);
    assert_eq!(rows(&rt), ["Alder Studio", "trail-app, in Alder Studio"]);
    assert_eq!(reached(&rt), None, "no row is reached");
    press(&mut rt, Key::Text(" ".into()));
    press(&mut rt, Key::Right);
    assert!(draft(&rt).is_all(), "no key acted on another row");
    press(&mut rt, Key::Up);
    assert_eq!(
        reached(&rt).as_deref(),
        Some("trail-app, in Alder Studio"),
        "↑ reaches the last row"
    );
    press(&mut rt, Key::Text(" ".into()));
    assert_eq!(draft(&rt).choices, [project("desk")]);

    // Back in the search, more words make a new search, which starts the
    // tree at its top.
    press_with(
        &mut rt,
        Key::Tab,
        Mods {
            shift: true,
            ..Mods::default()
        },
    );
    assert_eq!(keyboard(&rt).as_deref(), Some(SEARCH));
    types(&mut rt, "-app");
    assert_eq!(rows(&rt), ["Alder Studio", "trail-app, in Alder Studio"]);
    press(&mut rt, Key::Down);
    assert_eq!(reached(&rt).as_deref(), Some("Alder Studio"));
    press(&mut rt, Key::Text(" ".into()));
    assert_eq!(draft(&rt).choices, [Choice::Workspace("alder".into())]);
}

/// Tab from the search comes into the tree on its first row, which the
/// keyboard then holds by what it stands for, so a refresh that puts
/// another row first moves nothing. While the search matches nothing there
/// is no tree to come into: ↓ stays in the search and Tab passes on to
/// Cancel.
#[test]
fn tab_into_the_tree_holds_its_first_row_and_no_match_has_no_tree_to_enter() {
    let mut rt = rail_window(true, placed);
    click_on(&mut rt, FILTER_BUTTON);
    types(&mut rt, "zzz");
    assert!(rows(&rt).is_empty());
    press(&mut rt, Key::Down);
    assert_eq!(keyboard(&rt).as_deref(), Some(SEARCH), "no tree to go into");
    press(&mut rt, Key::Tab);
    assert_eq!(keyboard(&rt).as_deref(), Some(CANCEL), "Tab passes no tree");
    press_with(
        &mut rt,
        Key::Tab,
        Mods {
            shift: true,
            ..Mods::default()
        },
    );
    assert_eq!(keyboard(&rt).as_deref(), Some(SEARCH));
    for _ in 0..3 {
        press(&mut rt, Key::Backspace);
    }
    types(&mut rt, "studio");
    assert_eq!(
        rows(&rt),
        [
            "Alder Studio",
            "trail-app, in Alder Studio",
            "trail-maps, in Alder Studio"
        ]
    );
    press(&mut rt, Key::Tab);
    assert_eq!(keyboard(&rt).as_deref(), Some(TREE));
    assert_eq!(reached(&rt).as_deref(), Some("Alder Studio"));

    // A refresh adds Aardvark Studio before Alder Studio.
    rt.update(|s, _| {
        s.model.agents[6].workspace = Some(alfonso_core::model::Workspace {
            id: "aardvark".into(),
            name: "Aardvark Studio".into(),
        });
    });
    settle(&mut rt, 30);
    assert_eq!(rows(&rt)[0], "Aardvark Studio");
    assert_eq!(reached(&rt).as_deref(), Some("Alder Studio"));
    press(&mut rt, Key::Text(" ".into()));
    assert_eq!(draft(&rt).choices, [Choice::Workspace("alder".into())]);
}
