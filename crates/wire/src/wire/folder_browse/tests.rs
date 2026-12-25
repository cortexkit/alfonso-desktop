use serde_json::{Value, json};
use subc_client_rs::CallError;
use subc_protocol::ErrorBody;

use super::*;
use crate::wire::conn::{DetailsUnavailable, PairedError, PairedFailure};

const PLACES: &str = include_str!("../../../../../fixtures/folder-browse-v1/places.json");
const PAGE: &str = include_str!("../../../../../fixtures/folder-browse-v1/folder-page.json");
const PAGE_2: &str = include_str!("../../../../../fixtures/folder-browse-v1/folder-page-2.json");
const DENIED: &str = include_str!("../../../../../fixtures/folder-browse-v1/protected-path.json");
const WINDOWS_PLACES: &str =
    include_str!("../../../../../fixtures/folder-browse-v1/windows-places.json");
const WINDOWS_PAGE: &str =
    include_str!("../../../../../fixtures/folder-browse-v1/windows-folder-page.json");
const WINDOWS_PAGE_2: &str =
    include_str!("../../../../../fixtures/folder-browse-v1/windows-folder-page-2.json");
const WINDOWS_DENIED: &str =
    include_str!("../../../../../fixtures/folder-browse-v1/windows-protected-path.json");

const ALL: [&str; 8] = [
    PLACES,
    PAGE,
    PAGE_2,
    DENIED,
    WINDOWS_PLACES,
    WINDOWS_PAGE,
    WINDOWS_PAGE_2,
    WINDOWS_DENIED,
];

fn case(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

/// What the recorded exchange's reply arrives as: the success frame's body
/// as the paired link hands it over, or its refusal.
fn answer(case: &Value) -> Result<Vec<u8>, CallError> {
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

/// The request the picker makes for the recorded request.
fn request_for(case: &Value) -> Request {
    let params = &case["request"]["params"];
    match (params["path"].as_str(), params["cursor"].as_str()) {
        (None, _) => places(),
        (Some(path), None) => folder(path),
        (Some(path), Some(cursor)) => more(path, cursor),
    }
}

#[test]
fn requests_match_the_recorded_ones_without_a_page_size() {
    for text in ALL {
        let case = case(text);
        let request = request_for(&case);
        let sent: Value = serde_json::from_slice(&request.body()).unwrap();
        assert_eq!(sent["method"], case["request"]["method"]);
        assert_eq!(sent["method"], Op::CoreFolderBrowse.name());
        // The holder picks the page size; everything else is the recording's.
        let mut recorded = case["request"]["params"].clone();
        recorded.as_object_mut().unwrap().remove("limit");
        assert_eq!(sent["params"], recorded);
        assert_eq!(request.params(), recorded);
        assert!(sent["params"].get("limit").is_none());
    }
    assert_eq!(
        Op::CoreFolderBrowse.module(),
        Op::CoreAgentOpenWork.module()
    );
    assert_eq!(Op::CoreFolderBrowse.far_module(), Some("prefrontal"));
    assert_ne!(Op::CoreFolderBrowse.name(), Op::CoreDirList.name());
}

#[test]
fn places_read_as_the_holder_gave_them_on_either_system() {
    let read = |text| places_reply(answer(&case(text))).unwrap();
    assert_eq!(
        read(PLACES),
        [
            Place {
                kind: PlaceKind::Home,
                label: "Home".into(),
                path: "/home/example".into(),
            },
            Place {
                kind: PlaceKind::Drive,
                label: "File System".into(),
                path: "/".into(),
            },
        ]
    );
    assert_eq!(
        read(WINDOWS_PLACES),
        [
            Place {
                kind: PlaceKind::Home,
                label: "Home".into(),
                path: r"C:\Users\example".into(),
            },
            Place {
                kind: PlaceKind::Drive,
                label: "Example Local Disk".into(),
                path: r"C:\".into(),
            },
        ]
    );
}

#[test]
fn pages_keep_the_holders_names_paths_parents_and_cursor() {
    let read = |text| page_reply(answer(&case(text))).unwrap();
    let first = read(PAGE);
    assert_eq!(first.name, "Projects");
    assert_eq!(first.path, "/Projects");
    assert_eq!(
        first.parents,
        [Named {
            name: "File System".into(),
            path: "/".into(),
        }]
    );
    assert_eq!(
        first.folders,
        [Folder {
            name: "Alpha".into(),
            path: "/Projects/Alpha".into(),
            link_target: None,
        }]
    );
    assert_eq!(first.next_cursor.as_deref(), Some("QWxwaGE"));
    assert_eq!(first.total, Some(3));

    // The second page carries a link whose destination has a name and a
    // canonical path of its own, and no cursor: the folder is complete.
    let second = read(PAGE_2);
    assert_eq!(second.path, first.path);
    assert_eq!(second.next_cursor, None);
    assert_eq!(
        second.folders[0],
        Folder {
            name: "Link".into(),
            path: "/Projects/Link".into(),
            link_target: Some(Named {
                name: "Zulu".into(),
                path: "/Projects/Zulu".into(),
            }),
        }
    );
    assert_eq!(second.folders[1].link_target, None);

    // A Windows holder's spelling is kept exactly, from a Unix viewer too.
    let windows = read(WINDOWS_PAGE);
    assert_eq!(windows.path, r"C:\Projects");
    assert_eq!(
        windows.parents,
        [Named {
            name: "Example Local Disk".into(),
            path: r"C:\".into(),
        }]
    );
    assert_eq!(windows.folders[0].path, r"C:\Projects\Alpha");
    assert_eq!(windows.next_cursor.as_deref(), Some("QWxwaGE"));
    let windows_2 = read(WINDOWS_PAGE_2);
    assert_eq!(windows_2.folders[0].path, r"C:\Projects\Zulu");
    assert_eq!(windows_2.next_cursor, None);
}

/// Recordings and live replies have differed in whether the body is
/// wrapped in `{"result": …}`; both read the same.
#[test]
fn a_bare_live_reply_reads_as_the_wrapped_recording() {
    for text in [PLACES, WINDOWS_PLACES] {
        let case = case(text);
        let bare = serde_json::to_vec(&case["reply"]["result"]).unwrap();
        assert_eq!(
            places_reply(Ok(bare)).unwrap(),
            places_reply(answer(&case)).unwrap()
        );
    }
    for text in [PAGE, PAGE_2, WINDOWS_PAGE, WINDOWS_PAGE_2] {
        let case = case(text);
        let bare = serde_json::to_vec(&case["reply"]["result"]).unwrap();
        assert_eq!(
            page_reply(Ok(bare)).unwrap(),
            page_reply(answer(&case)).unwrap()
        );
    }
}

fn refusal(code: &str) -> Result<Vec<u8>, CallError> {
    Err(CallError::Module(ErrorBody {
        code: code.into(),
        message: "a message that may name a folder".into(),
        detail: None,
    }))
}

#[test]
fn failures_are_typed_and_never_read_as_an_empty_folder() {
    for text in [DENIED, WINDOWS_DENIED] {
        assert_eq!(page_reply(answer(&case(text))), Err(Failure::Denied));
    }
    assert_eq!(
        page_reply(refusal("cursor_invalid")),
        Err(Failure::CursorInvalid)
    );
    assert_eq!(
        page_reply(refusal("fed_not_exposed")),
        Err(Failure::NotShared)
    );
    assert_eq!(
        places_reply(Err(CallError::NotSent(Box::new(DetailsUnavailable)))),
        Err(Failure::NotShared)
    );
    assert_eq!(
        page_reply(refusal("busy")),
        Err(Failure::Refused("busy".into()))
    );
    let timed_out = page_reply(Err(PairedError::Failed(PairedFailure::TimedOut).into()));
    let Err(Failure::Unanswered(words)) = &timed_out else {
        panic!("a timeout is unanswered: {timed_out:?}");
    };
    assert!(words.contains("answer in time"), "{words}");
    assert!(timed_out.unwrap_err().words().is_some());
    assert_eq!(Failure::Denied.words(), None);

    // A reply that isn't JSON, or that leaves out what a page needs.
    assert_eq!(
        page_reply(Ok(b"not json".to_vec())),
        Err(Failure::Unreadable)
    );
    let mut page = case(PAGE)["reply"].clone();
    page["result"].as_object_mut().unwrap().remove("folders");
    let missing = serde_json::to_vec(&page).unwrap();
    assert_eq!(page_reply(Ok(missing)), Err(Failure::Unreadable));
    assert_eq!(
        places_reply(Ok(br#"{"result": {}}"#.to_vec())),
        Err(Failure::Unreadable)
    );
    // Places are not a page, and a page is not places.
    assert!(page_reply(answer(&case(PLACES))).is_err());
    assert!(places_reply(answer(&case(PAGE))).is_err());
}

#[test]
fn an_unreadable_row_is_left_out_and_the_rest_still_show() {
    let mut page = case(PAGE_2)["reply"].clone();
    page["result"]["folders"] = json!([
        {"name": "No path"},
        {"name": "Empty path", "path": ""},
        {"name": "Zulu", "path": "/Projects/Zulu"},
    ]);
    let read = page_reply(Ok(serde_json::to_vec(&page).unwrap())).unwrap();
    assert_eq!(read.folders.len(), 1);
    assert_eq!(read.folders[0].path, "/Projects/Zulu");
}
