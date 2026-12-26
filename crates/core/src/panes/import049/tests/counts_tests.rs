//! The numbers beside each project's memories, from Magic Context's six
//! recorded replies and from replies written by hand where no sample has the
//! case, over chats in the samples' own folders.

use serde_json::{Value, json};

use super::super::chats::{Group, Place};
use super::super::counts::{self, served};
use super::super::memories::{self, Tick};
use super::super::review;
use super::*;
use crate::wire::harness_programs::OPENCODE;
use crate::wire::mc_import::projects::{Projects, projects};

const MAPLE: &str = "/home/anna/maple";
const FIX: &str = "/home/anna/maple-fix";
const RECIPES: &str = "/home/anna/recipes";

fn sample(name: &str) -> Projects {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/mc-import-projects-v2")
        .join(format!("projects.{name}reply.json"));
    projects(&std::fs::read(path).unwrap()).unwrap()
}

/// A reply with these projects, in the samples' shape.
fn made(rows: &[(&str, &[&str], u64, u64)]) -> Projects {
    let rows: Vec<Value> = rows
        .iter()
        .map(|(folder, folders, memories, notes)| {
            json!({"folder": folder, "folders": folders, "memories": memories,
                "notes": notes, "last_used_ms": 1})
        })
        .collect();
    let reply = json!({"result": {
        "store": {"state": "plugin", "schema": 95},
        "listings": {"thalamus": "ok", "model_runner": "ok"},
        "projects": rows, "without_folder": {"memories": 0, "notes": 0}
    }});
    projects(reply.to_string().as_bytes()).unwrap()
}

fn anna() -> Known {
    Known {
        home: Some("/home/anna".into()),
        ..Known::default()
    }
}

fn scanned(chats: Vec<Chat>) -> Scan {
    Scan { chats, ..scan() }
}

/// A chat in the worktree, one in the main checkout and one in the recipes.
fn three() -> Scan {
    scanned(vec![
        chat("opencode2", "Fix", FIX, HOUR),
        chat("pi", "Tree", MAPLE, 2 * HOUR),
        chat("pi", "Menu", RECIPES, 3 * HOUR),
    ])
}

fn offered<'a>(
    scan: &'a Scan,
    known: &'a Known,
    out: &[&str],
    read: Option<&Projects>,
) -> Vec<Group<'a>> {
    let mut groups = chats::groups(scan, known);
    memories::offer(&mut groups, scan, out, read, known);
    groups
}

/// Each group's folder with what stands under it for its memories, while no
/// chat is picked.
fn says(groups: &[Group]) -> Vec<(String, Option<String>)> {
    groups
        .iter()
        .map(|group| {
            let row = memories::row(group, &Picks::default()).map(|row| row.sub);
            let elsewhere = group
                .elsewhere
                .as_ref()
                .map(|(_, folder)| counts::elsewhere_words(folder));
            assert!(row.is_none() || elsewhere.is_none());
            (group.folder.clone(), row.or(elsewhere))
        })
        .collect()
}

fn line(folder: &str, words: &str) -> (String, Option<String>) {
    (folder.into(), Some(words.into()))
}

/// Every recorded reply over the same three chats: the project of two
/// folders has one row, under the folder an import is made for.
#[test]
fn every_recorded_reply_shows_as_it_should() {
    let (raw, known) = (three(), anna());
    let fix = || line("~/maple-fix", "Its memories come with ~/maple.");
    let maple = || line("~/maple", "812 memories, 14 notes");
    let uncounted = |folder| line(folder, memories::UNCOUNTED);
    let bare = |folder: &str| (folder.to_owned(), None);
    let without = || {
        vec![
            uncounted("~/maple-fix"),
            uncounted("~/maple"),
            uncounted("~/recipes"),
        ]
    };
    let counted = || vec![fix(), maple(), line("~/recipes", "1 note")];
    for (name, rows, notes) in [
        ("", counted(), vec![]),
        (
            "without_folder.",
            counted(),
            vec!["46 memories and notes belong to projects whose folder wasn’t found."],
        ),
        // The recipes are in no reply while the program that knows of them is
        // silent, and their note isn't said to have lost its folder.
        (
            "listing_unavailable.",
            vec![fix(), maple(), uncounted("~/recipes")],
            vec!["Some projects may be missing from this list."],
        ),
        (
            "empty.",
            vec![bare("~/maple-fix"), bare("~/maple"), bare("~/recipes")],
            vec![],
        ),
        // The scan's own page says how the store stands.
        ("store_none.", without(), vec![]),
        ("store_unreadable.", without(), vec![]),
    ] {
        let read = sample(name);
        let groups = offered(&raw, &known, &[], Some(&read));
        assert_eq!(says(&groups), rows, "{name}");
        assert_eq!(counts::notes(&read, false), notes, "{name}");
    }
    assert_eq!(says(&offered(&raw, &known, &[], None)), without());
}

/// What the scan says of the store stands over any reply.
#[test]
fn a_store_the_scan_couldnt_read_has_no_rows() {
    let mut raw = three();
    raw.store.state = StoreState::Unreadable;
    let known = anna();
    let groups = offered(&raw, &known, &[], Some(&sample("")));
    assert_eq!(groups.len(), 3);
    assert!(says(&groups).iter().all(|(_, words)| words.is_none()));
}

/// A project without any chat has a group of its own with that row alone,
/// after the others, starts empty, and is imported for its folder.
#[test]
fn a_project_without_a_chat_has_a_group_of_its_own() {
    let raw = scanned(vec![chat("pi", "Menu", RECIPES, HOUR)]);
    let known = anna();
    let groups = offered(&raw, &known, &[], Some(&sample("")));
    assert_eq!(
        says(&groups),
        [
            line("~/recipes", "1 note"),
            line("~/maple", "812 memories, 14 notes"),
        ]
    );
    assert!(groups[1].chats.is_empty());
    assert_eq!(groups[1].key, GroupKey::Folder(MAPLE.into()));
    let order = chats::order(&groups);
    assert_eq!(order.last(), Some(&Place::Memories(groups[1].key.clone())));
    let mut picks = Picks::default();
    assert_eq!(groups[1].tick(&picks), Some(Tick::Off));
    picks.set_all_memories(&groups, true);
    assert_eq!(
        chats::about(&groups, &picks),
        "The memories of 1 project picked",
        "the recipes have a chat that can come"
    );
    let mut setup = Setup::default();
    setup.follow(&groups, &picks, || panic!("no Fonso, no avatar"));
    let page = setup::page(&setup.projects[0], &groups[1], &known, 0, 1);
    assert_eq!(
        (page.name.as_str(), page.alone),
        ("maple", Some(setup::ALONE))
    );
    let cards = review::cards(&setup, &groups, &known, &models(), &Default::default());
    assert_eq!(
        cards[0].knowledge,
        "Memories and notes only \u{b7} 812 memories and 14 notes in use, and older ones that were put away."
    );

    // Only the worktree has a chat: the row still stands under the folder an
    // import is made for.
    let raw = scanned(vec![chat("pi", "Fix", FIX, HOUR)]);
    let groups = offered(&raw, &known, &[], Some(&sample("listing_unavailable.")));
    assert_eq!(
        says(&groups),
        [
            line("~/maple-fix", "Its memories come with ~/maple."),
            line("~/maple", "812 memories, 14 notes"),
        ]
    );
}

/// A row starts ticked where a missing program keeps out every chat of the
/// project, whichever of its folders they are in; and what the person ticked
/// under another folder moves to it.
#[test]
fn a_row_answers_for_all_folders_of_its_project() {
    let known = anna();
    let out = [OPENCODE];
    let ticked = |chats: Vec<Chat>| {
        let raw = scanned(chats);
        let shown = super::super::programs::without(&raw, &out);
        let groups = offered(&shown, &known, &out, Some(&sample("")));
        let maple = groups.iter().find(|group| group.path == MAPLE).unwrap();
        maple.tick(&Picks::default())
    };
    let fix = || chat("opencode2", "Fix", FIX, HOUR);
    assert_eq!(ticked(vec![fix()]), Some(Tick::On));
    assert_eq!(
        ticked(vec![chat("opencode2", "Tree", MAPLE, HOUR), fix()]),
        Some(Tick::On)
    );
    assert_eq!(
        ticked(vec![
            chat("opencode2", "Tree", MAPLE, HOUR),
            chat("pi", "Fix", FIX, HOUR)
        ]),
        Some(Tick::Off)
    );

    let raw = three();
    let mut picks = Picks::default();
    let before = offered(&raw, &known, &[], None);
    assert!(picks.toggle_memories(&before[0]));
    let after = offered(&raw, &known, &[], Some(&sample("")));
    picks.moved(&after);
    assert_eq!(after[0].tick(&picks), None);
    assert_eq!(after[1].tick(&picks), Some(Tick::On));
}

/// Folders of the registry and of the list meet by the rules of the system
/// they are from: Windows doesn't tell capital letters apart, the others do.
#[test]
fn folders_meet_as_their_own_system_compares_them() {
    let project = |id: &str, root: &str| KnownProject {
        id: id.into(),
        name: id.into(),
        workspace: None,
        roots: vec![root.into()],
        head: None,
    };
    let known = Known {
        projects: vec![
            project("pj-win", "C:\\Work\\Maple"),
            project("pj-unix", "/srv/oak"),
        ],
        ..Known::default()
    };
    let raw = scanned(vec![
        chat("pi", "Here", "C:\\Work\\Maple", HOUR),
        chat("pi", "Folder", "D:\\Fern", 2 * HOUR),
    ]);
    let read = made(&[
        ("c:\\work\\maple", &["c:\\work\\maple"], 3, 0),
        ("d:/fern", &["d:/fern"], 4, 0),
        ("/srv/Oak", &["/srv/Oak"], 5, 0),
    ]);
    let groups = offered(&raw, &known, &[], Some(&read));
    assert_eq!(
        says(&groups),
        [
            line("C:\\Work\\Maple", "3 memories"),
            line("D:\\Fern", "4 memories"),
            line("/srv/Oak", "5 memories"),
        ]
    );
    assert!(groups[2].project.is_none(), "another folder than /srv/oak");
}

/// A project of the registry can hold two old ones in its folders. It comes
/// as one, so its row has the numbers of both.
#[test]
fn two_old_projects_in_one_have_one_row() {
    let known = known();
    let web = format!("{BILLING}/web");
    let raw = scanned(vec![
        chat("pi", "Load", BILLING, HOUR),
        chat("pi", "Page", &web, 2 * HOUR),
    ]);
    let read = made(&[(BILLING, &[BILLING], 1200, 0), (&web, &[&web], 4, 1)]);
    let groups = offered(&raw, &known, &[], Some(&read));
    assert_eq!(
        says(&groups),
        [line("~/Work/billing-api", "1,204 memories, 1 note")]
    );
}

const BILLING: &str = "/home/ada/Work/billing-api";

/// The lines under the list, with one and with many, which no sample has.
#[test]
fn the_lines_under_the_list_count_what_has_no_folder() {
    let mut read = made(&[]);
    let mut gone = |memories, notes| {
        read.without_folder = crate::wire::mc_import::projects::Counts { memories, notes };
        counts::notes(&read, false)
    };
    assert!(gone(0, 0).is_empty());
    assert_eq!(
        gone(1, 0),
        ["1 memory belongs to a project whose folder wasn’t found."]
    );
    assert_eq!(
        gone(0, 1),
        ["1 note belongs to a project whose folder wasn’t found."]
    );
    assert_eq!(
        gone(0, 3),
        ["3 notes belong to projects whose folder wasn’t found."]
    );
    assert_eq!(
        gone(1, 1),
        ["2 memories and notes belong to projects whose folder wasn’t found."]
    );
    assert_eq!(
        gone(1200, 4),
        ["1,204 memories and notes belong to projects whose folder wasn’t found."]
    );
    read.truncated = true;
    assert_eq!(
        counts::notes(&read, false),
        [
            "Only the 500 projects you used last are listed.",
            "1,204 memories and notes belong to projects whose folder wasn’t found.",
        ]
    );
    // A project that a cut list leaves out isn't one with nothing to bring.
    let (raw, known) = (three(), anna());
    let groups = offered(&raw, &known, &[], Some(&read));
    assert_eq!(says(&groups)[2], line("~/recipes", memories::UNCOUNTED));
}

/// Only a Magic Context that names the operation on its import service.
#[test]
fn an_older_magic_context_isnt_asked() {
    let catalog = |module: &str, operations: &[&str]| {
        serde_json::from_value::<subc_client_rs::CatalogList>(json!({
            "generation": 1,
            "modules": [{
                "module_id": module, "control_ops": [],
                "roles": [{"role": "internal_service", "service_id": "mc-import/v1",
                    "transport": "bulk", "agent_facing": false, "operations": operations}]
            }]
        }))
        .unwrap()
    };
    assert!(served(&catalog(
        "magic-context",
        &["import.scan", "import.projects"]
    )));
    assert!(!served(&catalog("magic-context", &["import.scan"])));
    assert!(!served(&catalog("prefrontal", &["import.projects"])));
}
