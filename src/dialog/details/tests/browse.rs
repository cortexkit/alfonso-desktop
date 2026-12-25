//! The folder picker of an Alfonso on Studio, drawn by the shared folder
//! browser: the keys that move about it, what its rows and crumbs say to
//! assistive technology, a long folder scrolled to its highlight, and a
//! picker that no longer stands opening nothing.
//!
//! Studio's answers are the recorded `folder-browse-v1` replies, kept
//! whole: a Unix computer's first page and a folder read on with its cursor
//! to a page with a link, the same on a Windows drive, and each one's
//! protected path. The picker opens on the scene's Studio, whose link reads
//! nothing here, so each read is answered by the test, and only once the
//! picker asks for exactly what was recorded.

use alfonso_core::panes::details_dialog::Page;
use alfonso_core::panes::details_dialog::folders::browse::Picker;
use alfonso_core::wire::folder_browse::{self, Failure};
use alfonso_core::wire::projects::Listing;
use rune::accesskit::Role;
use rune::{Key, KeyEvent, Runtime};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::super::{opened_mut, picker_in, replace_registry};
use super::{App, element, text};
use crate::screen_tests::{rect_of, settle, window_of};
use crate::state::SCENE;

const PLACES: &str = include_str!("../../../../fixtures/folder-browse-v1/places.json");
const PAGE: &str = include_str!("../../../../fixtures/folder-browse-v1/folder-page.json");
const PAGE_2: &str = include_str!("../../../../fixtures/folder-browse-v1/folder-page-2.json");
const DENIED: &str = include_str!("../../../../fixtures/folder-browse-v1/protected-path.json");
const WINDOWS_PLACES: &str =
    include_str!("../../../../fixtures/folder-browse-v1/windows-places.json");
const WINDOWS_PAGE: &str =
    include_str!("../../../../fixtures/folder-browse-v1/windows-folder-page.json");
const WINDOWS_PAGE_2: &str =
    include_str!("../../../../fixtures/folder-browse-v1/windows-folder-page-2.json");
const WINDOWS_DENIED: &str =
    include_str!("../../../../fixtures/folder-browse-v1/windows-protected-path.json");

/// The list of folders, which scrolls once it is long.
const LIST: &str = "details-browse-list";

fn case(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

/// What the recorded exchange's reply arrives as: the success frame's body
/// as the link hands it over, or its refusal.
fn answer(case: &Value) -> Result<Vec<u8>, CallError> {
    match case["frame"].as_str() {
        Some("response") => Ok(serde_json::to_vec(&case["reply"]).unwrap()),
        Some("error") => Err(CallError::Module(subc_protocol::ErrorBody::new(
            case["reply"]["code"].as_str().unwrap(),
            case["reply"]["message"].as_str().unwrap(),
        ))),
        other => panic!("not a recorded frame: {other:?}"),
    }
}

/// The folder the recorded exchange asked for, and the cursor it continued
/// after.
fn asked(case: &Value) -> (String, Option<String>) {
    let params = &case["request"]["params"];
    (
        params["path"].as_str().unwrap().to_owned(),
        params["cursor"].as_str().map(str::to_owned),
    )
}

fn with_picker<T>(rt: &mut Runtime<App>, change: impl FnOnce(&mut Picker) -> T) -> T {
    let mut change = Some(change);
    let mut done = None;
    rt.update(|s, _| {
        if let Some(opened) = opened_mut(s, SCENE)
            && let Page::Browse(picker) = &mut opened.page
            && let Some(change) = change.take()
        {
            done = Some(change(picker));
        }
    });
    done.expect("the picker is open")
}

fn picker(rt: &Runtime<App>) -> &Picker {
    picker_in(&rt.state, rt.state.windows.first_id()).expect("the picker is open")
}

/// A window showing the picker on Studio, opened as the scene opens it and
/// read afresh from Studio's recorded first page `places`. Studio's list of
/// projects puts the project in a workspace whose approved folder is
/// `workspace` and gives it the folder `added`.
fn picker_on(places: &str, workspace: &str, added: &str) -> Runtime<App> {
    let start = crate::scene_table::picture_scenes()
        .iter()
        .find(|(scene, _)| *scene == "browse-start")
        .expect("the picker's first scene")
        .1;
    let mut rt = window_of((1280., 800.));
    // A window drawn for a picture: the picker's reads are answered here.
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    rt.update(|s, _| start(s));
    settle(&mut rt, 4);
    let project = picker(&rt).origin.project.clone();
    let listing: Listing = serde_json::from_value(json!({
        "workspaces": [{
            "workspaceId": "ws-studio", "name": "Projects", "root": workspace,
            "approval": {"state": "approved"},
        }],
        "projects": [{
            "projectId": project, "name": "Atlas", "workspaceId": "ws-studio",
            "roots": [added],
        }],
    }))
    .unwrap();
    rt.update(|s, _| replace_registry(s, s.windows.first_id(), listing));
    let places = case(places);
    with_picker(&mut rt, |picker| {
        *picker = Picker::new(picker.origin.clone());
        let (request, read) = picker.start().expect("the first page's read");
        assert_eq!(read.params(), places["request"]["params"]);
        assert!(picker.finish_places(request, folder_browse::places_reply(answer(&places))));
    });
    settle(&mut rt, 4);
    rt
}

/// The open folder's read goes out as the recorded `page` asked it, and
/// the recorded reply answers it.
fn answer_page(rt: &mut Runtime<App>, page: &Value) {
    let (path, cursor) = asked(page);
    let page = page.clone();
    with_picker(rt, move |picker| {
        let (request, read) = picker.start().expect("the folder's read");
        assert_eq!(read.path(), Some(path.as_str()));
        assert_eq!(read.cursor(), cursor.as_deref());
        picker.finish_page(request, folder_browse::page_reply(answer(&page)));
    });
    settle(rt, 4);
}

fn key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent::from(key));
    settle(rt, 4);
}

/// Where the keyboard is, by its key.
fn keyboard_at(rt: &Runtime<App>) -> Option<String> {
    element(rt, |element| element.focused).and_then(|element| element.key)
}

/// Every button drawn, by what it says to assistive technology, with
/// whether it can act.
fn buttons(rt: &Runtime<App>) -> Vec<(String, bool)> {
    rt.accessibility_tree()
        .nodes
        .into_iter()
        .filter(|(_, node)| node.role() == Role::Button)
        .filter_map(|(_, node)| Some((node.label()?.to_owned(), !node.is_disabled())))
        .collect()
}

fn spoken(rt: &Runtime<App>, label: &str) -> Option<bool> {
    buttons(rt)
        .into_iter()
        .find(|(said, _)| said == label)
        .map(|(_, enabled)| enabled)
}

#[test]
fn the_keys_read_the_recorded_folder_on_its_cursor_and_its_rows_say_what_they_are() {
    let mut rt = picker_on(PLACES, "/Projects", "/Projects/Alpha");
    for row in [
        "Projects, Workspace folder",
        "Home, /home/example",
        "/, File System",
    ] {
        assert_eq!(spoken(&rt, row), Some(true), "{row}: {:?}", buttons(&rt));
    }
    // ↓ highlights the first row and gives it the keyboard; → opens it.
    key(&mut rt, Key::Down);
    assert_eq!(keyboard_at(&rt).as_deref(), Some("details-browse-row-0"));
    key(&mut rt, Key::Right);
    assert_eq!(picker(&rt).due(), Some(folder_browse::folder("/Projects")));
    assert!(text(&rt, "Reading folders on Studio\u{2026}"));
    assert_eq!(keyboard_at(&rt).as_deref(), Some(crate::dialog::SURFACE));

    answer_page(&mut rt, &case(PAGE));
    answer_page(&mut rt, &case(PAGE_2));
    assert!(picker(&rt).complete().is_some());
    for row in [
        "Alpha, Already added",
        "Link, \u{2192} /Projects/Zulu",
        "Zulu",
    ] {
        assert_eq!(spoken(&rt, row), Some(true), "{row}: {:?}", buttons(&rt));
    }
    for crumb in ["Up", "Studio", "File System"] {
        assert_eq!(spoken(&rt, crumb), Some(true), "{crumb}");
    }
    // The open folder's own crumb opens nothing.
    assert_eq!(spoken(&rt, "Projects"), Some(false));
    assert!(text(&rt, "Open folder:  /Projects"));

    // A typed letter finds Zulu; ↑ goes to Link, and Return opens where
    // it leads.
    key(&mut rt, Key::Text("z".into()));
    assert_eq!(keyboard_at(&rt).as_deref(), Some("details-browse-row-2"));
    key(&mut rt, Key::Up);
    assert_eq!(keyboard_at(&rt).as_deref(), Some("details-browse-row-1"));
    key(&mut rt, Key::Enter);
    assert_eq!(
        picker(&rt).due(),
        Some(folder_browse::folder("/Projects/Zulu"))
    );
    assert_eq!(spoken(&rt, "Zulu"), Some(false), "the open folder's crumb");
    // ← goes back up to Projects.
    key(&mut rt, Key::Left);
    assert_eq!(picker(&rt).due(), Some(folder_browse::folder("/Projects")));
}

#[test]
fn a_windows_folder_shows_its_own_backslashes_and_a_typed_row_opens_by_return() {
    let mut rt = picker_on(WINDOWS_PLACES, r"C:\Projects", r"C:\Projects\Alpha");
    for row in [r"Home, C:\Users\example", r"C:\, Example Local Disk"] {
        assert_eq!(spoken(&rt, row), Some(true), "{row}: {:?}", buttons(&rt));
    }
    key(&mut rt, Key::Text("p".into()));
    assert_eq!(keyboard_at(&rt).as_deref(), Some("details-browse-row-0"));
    // Return on the row that holds the keyboard opens that row.
    key(&mut rt, Key::Enter);
    answer_page(&mut rt, &case(WINDOWS_PAGE));
    answer_page(&mut rt, &case(WINDOWS_PAGE_2));
    assert!(picker(&rt).complete().is_some());
    assert!(text(&rt, r"Open folder:  C:\Projects"));
    for said in ["Alpha, Already added", "Zulu", "Example Local Disk"] {
        assert!(spoken(&rt, said).is_some(), "{said}: {:?}", buttons(&rt));
    }
    key(&mut rt, Key::Left);
    assert_eq!(picker(&rt).due(), Some(folder_browse::folder(r"C:\")));
}

#[test]
fn a_protected_path_says_so_in_the_lists_place_with_no_try_again() {
    for (places, denied) in [(PLACES, DENIED), (WINDOWS_PLACES, WINDOWS_DENIED)] {
        let denied = case(denied);
        let (path, _) = asked(&denied);
        let mut rt = picker_on(places, &path, "/elsewhere");
        key(&mut rt, Key::Down);
        key(&mut rt, Key::Right);
        answer_page(&mut rt, &denied);
        let what = path.as_str();
        assert!(
            text(&rt, "Studio doesn\u{2019}t allow access to this folder."),
            "{what}"
        );
        assert!(text(&rt, &format!("Open folder:  {path}")), "{what}");
        assert_eq!(spoken(&rt, "Try again"), None, "{what}");
        assert_eq!(picker(&rt).due(), None, "{what}: nothing read again");
    }
}

#[test]
fn a_long_folder_builds_only_the_rows_in_sight_and_the_keys_scroll_to_the_highlight() {
    let mut rt = picker_on(PLACES, "/Projects", "/Projects/Alpha");
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Right);
    // The recorded last page, with forty folders put in.
    let mut page = case(PAGE_2);
    page["request"]["params"]
        .as_object_mut()
        .unwrap()
        .remove("cursor");
    page["reply"]["result"]["folders"] = (0..40)
        .map(|at| json!({"name": format!("Folder {at:02}"), "path": format!("/Projects/f{at:02}")}))
        .collect();
    answer_page(&mut rt, &page);
    // Each row in sight is built, under its own key; the rest are not.
    let built: std::collections::BTreeSet<String> = rt
        .elements()
        .into_iter()
        .filter(|element| !element.exiting)
        .filter_map(|element| element.key)
        .filter(|key| key.starts_with("details-browse-row-"))
        .collect();
    assert!((1..40).contains(&built.len()), "rows built: {built:?}");
    let in_sight = |rt: &Runtime<App>, row: &str| {
        let ([_, top, _, height], Some([_, y, _, h])) =
            (rect_of(rt, LIST).expect("the list"), rect_of(rt, row))
        else {
            return false;
        };
        y >= top && y + h <= top + height
    };
    assert!(!in_sight(&rt, "details-browse-row-35"));
    key(&mut rt, Key::Text("folder 35".into()));
    assert_eq!(keyboard_at(&rt).as_deref(), Some("details-browse-row-35"));
    assert!(in_sight(&rt, "details-browse-row-35"));
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Down);
    assert_eq!(keyboard_at(&rt).as_deref(), Some("details-browse-row-37"));
    assert!(in_sight(&rt, "details-browse-row-37"));
}

#[test]
fn a_picker_whose_holder_moved_opens_nothing_and_says_where_the_alfonso_went() {
    let mut rt = picker_on(PLACES, "/Projects", "/Projects/Alpha");
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Right);
    answer_page(&mut rt, &case(PAGE));
    key(&mut rt, Key::Down);
    for crumb in ["Up", "Studio", "File System"] {
        assert_eq!(spoken(&rt, crumb), Some(true), "{crumb} before the move");
    }
    // The picker was opened on another of the holder's members: it no
    // longer stands on what it opened on.
    with_picker(&mut rt, |picker| {
        picker.origin.at.pair.member = "studio-before-the-move".into();
    });
    settle(&mut rt, 4);
    assert!(text(
        &rt,
        "Alba moved to Studio. Close the picker and reopen Alba\u{2019}s details."
    ));
    // What it showed stays in sight, and nothing in it opens.
    for crumb in ["Up", "Studio", "File System"] {
        assert_eq!(spoken(&rt, crumb), Some(false), "{crumb} after the move");
    }
    assert!(text(&rt, "Open folder:  /Projects"));
    let visit = picker(&rt).visit();
    for step in [Key::Right, Key::Left] {
        let what = format!("{step:?}");
        key(&mut rt, step);
        assert_eq!(picker(&rt).visit(), visit, "{what} opened a folder");
    }
}

#[test]
fn a_failed_read_offers_try_again_and_reads_the_page_again_on_the_press() {
    let mut rt = picker_on(PLACES, "/Projects", "/Projects/Alpha");
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Right);
    with_picker(&mut rt, |picker| {
        let (request, _) = picker.start().expect("the folder's read");
        picker.finish_page(request, Err(Failure::Unreadable));
    });
    settle(&mut rt, 4);
    assert!(text(&rt, "Couldn\u{2019}t load this folder from Studio."));
    assert_eq!(picker(&rt).due(), None, "nothing is read again by itself");
    assert_eq!(spoken(&rt, "Try again"), Some(true), "{:?}", buttons(&rt));
    super::press(&mut rt, "details-browse-again");
    assert_eq!(picker(&rt).due(), Some(folder_browse::folder("/Projects")));
}
