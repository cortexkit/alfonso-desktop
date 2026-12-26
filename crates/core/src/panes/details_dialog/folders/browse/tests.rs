use std::time::{Duration, Instant};

use super::*;
use crate::panes::details_dialog::folder_browser::{ALREADY, Reading, WORKSPACE};
use crate::wire::folder_browse::{Folder, Named, PlaceKind};
use crate::wire::projects::Listing;

const STUDIO: &str = "studio-fingerprint";
const PROJECT: &str = "pj-atlas";

fn pair() -> Pair {
    Pair {
        member: "studio-member".into(),
        fingerprint: STUDIO.into(),
        pairing_id: Some("pairing-1".into()),
    }
}

fn origin() -> Origin {
    Origin {
        at: ComputerLink {
            pair: pair(),
            generation: 7,
        },
        computer: "Studio".into(),
        binding: 3,
        project: PROJECT.into(),
    }
}

fn named(name: &str, path: &str) -> Named {
    Named {
        name: name.into(),
        path: path.into(),
    }
}

fn folder(name: &str, path: &str) -> Folder {
    Folder {
        name: name.into(),
        path: path.into(),
        link_target: None,
    }
}

fn page(path: &str, folders: Vec<Folder>, cursor: Option<&str>) -> Page {
    Page {
        name: "Work".into(),
        path: path.into(),
        parents: vec![
            named("File System", "/"),
            named("home", "/home"),
            named("ada", "/home/ada"),
        ],
        folders,
        next_cursor: cursor.map(str::to_owned),
        total: None,
    }
}

fn places() -> Vec<Place> {
    vec![
        Place {
            kind: PlaceKind::Home,
            label: "Home".into(),
            path: "/home/ada".into(),
        },
        Place {
            kind: PlaceKind::Drive,
            label: "File System".into(),
            path: "/".into(),
        },
    ]
}

/// The holder's registry: the project in a workspace whose root is
/// `/home/ada/Work`, approved or not, with `roots`.
fn registry(approved: bool, roots: serde_json::Value, rootless: bool) -> Listing {
    let state = if approved { "approved" } else { "unapproved" };
    serde_json::from_value(serde_json::json!({
        "workspaces": [{
            "workspaceId": "ws-work", "name": "Work", "root": "/home/ada/Work",
            "approval": {"state": state},
        }],
        "projects": [{
            "projectId": PROJECT, "name": "Atlas", "workspaceId": "ws-work",
            "roots": roots, "rootless": rootless,
        }],
    }))
    .unwrap()
}

/// A picker on its first page, read.
fn on_places() -> Picker {
    let mut picker = Picker::new(origin());
    let (request, read) = picker.start().unwrap();
    assert_eq!(read, wire::places());
    assert!(picker.finish_places(request, Ok(places())));
    picker
}

/// The folder `/home/ada/Work` opened from the first page's workspace row,
/// its first page sent: the number its answer must bring.
fn opening_work(picker: &mut Picker) -> u64 {
    let listing = registry(true, serde_json::json!(["/home/ada/Atlas"]), false);
    assert!(picker.open(Some(&listing), PROJECT, "/home/ada/Work"));
    let (request, read) = picker.start().unwrap();
    assert_eq!(read, wire::folder("/home/ada/Work"));
    request
}

#[test]
fn the_first_page_offers_the_approved_workspace_folder_then_home_and_drives() {
    let picker = on_places();
    let names = |listing: Option<&Listing>| -> Vec<(String, Option<String>)> {
        picker
            .rows(listing, PROJECT)
            .iter()
            .map(|row| (row.name.clone(), row.detail(&[])))
            .collect()
    };
    let approved = registry(true, serde_json::json!([]), false);
    assert_eq!(
        names(Some(&approved)),
        [
            ("Work".into(), Some(WORKSPACE.into())),
            ("Home".into(), Some("/home/ada".into())),
            ("/".into(), Some("File System".into())),
        ]
    );
    // A root that isn't approved, or no registry at all, offers no shortcut.
    let unapproved = registry(false, serde_json::json!([]), false);
    assert_eq!(names(Some(&unapproved)).len(), 2);
    assert_eq!(names(None).len(), 2);
    // Nothing else is read until the person opens something.
    assert_eq!(picker.due(), None);
    assert_eq!(picker.add_label(), ADD_FOLDER);
    assert!(picker.addable(approved.project(PROJECT)).is_none());
}

#[test]
fn a_windows_holder_shows_its_drive_path_then_its_label() {
    let mut picker = Picker::new(origin());
    let (request, _) = picker.start().unwrap();
    let windows = vec![Place {
        kind: PlaceKind::Drive,
        label: "Example Local Disk".into(),
        path: r"D:\".into(),
    }];
    assert!(picker.finish_places(request, Ok(windows)));
    let rows = picker.rows(None, PROJECT);
    assert_eq!(rows[0].name, r"D:\");
    assert_eq!(rows[0].spoken(&[]), r"D:\, Example Local Disk");
}

#[test]
fn a_folder_is_read_on_to_its_last_page_and_only_then_can_be_added() {
    let mut picker = on_places();
    let listing = registry(true, serde_json::json!(["/home/ada/Atlas"]), false);
    let first = opening_work(&mut picker);
    // Before the holder answers: the trail it was opened from.
    assert_eq!(picker.crumbs(), [named("Work", "/home/ada/Work")]);
    assert_eq!(picker.shown_path(), Some("/home/ada/Work"));
    let page_1 = page(
        "/home/ada/Work",
        vec![folder("Atlas", "/home/ada/Work/Atlas")],
        Some("c1"),
    );
    assert_eq!(picker.finish_page(first, Ok(page_1)), Some(false));
    // The holder's own crumbs replace the trail.
    assert_eq!(
        picker
            .crumbs()
            .iter()
            .map(|c| c.name.as_str())
            .collect::<Vec<_>>(),
        ["File System", "home", "ada", "Work"]
    );
    assert_eq!(picker.add_label(), "Add Work");
    // Still reading: never added, never taken for the whole folder.
    assert!(picker.addable(listing.project(PROJECT)).is_none());
    assert_eq!(picker.due(), Some(wire::more("/home/ada/Work", "c1")));
    let (second, _) = picker.start().unwrap();
    // A page arriving for a request that isn't on its way lands nowhere.
    assert_eq!(
        picker.finish_page(first, Ok(page("/home/ada/Work", vec![], None))),
        None
    );
    let page_2 = page(
        "/home/ada/Work",
        vec![folder("Maps", "/home/ada/Work/Maps")],
        None,
    );
    assert_eq!(picker.finish_page(second, Ok(page_2)), Some(false));
    assert_eq!(picker.rows(None, PROJECT).len(), 2);
    assert_eq!(picker.due(), None);
    assert_eq!(
        picker.addable(listing.project(PROJECT)),
        Some(("/home/ada/Work", picker.visit()))
    );
}

#[test]
fn a_typed_name_reaches_a_row_past_five_hundred_without_scrolling() {
    let mut picker = on_places();
    let first = opening_work(&mut picker);
    let numbered = |from: usize, to: usize| -> Vec<Folder> {
        (from..to)
            .map(|at| folder(&format!("Folder {at:04}"), &format!("/w/f{at:04}")))
            .collect()
    };
    picker.finish_page(
        first,
        Ok(page("/home/ada/Work", numbered(0, 500), Some("c1"))),
    );
    let now = Instant::now();
    // No row read so far matches: the name waits for the later pages.
    assert!(!picker.typed(None, PROJECT, "zebra", now));
    assert_eq!(picker.highlight(), None);
    let (second, _) = picker.start().unwrap();
    let mut later = numbered(500, 540);
    later.push(folder("Zebra stripes", "/w/zebra"));
    assert_eq!(
        picker.finish_page(second, Ok(page("/home/ada/Work", later, Some("c2")))),
        Some(true)
    );
    assert_eq!(picker.highlight(), Some("/w/zebra"));
    assert_eq!(
        picker
            .rows(None, PROJECT)
            .iter()
            .position(|row| row.path == "/w/zebra"),
        Some(540)
    );
    // The highlight keeps its row as more pages arrive.
    let (third, _) = picker.start().unwrap();
    picker.finish_page(third, Ok(page("/home/ada/Work", numbered(540, 560), None)));
    assert_eq!(picker.highlight(), Some("/w/zebra"));
}

#[test]
fn a_newer_action_drops_a_name_still_waiting_for_later_pages() {
    let mut picker = on_places();
    let first = opening_work(&mut picker);
    picker.finish_page(
        first,
        Ok(page(
            "/home/ada/Work",
            vec![folder("Alpha", "/w/a")],
            Some("c1"),
        )),
    );
    picker.typed(None, PROJECT, "z", Instant::now());
    // The person moves the highlight before the next page comes.
    assert_eq!(picker.step(None, PROJECT, 1), Some("/w/a"));
    let (second, _) = picker.start().unwrap();
    assert_eq!(
        picker.finish_page(
            second,
            Ok(page("/home/ada/Work", vec![folder("Zulu", "/w/z")], None))
        ),
        Some(false)
    );
    assert_eq!(picker.highlight(), Some("/w/a"));
}

#[test]
fn typed_letters_build_a_name_until_a_pause() {
    let mut picker = on_places();
    let first = opening_work(&mut picker);
    picker.finish_page(
        first,
        Ok(page(
            "/home/ada/Work",
            vec![
                folder("Maps", "/w/maps"),
                folder("Mars", "/w/mars"),
                folder("Atlas", "/w/atlas"),
            ],
            None,
        )),
    );
    let now = Instant::now();
    assert!(picker.typed(None, PROJECT, "m", now));
    assert_eq!(picker.highlight(), Some("/w/maps"));
    assert!(!picker.typed(None, PROJECT, "a", now + Duration::from_millis(200)));
    assert!(picker.typed(None, PROJECT, "R", now + Duration::from_millis(400)));
    assert_eq!(picker.highlight(), Some("/w/mars"));
    // After a pause, a letter starts a new name.
    assert!(picker.typed(None, PROJECT, "a", now + Duration::from_secs(3)));
    assert_eq!(picker.highlight(), Some("/w/atlas"));
    // A completed folder doesn't wait for a name nothing matches.
    assert!(!picker.typed(None, PROJECT, "q", now + Duration::from_secs(9)));
    assert_eq!(picker.highlight(), Some("/w/atlas"));
}

#[test]
fn a_cursor_the_holder_no_longer_takes_restarts_the_folder_once() {
    let mut picker = on_places();
    let first = opening_work(&mut picker);
    picker.finish_page(
        first,
        Ok(page(
            "/home/ada/Work",
            vec![folder("Old", "/w/old")],
            Some("c1"),
        )),
    );
    let (more, _) = picker.start().unwrap();
    picker.finish_page(more, Err(Failure::CursorInvalid));
    // The old rows are gone: the folder is read again from its first page.
    assert!(picker.rows(None, PROJECT).is_empty());
    assert_eq!(picker.due(), Some(wire::folder("/home/ada/Work")));
    let (again, _) = picker.start().unwrap();
    picker.finish_page(
        again,
        Ok(page(
            "/home/ada/Work",
            vec![folder("New", "/w/new")],
            Some("c9"),
        )),
    );
    let (more, _) = picker.start().unwrap();
    picker.finish_page(more, Err(Failure::CursorInvalid));
    // A second one stops the reading; what was read stays, short of whole.
    assert_eq!(picker.due(), None);
    assert_eq!(picker.rows(None, PROJECT)[0].path, "/w/new");
    assert!(picker.complete().is_none());
    let View::Folder(open) = picker.view() else {
        panic!("a folder is open");
    };
    assert_eq!(open.reading, Reading::Failed(Failure::CursorInvalid));
}

#[test]
fn a_repeated_cursor_a_page_without_progress_or_another_folder_stops_the_reading() {
    let cases: [(&str, Vec<Folder>, Option<&str>); 4] = [
        ("/home/ada/Work", vec![folder("B", "/w/b")], Some("c1")),
        ("/home/ada/Work", vec![], Some("c2")),
        ("/home/ada/Work", vec![folder("A", "/w/a")], Some("c2")),
        ("/home/ada/Other", vec![folder("B", "/w/b")], None),
    ];
    for (path, folders, cursor) in cases {
        let mut picker = on_places();
        let first = opening_work(&mut picker);
        picker.finish_page(
            first,
            Ok(page(
                "/home/ada/Work",
                vec![folder("A", "/w/a")],
                Some("c1"),
            )),
        );
        let (more, _) = picker.start().unwrap();
        picker.finish_page(more, Ok(page(path, folders, cursor)));
        assert_eq!(picker.due(), None, "{path} {cursor:?}");
        assert!(picker.complete().is_none(), "{path} {cursor:?}");
        assert_eq!(picker.rows(None, PROJECT).len(), 1, "{path} {cursor:?}");
        // Try again reads the whole folder afresh.
        assert!(picker.retry());
        assert_eq!(picker.due(), Some(wire::folder("/home/ada/Work")));
        assert!(picker.rows(None, PROJECT).is_empty());
    }
}

#[test]
fn a_nonfinal_page_with_no_new_rows_cannot_keep_the_picker_reading() {
    let mut picker = on_places();
    let first = opening_work(&mut picker);
    picker.finish_page(first, Ok(page("/home/ada/Work", vec![], Some("more"))));
    assert_eq!(picker.due(), None);
    assert!(picker.complete().is_none());
    assert!(picker.retry());
    assert_eq!(picker.due(), Some(wire::folder("/home/ada/Work")));
}

#[test]
fn leaving_a_folder_mid_read_drops_its_answers_and_reads_nothing_more_of_it() {
    let mut picker = on_places();
    let first = opening_work(&mut picker);
    picker.finish_page(
        first,
        Ok(page(
            "/home/ada/Work",
            vec![folder("Maps", "/w/maps")],
            Some("c1"),
        )),
    );
    let (more, _) = picker.start().unwrap();
    // The person opens Maps while the next page is on its way.
    assert!(picker.open(None, PROJECT, "/w/maps"));
    assert_eq!(picker.due(), Some(wire::folder("/w/maps")));
    // The old folder's page lands nowhere.
    assert_eq!(
        picker.finish_page(
            more,
            Ok(page(
                "/home/ada/Work",
                vec![folder("Stale", "/w/stale")],
                None
            ))
        ),
        None
    );
    assert!(picker.rows(None, PROJECT).is_empty());
    let (maps, read) = picker.start().unwrap();
    assert_eq!(read, wire::folder("/w/maps"));
    assert!(maps > more);
    // An answer for the old folder's number still doesn't land in the new.
    assert_eq!(picker.finish_page(more, Err(Failure::Denied)), None);
}

#[test]
fn a_link_opens_its_destination_and_adds_only_the_holders_canonical_path() {
    let mut picker = on_places();
    let first = opening_work(&mut picker);
    let link = Folder {
        name: "Link".into(),
        path: "/home/ada/Work/Link".into(),
        link_target: Some(named("Zulu", "/srv/Zulu")),
    };
    picker.finish_page(first, Ok(page("/home/ada/Work", vec![link], None)));
    let rows = picker.rows(None, PROJECT);
    assert_eq!(rows[0].spoken(&[]), "Link, \u{2192} /srv/Zulu");
    assert!(picker.open(None, PROJECT, "/home/ada/Work/Link"));
    let (request, read) = picker.start().unwrap();
    assert_eq!(read, wire::folder("/srv/Zulu"));
    let mut reply = page("/srv/Zulu-canonical", vec![], None);
    reply.name = "Zulu".into();
    picker.finish_page(request, Ok(reply));
    let listing = registry(true, serde_json::json!([]), false);
    assert_eq!(
        picker
            .addable(listing.project(PROJECT))
            .map(|(path, _)| path),
        Some("/srv/Zulu-canonical")
    );
    assert_eq!(picker.shown_path(), Some("/srv/Zulu-canonical"));
}

#[test]
fn a_folder_already_in_the_project_opens_but_never_adds_twice() {
    let mut picker = on_places();
    let first = opening_work(&mut picker);
    picker.finish_page(
        first,
        Ok(page(
            "/home/ada/Work",
            vec![folder("Atlas", "/home/ada/Work/Atlas")],
            None,
        )),
    );
    let already = registry(true, serde_json::json!(["/home/ada/Work"]), false);
    assert!(picker.addable(already.project(PROJECT)).is_none());
    let roots = vec!["/home/ada/Work/Atlas".to_owned()];
    assert_eq!(
        picker.rows(None, PROJECT)[0].detail(&roots),
        Some(ALREADY.into())
    );
    // Byte for byte: another spelling is another folder.
    let other = registry(true, serde_json::json!(["/home/ada/work"]), false);
    assert!(picker.addable(other.project(PROJECT)).is_some());
    // A project made without a folder never takes one, and an unknown
    // project or list gives nothing to add to.
    let rootless = registry(true, serde_json::json!([]), true);
    assert!(picker.addable(rootless.project(PROJECT)).is_none());
    assert!(picker.addable(None).is_none());
    let unlisted = registry(true, serde_json::Value::Null, false);
    assert!(picker.addable(unlisted.project(PROJECT)).is_none());
}

#[test]
fn an_add_on_its_way_holds_the_picker_and_a_refusal_keeps_it_open() {
    let mut picker = on_places();
    let first = opening_work(&mut picker);
    picker.finish_page(first, Ok(page("/home/ada/Work", vec![], None)));
    let listing = registry(true, serde_json::json!([]), false);
    let (path, visit) = picker.addable(listing.project(PROJECT)).unwrap();
    let path = path.to_owned();
    picker.start_adding(&path, visit, "attempt-1");
    assert_eq!(picker.add_label(), ADDING);
    assert!(picker.addable(listing.project(PROJECT)).is_none());
    assert!(!picker.up());
    assert!(!picker.add_ended("attempt-0", None));
    let refused = projects::Failure::RootConflict(Some("pj-gallery".into()));
    assert!(picker.add_ended("attempt-1", Some(refused.clone())));
    assert_eq!(picker.refused(), Some(&refused));
    assert_eq!(picker.add_label(), "Add Work");
    // Another project's folder would be refused again: Add stays off until
    // the person chooses another folder. A declined confirmation doesn't.
    assert!(picker.addable(listing.project(PROJECT)).is_none());
    picker.start_adding(&path, visit, "attempt-2");
    assert!(picker.add_ended(
        "attempt-2",
        Some(projects::Failure::Refusal("operator_declined".into()))
    ));
    assert!(picker.addable(listing.project(PROJECT)).is_some());
    picker.start_adding(&path, visit, "attempt-3");
    assert!(picker.add_ended("attempt-3", Some(refused.clone())));
    // Moving on drops the refusal.
    assert!(picker.up());
    assert_eq!(picker.refused(), None);
}

#[test]
fn up_and_the_crumbs_go_to_the_holders_own_folders_above() {
    let mut picker = on_places();
    let first = opening_work(&mut picker);
    picker.finish_page(first, Ok(page("/home/ada/Work", vec![], None)));
    assert!(picker.up());
    assert_eq!(picker.due(), Some(wire::folder("/home/ada")));
    assert_eq!(
        picker
            .crumbs()
            .iter()
            .map(|c| c.path.as_str())
            .collect::<Vec<_>>(),
        ["/", "/home", "/home/ada"]
    );
    // The holder's crumb at the drive's root.
    assert!(picker.open_crumb(Some(0)));
    assert_eq!(picker.due(), Some(wire::folder("/")));
    // The open folder's own crumb changes nothing.
    assert!(!picker.open_crumb(Some(0)));
    // Up from a drive's root, and the holder's name, go to the first page.
    assert!(picker.up());
    assert_eq!(picker.due(), Some(wire::places()));
    assert!(!picker.up());
    assert!(!picker.open_crumb(None));
}

#[test]
fn a_refused_or_failed_read_says_so_and_only_try_again_reads_it_again() {
    let mut picker = on_places();
    let first = opening_work(&mut picker);
    picker.finish_page(first, Err(Failure::Denied));
    assert_eq!(picker.due(), None);
    assert_eq!(picker.shown_path(), Some("/home/ada/Work"));
    assert!(picker.retry());
    let (again, _) = picker.start().unwrap();
    picker.finish_page(again, Err(Failure::NotShared));
    // A read the holder no longer shares stops the picker for good.
    assert!(picker.lost());
    assert!(!picker.retry());
    assert_eq!(picker.due(), None);
    assert!(!picker.up());

    let mut picker = Picker::new(origin());
    let (request, _) = picker.start().unwrap();
    assert!(picker.finish_places(request, Err(Failure::Unreadable)));
    assert!(picker.rows(None, PROJECT).is_empty());
    assert!(picker.retry());
    assert_eq!(picker.due(), Some(wire::places()));
}

#[test]
fn the_picker_stands_only_on_the_holder_link_binding_and_permission_it_opened_on() {
    let origin = origin();
    let studio = pair();
    let paired = |pair, binding, link| Holding::Paired {
        pair,
        name: Some("Office"),
        binding,
        link,
    };
    assert_eq!(
        origin.standing(paired(&studio, 3, Some(7)), Offer::Shared),
        Standing::Current
    );
    assert_eq!(
        origin.standing(paired(&studio, 3, Some(7)), Offer::Absent),
        Standing::Lost
    );
    assert_eq!(
        origin.standing(paired(&studio, 3, Some(7)), Offer::Unknown),
        Standing::Checking
    );
    for (binding, link) in [(4, Some(7)), (3, Some(8)), (3, None)] {
        assert_eq!(
            origin.standing(paired(&studio, binding, link), Offer::Shared),
            Standing::Reconnected,
            "{binding} {link:?}"
        );
    }
    let repaired = Pair {
        pairing_id: Some("pairing-2".into()),
        ..pair()
    };
    assert_eq!(
        origin.standing(paired(&repaired, 3, Some(7)), Offer::Shared),
        Standing::Reconnected
    );
    let office = Pair {
        member: "office-member".into(),
        fingerprint: "office-fingerprint".into(),
        pairing_id: None,
    };
    let moved = origin.standing(paired(&office, 3, Some(7)), Offer::Shared);
    assert_eq!(moved, Standing::Moved("Office".into()));
    assert_eq!(
        moved.words("Alba", "Studio").as_deref(),
        Some("Alba moved to Office. Close the picker and reopen Alba\u{2019}s details.")
    );
    assert_eq!(
        origin.standing(Holding::Here, Offer::Shared),
        Standing::Moved(THIS_COMPUTER.into())
    );
    // A holder that can no longer be named has lost the link the picker
    // was opened on; any link it gets later is another one.
    assert_eq!(
        origin.standing(Holding::Unknown, Offer::Shared),
        Standing::Reconnected
    );
    assert_eq!(Standing::Checking.words("Alba", "Studio"), None);
}

#[test]
fn a_refused_add_names_the_owner_from_the_holders_registry() {
    let listing: Listing = serde_json::from_value(serde_json::json!({
        "projects": [{"projectId": "pj-gallery", "name": "Gallery", "roots": []}],
    }))
    .unwrap();
    let words = |failure: &projects::Failure| refusal(failure, Some(&listing), "Atlas", "Studio");
    let owner = add_failure(
        "root_conflict",
        Some(&serde_json::json!({"project_id": "pj-gallery"})),
    );
    assert_eq!(
        words(&owner),
        "This folder belongs to the project Gallery. Choose another folder."
    );
    assert_eq!(
        words(&add_failure("root_conflict", None)),
        "This folder belongs to another project. Choose another folder."
    );
    assert_eq!(
        words(&add_failure("repository_owned", None)),
        "Another project already uses this repository. Choose another folder."
    );
    assert_eq!(
        words(&add_failure("not_found", None)),
        "Atlas is no longer on Studio."
    );
    assert_eq!(
        words(&add_failure("operator_declined", None)),
        "Verifying it\u{2019}s you didn\u{2019}t complete, so nothing was changed."
    );
}

#[test]
fn an_empty_last_page_completes_the_folder_and_a_page_with_some_new_rows_reads_on() {
    // An empty folder: its only page is its last, and it may be added.
    let mut picker = on_places();
    let first = opening_work(&mut picker);
    picker.finish_page(first, Ok(page("/home/ada/Work", vec![], None)));
    assert!(picker.complete().is_some());
    assert_eq!(picker.due(), None);
    let listing = registry(true, serde_json::json!([]), false);
    assert!(picker.addable(listing.project(PROJECT)).is_some());

    // A page that repeats a folder already read beside a new one reads on,
    // adding only the new one; an empty last page, or a last page of
    // folders read before, completes the folder.
    for last in [vec![], vec![folder("A", "/w/a")]] {
        let mut picker = on_places();
        let first = opening_work(&mut picker);
        picker.finish_page(
            first,
            Ok(page(
                "/home/ada/Work",
                vec![folder("A", "/w/a")],
                Some("c1"),
            )),
        );
        let (more, _) = picker.start().unwrap();
        let mixed = vec![folder("A", "/w/a"), folder("B", "/w/b")];
        picker.finish_page(more, Ok(page("/home/ada/Work", mixed, Some("c2"))));
        assert_eq!(picker.due(), Some(wire::more("/home/ada/Work", "c2")));
        let paths: Vec<String> = picker
            .rows(None, PROJECT)
            .into_iter()
            .map(|row| row.path)
            .collect();
        assert_eq!(paths, ["/w/a", "/w/b"]);
        assert_eq!(picker.position(None, PROJECT, "/w/b"), Some(1));
        let (end, _) = picker.start().unwrap();
        picker.finish_page(end, Ok(page("/home/ada/Work", last.clone(), None)));
        assert!(picker.complete().is_some(), "{last:?}");
        assert_eq!(picker.rows(None, PROJECT).len(), 2, "{last:?}");
    }
}

/// A picker inside `/home/ada/Work`, listed whole with two folders, the
/// second highlighted.
fn in_work() -> Picker {
    let mut picker = on_places();
    let first = opening_work(&mut picker);
    picker.finish_page(
        first,
        Ok(page(
            "/home/ada/Work",
            vec![folder("Atlas", "/w/atlas"), folder("Maps", "/w/maps")],
            None,
        )),
    );
    picker.highlight_row("/w/maps");
    picker
}

#[test]
fn a_lost_permission_or_a_replaced_link_clears_the_picker_for_good() {
    let listing = registry(true, serde_json::json!([]), false);
    for now in [Standing::Lost, Standing::Reconnected] {
        let mut picker = in_work();
        let visit = picker.visit();
        assert!(picker.settle(&now), "{now:?}");
        assert!(!picker.settle(&now), "{now:?}: once");
        // Nothing of the folder is left: crumbs, rows, path, highlight.
        assert!(picker.crumbs().is_empty(), "{now:?}");
        assert!(picker.rows(Some(&listing), PROJECT).is_empty(), "{now:?}");
        assert_eq!(picker.shown_path(), None, "{now:?}");
        assert_eq!(picker.highlight(), None, "{now:?}");
        assert_ne!(picker.visit(), visit, "{now:?}");
        // Access back changes nothing: it reads, moves and adds nothing,
        // and says the connection changed.
        assert_eq!(picker.standing(Standing::Current), Standing::Reconnected);
        assert_eq!(picker.standing(Standing::Lost), Standing::Lost);
        assert_eq!(picker.due(), None, "{now:?}");
        assert!(picker.addable(listing.project(PROJECT)).is_none());
        assert!(!picker.retry(), "{now:?}");
        assert!(!picker.open_crumb(None), "{now:?}");
        assert!(!picker.open(Some(&listing), PROJECT, "/home/ada/Work"));
        assert_eq!(picker.step(Some(&listing), PROJECT, 1), None);
        assert!(!picker.typed(Some(&listing), PROJECT, "w", Instant::now()));
    }
}

#[test]
fn a_move_keeps_what_the_picker_showed_in_sight_and_nothing_in_it_acts() {
    let listing = registry(true, serde_json::json!([]), false);
    let mut picker = in_work();
    let (crumbs, visit) = (picker.crumbs(), picker.visit());
    let office = Standing::Moved("Office".into());
    assert!(picker.settle(&office));
    assert_eq!(picker.crumbs(), crumbs);
    assert_eq!(picker.shown_path(), Some("/home/ada/Work"));
    assert_ne!(picker.visit(), visit);
    // Even back on the same link it stays moved.
    assert_eq!(picker.standing(Standing::Current), office);
    assert!(picker.addable(listing.project(PROJECT)).is_none());
    assert!(!picker.up());
    assert_eq!(picker.due(), None);
    // A lost permission later still clears it.
    assert!(picker.settle(&Standing::Lost));
    assert!(picker.crumbs().is_empty());
}

#[test]
fn a_read_retired_under_a_cover_keeps_what_was_read_and_goes_again_with_a_new_number() {
    let mut picker = on_places();
    let first = opening_work(&mut picker);
    picker.finish_page(
        first,
        Ok(page(
            "/home/ada/Work",
            vec![folder("Atlas", "/w/atlas"), folder("Maps", "/w/maps")],
            Some("c1"),
        )),
    );
    picker.highlight_row("/w/maps");
    let (cut_off, read) = picker.start().unwrap();
    assert_eq!(read, wire::more("/home/ada/Work", "c1"));
    assert!(picker.read_on_its_way());
    assert!(picker.retire_read());
    assert!(!picker.retire_read(), "once");
    // The same page is due, with the same cursor; what was read and the
    // highlight stay.
    assert_eq!(picker.due(), Some(wire::more("/home/ada/Work", "c1")));
    assert_eq!(picker.rows(None, PROJECT).len(), 2);
    assert_eq!(picker.highlight(), Some("/w/maps"));
    // The dropped read's answer lands nowhere, before or after the read
    // goes again.
    let late = || -> Result<Page, Failure> {
        Ok(page(
            "/home/ada/Work",
            vec![folder("Late", "/w/late")],
            None,
        ))
    };
    assert_eq!(picker.finish_page(cut_off, late()), None);
    let (again, _) = picker.start().unwrap();
    assert!(again > cut_off);
    assert_eq!(picker.finish_page(cut_off, late()), None);
    assert_eq!(picker.rows(None, PROJECT).len(), 2);
    let last = page("/home/ada/Work", vec![folder("Zulu", "/w/zulu")], None);
    assert_eq!(picker.finish_page(again, Ok(last)), Some(false));
    assert!(picker.complete().is_some());
    assert_eq!(picker.rows(None, PROJECT).len(), 3);
    assert_eq!(picker.highlight(), Some("/w/maps"));

    // The first page's read, retired, is due again as it was.
    let mut picker = Picker::new(origin());
    let (cut_off, _) = picker.start().unwrap();
    assert!(picker.retire_read());
    assert_eq!(picker.due(), Some(wire::places()));
    assert!(!picker.finish_places(cut_off, Ok(places())));
}
