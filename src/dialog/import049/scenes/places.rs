//! Pictures of folders that can't be projects as they stand: one that is
//! gone, before and after the person says where its chats go, a gone worktree of
//! a living project, a drive that isn't connected, a worktree beside its main
//! folder, and an old project that no chat is listed for. The replies have the
//! shape of Magic Context's samples in `fixtures/mc-import-projects-v2/`,
//! with the pictures' own folders.

use alfonso_core::panes::import049::chats::GroupKey;
use alfonso_core::panes::import049::places::Choice;
use alfonso_core::wire::mc_import::projects::{Projects, projects};

use super::*;

pub(crate) const GONE: &str = "old-website";
const DEAD_TREE: &str = "billing-api-hotfix";
const STICK: &str = "field-notes-backup";
const TREE: &str = "billing-api-retries";

/// Two projects with a folder, and two old ones without: the website, whose
/// folder is gone, and one that no chat names.
pub(crate) fn read(gone: &str) -> Projects {
    let gone = folder(gone);
    let reply = json!({"result": {
        "store": {"state": "plugin", "schema": 95},
        "listings": {"thalamus": "ok", "model_runner": "ok"},
        "projects": [
            {"id": "git:billing", "folder": folder("billing-api"),
             "folders": [folder("billing-api"), folder(DEAD_TREE), folder(TREE)],
             "missing_folders": [folder(DEAD_TREE)],
             "memories": 812, "notes": 14, "last_used_ms": 1_766_000_000_000_u64},
            {"id": "dir:notes", "folder": folder("field-notes"),
             "folders": [folder("field-notes"), folder(STICK)],
             "unreachable_folders": [folder(STICK)],
             "memories": 1204, "notes": 1, "last_used_ms": 1_765_000_000_000_u64},
        ],
        "projects_without_folder": [
            {"id": "dir:website", "folders": [&gone], "missing_folders": [&gone],
             "memories": 120, "notes": 14, "last_used_ms": 1_764_000_000_000_u64},
            {"id": "dir:planner", "folders": [folder("travel-journal")],
             "missing_folders": [folder("travel-journal")],
             "memories": 38, "notes": 6, "last_used_ms": 0},
        ],
        "without_folder": {"memories": 158, "notes": 20},
    }});
    projects(reply.to_string().as_bytes()).expect("a reply in the samples' shape")
}

/// The chats' page with two chats of the gone folder `gone`, and `more`.
pub(crate) fn prepare_page(s: &mut App, gone: &str, more: &[(&str, &str)], read: Option<Projects>) {
    let now = s.fleet_model().now;
    let mut list = vec![
        chat(
            now,
            "pi",
            "Move to the new host",
            gone,
            3 * HOUR,
            214,
            Some(3),
        ),
        chat(now, "pi", "Contact form", gone, 2 * DAY, 96, Some(1)),
        chat(
            now,
            "pi",
            "Load tests",
            "billing-api",
            5 * HOUR,
            410,
            Some(4),
        ),
        chat(now, "pi", "Weekly notes", "field-notes", 4 * DAY, 95, None),
    ];
    for (at, (title, folder)) in more.iter().enumerate() {
        let ago = DAY + at as i64 * HOUR;
        list.push(chat(now, "pi", title, folder, ago, 120, Some(1)));
    }
    let held = Shown::quiet(&mut s.data.import049);
    held.projects = read;
    held.old_projects = true;
    with_memories(s, Stage::Chats, list, None);
    // The pictures say where the chats go themselves.
    let window = s.windows.first_id();
    let scan = s
        .data
        .import049
        .scan
        .clone()
        .and_then(Result::ok)
        .expect("the scene's scan");
    let sheet = opened_mut(s, window).expect("the sheet");
    sheet.picks = Default::default();
    sheet.picks.seed(&scan);
    sheet.setup = Default::default();
}

fn page(s: &mut App, more: &[(&str, &str)]) {
    prepare_page(s, GONE, more, Some(read(GONE)));
    s.windows.scene_mut().gate.look_only();
}

fn choose(s: &mut App, old: &str, choice: Choice) {
    let window = s.windows.first_id();
    let sheet = opened_mut(s, window).expect("the sheet");
    sheet.choices.insert(folder(old), choice);
}

pub(super) fn gone(s: &mut App) {
    page(s, &[]);
}

pub(super) fn chosen(s: &mut App) {
    page(s, &[]);
    choose(s, GONE, Choice::Into(folder("billing-api")));
}

pub(super) fn menu(s: &mut App) {
    page(s, &[]);
    let key = GroupKey::Folder(folder(GONE));
    super::super::places::open(s, &key, &mut Tx::default());
}

/// A gone worktree goes into its living project by itself.
pub(super) fn clear(s: &mut App) {
    page(s, &[("Hotfix for the tax rate", DEAD_TREE)]);
    choose(s, GONE, Choice::Into(folder("billing-api")));
}

pub(super) fn unplugged(s: &mut App) {
    page(s, &[("Notes from the train", STICK)]);
    choose(s, GONE, Choice::Into(folder("billing-api")));
}

pub(super) fn worktree(s: &mut App) {
    page(s, &[("Retry a failed payment", TREE)]);
    choose(s, GONE, Choice::Into(folder("billing-api")));
}

pub(super) fn calm(s: &mut App) {
    page(s, &[("Hotfix for the tax rate", DEAD_TREE)]);
    let held = Shown::quiet(&mut s.data.import049);
    if let Some(Ok(scan)) = &mut held.scan
        && let Some(chat) = scan
            .chats
            .iter_mut()
            .find(|chat| chat.title == "Load tests")
    {
        chat.harness = "oh-my-pi".into();
        let scan = scan.clone();
        let window = s.windows.first_id();
        if let Some(sheet) = opened_mut(s, window) {
            sheet.picks.seed(&scan);
        }
    }
}

pub(super) fn calm_found(s: &mut App) {
    calm(s);
    let window = s.windows.first_id();
    let sheet = opened_mut(s, window).expect("the sheet");
    sheet.finding = Some("sample".into());
    super::super::places::take_find(
        s,
        window,
        "sample",
        Ok(vec![(folder(GONE), "/Work/bakery/old-website".into())]),
    );
}

pub(super) fn calm_no_missing(s: &mut App) {
    prepare_page(s, GONE, &[], None);
    s.windows.scene_mut().gate.look_only();
}

pub(super) fn calm_dark(s: &mut App) {
    calm(s);
    s.pick_theme(alfonso_core::appearance::Theme::Dark);
}

pub(super) fn worktree_own(s: &mut App) {
    worktree(s);
    choose(s, TREE, Choice::Own);
}

/// The old project without a listed chat has its choice, too.
pub(super) fn no_chat(s: &mut App) {
    page(s, &[]);
    choose(s, GONE, Choice::Into(folder("billing-api")));
    choose(s, "travel-journal", Choice::Into(folder("field-notes")));
}

/// Modules that can't bring memories by an old project's id.
pub(super) fn later(s: &mut App) {
    chosen(s);
    Shown::quiet(&mut s.data.import049).old_projects = false;
}

/// Goes from the chats' page to `stage`, with every page filled in.
fn on(s: &mut App, stage: Stage) {
    let window = s.windows.first_id();
    let sheet = super::super::opened(s, window).expect("the sheet");
    let places = super::super::places::now(s, sheet);
    let scan = super::super::programs::scan(s, sheet)
        .expect("a scan")
        .into_owned();
    let known = super::super::known(s);
    let groups = super::super::groups(s, sheet, &scan, &known);
    let mut setup = alfonso_core::panes::import049::setup::Setup::default();
    let mut kinds = 0u8;
    setup.follow(&groups, &sheet.picks, || {
        kinds += 1;
        super::super::art::random(Some(kinds.wrapping_mul(37))).expect("an avatar")
    });
    let names = ["Host", "Load", "Retry", "Form", "Notes", "Hotfix"];
    let mut names = names.into_iter();
    for project in &mut setup.projects {
        if project.workspace == Workspace::Unpicked {
            project.workspace = Workspace::Existing("wk-personal".into());
        }
        for one in &mut project.alfonsos {
            one.name = names.next().unwrap_or("Ada").into();
        }
    }
    let sheet = opened_mut(s, window).expect("the sheet");
    for one in setup.projects.iter().flat_map(|project| &project.alfonsos) {
        let field = TextEdit::new(one.name.clone());
        sheet.names.insert(one.chat.clone(), field);
    }
    sheet.setup = setup;
    sheet.places = Some(places);
    sheet.stage = stage;
    let wanted = super::super::wanted_art(sheet);
    sheet.art.draw_now(wanted, 2.);
}

/// The page of the project that got the gone folder's chats.
pub(super) fn project(s: &mut App) {
    chosen(s);
    on(s, Stage::Project(0));
}

/// A worktree that becomes a project of its own, a gone folder's chats, and
/// the memories of a project without a chat.
pub(super) fn review(s: &mut App) {
    worktree_own(s);
    choose(s, GONE, Choice::Into(folder("field-notes")));
    choose(s, "travel-journal", Choice::Into(folder("field-notes")));
    on(s, Stage::Review);
}

pub(super) fn long(s: &mut App) {
    const LONG: &str = "a-folder-with-a-very-long-name-that-somebody-gave-to-a-project-years-ago-and-never-changed-since-until-it-was-deleted-by-somebody-else";
    prepare_page(s, LONG, &[], Some(read(LONG)));
    s.windows.scene_mut().gate.look_only();
    choose(
        s,
        LONG,
        Choice::Into(folder(
            "another-folder-with-a-name-that-goes-on-and-on-until-nobody-reads-it-to-its-end",
        )),
    );
}
