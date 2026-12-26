//! Pictures of the folder picker of Alba, an Alfonso held on Studio, one per
//! state: Studio's first page; its Work folder, two of whose folders Atlas has
//! already; a folder with nothing inside; a folder on a Windows drive; a folder
//! Studio won't list; Alba moved to Office while the picker was open; a folder
//! still being read; and a folder Studio refused to add because another project
//! owns it.
//!
//! Studio's answers are its recorded replies (`fixtures/folder-browse-v1` and
//! the list of projects that Fonsos and Projects on Studio gives), kept whole,
//! with the picture's own folder names and paths put in. Studio's link is a
//! picture's own: it reads nothing and sends nothing, and no Add is pressed.

use alfonso_core::panes::details_dialog::Reading;
use alfonso_core::panes::details_dialog::folders::browse::Picker;
use alfonso_core::wire::{folder_browse, projects};
use rune::Tx;
use serde_json::{Value, json};

use super::opened_mut;
use crate::dialog::agent_scenes;
use crate::state::{App, SCENE};

const PLACES: &str = include_str!("../../../../fixtures/folder-browse-v1/places.json");
const PAGE: &str = include_str!("../../../../fixtures/folder-browse-v1/folder-page-2.json");
const ENUMERATE: &str = include_str!("../../../../fixtures/project-resolve-v1/enumerate.json");

/// Studio's workspace folder, and the folders of Atlas in it.
const WORK: &str = "/home/ada/Work";
const ATLAS: &str = "/home/ada/Work/Atlas";
const ATLAS_NOTES: &str = "/home/ada/Work/Atlas-notes";
const ATLAS_ART: &str = "/home/ada/Work/Atlas-art";
/// The project that owns Atlas-art in the refused picture.
const GALLERY: &str = "pj-gallery";

/// The folders above `/home/ada/Work` on Studio, from its drive's root.
const ABOVE_WORK: &[(&str, &str)] = &[
    ("File System", "/"),
    ("home", "/home"),
    ("ada", "/home/ada"),
];

/// Studio's first page.
pub(super) fn start(s: &mut App) {
    opened_on_studio(s, "/home/ada", "File System", "/");
}

/// Studio's Work folder, open from the workspace row.
pub(in crate::dialog::details) fn list(s: &mut App) {
    start(s);
    in_work(s);
}

/// Atlas-art, open, with no folders inside.
pub(super) fn pick(s: &mut App) {
    list(s);
    open(s, ATLAS_ART);
    let above = with_work(ABOVE_WORK);
    answer(s, page("Atlas-art", ATLAS_ART, &above, &[]));
}

/// A folder of a Windows drive.
pub(super) fn windows(s: &mut App) {
    opened_on_studio(s, r"C:\Users\ada", "Studio Data", r"D:\");
    open(s, r"D:\");
    let drive = [("Studio Data", r"D:\")];
    answer(s, page("Studio Data", r"D:\", &[], &[("Work", r"D:\Work")]));
    open(s, r"D:\Work");
    answer(
        s,
        page(
            "Work",
            r"D:\Work",
            &drive,
            &[("Illustrations", r"D:\Work\Illustrations")],
        ),
    );
    open(s, r"D:\Work\Illustrations");
    let above = [("Studio Data", r"D:\"), ("Work", r"D:\Work")];
    answer(
        s,
        page(
            "Illustrations",
            r"D:\Work\Illustrations",
            &above,
            &[("Sketches", r"D:\Work\Illustrations\Sketches")],
        ),
    );
    open(s, r"D:\Work\Illustrations\Sketches");
    let above = [
        ("Studio Data", r"D:\"),
        ("Work", r"D:\Work"),
        ("Illustrations", r"D:\Work\Illustrations"),
    ];
    let inside = [
        ("Estimates", r"D:\Work\Illustrations\Sketches\Estimates"),
        ("First pass", r"D:\Work\Illustrations\Sketches\First pass"),
        ("New brief", r"D:\Work\Illustrations\Sketches\New brief"),
        ("Proofs", r"D:\Work\Illustrations\Sketches\Proofs"),
    ];
    answer(
        s,
        page(
            "Sketches",
            r"D:\Work\Illustrations\Sketches",
            &above,
            &inside,
        ),
    );
}

/// A folder Studio doesn't list: its name matches a protected path.
pub(super) fn denied(s: &mut App) {
    start(s);
    open(s, "/home/ada");
    let above = [("File System", "/"), ("home", "/home")];
    answer(
        s,
        page(
            "ada",
            "/home/ada",
            &above,
            &[("Private", "/home/ada/Private"), ("Work", WORK)],
        ),
    );
    open(s, "/home/ada/Private");
    // Studio refuses it as its recorded protected path is refused.
    answer(s, Err(folder_browse::Failure::Denied));
}

/// Alba moved to Office while Atlas-art was open on Studio.
pub(super) fn moved(s: &mut App) {
    pick(s);
    let Some(id) = super::super::shown_agent(s, SCENE).map(str::to_owned) else {
        return;
    };
    // Office holds Alba now: the picker was opened on Studio, another
    // computer, so it lists and adds nothing more.
    if let Some(place) = s.data.places.by_agent.get_mut(&id) {
        place.holder_name = Some("Office".into());
    }
    if let Some(agent) = s.model.agents.iter_mut().find(|agent| agent.id == id)
        && let Some(place) = agent.place.as_mut()
    {
        place.holder_name = Some("Office".into());
    }
    with_picker(s, |picker| {
        picker.origin.at.pair.member = "studio-before-the-move".into();
    });
}

/// Atlas-art on a Mac, opened, its folders not read yet.
pub(super) fn busy(s: &mut App) {
    opened_on_studio(s, "/Users/ada", "Macintosh HD", "/");
    open(s, "/Users/ada");
    let above = [("Macintosh HD", "/"), ("Users", "/Users")];
    answer(
        s,
        page("ada", "/Users/ada", &above, &[("Work", "/Users/ada/Work")]),
    );
    open(s, "/Users/ada/Work");
    let above = [
        ("Macintosh HD", "/"),
        ("Users", "/Users"),
        ("ada", "/Users/ada"),
    ];
    answer(
        s,
        page(
            "Work",
            "/Users/ada/Work",
            &above,
            &[("Atlas-art", "/Users/ada/Work/Atlas-art")],
        ),
    );
    open(s, "/Users/ada/Work/Atlas-art");
    // Its read goes out, and hasn't answered.
    with_picker(s, Picker::start);
}

/// Atlas-art, whose Add Studio refused: the project Gallery owns it.
pub(super) fn conflict(s: &mut App) {
    list(s);
    open(s, ATLAS_ART);
    let above = with_work(ABOVE_WORK);
    answer(
        s,
        page(
            "Atlas-art",
            ATLAS_ART,
            &above,
            &[
                ("Frames", "/home/ada/Work/Atlas-art/Frames"),
                ("Images", "/home/ada/Work/Atlas-art/Images"),
                ("Output", "/home/ada/Work/Atlas-art/Output"),
            ],
        ),
    );
    with_picker(s, |picker| {
        let visit = picker.visit();
        picker.start_adding(ATLAS_ART, visit, "scene-add");
        picker.add_ended(
            "scene-add",
            Some(projects::Failure::RootConflict(Some(GALLERY.into()))),
        );
    });
}

/// The folders above Work, then Work.
fn with_work<'a>(above: &[(&'a str, &'a str)]) -> Vec<(&'a str, &'a str)> {
    above.iter().copied().chain([("Work", WORK)]).collect()
}

/// Work, open from the first page's workspace row, read whole.
fn in_work(s: &mut App) {
    open(s, WORK);
    let inside = [
        ("Atlas", ATLAS),
        ("Atlas-art", ATLAS_ART),
        ("Atlas-notes", ATLAS_NOTES),
        ("Field recordings", "/home/ada/Work/Field recordings"),
        ("Index", "/home/ada/Work/Index"),
        ("Maps", "/home/ada/Work/Maps"),
        ("Pictures", "/home/ada/Work/Pictures"),
        ("Press", "/home/ada/Work/Press"),
    ];
    answer(s, page("Work", WORK, ABOVE_WORK, &inside));
}

/// Alba's details on Studio with Studio's list of projects, the picker
/// opened from Add folder…, and Studio's first page read: home at `home`
/// and one drive, `drive` labelled `label`.
fn opened_on_studio(s: &mut App, home: &str, label: &str, drive: &str) {
    if super::remote::story(s, true).is_none() {
        return;
    }
    registry(s);
    super::super::browse::open(s, &mut Tx::default());
    let mut reply = agent_scenes::value(PLACES)["reply"].clone();
    reply["result"]["places"] = json!([
        {"kind": "home", "label": "Home", "path": home},
        {"kind": "drive", "label": label, "path": drive},
    ]);
    let places = folder_browse::places_reply(Ok(bytes(&reply)));
    with_picker(s, |picker| {
        if let Some((request, _)) = picker.start() {
            picker.finish_places(request, places);
        }
    });
}

/// Studio's list of projects: Atlas, in the workspace Work whose approved
/// root is Studio's Work folder, with two folders there; and Gallery.
fn registry(s: &mut App) {
    let Some(project) = super::super::shown_agent(s, SCENE)
        .and_then(|id| s.agent(id))
        .and_then(|agent| agent.project_id.clone())
    else {
        return;
    };
    let mut listed = agent_scenes::value(ENUMERATE)
        .as_array()
        .and_then(|cases| {
            cases
                .iter()
                .find(|case| case["request"]["method"] == "enumerate" || case["op"] == "enumerate")
        })
        .map(|case| case["reply"].clone())
        .unwrap_or_default();
    let template = listed["result"]["projects"][0].clone();
    let row = |id: &str, name: &str, roots: Value| {
        let mut row = template.clone();
        row["projectId"] = json!(id);
        row["name"] = json!(name);
        row["workspaceId"] = json!("ws-work");
        row["roots"] = roots;
        row["rootRecords"] = json!([]);
        row
    };
    listed["result"]["projects"] = json!([
        row(&project, "Atlas", json!([ATLAS, ATLAS_NOTES])),
        row(GALLERY, "Gallery", json!(["/home/ada/Gallery"])),
    ]);
    listed["result"]["workspaces"] = json!([{
        "workspaceId": "ws-work", "name": "Work", "root": WORK,
        "approval": {"state": "approved"},
    }]);
    let Ok(listing) = projects::listing(&bytes(&listed)) else {
        return;
    };
    if let Some(opened) = opened_mut(s, SCENE) {
        opened.folders.listing = Reading::Read(listing);
    }
}

/// A page of the folder `name` at `path`, below `above`, holding `inside`,
/// in the recorded page's shape, complete.
fn page(
    name: &str,
    path: &str,
    above: &[(&str, &str)],
    inside: &[(&str, &str)],
) -> Result<folder_browse::Page, folder_browse::Failure> {
    let mut reply = agent_scenes::value(PAGE)["reply"].clone();
    let named = |pairs: &[(&str, &str)]| -> Value {
        pairs
            .iter()
            .map(|(name, path)| json!({"name": name, "path": path}))
            .collect()
    };
    reply["result"]["name"] = json!(name);
    reply["result"]["path"] = json!(path);
    reply["result"]["parents"] = named(above);
    reply["result"]["folders"] = named(inside);
    reply["result"]["total"] = json!(inside.len());
    folder_browse::page_reply(Ok(bytes(&reply)))
}

/// Opens the row whose path is `path`, as a press on it would.
fn open(s: &mut App, path: &str) {
    let Some(registry) = super::super::opened(s, SCENE)
        .map(|opened| super::super::browse::registry(opened).cloned())
    else {
        return;
    };
    let path = path.to_owned();
    with_picker(s, move |picker| {
        let project = picker.origin.project.clone();
        picker.open(registry.as_ref(), &project, &path)
    });
}

/// The open folder's read goes out and answers `result`.
fn answer(s: &mut App, result: Result<folder_browse::Page, folder_browse::Failure>) {
    with_picker(s, move |picker| {
        if let Some((request, _)) = picker.start() {
            picker.finish_page(request, result);
        }
    });
}

fn with_picker<T>(s: &mut App, change: impl FnOnce(&mut Picker) -> T) -> Option<T> {
    match &mut opened_mut(s, SCENE)?.page {
        alfonso_core::panes::details_dialog::Page::Browse(picker) => Some(change(picker)),
        _ => None,
    }
}

fn bytes(value: &Value) -> Vec<u8> {
    value.to_string().into_bytes()
}
