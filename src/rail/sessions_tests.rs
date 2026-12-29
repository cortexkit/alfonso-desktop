//! The Sessions list's order and what it says in place of rows, worked out
//! from the rows and holds the app's pass leaves for a window.

use std::collections::BTreeMap;
use std::sync::Arc;

use alfonso_core::panes::quick_sessions::{OwnerKey, RowKey, ScopeStatus};
use alfonso_core::wire::Link;

use super::*;
use crate::source::quick_sessions::Held;

const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

/// Computer `owner`'s session `id`, named `computer`, in `folder`, started
/// at `at`.
fn line(owner: &str, id: &str, computer: &str, folder: &str, at: u64) -> Line {
    Line {
        key: RowKey {
            owner: OwnerKey::new(owner),
            id: id.to_owned(),
        },
        title: Some(format!("title of {id}")),
        folder: folder.to_owned(),
        own_folder: false,
        computer: computer.to_owned(),
        here: false,
        created_at_ms: at,
        activity: None,
        last_activity_at_ms: None,
        last_turn_failed: None,
    }
}

/// The ids of `rows` in the order `sort` draws them, with each heading.
fn drawn(rows: &[Line], sort: Sort) -> Vec<String> {
    items(rows, sort, &activity::order(rows, &Default::default()))
        .into_iter()
        .map(|item| match item {
            Item::Heading(words) => format!("# {words}"),
            Item::Row(at) => format!("{}/{}", &rows[at].key.owner.as_str()[..1], rows[at].key.id),
        })
        .collect()
}

/// Rows newest first, as the engine lists them: two computers whose
/// folders differ only in case and in a trailing slash, and B, whose rows
/// in one folder carry two names for it: its newest "Workshop", which
/// comes after A's "Studio", its oldest "Desk", which would come before.
fn mixed() -> Vec<Line> {
    vec![
        line(B, "b-new", "Workshop", "/p/x", 90),
        line(A, "a-upper", "Studio", "/A/x", 80),
        line(B, "b-slash", "Desk", "/p/x/", 70),
        line(A, "a-lower", "Studio", "/a/x", 60),
        line(A, "a-p", "Studio", "/p/x", 50),
        line(B, "b-old", "Desk", "/p/x", 40),
        line(A, "a-slash", "Studio", "/p/x/", 30),
    ]
}

#[test]
fn most_recent_keeps_the_engines_order_under_one_heading() {
    assert_eq!(
        drawn(&mixed(), Sort::MostRecent),
        [
            "# RECENT SESSIONS",
            "b/b-new",
            "a/a-upper",
            "b/b-slash",
            "a/a-lower",
            "a/a-p",
            "b/b-old",
            "a/a-slash",
        ]
    );
}

#[test]
fn activity_order_falls_back_to_creation_and_keeps_folder_groups() {
    let mut rows = mixed();
    rows[5].last_activity_at_ms = Some(100);
    rows[4].last_activity_at_ms = Some(90);
    let order = activity::order(&rows, &Default::default());
    assert_eq!(
        order.iter().map(|key| key.id.as_str()).collect::<Vec<_>>(),
        [
            "b-old", "b-new", "a-p", "a-upper", "b-slash", "a-lower", "a-slash"
        ],
    );
    let grouped = items(&rows, Sort::Folder, &order);
    let grouped: Vec<_> = grouped
        .into_iter()
        .filter_map(|item| match item {
            Item::Row(at) => Some(rows[at].key.id.as_str()),
            Item::Heading(_) => None,
        })
        .collect();
    assert_eq!(
        grouped,
        [
            "a-upper", "a-lower", "a-p", "b-old", "b-new", "b-slash", "a-slash"
        ]
    );
}

#[test]
fn activity_order_breaks_exact_ties_by_computer_then_id() {
    let rows = [
        line(B, "a", "Desk", "/p", 20),
        line(A, "b", "Desk", "/p", 20),
        line(A, "a", "Desk", "/p", 20),
    ];
    assert_eq!(
        activity::order(&rows, &Default::default()),
        [
            rows[2].key.clone(),
            rows[1].key.clone(),
            rows[0].key.clone(),
        ]
    );
}

/// Each computer's folder is its own group, kept together and newest
/// first inside. Groups go by folder byte for byte ("/A/x" before "/a/x",
/// "/p/x" before "/p/x/"), then by the name on the group's newest row,
/// then by computer. A folder name is never folded with another that
/// differs only in case or a trailing slash.
#[test]
fn folder_order_groups_each_computers_exact_folder() {
    assert_eq!(
        drawn(&mixed(), Sort::Folder),
        [
            "# X",
            "a/a-upper",
            "# X",
            "a/a-lower",
            // "/p/x": the name on B's newest row, "Workshop", puts B's
            // group after A's "Studio".
            "# X",
            "a/a-p",
            "# X",
            "b/b-new",
            "b/b-old",
            "# X",
            "b/b-slash",
            "# X",
            "a/a-slash",
        ]
    );
    let rows = mixed();
    let groups = folders(&rows);
    let order: Vec<(&str, &str, &str)> = groups
        .iter()
        .map(|group| (group.folder, group.label, &group.owner.as_str()[..1]))
        .collect();
    assert_eq!(
        order,
        [
            ("/A/x", "Studio", "a"),
            ("/a/x", "Studio", "a"),
            ("/p/x", "Studio", "a"),
            ("/p/x", "Workshop", "b"),
            ("/p/x/", "Desk", "b"),
            ("/p/x/", "Studio", "a"),
        ]
    );
}

/// Sessions without a project stand together under one heading, whichever
/// computer they are on, after those in a folder and before those whose
/// folder isn't known.
#[test]
fn sessions_without_a_project_share_one_heading() {
    let own = |owner, id, computer, at| Line {
        own_folder: true,
        ..line(owner, id, computer, "", at)
    };
    let rows = vec![
        line(B, "b-unknown", "Workshop", "", 50),
        own(B, "b-own", "Workshop", 40),
        line(A, "a-p", "Studio", "/p", 30),
        own(A, "a-new", "Studio", 20),
        own(A, "a-old", "Studio", 10),
    ];
    assert_eq!(
        drawn(&rows, Sort::Folder),
        [
            "# P",
            "a/a-p",
            "# NO PROJECT",
            "a/a-new",
            "a/a-old",
            "b/b-own",
            "b/b-unknown",
        ]
    );
}

/// Two computers with one name in one folder are ordered by computer.
#[test]
fn one_folder_and_one_name_on_two_computers_goes_by_computer() {
    let rows = vec![
        line(B, "b1", "Studio", "/p", 20),
        line(A, "a1", "Studio", "/p", 10),
    ];
    assert_eq!(drawn(&rows, Sort::Folder), ["# P", "a/a1", "# P", "b/b1"]);
}

/// A new title changes no group and no place: the order comes from the
/// folders, the computers' names and when each session started.
#[test]
fn a_new_title_keeps_every_row_in_its_place() {
    let before = mixed();
    let mut after = before.clone();
    for line in &mut after {
        line.title = Some(format!("renamed {}", line.key.id));
    }
    for sort in [Sort::MostRecent, Sort::Folder] {
        assert_eq!(drawn(&before, sort), drawn(&after, sort));
    }
}

#[test]
fn a_session_with_no_folder_comes_last_under_no_heading() {
    let rows = vec![
        line(A, "loose", "Studio", "", 30),
        line(A, "kept", "Studio", "/z/garden", 20),
    ];
    assert_eq!(
        drawn(&rows, Sort::Folder),
        ["# GARDEN", "a/kept", "a/loose"]
    );
}

#[test]
fn a_heading_names_the_folder_by_its_last_part() {
    assert_eq!(base_name("/Work/bakery-orders/"), "bakery-orders");
    assert_eq!(
        base_name("D:\\Work\\Projects\\bakery-orders"),
        "bakery-orders"
    );
    assert_eq!(base_name("/"), "/");
}

/// A window's held computers: each with its status and whether it has a link.
type Holds<'a> = &'a [(&'a str, Option<ScopeStatus>, bool)];

/// A window's list holding `owners`, and `rows` rows.
fn rail(identified: bool, owners: Holds<'_>, rows: usize) -> Rail {
    let mut held = BTreeMap::new();
    let mut engine = alfonso_core::panes::quick_sessions::Sessions::new(1);
    for (owner, status, bound) in owners {
        let key = OwnerKey::new(*owner);
        held.insert(
            key.clone(),
            Held {
                consumer: engine.acquire(&key, None),
                bound: *bound,
                status: *status,
                needs_update: false,
            },
        );
    }
    Rail {
        identified,
        owners: held,
        revision: 0,
        rows: Arc::new(
            (0..rows)
                .map(|at| line(A, &format!("r{at}"), "Studio", "/p", 1))
                .collect(),
        ),
        ready: false,
    }
}

#[test]
fn the_list_is_empty_only_when_every_computer_was_read_in_full() {
    use ScopeStatus::{Complete, IncompleteOrFailed, NotYetRead, Stale};
    let link = Link::Connecting;
    let down = Link::Unavailable("The daemon isn\u{2019}t running.".into());
    // Before the directory names this computer: loading, whatever is held.
    assert_eq!(shows(None, &link), Shows::Loading(READING));
    assert_eq!(
        shows(Some(&rail(false, &[], 0)), &down),
        Shows::Loading("The daemon isn\u{2019}t running.")
    );
    let unrecognised = Link::Recovery(alfonso_core::wire::recognition::Recovery::Installed);
    assert_eq!(
        shows(Some(&rail(false, &[], 0)), &unrecognised),
        Shows::Loading("No link to CortexKit")
    );
    let cases: [(Holds<'_>, Shows<'_>); 6] = [
        (
            &[(A, Some(Complete), true), (B, Some(Complete), true)],
            Shows::Empty,
        ),
        // B can't be reached: its sessions may exist.
        (
            &[(A, Some(Complete), true), (B, Some(Stale), false)],
            Shows::Blank,
        ),
        (
            &[(A, Some(Complete), true), (B, Some(NotYetRead), false)],
            Shows::Blank,
        ),
        // B's last read answered in part, or named another computer's row.
        (
            &[
                (A, Some(Complete), true),
                (B, Some(IncompleteOrFailed), true),
            ],
            Shows::Blank,
        ),
        // B is being read for the first time.
        (
            &[(A, Some(Complete), true), (B, Some(NotYetRead), true)],
            Shows::Loading(READING),
        ),
        (&[], Shows::Loading(READING)),
    ];
    for (owners, expected) in cases {
        assert_eq!(
            shows(Some(&rail(true, owners, 0)), &link),
            expected,
            "{owners:?}"
        );
    }
    // Any row is shown, whatever else stands.
    assert_eq!(
        shows(Some(&rail(true, &[(A, Some(Stale), false)], 1)), &link),
        Shows::Rows
    );
}

/// A session with no title yet is "Untitled session": the computer the app runs
/// on is left out under it, a paired one is named there.
#[test]
fn an_untitled_session_names_only_a_paired_computer() {
    use crate::screen_tests::{rect_of, settle, top_of, window_of};
    use crate::source::quick_sessions::{Rail, WindowChoice};

    let mut rt = window_of((1280., 800.));
    let now = rt.state.model.now;
    let at = |minutes: i64| u64::try_from(now - minutes * 60_000).unwrap();
    let untitled = |mut line: Line, here| {
        line.title = None;
        line.here = here;
        line
    };
    // The computer itself gives its id where it has no name to give.
    let here = untitled(line(A, "here", A, "/w/garden", at(3)), true);
    let there = untitled(line(B, "there", "Workshop", "/w/orders/", at(5)), false);
    let mut titled = line(A, "titled", A, "/w/notes", at(8));
    titled.here = true;
    let rows = vec![here, there, titled];
    rt.update(move |s, _| {
        *s.windows.first_mut().quick_sessions = WindowChoice {
            sessions: true,
            ..WindowChoice::default()
        };
        let number = s.windows.number(crate::state::FIRST);
        ShownBy::apply(&mut s.data.quick_session_rails, |rails| {
            rails.insert(
                number,
                Rail {
                    identified: true,
                    rows: Arc::new(rows),
                    ..Rail::default()
                },
            );
            crate::shown::Change::Keys(vec![number])
        });
    });
    settle(&mut rt, 4);
    let time = |minutes: i64| alfonso_core::model::clock(now - minutes * 60_000, rt.state.zone());
    assert!(rect_of(&rt, &format!("{ROW}{A}/here")).is_some());
    assert!(top_of(&rt, &format!("garden \u{b7} {}", time(3))).is_some());
    assert!(top_of(&rt, &format!("Workshop \u{b7} orders \u{b7} {}", time(5))).is_some());
    assert!(top_of(&rt, "notes").is_some());
    let titles = |words: &str| {
        rt.elements()
            .iter()
            .filter(|e| e.text.as_deref() == Some(words))
            .count()
    };
    assert_eq!((titles(UNTITLED), titles("title of titled")), (2, 1));
    assert!(
        !rt.elements()
            .iter()
            .any(|e| e.text.as_deref().is_some_and(|text| text.contains(A))),
        "no raw id is drawn"
    );
}
