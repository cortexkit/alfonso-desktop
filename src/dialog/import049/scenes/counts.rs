//! Pictures of the import sheet with how much each project has left to bring:
//! beside each project's row, for a project none of whose chats is listed, and
//! in the lines under the list. The replies have the shape of Magic Context's
//! samples in `fixtures/mc-import-projects-v2-pretag/`, with the pictures'
//! own folders.

use alfonso_core::wire::mc_import::projects::{Projects, projects};

use super::*;

/// A project of a reply: the folder an import is made for, the others its
/// chats ran in, its memories and its notes.
type Row<'a> = (&'a str, &'a [&'a str], u64, u64);

/// A whole reply that lists `rows`, all of them in the pictures' work folder.
fn read(rows: &[Row]) -> Projects {
    let rows: Vec<Value> = rows
        .iter()
        .map(|(name, others, memories, notes)| {
            let mut folders = vec![folder(name)];
            folders.extend(others.iter().map(|other| folder(other)));
            json!({"folder": folder(name), "folders": folders, "memories": memories,
                "notes": notes, "last_used_ms": 1_766_000_000_000_u64})
        })
        .collect();
    let reply = json!({"result": {
        "store": {"state": "plugin", "schema": 95},
        "listings": {"thalamus": "ok", "model_runner": "ok"},
        "projects": rows, "without_folder": {"memories": 0, "notes": 0}
    }});
    projects(reply.to_string().as_bytes()).expect("a reply in the samples' shape")
}

const RETRIES: &str = "billing-api-retries";

/// billing-api with a worktree beside it, field-notes, the recipes, and two
/// projects without a listed chat.
fn all() -> Projects {
    read(&[
        ("billing-api", &[RETRIES], 812, 14),
        ("field-notes", &[], 1204, 1),
        ("recipes", &[], 0, 1),
        ("garden-planner", &[], 38, 6),
        ("old-website", &[], 97, 0),
    ])
}

/// The pictures' chats, with one in billing-api's worktree.
fn with_worktree(s: &App) -> Vec<Chat> {
    let now = s.fleet_model().now;
    let mut chats = mixed_chats(now);
    chats.push(chat(
        now,
        "pi",
        "Retry a failed payment",
        RETRIES,
        2 * DAY,
        214,
        Some(1),
    ));
    chats
}

/// The sheet at `stage` with what `read` says, sending nothing.
fn show(s: &mut App, stage: Stage, chats: Vec<Chat>, read: Option<Projects>) {
    Shown::quiet(&mut s.data.import049).projects = read;
    with_memories(s, stage, chats, None);
    s.windows.scene_mut().gate.look_only();
}

pub(super) fn chats(s: &mut App) {
    let chats = with_worktree(s);
    show(s, Stage::Chats, chats, Some(all()));
}

/// The same chats before the numbers came.
pub(super) fn reading(s: &mut App) {
    let chats = with_worktree(s);
    show(s, Stage::Chats, chats, None);
}

/// The projects of somebody whose chats no program lists, as with OpenCode 1.
pub(super) fn no_chats(s: &mut App) {
    let read = read(&[
        ("garden-planner", &[], 412, 38),
        ("old-website", &[], 97, 0),
    ]);
    show(s, Stage::Chats, Vec::new(), Some(read));
}

/// A list short enough for the lines under it to be in sight.
fn short(s: &mut App, change: impl FnOnce(&mut Projects)) {
    let mut read = read(&[("billing-api", &[RETRIES], 812, 14), ("recipes", &[], 0, 1)]);
    change(&mut read);
    let mut chats = with_worktree(s);
    chats.retain(|chat| chat.harness == "pi");
    show(s, Stage::Chats, chats, Some(read));
}

pub(super) fn gone(s: &mut App) {
    short(s, |read| {
        read.without_folder.memories = 40;
        read.without_folder.notes = 2;
    });
}

pub(super) fn missing(s: &mut App) {
    short(s, |read| read.listings.model_runner = Listing::Unavailable);
}

pub(super) fn review(s: &mut App) {
    let mut read = all();
    let notes = &mut read.projects[1].counts;
    (notes.memories, notes.notes) = (812, 14);
    let chats = with_worktree(s);
    show(s, Stage::Review, chats, Some(read));
}

/// Folders with long names.
pub(super) fn long(s: &mut App) {
    const HOME: &str = "a-folder-with-a-very-long-name-that-somebody-gave-to-the-main-checkout-of-a-project-years-ago-and-never-changed-since-by-anybody";
    const TREE: &str = "a-folder-with-a-very-long-name-for-the-worktree-of-that-same-project-where-one-old-mistake-was-looked-for-and-found";
    let now = s.fleet_model().now;
    let mut chats = mixed_chats(now);
    chats.push(chat(now, "pi", "Look for it", TREE, DAY, 214, Some(1)));
    let read = read(&[(HOME, &[TREE], 1_204_812, 38_014)]);
    show(s, Stage::Chats, chats, Some(read));
}
