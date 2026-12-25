//! A workspace's memories, reached with the keyboard alone: from the menu
//! behind the page's title, and from the line under a project's memories.

use alfonso_core::{
    magic_context::place::{Destination, WORKSPACE_UNLISTED},
    wire::Op,
};
use rune::{
    Key, Mods, Runtime,
    accesskit::{Role, Toggled},
};
use serde_json::{Value, json};

use super::{
    CHOOSE, FIND, focus, key, key_with, project, projects, tab_to, until, view, window_replies,
};
use crate::{
    screen_tests::{labelled, rect_of},
    source::magic_context as source,
    state::App,
};

/// The workspace Magic Context's recorded answers are about.
const STUDIO: &str = "studio";
const ROW: &str = "mc-workspace-studio";
const LINE: &str = "mc-workspace-memories";

fn sample(sample: &str) -> Value {
    serde_json::from_str::<Value>(sample).unwrap()["response"].clone()
}

/// Magic Context's recorded answers about the workspace, and about the
/// project in it. The page asks for one category at a time while the pages
/// were recorded over all of them, so a first page holds that page's
/// memories of the category; the last page is replayed as it was recorded.
fn reply(op: Op, params: &Value) -> Option<Vec<u8>> {
    let first = sample(include_str!(
        "../../../fixtures/mc-app-read-samples-v41/memories-page-workspace.json"
    ));
    let last = sample(include_str!(
        "../../../fixtures/mc-app-read-samples-v41/memories-page-workspace-2.json"
    ));
    let of_studio = params["level"] == "workspace" && params["owner"] == STUDIO;
    let body = match op {
        Op::McMemoriesStats if of_studio => sample(include_str!(
            "../../../fixtures/mc-app-read-samples-v41/memories-stats-workspace.json"
        )),
        Op::McMemoriesPage if of_studio && params["cursor"] == first["result"]["next"] => last,
        Op::McMemoriesPage if of_studio => {
            let mut page = first;
            let result = &mut page["result"];
            let rows = result["memories"].as_array_mut().unwrap();
            rows.retain(|row| row["category"] == params["category"]);
            if params["category"] != last["result"]["memories"][0]["category"] {
                result.as_object_mut().unwrap().remove("next");
            }
            page
        }
        // No workspace's memory was recorded opened, so the recorded one of a
        // project gives what an opened memory adds to its row in the list.
        Op::McMemoriesGet if params["id"].as_u64() > Some(900) => {
            let id = &params["id"];
            let row = [&first, &last]
                .into_iter()
                .flat_map(|page| page["result"]["memories"].as_array().unwrap())
                .find(|row| row["id"] == *id)?;
            let opened = source::recorded_call(op, &json!({"id": 2}))?;
            let mut opened: Value = serde_json::from_slice(&opened).unwrap();
            let memory = opened["result"]["memory"].as_object_mut().unwrap();
            memory.extend(row.as_object().unwrap().clone());
            opened
        }
        _ => return source::recorded_call(op, params),
    };
    Some(serde_json::to_vec(&body).unwrap())
}

/// The page with the sample project in the workspace the answers are about.
fn studio(
    reply: impl FnMut(Op, &Value) -> Option<Vec<u8>> + 'static,
) -> (Runtime<App>, super::Runs) {
    let (mut rt, runs) = window_replies(reply);
    rt.update(|s, _| {
        let listing = s.data.projects.registry.as_mut().unwrap();
        let workspace = &mut listing.workspaces.as_mut().unwrap()[0];
        let was = workspace.workspace_id.replace(STUDIO.into());
        for project in listing.projects.as_mut().unwrap() {
            if project.workspace_id == was {
                project.workspace_id = Some(STUDIO.into());
            }
        }
    });
    (rt, runs)
}

fn refused(op: Op, params: &Value) -> Option<Vec<u8>> {
    if params["level"] == "workspace" {
        return Some(
            br#"{"error":{"code":"invalid_params","message":"level must be project or global"}}"#
                .to_vec(),
        );
    }
    source::recorded_call(op, params)
}

fn shown(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

fn on_studio(rt: &Runtime<App>) -> bool {
    view(&rt.state).destination == Destination::Workspace(STUDIO.into())
        && focus(rt).as_deref() == Some(CHOOSE)
}

#[test]
fn a_workspace_is_chosen_in_the_menu_and_its_memories_are_read_and_archived() {
    let (mut rt, runs) = studio(reply);
    projects(&mut rt);
    until(&mut rt, |rt| {
        rect_of(rt, ROW).is_some() && labelled(rt, "Studio").is_some()
    });
    until(&mut rt, |rt| {
        rt.elements()
            .iter()
            .any(|e| e.path.contains(ROW) && e.text.as_deref() == Some("3"))
    });
    key(&mut rt, Key::Text("stUD".into()));
    until(&mut rt, |rt| {
        rect_of(rt, ROW).is_some() && rect_of(rt, "mc-project-pj-atlas").is_none()
    });
    assert_eq!(view(&rt.state).project_cursor.as_deref(), Some(ROW));
    assert_eq!(focus(&rt).as_deref(), Some(FIND));
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| {
        on_studio(rt) && rect_of(rt, "mc-memory-902").is_some()
    });
    assert!(shown(&rt, "Studio"));
    assert!(shown(&rt, "Workspace  ·  3 live  ·  1 archived"));
    for tab in ["Memories", "Simulator", "Dreamer"] {
        assert!(rect_of(&rt, &format!("mc-tab-{tab}")).is_none(), "{tab}");
    }
    assert!(
        rect_of(&rt, LINE).is_none(),
        "it leads to the page it is on"
    );

    // The filters come first, then the list, where the arrows move.
    tab_to(&mut rt, "mc-search");
    tab_to(&mut rt, "mc-memory-902");
    // The last one stands on a page of its own, read as the list comes to it.
    for (step, row) in [
        (Key::Down, "mc-memory-903"),
        (Key::Down, "mc-memory-901"),
        (Key::Up, "mc-memory-903"),
        (Key::Up, "mc-memory-902"),
    ] {
        until(&mut rt, |rt| rect_of(rt, "mc-memory-901").is_some());
        key(&mut rt, step);
        until(&mut rt, |rt| focus(rt).as_deref() == Some(row));
    }
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| {
        view(&rt.state).open_id() == Some(902) && rect_of(rt, "mc-says").is_some()
    });
    until(&mut rt, |rt| {
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some("mc-detail-Archive") && e.focusable)
    });
    tab_to(&mut rt, "mc-detail-Archive");
    assert!(runs.borrow().is_empty());
    key(&mut rt, Key::Enter);
    until(&mut rt, |_| !runs.borrow().is_empty());
    assert_eq!(runs.borrow().len(), 1);
    assert_eq!(runs.borrow()[0]["id"], "workspace_memory_archive");
    assert_eq!(
        runs.borrow()[0]["subject"],
        json!({"kind":"workspace","workspace_id":STUDIO})
    );
}

#[test]
fn the_arrows_reach_a_workspace_in_the_menu_and_pass_the_heading_over_the_rest() {
    let (mut rt, _) = studio(reply);
    projects(&mut rt);
    let mut visited = Vec::new();
    for _ in 0..3 {
        key(&mut rt, Key::Down);
        visited.push(view(&rt.state).project_cursor.clone().unwrap());
    }
    assert_eq!(visited, [ROW, "mc-project-pj-atlas", "mc-project-pj-notes"]);
    assert!(shown(&rt, "NO WORKSPACE"));
    assert!(
        !rt.elements()
            .iter()
            .any(|e| e.focusable && e.path.contains("mc-unplaced")),
        "the heading over the projects in no workspace is only read"
    );

    // The words found the project, so Return opens it and not the
    // workspace that stands above it.
    key(&mut rt, Key::Text("atlas".into()));
    until(&mut rt, |rt| rect_of(rt, "mc-project-pj-notes").is_none());
    assert!(rect_of(&rt, ROW).is_some());
    assert_eq!(
        view(&rt.state).project_cursor.as_deref(),
        Some("mc-project-pj-atlas")
    );
}

#[test]
fn a_projects_page_leads_to_its_workspace_and_the_menu_leads_back() {
    let (mut rt, _) = studio(reply);
    project(&mut rt);
    until(&mut rt, |rt| {
        labelled(rt, "Studio workspace, 3 memories").is_some()
    });
    // From the title backwards, Tab comes to the end of the list first.
    tab_to(&mut rt, LINE);
    until(&mut rt, |rt| {
        let (line, list) = (rect_of(rt, LINE), rect_of(rt, "mc-memories"));
        line.zip(list)
            .is_some_and(|(line, list)| line[1] + line[3] <= list[1] + list[3])
    });
    let line = rect_of(&rt, LINE).unwrap();
    for e in rt.elements() {
        if e.key
            .as_deref()
            .is_some_and(|key| key.starts_with("mc-memory-"))
        {
            assert!(
                e.rect[1] + e.rect[3] <= line[1],
                "the line covers {:?}",
                e.key
            );
        }
    }
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| {
        on_studio(rt) && rect_of(rt, "mc-memory-902").is_some()
    });

    projects(&mut rt);
    assert_eq!(view(&rt.state).project_cursor.as_deref(), Some(ROW));
    let tree = rt.accessibility_tree();
    let (_, row) = tree
        .nodes
        .iter()
        .find(|(_, node)| node.role() == Role::ListBoxOption && node.label() == Some("Studio"))
        .expect("the workspace's row in the menu");
    assert!(row.is_selected() == Some(true) || row.toggled() == Some(Toggled::True));
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| {
        view(&rt.state).project() == Some("pj-atlas") && rect_of(rt, "mc-tab-Dreamer").is_some()
    });
    key_with(
        &mut rt,
        Key::Tab,
        Mods {
            shift: true,
            ..Default::default()
        },
    );
    assert_eq!(
        focus(&rt).as_deref(),
        Some(LINE),
        "the last stop of the page"
    );
}

#[test]
fn a_magic_context_that_lists_no_workspace_says_so_and_never_shows_an_empty_list() {
    let (mut rt, _) = studio(refused);
    project(&mut rt);
    assert!(rect_of(&rt, LINE).is_none());
    projects(&mut rt);
    until(&mut rt, |rt| rect_of(rt, ROW).is_some());
    assert!(
        !rt.elements().iter().any(|e| e.path.contains(ROW)
            && e.text
                .as_deref()
                .is_some_and(|text| text == "—" || text.starts_with(|c: char| c.is_ascii_digit()))),
        "a workspace that can't be counted has no number"
    );
    key(&mut rt, Key::Text("studio".into()));
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| on_studio(rt) && shown(rt, WORKSPACE_UNLISTED));
    assert!(!shown(&rt, "No memories"));
    assert!(!shown(&rt, alfonso_core::magic_context::READ_FAILED));
    assert!(rect_of(&rt, "mc-search").is_none());
    key(&mut rt, Key::Tab);
    assert_eq!(
        focus(&rt).as_deref(),
        Some(CHOOSE),
        "the title's menu is the page's only control"
    );
    projects(&mut rt);
    key(&mut rt, Key::Text("atlas".into()));
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| {
        view(&rt.state).project() == Some("pj-atlas") && rect_of(rt, "mc-memory-2").is_some()
    });
    assert!(!shown(&rt, WORKSPACE_UNLISTED));
}

#[test]
fn a_refused_page_of_a_counted_workspace_says_that_it_cant_be_listed() {
    let (mut rt, _) = studio(|op, params| {
        if op == Op::McMemoriesPage {
            refused(op, params)
        } else {
            reply(op, params)
        }
    });
    projects(&mut rt);
    key(&mut rt, Key::Text("studio".into()));
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| on_studio(rt) && shown(rt, WORKSPACE_UNLISTED));
}

#[test]
fn the_page_of_a_workspace_that_is_gone_opens_you() {
    let (mut rt, _) = studio(reply);
    projects(&mut rt);
    key(&mut rt, Key::Text("studio".into()));
    key(&mut rt, Key::Enter);
    until(&mut rt, on_studio);
    rt.update(|s, _| {
        let listing = s.data.projects.registry.as_mut().unwrap();
        listing.workspaces.as_mut().unwrap().clear();
        s.wake_for_poll();
    });
    until(&mut rt, |rt| {
        view(&rt.state).destination == Destination::You && rect_of(rt, "mc-memory-21").is_some()
    });
}

/// Until the workspace's memories are counted, its row shows that the number
/// isn't known, and no line leads to it.
#[test]
fn an_uncounted_workspace_shows_a_dash_and_no_line() {
    let (mut rt, _) = studio(source::recorded_call);
    project(&mut rt);
    assert!(rect_of(&rt, LINE).is_none());
    projects(&mut rt);
    until(&mut rt, |rt| {
        rt.elements()
            .iter()
            .any(|e| e.path.contains(ROW) && e.text.as_deref() == Some("—"))
    });
}

/// Magic Context tells the app of a change in a workspace's memories only
/// when the watch names the workspace, so a project's page names its own: the
/// number on the line to it would stay behind otherwise.
#[test]
fn the_watch_names_the_workspace_of_the_shown_project() {
    let mut w = crate::screen_tests::paired_reads::window_with_recorder(|s, _, here| {
        here.events("context.watch", Vec::new());
        source::scene(s, "opened");
    });
    let here = w.here.clone();
    w.until("a watch over the project and its workspace", |_| {
        here.asked().iter().any(|ask| {
            ask.watch
                && ask.method == "context.watch"
                && ask.params["projects"] == json!(["pj-atlas"])
                && ask.params["workspaces"] == json!(["wk-studio"])
        })
    });
}
