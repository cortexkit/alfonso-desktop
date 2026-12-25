//! What Filter and sort leaves alone, and what it refuses: Apply keeps the
//! page, the chat in focus with what is typed in it, and every other
//! window; a press held while what the panel was drawn from changed does
//! nothing; leaving the page closes the panel, and a window holds one
//! panel at a time.

use alfonso_core::model::Workspace;
use alfonso_core::panes::rail::{Choice, RailList, Sort};
use rune::{Key, Runtime};

use super::{
    click_on, click_row, click_starting, keyboard, panel_open, placed, press, rail_window,
    starting, tree_row,
};
use crate::rail::panel::filter::{APPLY, draft_of};
use crate::rail::panel::{FILTER_BUTTON, NEW_BUTTON};
use crate::screen_tests::{click, labelled, settle};
use crate::state::{App, FIRST};

/// The second window's key.
const B: &str = "b";

fn applied(rt: &Runtime<App>) -> RailList {
    (*rt.state.windows.first().rail_list).clone()
}

fn draft(rt: &Runtime<App>) -> RailList {
    draft_of(&rt.state, FIRST).expect("Filter and sort is open")
}

/// Holds the pointer down in the middle of `rect`.
fn hold(rt: &mut Runtime<App>, rect: [f32; 4]) -> (f32, f32) {
    let (x, y) = (rect[0] + rect[2] / 2., rect[1] + rect[3] / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    (x, y)
}

/// Applying a filter that leaves out the Alfonso whose chat is in focus
/// keeps that chat on the page, with what is typed in its box, the page as
/// it was, and the other window's list; the keyboard comes back to Filter
/// and sort, never lost.
#[test]
fn apply_keeps_the_page_the_chat_its_words_and_the_other_window() {
    let mut rt = rail_window(true, placed);
    rt.update(|s, _| s.open_test_window(B));
    settle(&mut rt, 2);
    let current = rt
        .state
        .current_agent(FIRST)
        .expect("a chat in focus")
        .to_owned();
    let name = rt.state.agent(&current).expect("its Fonso").name.clone();
    let field = labelled(&rt, &format!("Message {name}")).expect("its message box");
    click(&mut rt, field);
    press(&mut rt, Key::Text("half a thought".into()));
    let page = rt.state.view_of(FIRST).id.clone();
    let other = (*rt.state.windows.get(Some(B)).rail_list).clone();
    // A workspace the Alfonso in focus is not in.
    let workspace = rt
        .state
        .agent(&current)
        .and_then(|agent| agent.workspace.as_ref())
        .map(|workspace| workspace.id.clone());
    let leave_out = if workspace.as_deref() == Some("birch") {
        "rail-tick-w-alder"
    } else {
        "rail-tick-w-birch"
    };

    click_on(&mut rt, FILTER_BUTTON);
    click_row(&mut rt, leave_out);
    click_starting(&mut rt, APPLY);
    settle(&mut rt, 3);
    assert!(!panel_open(&rt));
    assert!(!applied(&rt).is_all());
    assert_eq!(rt.state.view_of(FIRST).id, page, "the same page");
    assert_eq!(
        rt.state.current_agent(FIRST),
        Some(current.as_str()),
        "the chat in focus stays"
    );
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.text.as_deref() == Some("half a thought") && !e.exiting),
        "what was typed is still in the box"
    );
    assert_eq!(keyboard(&rt).as_deref(), Some(FILTER_BUTTON));
    assert_eq!(*rt.state.windows.get(Some(B)).rail_list, other);
}

/// A press on Apply held while the window's list changed under the panel
/// puts nothing in place; a new press applies what the panel shows.
#[test]
fn apply_held_across_a_change_of_the_windows_list_does_nothing() {
    let mut rt = rail_window(true, placed);
    click_on(&mut rt, FILTER_BUTTON);
    click_row(&mut rt, "rail-tick-w-birch");
    let rect = starting(&rt, APPLY).expect("Apply").rect;
    let (x, y) = hold(&mut rt, rect);
    rt.update(|s, _| s.windows.first_mut().rail_list.sort = Sort::Name);
    settle(&mut rt, 2);
    rt.pointer_up(x, y);
    settle(&mut rt, 2);
    assert!(panel_open(&rt), "the held press did nothing");
    assert_eq!(
        applied(&rt),
        RailList {
            sort: Sort::Name,
            choices: Vec::new()
        }
    );
    click_starting(&mut rt, APPLY);
    settle(&mut rt, 2);
    assert_eq!(applied(&rt), draft_shown());
}

/// What the panel above shows: Birch Lab ticked, in the order it opened on.
fn draft_shown() -> RailList {
    RailList {
        sort: Sort::Asks,
        choices: vec![Choice::Workspace("birch".into())],
    }
}

#[test]
fn losing_the_reached_workspace_does_not_turn_space_into_clear_all() {
    let mut rt = rail_window(true, placed);
    click_on(&mut rt, FILTER_BUTTON);
    click_row(&mut rt, "rail-tick-w-birch");
    assert_eq!(draft(&rt), draft_shown());
    let search = super::element(&rt, crate::rail::panel::filter::SEARCH)
        .unwrap()
        .rect;
    click(&mut rt, search);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Down);
    assert_eq!(
        keyboard(&rt).as_deref(),
        Some(crate::rail::panel::filter::TREE)
    );
    assert!(tree_row(&rt, "rail-tick-w-alder").is_some());
    rt.update(|s, _| {
        for agent in &mut s.model.agents[..3] {
            agent.workspace = None;
            agent.project_id = None;
            agent.project.clear();
        }
    });
    settle(&mut rt, 3);
    assert!(tree_row(&rt, "rail-tick-w-alder").is_none());
    press(&mut rt, Key::Text(" ".into()));
    assert_eq!(
        draft(&rt),
        draft_shown(),
        "Space cleared a different workspace"
    );
    press(&mut rt, Key::Home);
    press(&mut rt, Key::Text(" ".into()));
    assert!(draft(&rt).is_all());
}

/// A press held on a row while a refresh of the fleet moved another row
/// under the pointer ticks nothing; one held on a row whose workspace is
/// renamed meanwhile still ticks that workspace, by its id.
#[test]
fn a_row_held_while_the_tree_moves_ticks_nothing_else() {
    let mut rt = rail_window(true, placed);
    click_on(&mut rt, FILTER_BUTTON);
    let birch = tree_row(&rt, "rail-tick-w-birch")
        .map(|e| e.rect)
        .expect("Birch Lab's row");
    let (x, y) = hold(&mut rt, birch);
    // A workspace named before the others: every row below it moves down,
    // and Alder Studio's comes to stand where Birch Lab's was.
    rt.update(|s, _| {
        s.model.agents[6].workspace = Some(Workspace {
            id: "aardvark".into(),
            name: "Aardvark".into(),
        });
    });
    settle(&mut rt, 2);
    let alder = tree_row(&rt, "rail-tick-w-alder")
        .map(|e| e.rect)
        .expect("Alder Studio's row");
    assert!(
        alder[1] <= y && y <= alder[1] + alder[3],
        "moved under the pointer"
    );
    rt.pointer_up(x, y);
    settle(&mut rt, 2);
    assert!(draft(&rt).is_all(), "nothing was ticked: {:?}", draft(&rt));

    let birch = tree_row(&rt, "rail-tick-w-birch")
        .map(|e| e.rect)
        .expect("Birch Lab's row");
    let (x, y) = hold(&mut rt, birch);
    rt.update(|s, _| {
        for agent in &mut s.model.agents {
            if let Some(workspace) = agent.workspace.as_mut().filter(|w| w.id == "birch") {
                workspace.name = "Beech Lab".into();
            }
        }
    });
    settle(&mut rt, 2);
    rt.pointer_up(x, y);
    settle(&mut rt, 2);
    assert_ne!(draft(&rt).choices, [Choice::Workspace("alder".into())]);
    assert_eq!(draft(&rt).choices, [Choice::Workspace("birch".into())]);
}

/// Leaving the page closes the panel; opening another panel puts it in
/// the first one's place, one at a time.
#[test]
fn leaving_the_page_closes_the_panel_and_one_panel_replaces_another() {
    let mut rt = rail_window(true, placed);
    click_on(&mut rt, FILTER_BUTTON);
    rt.update(|s, tx| crate::rail::panel::toggle_new(s, NEW_BUTTON, tx));
    settle(&mut rt, 2);
    let held = &rt.state.windows.first().rail_panel;
    assert!(
        held.new_open() && !held.filtering(),
        "New took Filter's place"
    );
    rt.update(crate::panes::commands::open_settings);
    settle(&mut rt, 3);
    assert!(!panel_open(&rt), "leaving the page closed it");
}
