//! The Artifacts place's lists as each window's rail filter and its own
//! refinement plan them: which lists are read for a union of scopes, what
//! the unrestricted list adds, how two windows share reads, how paired
//! computers' rows join, and what a refinement, a jump and a queued pick do
//! when the rail filter leaves them out. Reads are answered with recorded
//! Prefrontal rows.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use alfonso_core::artifacts_list::{OUTSIDE_FILTERS, PlaceFilter};
use alfonso_core::history::ListedReading;
use alfonso_core::model::{Agent, Source, Workspace};
use alfonso_core::panes::rail::Choice;
use alfonso_core::wire::artifacts::{self, Artifacts, Fetch, Page, Scope};
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

use super::{FIRST_REVIEWS, PLACE_LIST, WORKSPACE_PAGE, live_window, spoken, wait_for_artifact};
use crate::dialog::Dialog;
use crate::panes::artifacts::{held, place_key, read_keys, refine};
use crate::screen_tests::window_draws::{in_window, two_windows};
use crate::screen_tests::{press_return, settle, top_of, window_of};
use crate::source::Data;
use crate::state::{App, FIRST};

mod demand;

/// Each read the place made: the list's key, and whether it asked for the
/// next page.
type Reads = Rc<RefCell<Vec<(String, bool)>>>;

/// What one read answers: artifact and review rows, and where the
/// artifacts continue.
#[derive(Default)]
struct Reply {
    items: Vec<Value>,
    reviews: Vec<Value>,
    next: Option<&'static str>,
}

/// Prefrontal's recorded artifact row, as artifact `id` titled `title`, of
/// `agent` in `project`, made at `at`.
fn item(id: &str, title: &str, agent: &str, project: Option<&str>, at: i64) -> Value {
    let mut item = crate::pinned_reply(WORKSPACE_PAGE)["result"]["items"][0].clone();
    for (field, value) in [
        ("artifact_id", json!(id)),
        ("title", json!(title)),
        ("agentId", json!(agent)),
        ("agentName", json!(agent)),
        ("owner_agent_id", json!(agent)),
        ("projectId", json!(project)),
        ("project_id", json!(project)),
        ("created_at", json!(at)),
        ("copies", json!([{ "artifactId": id }])),
    ] {
        item[field] = value;
    }
    item
}

/// Prefrontal's recorded review row, as review `id` titled `title` of the
/// artifact `artifact`, by `agent`, updated at `at`.
fn review_of(id: &str, title: &str, artifact: &str, agent: &str, at: i64) -> Value {
    let mut review = crate::pinned_reply(FIRST_REVIEWS)["result"]["reviews"][0].clone();
    for (field, value) in [
        ("id", json!(id)),
        ("title", json!(title)),
        ("agentId", json!(agent)),
        ("agentName", json!(agent)),
        ("updatedAtMs", json!(at)),
        (
            "subject",
            json!({ "kind": "artifact", "artifact": artifact, "mime": "text/markdown" }),
        ),
    ] {
        review[field] = value;
    }
    review
}

/// `reply` as the two pages its read decodes: artifacts, then reviews.
fn decoded(reply: Reply) -> [Page; 2] {
    let body = |result: Value| serde_json::to_vec(&json!({ "result": result })).unwrap();
    let (files, _) = artifacts::decode_artifact_list(&body(
        json!({ "items": reply.items, "nextCursor": reply.next }),
    ))
    .unwrap();
    let (reviews, _) = artifacts::decode_review_list(&body(
        json!({ "reviews": reply.reviews, "nextCursor": null }),
    ))
    .unwrap();
    [files, reviews]
}

/// Applies `reply` as one read of list `key` answers it: a first page
/// replaces what the list holds, a next page adds to it and ends it.
fn answer(apply: &mut dyn FnMut(bool, Page), more: bool, reply: Reply) {
    if !more {
        apply(true, Page::default());
    }
    for page in decoded(reply) {
        apply(!more, page);
    }
    if more {
        apply(false, Page::default());
    }
}

/// A paired computer's lists, each answered as `replies` gives them.
fn paired(replies: Vec<(&str, Reply)>) -> Artifacts {
    let mut held = Artifacts::default();
    for (key, reply) in replies {
        answer(
            &mut |fresh, page| {
                held.apply_page(key, fresh, Ok(page), &[]);
            },
            false,
            reply,
        );
    }
    held
}

/// The stand-in connection: records each read in `reads` and answers it
/// with what `replies` gives for the list's key and whether the read asks
/// for the next page. A read `replies` gives nothing for is left waiting.
fn replying(
    reads: &Reads,
    mut replies: impl FnMut(&str, bool) -> Option<Reply> + 'static,
) -> crate::source::artifact_reads::PlaceCalls {
    let reads = reads.clone();
    Box::new(move |data: &mut Data, key: &str, fetch: Fetch| {
        let more = matches!(fetch, Fetch::Next(..));
        reads.borrow_mut().push((key.to_owned(), more));
        if let Some(reply) = replies(key, more) {
            answer(
                &mut |fresh, page| data.apply_artifact_page(key, fresh, Ok(page), &[]),
                more,
                reply,
            );
        }
    })
}

/// Places `agent` in `project` of `workspace`, as its fleet row would.
fn place(agent: &mut Agent, workspace: &str, project: Option<&str>) {
    agent.workspace = Some(Workspace {
        id: workspace.into(),
        name: workspace.to_uppercase(),
    });
    agent.project_id = project.map(str::to_owned);
    if let Some(project) = project {
        agent.project = project.to_uppercase();
    }
}

fn live(s: &mut App) {
    s.model.source = Source::Live;
    s.model.now = 1_700_000_100_000;
}

fn scope(workspace: Option<&str>, project: Option<&str>, agent: Option<&str>) -> String {
    let id = |id: Option<&str>| id.map(str::to_owned);
    Scope {
        workspace: id(workspace),
        project: id(project),
        agent: id(agent),
    }
    .key()
}

fn workspace(id: &str) -> Choice {
    Choice::Workspace(id.into())
}

fn project(id: &str) -> Choice {
    Choice::Project(id.into())
}

/// How many reads of list `key` asked for the first page (`more` false) or
/// the next.
fn read(reads: &Reads, key: &str, more: bool) -> usize {
    reads
        .borrow()
        .iter()
        .filter(|(read, next)| read == key && *next == more)
        .count()
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 2);
}

fn filter_of(rt: &Runtime<App>, which: Option<&str>) -> PlaceFilter {
    rt.state.windows.get(which).panes.artifacts.filter().clone()
}

#[test]
fn a_failed_project_refresh_cannot_certify_no_workspace_empty() {
    use crate::source::projects::{Event, ListRead};
    let mut rt = window_of((1280., 800.));
    let reads = Reads::default();
    let sent = reads.clone();
    let list = || serde_json::from_value(json!({"workspaces": [], "projects": []})).unwrap();
    rt.update(move |s, tx| {
        live(s);
        s.data.projects.registry = Some(list());
        s.panes.artifacts.place_calls = Some(replying(&sent, |_, _| Some(Reply::default())));
        s.windows.get_mut(tx.window_key()).rail_list.choices = vec![Choice::NoWorkspace];
        s.open_view_keyed("Artifacts", tx);
    });
    settle(&mut rt, 4);
    let whole = |rt: &Runtime<App>| {
        let s = &rt.state;
        held(s, &place_key(s, FIRST)).unwrap().whole
    };
    assert!(whole(&rt));
    assert_eq!(read(&reads, "@||", false), 1);
    rt.update(|s, _| {
        s.data
            .projects
            .events
            .push(Event::List(ListRead::Refresh, None))
    });
    settle(&mut rt, 3);
    assert!(
        rt.state.data.projects.registry.is_some(),
        "lost the last known list"
    );
    assert!(
        !whole(&rt),
        "a failed refresh left the empty list marked complete"
    );
    assert!(
        top_of(
            &rt,
            "Showing the last artifacts read. The latest read failed."
        )
        .is_some()
    );
    rt.update(move |s, _| {
        s.data
            .projects
            .events
            .push(Event::List(ListRead::Refresh, Some(list())))
    });
    settle(&mut rt, 3);
    assert!(
        whole(&rt),
        "an unchanged successful reply clears the failure"
    );
    assert!(
        top_of(
            &rt,
            "Showing the last artifacts read. The latest read failed."
        )
        .is_none()
    );
}

#[test]
fn a_retired_projects_refinement_cannot_leave_one_window_waiting_for_no_reads() {
    let (mut rt, b) = two_windows();
    let reads = Reads::default();
    let sent = reads.clone();
    let old = PlaceFilter::Project("retired".into());
    let first = old.clone();
    rt.update(move |s, tx| {
        live(s);
        s.panes.artifacts.place_calls = Some(replying(&sent, |key, _| {
            let (id, name, project) = match key {
                "@|retired|" => ("art_then", "Earlier file", "retired"),
                "@|new|" => ("art_now", "Current file", "new"),
                _ => panic!("unexpected scope: {key}"),
            };
            Some(Reply {
                items: vec![item(id, name, "agent_former", Some(project), 10)],
                ..Reply::default()
            })
        }));
        refine(s, tx.window_key(), first);
        s.open_view_keyed("Artifacts", tx);
    });
    in_window(&mut rt, &b, |s, tx| {
        refine(s, tx.window_key(), PlaceFilter::Project("retired".into()));
        s.open_view_keyed("Artifacts", tx);
    });
    wait_for_artifact(&mut rt, "Earlier file");
    assert_eq!(filter_of(&rt, FIRST), old);
    rt.update(|s, tx| {
        s.windows.get_mut(tx.window_key()).rail_list.choices = vec![project("new")];
    });
    settle(&mut rt, 3);
    assert_eq!(filter_of(&rt, Some(b.as_str())), old);
    assert_eq!(
        filter_of(&rt, FIRST),
        PlaceFilter::Everything,
        "no scope would be read: {:?}",
        read_keys(&rt.state, &place_key(&rt.state, FIRST))
    );
    wait_for_artifact(&mut rt, "Current file");
    assert_eq!(read(&reads, "@|new|", false), 1);
    assert_eq!(read(&reads, "@|retired|", false), 1);
    rt.update(move |s, tx| refine(s, tx.window_key(), old));
    assert_eq!(filter_of(&rt, FIRST), PlaceFilter::Everything);
}

/// Alfonso A, refined to in both windows, moves from project P to Q. The
/// window whose filter takes in both projects keeps the refinement; the one
/// that takes in P alone goes back to every artifact. When the first window
/// then applies P alone, it does too, and both read P's one list once.
#[test]
fn an_alfonso_refinement_follows_each_windows_filter_as_the_alfonso_moves() {
    let (mut rt, b) = two_windows();
    let other = Some(b.as_str());
    let reads = Reads::default();
    let a = rt.state.model.agents[0].id.clone();
    let refined = PlaceFilter::Alfonso(a.clone());
    let (sent, first) = (reads.clone(), refined.clone());
    rt.update(move |s, tx| {
        live(s);
        place(&mut s.model.agents[0], "w", Some("p"));
        place(&mut s.model.agents[1], "w", Some("q"));
        s.panes.artifacts.place_calls = Some(replying(&sent, |_, _| Some(Reply::default())));
        s.windows.get_mut(tx.window_key()).rail_list.choices = vec![project("p"), project("q")];
        refine(s, tx.window_key(), first);
        s.open_view_keyed("Artifacts", tx);
    });
    let second = refined.clone();
    in_window(&mut rt, &b, move |s, tx| {
        s.windows.get_mut(tx.window_key()).rail_list.choices = vec![project("p")];
        refine(s, tx.window_key(), second);
        s.open_view_keyed("Artifacts", tx);
    });
    settle(&mut rt, 3);
    let (p_a, q_a) = (
        scope(None, Some("p"), Some(&a)),
        scope(None, Some("q"), Some(&a)),
    );
    assert_eq!(filter_of(&rt, FIRST), refined);
    assert_eq!(filter_of(&rt, other), refined);
    assert!(place_key(&rt.state, FIRST).starts_with("@@"));
    assert_eq!(place_key(&rt.state, other), p_a);
    assert_eq!(read(&reads, &p_a, false), 1, "both windows share P's read");
    assert_eq!(read(&reads, &q_a, false), 1);

    rt.update(|s, _| {
        s.model.agents[0].project_id = Some("q".into());
        s.model.agents[0].project = "Q".into();
    });
    settle(&mut rt, 3);
    assert_eq!(filter_of(&rt, FIRST), refined, "P or Q still takes A in");
    assert_eq!(filter_of(&rt, other), PlaceFilter::Everything);
    let p = scope(None, Some("p"), None);
    assert_eq!(place_key(&rt.state, other), p);
    assert_eq!(read(&reads, &p, false), 1);
    assert!(
        read_keys(&rt.state, &place_key(&rt.state, FIRST)).contains(&q_a),
        "the first window still reads A's list under Q"
    );

    rt.update(|s, tx| {
        s.windows.get_mut(tx.window_key()).rail_list.choices = vec![project("p")];
    });
    settle(&mut rt, 3);
    assert_eq!(filter_of(&rt, FIRST), PlaceFilter::Everything);
    assert_eq!(filter_of(&rt, other), PlaceFilter::Everything);
    assert_eq!(place_key(&rt.state, FIRST), p);
    assert_eq!(read(&reads, &p, false), 1, "the two windows share one read");
    assert_eq!(reads.borrow().len(), 3, "{:?}", reads.borrow());
}

/// A whole workspace with No workspace / No project reads the workspace's
/// list and the unrestricted one. The unrestricted list adds only rows with
/// no project of Alfonsos the fleet places nowhere: not an Alfonso placed in
/// a workspace, not an owner the fleet doesn't know, even when its first
/// page holds no such row and only its second does.
#[test]
fn a_union_adds_from_the_unrestricted_list_only_alfonsos_placed_nowhere() {
    let mut rt = window_of((1400., 1200.));
    let reads = Reads::default();
    let a = rt.state.model.agents[0].id.clone();
    let nowhere = rt.state.model.agents[1].id.clone();
    let (sent, owner) = (reads.clone(), a.clone());
    let replies = move |key: &str, more: bool| match (key, more) {
        ("@w||", false) => Some(Reply {
            items: vec![item("art_named", "Named", &owner, Some("p"), 500)],
            ..Reply::default()
        }),
        ("@||", false) => Some(Reply {
            items: vec![
                item("art_placed", "Placed elsewhere", &owner, None, 400),
                item("art_retired", "Retired", "agent_retired", None, 300),
            ],
            next: Some("page-2"),
            ..Reply::default()
        }),
        ("@||", true) => Some(Reply {
            items: vec![item("art_nowhere", "Nowhere", &nowhere, None, 100)],
            ..Reply::default()
        }),
        _ => None,
    };
    rt.update(move |s, tx| {
        live(s);
        place(&mut s.model.agents[0], "w", Some("p"));
        s.panes.artifacts.place_calls = Some(replying(&sent, replies));
        s.windows.get_mut(tx.window_key()).rail_list.choices =
            vec![workspace("w"), Choice::NoProject(None)];
        s.open_view_keyed("Artifacts", tx);
        tx.focus(crate::holder::pane_key(PLACE_LIST), false);
    });
    wait_for_artifact(&mut rt, "Named");
    assert_eq!(
        read(&reads, "@w||", false),
        1,
        "the workspace is read itself"
    );
    assert_eq!(
        read(&reads, "@||", false),
        1,
        "and so is the unrestricted list"
    );
    assert_eq!(reads.borrow().len(), 2, "{:?}", reads.borrow());
    for absent in ["Placed elsewhere", "Retired", "No artifacts yet"] {
        assert!(top_of(&rt, absent).is_none(), "{absent} shows");
    }
    assert!(
        spoken(&rt, "Show more artifacts").is_some(),
        "the unrestricted list may still hold a match"
    );
    press(&mut rt, Key::Text("m".into()));
    wait_for_artifact(&mut rt, "Nowhere");
    assert_eq!(read(&reads, "@||", true), 1);
    assert_eq!(
        read(&reads, "@w||", true),
        0,
        "the workspace has no next page"
    );
    assert!(top_of(&rt, "Retired").is_none());
    assert!(spoken(&rt, "Show more artifacts").is_none());
}

/// Two windows whose filters overlap read the list they share once, and
/// each shows its own rows. A file kept under a chosen project that neither
/// the fleet nor the registry names, as a retired Alfonso's, is read by
/// that project's id before the registry answers and after it does.
#[test]
fn overlapping_filters_share_reads_and_keep_a_project_no_one_lists_any_more() {
    let (mut rt, b) = two_windows();
    let other = Some(b.as_str());
    let reads = Reads::default();
    let a = rt.state.model.agents[0].id.clone();
    let sent = reads.clone();
    let replies = move |key: &str, _| match key {
        "@w||" => Some(Reply {
            items: vec![item("art_named", "Named", &a, Some("p"), 500)],
            ..Reply::default()
        }),
        "@|old|" => Some(Reply {
            items: vec![item(
                "art_old",
                "Old report",
                "agent_retired",
                Some("old"),
                50,
            )],
            ..Reply::default()
        }),
        _ => Some(Reply::default()),
    };
    rt.update(move |s, tx| {
        live(s);
        place(&mut s.model.agents[0], "w", Some("p"));
        s.panes.artifacts.place_calls = Some(replying(&sent, replies));
        s.windows.get_mut(tx.window_key()).rail_list.choices = vec![workspace("w"), project("old")];
        s.open_view_keyed("Artifacts", tx);
    });
    in_window(&mut rt, &b, |s, tx| {
        s.windows.get_mut(tx.window_key()).rail_list.choices = vec![workspace("w")];
        s.open_view_keyed("Artifacts", tx);
    });
    wait_for_artifact(&mut rt, "Old report");
    assert!(top_of(&rt, "Named").is_some());
    rt.with_window(&b, |rt| {
        wait_for_artifact(rt, "Named");
        assert!(top_of(rt, "Old report").is_none());
    })
    .unwrap();
    assert_eq!(read(&reads, "@w||", false), 1, "{:?}", reads.borrow());
    assert_eq!(read(&reads, "@|old|", false), 1);

    // The registry answers, naming the workspace and its project only.
    rt.update(|s, _| {
        s.data.projects.registry = Some(
            serde_json::from_value(json!({
                "workspaces": [{ "workspaceId": "w", "name": "W" }],
                "projects": [{ "projectId": "p", "name": "P", "workspaceId": "w" }],
            }))
            .unwrap(),
        );
    });
    settle(&mut rt, 3);
    assert!(top_of(&rt, "Old report").is_some());
    assert_eq!(
        read_keys(&rt.state, &place_key(&rt.state, FIRST)),
        ["@w||", "@|old|"]
    );

    // A filter the first window doesn't share reads its own list.
    in_window(&mut rt, &b, |s, tx| {
        s.windows.get_mut(tx.window_key()).rail_list.choices = vec![workspace("v")];
    });
    settle(&mut rt, 3);
    rt.with_window(&b, |rt| {
        settle(rt, 2);
        assert!(top_of(rt, "Named").is_none());
    })
    .unwrap();
    assert!(top_of(&rt, "Named").is_some());
    assert_eq!(read(&reads, "@v||", false), 1);
    assert_eq!(place_key(&rt.state, other), "@v||");
}

/// The union of a workspace and a project, as this computer and a paired one
/// list them. A row both list shows as this computer's; a review the paired
/// computer lists stands in for the artifact this one lists; the arrows step
/// through the joined rows in the order shown; Return opens a row only the
/// paired computer lists; and the reader opened from the list steps through the
/// same rows after the rail's filter changed, and again when history reopens
/// it.
#[test]
fn a_union_joins_paired_rows_that_the_keys_the_reader_and_history_step_through() {
    let mut rt = window_of((1400., 1200.));
    let reads = Reads::default();
    let a = rt.state.model.agents[0].id.clone();
    let b = rt.state.model.agents[1].id.clone();
    let (sent, owner, q_owner) = (reads.clone(), a.clone(), b.clone());
    let replies = move |key: &str, _| match key {
        "@w||" => Some(Reply {
            items: vec![
                item("art_a1", "Here A1", &owner, Some("p"), 500),
                item("art_x", "Bare X", &owner, Some("p"), 300),
            ],
            ..Reply::default()
        }),
        "@|q|" => Some(Reply {
            items: vec![item("art_q1", "Here Q1", &q_owner, Some("q"), 400)],
            ..Reply::default()
        }),
        _ => None,
    };
    let there = paired(vec![
        (
            "@w||",
            Reply {
                items: vec![
                    item("art_a1", "There A1", &a, Some("p"), 500),
                    item("art_there", "There only", &a, Some("p"), 200),
                ],
                reviews: vec![review_of("rev_x", "Review of X", "art_x", &a, 350)],
                ..Reply::default()
            },
        ),
        ("@|q|", Reply::default()),
    ]);
    rt.update(move |s, tx| {
        live(s);
        place(&mut s.model.agents[0], "w", Some("p"));
        place(&mut s.model.agents[1], "v", Some("q"));
        s.panes.artifacts.place_calls = Some(replying(&sent, replies));
        s.data.remote_artifacts.insert("fp".into(), there);
        s.windows.get_mut(tx.window_key()).rail_list.choices = vec![workspace("w"), project("q")];
        s.open_view_keyed("Artifacts", tx);
        tx.focus(crate::holder::pane_key(PLACE_LIST), false);
    });
    wait_for_artifact(&mut rt, "There only");
    let key = place_key(&rt.state, FIRST);
    assert!(key.starts_with("@@"), "{key}");
    for (words, shows) in [
        ("Here A1", true),
        ("There A1", false),
        ("Here Q1", true),
        ("Review of X", true),
        ("Bare X", false),
    ] {
        assert_eq!(top_of(&rt, words).is_some(), shows, "{words}");
    }
    let drawn: Vec<String> = {
        let s = &rt.state;
        let joined = held(s, &key).unwrap();
        alfonso_core::artifacts_list::rows(&key, &joined.rows, &s.data.seen_reviews)
            .into_iter()
            .map(|row| row.id.clone())
            .collect()
    };
    assert_eq!(drawn.len(), 4, "{drawn:?}");
    let picked = |rt: &Runtime<App>| {
        rt.state
            .windows
            .first()
            .panes
            .artifacts
            .held(&key)
            .map(str::to_owned)
    };
    press(&mut rt, Key::Home);
    let mut stepped = vec![picked(&rt).unwrap()];
    for _ in 1..drawn.len() {
        press(&mut rt, Key::Down);
        stepped.push(picked(&rt).unwrap());
    }
    assert_eq!(stepped, drawn, "the arrows go through the rows as drawn");

    let at = drawn.iter().position(|id| id == "art_there").unwrap();
    press(&mut rt, Key::Home);
    for _ in 0..at {
        press(&mut rt, Key::Down);
    }
    press_return(&mut rt, false);
    let listed = |rt: &Runtime<App>| match &*rt.state.windows.first().dialog {
        Some(Dialog::Document(view)) => view
            .listed
            .as_ref()
            .map(|listed| (listed.list.clone(), listed.row.clone())),
        _ => None,
    };
    assert_eq!(
        listed(&rt),
        Some((key.clone(), "art_there".to_owned())),
        "Return opens the row only the paired computer lists"
    );
    assert_eq!(rt.state.data.artifact_computer("art_there"), Some("fp"));

    // The rail's filter changes under the reader: it still steps through
    // the list it was opened from.
    rt.update(|s, tx| {
        s.windows.get_mut(tx.window_key()).rail_list.choices = vec![workspace("v")];
        crate::panes::document::listed::step(s, at == 0, tx);
    });
    settle(&mut rt, 2);
    let beside = if at == 0 { at + 1 } else { at - 1 };
    assert_eq!(listed(&rt), Some((key.clone(), drawn[beside].clone())));

    // History opens it again on its row of the same list.
    let reading = ListedReading {
        pane: PLACE_LIST,
        list: key.clone(),
        row: "art_there".into(),
        document: alfonso_core::history::Document::Artifact {
            id: "art_there".into(),
        },
    };
    rt.update(move |s, tx| {
        s.close_dialog(tx.window_key());
        crate::panes::document::listed::reopen(s, &reading, tx);
        crate::panes::document::listed::step(s, at == 0, tx);
    });
    settle(&mut rt, 2);
    assert_eq!(listed(&rt), Some((key.clone(), drawn[beside].clone())));
}

/// Show more reads the next page of each list behind the union that
/// continues, on this computer or only on a paired one. A read that fails
/// later, on either computer, keeps the rows read and says so, and never
/// says the list is empty. A press that went down on a card and came up
/// after another rail filter left that card out picks nothing.
#[test]
fn show_more_failures_and_a_stale_press_keep_to_the_lists_behind_the_union() {
    let mut rt = window_of((1400., 1200.));
    let reads = Reads::default();
    let a = rt.state.model.agents[0].id.clone();
    let b = rt.state.model.agents[1].id.clone();
    let (sent, owner, q_owner) = (reads.clone(), a.clone(), b.clone());
    let replies = move |key: &str, more: bool| match (key, more) {
        ("@w||", false) => Some(Reply {
            items: vec![item("art_a1", "Here A1", &owner, Some("p"), 500)],
            ..Reply::default()
        }),
        ("@|q|", false) => Some(Reply {
            items: vec![item("art_q1", "Here Q1", &q_owner, Some("q"), 400)],
            next: Some("q-2"),
            ..Reply::default()
        }),
        ("@|q|", true) => Some(Reply {
            items: vec![item("art_q2", "Older Q2", &q_owner, Some("q"), 40)],
            ..Reply::default()
        }),
        _ => None,
    };
    let there = paired(vec![
        (
            "@w||",
            Reply {
                next: Some("there-2"),
                ..Reply::default()
            },
        ),
        ("@|q|", Reply::default()),
    ]);
    rt.update(move |s, tx| {
        live(s);
        place(&mut s.model.agents[0], "w", Some("p"));
        place(&mut s.model.agents[1], "v", Some("q"));
        s.panes.artifacts.place_calls = Some(replying(&sent, replies));
        s.data.remote_artifacts.insert("fp".into(), there);
        s.windows.get_mut(tx.window_key()).rail_list.choices = vec![workspace("w"), project("q")];
        s.open_view_keyed("Artifacts", tx);
        tx.focus(crate::holder::pane_key(PLACE_LIST), false);
    });
    wait_for_artifact(&mut rt, "Here Q1");
    let key = place_key(&rt.state, FIRST);
    let asked = key.clone();
    rt.update(move |s, tx| super::super::ask_more(s, &asked, tx));
    assert_eq!(
        rt.state.panes.artifacts.more,
        HashSet::from(["@w||".to_owned(), "@|q|".to_owned()]),
        "the workspace continues on the paired computer alone"
    );
    settle(&mut rt, 2);
    wait_for_artifact(&mut rt, "Older Q2");
    assert_eq!(read(&reads, "@|q|", true), 1);
    assert_eq!(
        read(&reads, "@w||", true),
        0,
        "this computer's has no next page"
    );

    let note = "Showing the last artifacts read. The latest read failed.";
    assert!(top_of(&rt, note).is_none());
    rt.update(|s, _| {
        s.data
            .apply_artifact_page("@w||", true, Err("Agent Coordination is down.".into()), &[]);
    });
    settle(&mut rt, 2);
    assert!(top_of(&rt, note).is_some());
    assert!(top_of(&rt, "Here A1").is_some(), "the rows read stay");
    rt.update(|s, _| {
        s.data.remote_artifacts.get_mut("fp").unwrap().apply_page(
            "@|q|",
            true,
            Err("The link is down.".into()),
            &[],
        );
    });
    settle(&mut rt, 2);
    assert!(top_of(&rt, "Here Q1").is_some());
    assert!(top_of(&rt, note).is_some());
    assert!(top_of(&rt, "No artifacts yet").is_none());

    let card = rt
        .elements()
        .into_iter()
        .find(|e| e.label.as_deref() == Some("Here Q1") && !e.exiting)
        .expect("Q1's card")
        .rect;
    let (x, y) = (card[0] + card[2] / 2., card[1] + card[3] / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    rt.update(|s, tx| {
        s.windows.get_mut(tx.window_key()).rail_list.choices = vec![workspace("w")];
    });
    settle(&mut rt, 2);
    rt.pointer_up(x, y);
    settle(&mut rt, 2);
    let views = &rt.state.windows.first().panes.artifacts;
    assert_eq!(
        views.held("@w||"),
        Some("art_a1"),
        "the reader's first row: Q1 is no row of the workspace's"
    );
    assert_ne!(views.held(&key), Some("art_q1"));
}

#[test]
fn waiting_controls_keep_show_more_artifacts_in_place() {
    use crate::screen_tests::rect_of;
    use crate::test_support::{gate_later, waiting::observe};
    use std::cell::Cell;

    for slow in [false, true] {
        let mut rt = window_of((1400., 1200.));
        let owner = rt.state.model.agents[0].id.clone();
        let late_owner = owner.clone();
        let read = Rc::new(Cell::new(None));
        let sent = read.clone();
        rt.update(move |s, tx| {
            live(s);
            place(&mut s.model.agents[0], "w", Some("p"));
            s.windows.get_mut(tx.window_key()).rail_list.choices = vec![workspace("w")];
            s.data.remote_artifacts.insert(
                "other".into(),
                paired(vec![(
                    "@w||",
                    Reply {
                        next: Some("there-2"),
                        ..Reply::default()
                    },
                )]),
            );
            s.panes.artifacts.place_calls = Some(Box::new(move |data, key, fetch| {
                let more = matches!(fetch, Fetch::Next(..));
                let reply = if more {
                    let there = data.remote_artifacts.get_mut("other").unwrap();
                    let keys = HashSet::from([key.to_owned()]);
                    there.place_demand(&keys);
                    there.place_more(&keys);
                    let [start]: [artifacts::Start; 1] = there
                        .place_starts()
                        .try_into()
                        .unwrap_or_else(|_| panic!("one paired read"));
                    assert!(matches!(start.fetch, Fetch::Next(..)));
                    assert!(
                        sent.replace(Some(start.ticket)).is_none(),
                        "one next-page request"
                    );
                    Reply {
                        items: vec![item(
                            "art_local_early",
                            "Earlier here",
                            &owner,
                            Some("p"),
                            300,
                        )],
                        ..Reply::default()
                    }
                } else {
                    Reply {
                        items: vec![item(
                            "art_local_first",
                            "First here",
                            &owner,
                            Some("p"),
                            500,
                        )],
                        next: Some("here-2"),
                        ..Reply::default()
                    }
                };
                answer(
                    &mut |fresh, page| data.apply_artifact_page(key, fresh, Ok(page), &[]),
                    more,
                    reply,
                );
            }));
            s.open_view_keyed("Artifacts", tx);
        });
        wait_for_artifact(&mut rt, "First here");
        let key = format!("artifacts-{PLACE_LIST}-more");
        rt.update(|_, tx| crate::ui::focus(tx, key.clone()));
        settle(&mut rt, 3);
        let before = rect_of(&rt, &key);
        let seen = observe(
            &mut rt,
            &key,
            |_| read.get().is_some(),
            |rt| {
                assert!(
                    top_of(rt, "Earlier here").is_none(),
                    "the quick page waits for the other computer"
                );
                if slow {
                    // The gate's test clock sets the deadline, while Rune's
                    // frame clock delivers the scheduled wake.
                    for _ in 0..180 {
                        if top_of(rt, "Earlier here").is_some() {
                            break;
                        }
                        rt.update(|s, _| gate_later(s, 1. / 60.));
                        rt.frame(1. / 60.);
                    }
                    wait_for_artifact(rt, "Earlier here");
                    assert_ne!(rect_of(rt, &key), before, "the partial list now shows");
                    assert!(rt.elements().iter().any(|e| !e.exiting
                        && e.key.as_deref() == Some(&key)
                        && e.disabled
                        && e.focused));
                }
                rt.update(|s, _| {
                    let there = s.data.remote_artifacts.get_mut("other").unwrap();
                    assert!(there.place_finish("@w||", read.get().unwrap()));
                    answer(
                        &mut |fresh, page| {
                            there.apply_page("@w||", fresh, Ok(page), &[]);
                        },
                        true,
                        Reply {
                            items: vec![item(
                                "art_remote_late",
                                "Earlier there",
                                &late_owner,
                                Some("p"),
                                200,
                            )],
                            ..Reply::default()
                        },
                    );
                });
            },
            |rt| top_of(rt, "Earlier there").is_some() && rect_of(rt, &key).is_none(),
        );
        assert!(
            seen.while_waiting().is_empty(),
            "{:?}",
            seen.while_waiting()
        );
        assert!(seen.waits_with_focus(), "{:?}", seen.focus_problem());
        assert!(top_of(&rt, "Earlier here").is_some());
    }
}

/// A jump from an Alfonso's own list that would show that Alfonso in the
/// Artifacts place stays put and says why when the window's rail filter
/// leaves the Alfonso out; a pick of that Alfonso queued in the place's
/// filter list does nothing. Show from the command list still shows the
/// Alfonso, keeping both filters as they are.
#[test]
fn an_alfonso_outside_the_filter_is_never_jumped_to_but_can_still_be_shown() {
    let (mut rt, agent) = live_window();
    let outside = vec![workspace("elsewhere")];
    let kept = outside.clone();
    rt.update(move |s, _| s.windows.first_mut().rail_list.choices = kept);
    settle(&mut rt, 2);
    let title = rt.state.view_of(FIRST).title().to_owned();
    press(&mut rt, Key::Home);
    press_return(&mut rt, false);
    settle(&mut rt, 2);
    assert_eq!(
        rt.state.view_of(FIRST).title(),
        title,
        "the window stays put"
    );
    assert!(top_of(&rt, OUTSIDE_FILTERS).is_some(), "and says why");
    assert_eq!(filter_of(&rt, FIRST), PlaceFilter::Everything);

    let queued = PlaceFilter::Alfonso(agent.clone());
    rt.update(move |s, _| {
        *s.windows.first_mut().pending_command =
            Some((crate::panes::commands::Pending::ArtifactsFilter(queued), 0.));
    });
    settle(&mut rt, 3);
    assert!(rt.state.windows.first().pending_command.is_none());
    assert_eq!(filter_of(&rt, FIRST), PlaceFilter::Everything);

    let name = rt.state.model.agent(&agent).unwrap().name.clone();
    rt.key(KeyEvent {
        key: Key::Command('k'),
        mods: Mods::default(),
    });
    settle(&mut rt, 3);
    press(&mut rt, Key::Text(format!("Show {name}")));
    press(&mut rt, Key::Enter);
    settle(&mut rt, 3);
    assert_eq!(*rt.state.windows.first().focus, agent);
    assert_eq!(rt.state.windows.first().rail_list.choices, outside);
    assert_eq!(filter_of(&rt, FIRST), PlaceFilter::Everything);
}
