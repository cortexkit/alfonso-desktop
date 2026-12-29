use serde_json::{Value, json};

use super::*;
use crate::magic_context::place::{LeftList, LeftRow, Sight};
use crate::wire::memories::{Level, projects};

/// Thu 4 Dec 2025, 12:00 UTC.
const NOW: i64 = 1_764_849_600_000;
const DAY: i64 = 24 * 60 * 60 * 1000;

/// Magic Context's own recording: a project with a note alone, one that was
/// removed and one that exists.
fn recorded() -> Vec<StoredProject> {
    answered(fixture!(
        "mc-app-read-projects-v1-pretag/projects-list.json"
    ))
    .projects
}

fn answered(recording: &str) -> StoredProjects {
    let recording: Value = serde_json::from_str(recording).unwrap();
    let live = json!({"result": recording["response"]});
    projects()
        .decode(&serde_json::to_vec(&live).unwrap())
        .unwrap()
        .data
}

/// A list in which every person's own project has its mark.
fn checked(projects: Vec<StoredProject>) -> StoredProjects {
    StoredProjects {
        projects,
        unmanaged_unchecked: false,
    }
}

fn stored(id: &str, [live, archived, notes]: [u64; 3], changed_at: i64) -> StoredProject {
    StoredProject {
        project: id.into(),
        memories: CategoryCount {
            active: live,
            permanent: 0,
            archived,
        },
        notes,
        changed_at,
        unmanaged: false,
    }
}

fn existing(ids: &[&str]) -> Listing {
    let rows: Vec<_> = ids
        .iter()
        .map(|id| json!({"projectId": id, "name": format!("Project {id}")}))
        .collect();
    serde_json::from_value(json!({"projects": rows, "workspaces": []})).unwrap()
}

fn named(id: &str, name: Option<&str>, at: Option<i64>) -> RemovedProject {
    RemovedProject {
        project_id: id.into(),
        name: name.map(Into::into),
        removed_at_ms: at,
    }
}

fn since(listing: &Listing) -> Existing<'_> {
    Existing::Read {
        listing,
        since: true,
    }
}

fn ids(found: &Found) -> Vec<&str> {
    found.listed().iter().map(|row| row.id.as_str()).collect()
}

/// Both answers are in: `rows` from Magic Context, and no names.
fn found(rows: Vec<StoredProject>) -> Found {
    let mut found = Found::default();
    found.take_stored(Ok(checked(rows)));
    found.take_names(None);
    found
}

#[test]
fn what_the_list_of_existing_projects_lacks_was_removed() {
    let mut found = found(recorded());
    let settled = found.settle(since(&existing(&["pj-sample"])));
    assert!(settled.changed && !settled.read_again && !settled.list_again);
    assert_eq!(ids(&found), ["pj-notes-only", "pj-removed"]);
    assert_eq!(found.listed()[0].row_words(), "1 note", "notes alone");
    assert_eq!(found.listed()[1].row_words(), "1");
    assert!(found.get("pj-sample").is_none());
    assert_eq!(
        found.settle(since(&existing(&["pj-sample"]))),
        Settled::default()
    );
}

#[test]
fn a_project_with_nothing_left_is_not_listed() {
    let mut found = found(vec![stored("gone", [0, 0, 0], 5)]);
    found.settle(since(&existing(&[])));
    assert!(ids(&found).is_empty());
    assert!(!found.left_nothing("unheard-of"));
}

#[test]
fn no_project_looks_removed_while_the_existing_ones_arent_known() {
    let mut found = found(recorded());
    assert_eq!(found.settle(Existing::Unknown), Settled::default());
    assert!(ids(&found).is_empty(), "none read yet");
    let without_projects = Listing {
        workspaces: Some(Vec::new()),
        projects: None,
    };
    found.settle(since(&without_projects));
    assert!(ids(&found).is_empty(), "the list says nothing of projects");

    let list = existing(&["pj-sample"]);
    found.settle(since(&list));
    assert_eq!(ids(&found).len(), 2);
    assert!(found.settle(Existing::Unknown).changed, "its read failed");
    assert!(ids(&found).is_empty());
    assert!(
        found.get("pj-removed").is_some(),
        "an open page goes on saying whose memories it shows"
    );
    assert!(found.settle(since(&list)).changed);
    assert_eq!(ids(&found).len(), 2);
}

/// A project made since the list of existing ones was read has memories, too.
#[test]
fn an_older_list_of_existing_projects_condemns_none() {
    let mut found = found(vec![stored("new", [2, 0, 0], 5)]);
    let older = existing(&["pj-sample"]);
    let settled = found.settle(Existing::Read {
        listing: &older,
        since: false,
    });
    assert!(settled.list_again);
    assert!(ids(&found).is_empty());
    let settled = found.settle(since(&existing(&["pj-sample", "new"])));
    assert!(!settled.list_again);
    assert!(ids(&found).is_empty(), "it exists");
}

#[test]
fn nothing_shows_before_the_names_had_their_chance() {
    let mut found = Found::default();
    let list = existing(&["pj-sample"]);
    found.take_stored(Ok(checked(recorded())));
    found.settle(since(&list));
    assert!(ids(&found).is_empty());
    found.take_names(Some(vec![
        named("pj-removed", Some("Old website"), Some(NOW - DAY)),
        named("pj-removed", Some("Older website"), Some(NOW - 9 * DAY)),
        named("pj-notes-only", Some("  "), None),
    ]));
    assert!(found.settle(since(&list)).changed);
    let [notes, website] = found.listed() else {
        panic!("{:?}", found.listed());
    };
    assert_eq!(website.title(), "Old website", "its last removal");
    assert_eq!(website.removed_at, Some(NOW - DAY));
    assert_eq!(website.short_id(), None);
    assert_eq!(notes.title(), "Removed project", "a blank name is none");
    assert_eq!(notes.short_id(), Some("pj-notes"));
    assert_eq!(notes.spoken(), "Removed project pj-notes");
    // A later read that fails keeps the names.
    found.take_names(None);
    found.settle(since(&list));
    assert_eq!(found.get("pj-removed").unwrap().title(), "Old website");
}

#[test]
fn a_version_without_the_list_shows_nothing_and_a_failed_read_keeps_it() {
    let list = existing(&["pj-sample"]);
    let mut found = found(recorded());
    found.settle(since(&list));
    for failure in [
        Failure::Transport("gone".into()),
        Failure::Unreadable("odd".into()),
        Failure::refusal("store_unavailable", ""),
    ] {
        found.take_stored(Err(failure));
        found.settle(since(&list));
        assert_eq!(ids(&found).len(), 2);
        assert!(!found.refused());
    }
    for code in ["unknown_method", "unrecognized_request_shape"] {
        found.take_stored(Err(Failure::refusal(code, "")));
        found.settle(since(&list));
        assert!(ids(&found).is_empty() && found.refused(), "{code}");
        assert!(found.get("pj-removed").is_none());
    }
}

/// CortexKit's list never has a person's own project, so its absence there
/// doesn't make it a removed one.
#[test]
fn a_persons_own_project_never_counts_as_removed() {
    let marked = || {
        answered(fixture!(
            "mc-app-read-projects-v2-pretag/projects-list.json"
        ))
    };
    let unchecked = || {
        answered(fixture!(
            "mc-app-read-projects-v2-pretag/projects-list-unchecked.json"
        ))
    };
    let list = existing(&["pj-sample"]);
    let mut found = Found::default();
    found.take_names(None);
    // Any row without the mark may be somebody's own project here.
    found.take_stored(Ok(unchecked()));
    let old = Existing::Read {
        listing: &list,
        since: false,
    };
    assert!(!found.settle(old).list_again, "a newer list says no more");
    found.settle(since(&list));
    assert!(ids(&found).is_empty());
    assert!(!found.left_nothing("pj-removed"));
    found.take_stored(Ok(marked()));
    assert!(found.settle(since(&list)).changed);
    assert_eq!(ids(&found), ["pj-removed"]);
    assert!(found.get("pj-garden").is_none());
    // Its open page keeps its name, and offers to delete nothing.
    found.take_stored(Ok(unchecked()));
    found.settle(since(&list));
    assert!(found.get("pj-removed").is_some() && !found.confirmed("pj-removed"));
    // A version without the marks listed it; the mark takes it out again.
    let mut before = marked();
    before
        .projects
        .iter_mut()
        .for_each(|row| row.unmanaged = false);
    found.take_stored(Ok(before));
    found.settle(since(&list));
    assert_eq!(ids(&found), ["pj-garden", "pj-removed"]);
    found.take_stored(Ok(marked()));
    found.settle(since(&list));
    assert_eq!(ids(&found), ["pj-removed"]);
}

/// The person removes a project while its page is open, and adds it again.
#[test]
fn a_project_that_goes_and_comes_back_is_followed_at_once() {
    let mut found = found(vec![stored("site", [12, 3, 4], 5)]);
    found.settle(since(&existing(&["site", "other"])));
    assert!(ids(&found).is_empty());
    let older = existing(&["other"]);
    let settled = found.settle(Existing::Read {
        listing: &older,
        since: false,
    });
    assert!(settled.changed && settled.read_again, "{settled:?}");
    assert!(!settled.list_again, "the app saw it go");
    assert_eq!(
        found.get("site").unwrap().title(),
        "Project site",
        "called as before until its removal is read"
    );
    found.take_names(Some(vec![named("site", Some("Site"), Some(NOW))]));
    found.settle(since(&older));
    assert_eq!(found.get("site").unwrap().title(), "Site");
    let settled = found.settle(since(&existing(&["site", "other"])));
    assert!(settled.changed);
    assert!(found.get("site").is_none() && ids(&found).is_empty());
}

#[test]
fn a_removed_project_with_everything_deleted_has_left_nothing() {
    let mut found = found(vec![stored("site", [1, 0, 0], 5)]);
    let list = existing(&["other"]);
    found.settle(since(&list));
    assert!(!found.left_nothing("site"));
    assert!(!found.left_nothing("other"));
    found.take_stored(Ok(checked(Vec::new())));
    assert!(found.settle(since(&list)).changed);
    assert!(found.left_nothing("site"));
    assert!(!found.left_nothing("other"), "an existing project stays");
}

#[test]
fn the_one_changed_last_comes_first_and_a_tie_goes_by_name() {
    let mut found = found(vec![
        stored("b-id", [1, 0, 0], 5),
        stored("a-id", [1, 0, 0], 5),
        stored("zebra", [1, 0, 0], 5),
        stored("apple", [1, 0, 0], 5),
        stored("newest", [1, 0, 0], 9),
    ]);
    found.take_names(Some(vec![
        named("zebra", Some("apple cake"), None),
        named("apple", Some("Zebra"), None),
    ]));
    found.settle(since(&existing(&[])));
    assert_eq!(ids(&found), ["newest", "zebra", "apple", "a-id", "b-id"]);
}

fn website(counts: [u64; 3], name: Option<&str>, at: Option<i64>) -> Removed {
    let mut found = found(vec![stored("0f3a9c1e-77", counts, 5)]);
    found.take_names(Some(vec![named("0f3a9c1e-77", name, at)]));
    found.settle(since(&existing(&[])));
    found.listed()[0].clone()
}

#[test]
fn the_head_leaves_out_what_isnt_known() {
    let zone = Zone::Utc;
    let words = |project: Removed| project.head_words(None, NOW, zone);
    let at = Some(NOW - DAY);
    let all = website([12, 3, 4], Some("Old website"), at);
    assert_eq!(
        words(all.clone()),
        "Removed project · 12 live · 3 archived · 4 notes · removed on 3 Dec"
    );
    assert_eq!(
        words(website([1284, 0, 1], Some("Old website"), None)),
        "Removed project · 1,284 live · 0 archived · 1 note"
    );
    assert_eq!(
        words(website([12, 3, 4], None, at)),
        "0f3a9c1e · 12 live · 3 archived · 4 notes · removed on 3 Dec",
        "the title says already that it was removed"
    );
    assert_eq!(
        words(website([0, 0, 4], Some("Old website"), Some(NOW))),
        "Removed project · 0 live · 0 archived · 4 notes · removed today"
    );
    assert_eq!(
        words(website(
            [1, 0, 0],
            Some("Old website"),
            Some(NOW - 400 * DAY)
        )),
        "Removed project · 1 live · 0 archived · 0 notes · removed on 30 Oct 2024"
    );
    // The page's own counts are newer than the list's after a change there.
    let stats = Stats {
        level: Level::Project,
        owner: "0f3a9c1e-77".into(),
        by_category: BTreeMap::from([(
            "project:rules".into(),
            CategoryCount {
                active: 10,
                permanent: 1,
                archived: 4,
            },
        )]),
        total: 15,
        pending_observations: None,
    };
    assert_eq!(
        all.head_words(Some(&stats), NOW, zone),
        "Removed project · 11 live · 4 archived · 4 notes · removed on 3 Dec"
    );
}

#[test]
fn its_page_opens_where_it_left_something() {
    let tab = |counts| website(counts, None, None).opening_tab();
    assert_eq!(tab([1, 0, 4]), Tab::Memories);
    assert_eq!(tab([0, 1, 4]), Tab::Memories, "an archived one is one");
    assert_eq!(tab([0, 0, 4]), Tab::Notes);
    assert_eq!(Tab::REMOVED.map(Tab::words), ["Memories", "Notes"]);
}

#[test]
fn the_question_names_the_project() {
    let named = website([412, 0, 38], Some("Old website"), None);
    assert_eq!(
        named.delete_question(),
        "Delete everything Old website left on this computer?"
    );
    assert_eq!(
        website([1, 0, 0], None, None).delete_question(),
        "Delete everything this removed project left on this computer?"
    );
    let long = "The club’s old website, with every page of its first ten years";
    assert_eq!(
        website([1, 0, 0], Some(long), None).delete_question(),
        "Delete everything The club’s old website, with every page of its f… left on this \
         computer?"
    );
}

#[test]
fn the_menu_folds_them_under_its_last_line_and_finds_them_by_name_and_id() {
    let mut found = found(vec![
        stored("0f3a9c1e-77", [12, 3, 4], 9),
        stored("cafe0123-88", [0, 0, 4], 8),
    ]);
    found.take_names(Some(vec![named("0f3a9c1e-77", Some("Old website"), None)]));
    let listing = existing(&["desk", "empty"]);
    found.settle(since(&listing));
    let none = BTreeMap::new();
    let stats = BTreeMap::from([(
        "empty".to_owned(),
        Stats {
            level: Level::Project,
            owner: "empty".into(),
            by_category: BTreeMap::new(),
            total: 0,
            pending_observations: None,
        },
    )]);
    let rows = |query: &str, open: bool| {
        let list = LeftList::new(&listing, query, &stats, &BTreeSet::new(), &none, false)
            .with_removed(found.listed(), open);
        let sight = Sight {
            visible: 0..list.row_count(),
            padding: 0,
        };
        list.rows(&sight, None, &stats, &none, &BTreeMap::new())
            .map(|(_, row)| match row {
                LeftRow::You { .. } => "You".to_owned(),
                LeftRow::Workspace { name, .. } | LeftRow::Project { name, .. } => name.into(),
                LeftRow::EmptyProjects { count, .. } => format!("{count} empty"),
                LeftRow::RemovedProjects { count, open } => {
                    format!("{}{}", fold_words(count), if open { ":" } else { "" })
                }
                LeftRow::Removed(project) => {
                    format!("{} {}", project.spoken(), project.row_words())
                }
            })
            .collect::<Vec<_>>()
    };
    let folded = ["You", "No workspace", "Project desk", "1 empty"];
    assert_eq!(
        rows("", false),
        [folded.as_slice(), &["2 removed projects"]].concat()
    );
    let open = [
        "2 removed projects:",
        "Old website 12",
        "Removed project cafe0123 4 notes",
    ];
    assert_eq!(rows("", true), [folded.as_slice(), &open].concat());
    assert_eq!(
        rows(" WEBSITE ", true),
        ["You", "1 removed project:", "Old website 12"]
    );
    assert_eq!(
        rows("0123-88", true)[1..],
        ["1 removed project:", "Removed project cafe0123 4 notes"]
    );
    assert_eq!(rows("nothing has this", true), ["You"]);
}
