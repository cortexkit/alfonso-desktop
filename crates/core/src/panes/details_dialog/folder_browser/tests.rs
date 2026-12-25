//! The browser against the recorded `folder-browse-v1` exchanges, kept
//! whole: a Unix computer's first page, a folder read on with its cursor to
//! a page with a link, and a protected path; the same on a Windows drive.

use std::time::{Duration, Instant};

use serde_json::{Value, json};
use subc_client_rs::CallError;
use subc_protocol::ErrorBody;

use super::*;

const PLACES: &str = include_str!("../../../../../../fixtures/folder-browse-v1/places.json");
const PAGE: &str = include_str!("../../../../../../fixtures/folder-browse-v1/folder-page.json");
const PAGE_2: &str = include_str!("../../../../../../fixtures/folder-browse-v1/folder-page-2.json");
const DENIED: &str =
    include_str!("../../../../../../fixtures/folder-browse-v1/protected-path.json");
const WINDOWS_PLACES: &str =
    include_str!("../../../../../../fixtures/folder-browse-v1/windows-places.json");
const WINDOWS_PAGE: &str =
    include_str!("../../../../../../fixtures/folder-browse-v1/windows-folder-page.json");
const WINDOWS_PAGE_2: &str =
    include_str!("../../../../../../fixtures/folder-browse-v1/windows-folder-page-2.json");
const WINDOWS_DENIED: &str =
    include_str!("../../../../../../fixtures/folder-browse-v1/windows-protected-path.json");

fn case(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

/// What the recorded exchange's reply arrives as: the success frame's body
/// as the link hands it over, or its refusal.
fn answer(text: &str) -> Result<Vec<u8>, CallError> {
    let case = case(text);
    match case["frame"].as_str() {
        Some("response") => Ok(serde_json::to_vec(&case["reply"]).unwrap()),
        Some("error") => Err(CallError::Module(ErrorBody {
            code: case["reply"]["code"].as_str().unwrap().into(),
            message: case["reply"]["message"].as_str().unwrap().into(),
            detail: None,
        })),
        other => panic!("not a recorded frame: {other:?}"),
    }
}

fn places_of(text: &str) -> Result<Vec<Place>, Failure> {
    wire::places_reply(answer(text))
}

fn page_of(text: &str) -> Result<Page, Failure> {
    wire::page_reply(answer(text))
}

/// The folder the recorded exchange asked for, and the cursor it continued
/// after, as the recording spells them.
fn asked(text: &str) -> (String, Option<String>) {
    let params = &case(text)["request"]["params"];
    (
        params["path"].as_str().unwrap().to_owned(),
        params["cursor"].as_str().map(str::to_owned),
    )
}

/// A row a holder puts before the computer's places, opening the folder
/// `path` the recording asks for.
fn lead_to(name: &str, path: &str) -> Row {
    Row {
        name: name.into(),
        path: path.into(),
        opens: path.into(),
        opens_name: name.into(),
        kind: Kind::Workspace,
    }
}

/// A browser on the recorded first page `places`.
fn on_places(places: &str) -> Browser {
    let mut browser = Browser::default();
    let (request, read) = browser.start().unwrap();
    assert_eq!(read, wire::places());
    assert_eq!(read.params(), case(places)["request"]["params"]);
    assert!(browser.finish_places(request, places_of(places)));
    browser
}

/// The folder the recorded `page` was read from, opened from the first
/// page of `places` and asked for: the number its answer must bring.
fn opening(browser: &mut Browser, page: &str) -> u64 {
    let (path, _) = asked(page);
    let lead = lead_to("Projects", &path);
    assert!(browser.open(Some(&lead), &path));
    let (request, read) = browser.start().unwrap();
    assert_eq!(read, wire::folder(&path));
    // No page size is sent: the computer picks it.
    assert_eq!(read.params(), json!({"path": path}));
    request
}

/// The read the browser asks next, which must be the recorded `page`'s.
fn reads_on(browser: &mut Browser, page: &str) -> u64 {
    let (path, cursor) = asked(page);
    let (request, read) = browser.start().unwrap();
    assert_eq!(read, wire::more(&path, cursor.as_deref().unwrap()));
    request
}

fn paths(browser: &Browser) -> Vec<String> {
    browser.rows(None).into_iter().map(|row| row.path).collect()
}

fn crumbs(browser: &Browser) -> Vec<(String, String)> {
    browser
        .crumbs()
        .into_iter()
        .map(|crumb| (crumb.name, crumb.path))
        .collect()
}

fn pair(name: &str, path: &str) -> (String, String) {
    (name.into(), path.into())
}

#[test]
fn a_unix_computer_lists_home_and_its_drive_then_a_folder_read_on_through_the_link_page() {
    let mut browser = on_places(PLACES);
    let said: Vec<(String, String)> = browser
        .rows(None)
        .iter()
        .map(|row| (row.name.clone(), row.spoken(&[])))
        .collect();
    assert_eq!(
        said,
        [
            pair("Home", "Home, /home/example"),
            pair("/", "/, File System"),
        ]
    );
    // A holder's own row goes first, and only on the first page.
    let lead = lead_to("Projects", "/Projects");
    assert_eq!(browser.rows(Some(&lead))[0], lead);
    assert_eq!(browser.row_count(Some(&lead)), 3);
    assert_eq!(browser.due(), None, "nothing is read until a folder opens");

    let first = opening(&mut browser, PAGE);
    // Before the computer answers: the trail it was opened from.
    assert_eq!(crumbs(&browser), [pair("Projects", "/Projects")]);
    assert_eq!(browser.finish_page(first, page_of(PAGE)), Some(false));
    assert_eq!(paths(&browser), ["/Projects/Alpha"]);
    assert_eq!(
        crumbs(&browser),
        [pair("File System", "/"), pair("Projects", "/Projects")]
    );
    // More pages follow: never taken for the whole folder yet.
    assert!(browser.complete().is_none());
    let second = reads_on(&mut browser, PAGE_2);
    assert_eq!(browser.finish_page(second, page_of(PAGE_2)), Some(false));
    let listed = browser.complete().expect("the folder read whole");
    assert_eq!(
        (listed.name.as_str(), listed.path.as_str()),
        ("Projects", "/Projects")
    );
    assert_eq!(browser.due(), None);
    assert_eq!(
        paths(&browser),
        ["/Projects/Alpha", "/Projects/Link", "/Projects/Zulu"]
    );
    let rows = browser.rows(None);
    assert_eq!(rows[1].spoken(&[]), "Link, \u{2192} /Projects/Zulu");
    assert_eq!(rows[0].spoken(&[]), "Alpha");
    assert_eq!(
        rows[0].spoken(&["/Projects/Alpha".to_owned()]),
        "Alpha, Already added"
    );

    // The link opens its destination, under the trail it was opened from.
    assert!(browser.open(None, "/Projects/Link"));
    assert_eq!(browser.due(), Some(wire::folder("/Projects/Zulu")));
    assert_eq!(
        crumbs(&browser),
        [
            pair("File System", "/"),
            pair("Projects", "/Projects"),
            pair("Zulu", "/Projects/Zulu"),
        ]
    );
}

#[test]
fn a_windows_computer_keeps_its_own_path_spelling_from_the_drive_to_its_folder_and_up() {
    let mut browser = on_places(WINDOWS_PLACES);
    let said: Vec<String> = browser
        .rows(None)
        .iter()
        .map(|row| row.spoken(&[]))
        .collect();
    assert_eq!(
        said,
        [r"Home, C:\Users\example", r"C:\, Example Local Disk"]
    );
    let first = opening(&mut browser, WINDOWS_PAGE);
    assert_eq!(
        browser.finish_page(first, page_of(WINDOWS_PAGE)),
        Some(false)
    );
    let second = reads_on(&mut browser, WINDOWS_PAGE_2);
    assert_eq!(
        browser.finish_page(second, page_of(WINDOWS_PAGE_2)),
        Some(false)
    );
    assert!(browser.complete().is_some());
    assert_eq!(paths(&browser), [r"C:\Projects\Alpha", r"C:\Projects\Zulu"]);
    assert_eq!(browser.shown_path(), Some(r"C:\Projects"));
    assert_eq!(
        crumbs(&browser),
        [
            pair("Example Local Disk", r"C:\"),
            pair("Projects", r"C:\Projects"),
        ]
    );
    // Up opens the drive by the path the computer gave for it, then the
    // first page.
    assert!(browser.up());
    assert_eq!(browser.due(), Some(wire::folder(r"C:\")));
    assert!(browser.up());
    assert_eq!(browser.due(), Some(wire::places()));
    assert!(!browser.up());
}

#[test]
fn a_protected_path_is_refused_as_denied_and_read_again_only_by_try_again() {
    for (places, denied) in [(PLACES, DENIED), (WINDOWS_PLACES, WINDOWS_DENIED)] {
        let mut browser = on_places(places);
        let (path, _) = asked(denied);
        let lead = lead_to("Private.key", &path);
        assert!(browser.open(Some(&lead), &path));
        let (request, read) = browser.start().unwrap();
        assert_eq!(read, wire::folder(&path));
        assert_eq!(browser.finish_page(request, page_of(denied)), Some(false));
        let View::Folder(open) = browser.view() else {
            panic!("{path}: a folder is open");
        };
        assert_eq!(open.reading, Reading::Failed(Failure::Denied), "{path}");
        assert!(open.listed.is_none(), "{path}");
        // The folder asked for stays named, and nothing is read by itself.
        assert_eq!(browser.shown_path(), Some(path.as_str()));
        assert_eq!(crumbs(&browser), [pair("Private.key", &path)]);
        assert_eq!(browser.due(), None, "{path}");
        assert!(!browser.lost(), "{path}");
        assert!(browser.retry(), "{path}");
        assert_eq!(browser.due(), Some(wire::folder(&path)));
    }
}

#[test]
fn a_typed_name_waits_for_the_next_page_and_the_arrows_step_through_the_rows() {
    let mut browser = on_places(PLACES);
    let now = Instant::now();
    assert!(browser.typed(None, "h", now));
    assert_eq!(browser.highlight(), Some("/home/example"));
    let first = opening(&mut browser, PAGE);
    browser.finish_page(first, page_of(PAGE));
    // No folder read so far starts with it: the name waits for more.
    assert!(!browser.typed(None, "z", now));
    assert_eq!(browser.highlight(), None);
    let second = reads_on(&mut browser, PAGE_2);
    assert_eq!(browser.finish_page(second, page_of(PAGE_2)), Some(true));
    assert_eq!(browser.highlight(), Some("/Projects/Zulu"));
    // After a pause a letter starts a new name; letters soon after add to
    // it, and a name nothing matches in a whole folder waits for nothing.
    let later = now + Duration::from_secs(3);
    assert!(browser.typed(None, "L", later));
    assert_eq!(browser.highlight(), Some("/Projects/Link"));
    assert!(!browser.typed(None, "x", later + Duration::from_millis(200)));
    assert_eq!(browser.highlight(), Some("/Projects/Link"));
    assert_eq!(browser.step(None, 1), Some("/Projects/Zulu"));
    assert_eq!(
        browser.step(None, 1),
        Some("/Projects/Zulu"),
        "the last row"
    );
    assert_eq!(browser.step(None, -2), Some("/Projects/Alpha"));
    assert_eq!(browser.position(None, "/Projects/Link"), Some(1));
    assert!(browser.open_highlighted(None));
    assert_eq!(browser.due(), Some(wire::folder("/Projects/Alpha")));
}

#[test]
fn a_cursor_that_comes_back_stops_the_reading_with_what_was_read() {
    for (places, page) in [(PLACES, PAGE), (WINDOWS_PLACES, WINDOWS_PAGE)] {
        let mut browser = on_places(places);
        let first = opening(&mut browser, page);
        browser.finish_page(first, page_of(page));
        let read = paths(&browser);
        // The computer answers the next page with the first one again,
        // whose cursor it gave before.
        let (more, _) = browser.start().unwrap();
        assert_eq!(browser.finish_page(more, page_of(page)), Some(false));
        let View::Folder(open) = browser.view() else {
            panic!("a folder is open");
        };
        assert_eq!(open.reading, Reading::Failed(Failure::Unreadable));
        assert_eq!(browser.due(), None);
        assert!(browser.complete().is_none());
        assert_eq!(paths(&browser), read);
        // Try again reads the whole folder afresh.
        assert!(browser.retry());
        assert!(paths(&browser).is_empty());
        assert_eq!(browser.due(), Some(wire::folder(&asked(page).0)));
    }
}

#[test]
fn leaving_a_folder_or_retiring_its_read_drops_the_answer_on_its_way() {
    let mut browser = on_places(PLACES);
    let first = opening(&mut browser, PAGE);
    browser.finish_page(first, page_of(PAGE));
    let left = reads_on(&mut browser, PAGE_2);
    let visit = browser.visit();
    // Alpha opens while the next page of Projects is on its way.
    assert!(browser.open(None, "/Projects/Alpha"));
    assert_ne!(browser.visit(), visit);
    assert_eq!(browser.finish_page(left, page_of(PAGE_2)), None);
    assert!(paths(&browser).is_empty());
    assert_eq!(browser.due(), Some(wire::folder("/Projects/Alpha")));

    // A read dropped under a cover is due again as it was, under a new
    // number its old answer never matches.
    let mut browser = on_places(PLACES);
    let first = opening(&mut browser, PAGE);
    browser.finish_page(first, page_of(PAGE));
    browser.highlight_row("/Projects/Alpha");
    let cut_off = reads_on(&mut browser, PAGE_2);
    assert!(browser.read_on_its_way());
    assert!(browser.retire_read());
    assert!(!browser.read_on_its_way());
    assert_eq!(browser.finish_page(cut_off, page_of(PAGE_2)), None);
    let again = reads_on(&mut browser, PAGE_2);
    assert!(again > cut_off);
    assert_eq!(browser.highlight(), Some("/Projects/Alpha"));
    assert_eq!(browser.finish_page(again, page_of(PAGE_2)), Some(false));
    assert_eq!(paths(&browser).len(), 3);
}

#[test]
fn a_stopped_or_unshared_browser_reads_and_moves_no_more() {
    let read_whole = || {
        let mut browser = on_places(PLACES);
        let first = opening(&mut browser, PAGE);
        browser.finish_page(first, page_of(PAGE));
        let second = reads_on(&mut browser, PAGE_2);
        browser.finish_page(second, page_of(PAGE_2));
        browser.highlight_row("/Projects/Zulu");
        browser
    };
    let still = |browser: &mut Browser, what: &str| {
        assert_eq!(browser.due(), None, "{what}");
        assert!(!browser.open(None, "/Projects/Alpha"), "{what}");
        assert!(!browser.up(), "{what}");
        assert!(!browser.retry(), "{what}");
        assert_eq!(browser.step(None, 1), None, "{what}");
        assert!(
            !browser.typed(None, "a", Instant::now()),
            "{what}: typing moves nothing"
        );
    };

    // Frozen: what it showed stays in sight, without its highlight.
    let mut browser = read_whole();
    let visit = browser.visit();
    browser.freeze();
    assert_ne!(browser.visit(), visit);
    assert_eq!(browser.shown_path(), Some("/Projects"));
    assert_eq!(paths(&browser).len(), 3);
    assert_eq!(browser.highlight(), None);
    still(&mut browser, "frozen");

    // Cleared: nothing of what it showed is left.
    let mut browser = read_whole();
    browser.clear();
    assert!(browser.crumbs().is_empty());
    assert!(browser.rows(None).is_empty());
    assert_eq!(browser.shown_path(), None);
    assert_eq!(browser.highlight(), None);
    still(&mut browser, "cleared");

    // A read the computer no longer shares stops it the same way.
    let mut browser = on_places(PLACES);
    let first = opening(&mut browser, PAGE);
    browser.finish_page(first, Err(Failure::NotShared));
    assert!(browser.lost());
    assert_eq!(browser.due(), None);
    assert!(!browser.retry());
    assert!(!browser.up());
}
