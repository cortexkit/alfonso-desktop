//! The sheet that imports from Legacy Magic Context: what the scan found, the
//! chats to bring, a page for each project, the review and the run
//! (`alfonso_core::panes::import049` holds the rules; `draw` draws them).
//!
//! It opens from Settings and the Projects place while Magic Context's scan
//! finds anything not yet imported, or an import runs or can resume. Nothing is made
//! before the one press on Import, which the input gate lets through once
//! for everything the review showed; a row's Try again is one press of its
//! own. Closing the sheet keeps the picks made in this window, and a run
//! goes on without it: opening the sheet again shows the run.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use alfonso_core::panes::import049::chats::{self, Group, GroupKey, Picks, Place};
use alfonso_core::panes::import049::launch::{Launch, Refusal, Served};
use alfonso_core::panes::import049::no_model as no_model_rules;
use alfonso_core::panes::import049::places::{Choices, Places};
use alfonso_core::panes::import049::programs::{Installs, Missing};
use alfonso_core::panes::import049::run::{self as rows, Button};
use alfonso_core::panes::import049::setup::{self, Listing, Setup, Workspace};
use alfonso_core::panes::import049::{self as rules, ChatRef, Known, Stage};
use alfonso_core::panes::import049::{found, memories};
use alfonso_core::panes::model_dialog::Offers;
use alfonso_core::wire::head_model::Selection;
use alfonso_core::wire::import_run::{NewAvatar, RetryFailure};
use alfonso_core::wire::mc_import::Scan;
use alfonso_core::wire::outbox;
use rune::{Key, KeyEvent, Mods, TextEdit, Tx};

use super::{Dialog, choose_model};
use crate::shown::Shown;
use crate::source::import049::{self as source, Answer};
use crate::state::{App, Which, WindowId};

pub(super) mod art;
pub(crate) mod avatar;
mod chats_page;
mod draw;
pub(crate) mod folders;
mod memories_row;
mod no_model;
mod numbered;
pub(crate) mod places;
pub(crate) mod programs;
pub(super) mod retry_model;
pub(crate) mod scenes;
mod visit;
#[cfg(test)]
tests_in! { dialogs: mod tests; }

pub(super) use draw::draw;
#[cfg(test)]
pub(crate) use retry_model::key as retry_model_key;
pub(crate) use visit::{chat_action, open_chat_row};

pub(crate) const IMPORT: &str = "import049-import";
pub(crate) const NEXT: &str = "import049-next";
const SELECT_ALL: &str = "import049-select-all";
const DESELECT_ALL: &str = "import049-deselect-all";
pub(crate) const BACK: &str = "import049-back";
pub(crate) const SCAN: &str = "import049-scan";
pub(crate) const CLOSE: &str = "import049-close";
pub(crate) const WORKSPACE: &str = "import049-workspace";
pub(crate) const NEW_WORKSPACE: &str = "import049-new-workspace";

/// The key of the row at `at` among those the arrows move through on the
/// chats' page: a chat, or a project's memories and notes.
pub(crate) fn chat_key(at: usize) -> String {
    format!("import049-chat-{at}")
}

/// The keys of an Alfonso's fields on its project's page, by its place on
/// the page.
pub(crate) fn name_key(at: usize) -> String {
    format!("import049-name-{at}")
}

pub(crate) fn model_key(at: usize) -> String {
    format!("import049-model-{at}")
}

pub(crate) fn avatar_key(at: usize) -> String {
    format!("import049-avatar-{at}")
}

pub(crate) fn head_key(at: usize) -> String {
    format!("import049-head-{at}")
}

/// How many rows Page Up and Page Down move, about as many as the sheet
/// shows at once.
const PAGE: isize = 10;

/// What the keys of the run's rows start with.
const ROW: &str = "import049-row-";

/// The keys of a run row and of its button.
pub(crate) fn row_key(row: &str) -> String {
    format!("{ROW}{row}")
}

pub(crate) fn row_button_key(row: &str) -> String {
    format!("import049-row-button-{row}")
}

/// The key of a failed row's "Open the Catalog" button. Deliberately not
/// under `ROW`: `ROW` keys are the rows themselves, which arrows walk, Return
/// retries and `row_at` remembers.
pub(crate) fn row_catalog_key(row: &str) -> String {
    format!("import049-catalog-{row}")
}

pub(crate) fn rename_key(row: &str) -> String {
    format!("import049-rename-{row}")
}

pub(crate) fn retag_key(row: &str) -> String {
    format!("import049-retag-{row}")
}

/// The press on Import, sent and not yet answered, or refused.
pub(crate) struct Launching {
    pub launch: Launch,
    pub sending: bool,
    pub failure: Option<Refusal>,
}

pub struct Opened {
    pub(super) stage: Stage,
    pub(super) picks: Picks,
    pub(super) setup: Setup,
    /// Each Alfonso's name field, by the chat it continues.
    pub(super) names: HashMap<ChatRef, TextEdit>,
    /// The name field of a workspace a project's page makes.
    pub(super) workspaces: HashMap<GroupKey, TextEdit>,
    /// The control that takes the keyboard as soon as the sheet shows it
    /// again: after the installation this sheet opened, the button that
    /// opened it or the Model menu that stands there by then, and after an
    /// import that didn't start, Import.
    pub(super) returns_to: Option<String>,
    pub(super) launching: Option<Launching>,
    /// The press on Import that installs programs first, until each is
    /// ready and the import goes.
    pub(super) preparing: Option<programs::Preparing>,
    /// The programs that press installed, whose steps stay over the run's.
    pub(super) installed: Vec<&'static str>,
    /// The programs an import found missing.
    pub(super) missing: Missing,
    /// The programs whose chats were taken off Review.
    pub(super) taken: BTreeSet<&'static str>,
    /// The run this sheet started, and with what.
    started: Option<(String, Launch)>,
    /// The run the sheet shows, by Prefrontal's id.
    pub(super) run: Option<String>,
    resume: Option<source::Resume>,
    resume_failed: bool,
    /// Each new Alfonso's avatar, and each project's name, as the press on
    /// Import sent them, for the run's rows.
    pub(super) avatars: BTreeMap<ChatRef, NewAvatar>,
    pub(super) projects: BTreeMap<String, String>,
    /// Replacements typed on the run page, by the failed row they edit.
    pub(super) renames: HashMap<String, TextEdit>,
    pub(super) retags: HashMap<String, TextEdit>,
    retry_models: HashMap<String, retry_model::Pick>,
    model_refusals: HashMap<String, alfonso_core::wire::import_run::Row>,
    /// The rows whose Try again is on its way, and why one was refused.
    pub(super) retrying: BTreeSet<String>,
    pub(super) retry_failed: BTreeMap<String, RetryNotice>,
    /// What the person said of the folders that can't be projects as they
    /// stand, and where the chats went when they left the chats' page: what is
    /// read later doesn't move a project whose page they are on.
    pub(super) choices: Choices,
    pub(super) places: Option<Places>,
    pub(super) expanded: BTreeSet<GroupKey>,
    pub(super) finding: Option<String>,
    pub(super) find_notice: Option<&'static str>,
    pub(super) folder_pick_problem: Option<&'static str>,
    /// The project pages were set up without the list of projects, which
    /// says what folders are projects already.
    unlisted: bool,
    /// The page on which the projects' folders were last looked for, whether
    /// its window was the active one, and the folders.
    looked: Option<(Stage, bool, BTreeSet<String>)>,
    /// The row that last had the keyboard on the chats' page and on the
    /// run's, where Tab enters the list again.
    pub(super) chat_at: usize,
    pub(super) row_at: Option<String>,
    /// The chat’s link waits for its row before trying to scroll or focus it.
    landing: Option<alfonso_core::wire::start_status::ImportRow>,
    /// Which change of the numbers beside the projects the picks and the
    /// projects set up went along with last ([`numbered`]).
    numbered: u64,
    art: art::Art,
    /// The room under the program on each card that a missing model's line
    /// took.
    pub(super) rooms: crate::dialog::empty_models::Rooms<ChatRef>,
    /// The creature picker open under an Alfonso's card on a project's
    /// page, with the chat that Alfonso continues.
    pub(super) choosing: Option<(ChatRef, Box<crate::dialog::avatar_picker::Choosing>)>,
    /// Names each request. A test gives its own, so what it sees is the
    /// same each time.
    key: fn() -> String,
    /// Draws each new Alfonso's avatar; a test draws the same ones.
    avatar: fn() -> Option<NewAvatar>,
}

pub(super) struct RetryNotice {
    words: &'static str,
    cannot_ask: bool,
}

fn new_avatar() -> Option<NewAvatar> {
    art::random(None)
}

impl Opened {
    pub(super) fn holds_choices(&self) -> bool {
        match self.stage {
            Stage::Found => false,
            Stage::Import => {
                self.run.is_none() && (self.launching.is_some() || self.preparing.is_some())
                    || !self.renames.is_empty()
                    || !self.retags.is_empty()
                    || !self.retry_models.is_empty()
            }
            Stage::Chats | Stage::Project(_) | Stage::Review => true,
        }
    }

    pub(super) fn new() -> Self {
        Self {
            stage: Stage::Found,
            picks: Picks::default(),
            setup: Setup::default(),
            names: HashMap::new(),
            workspaces: HashMap::new(),
            returns_to: None,
            launching: None,
            preparing: None,
            installed: Vec::new(),
            missing: Missing::default(),
            taken: BTreeSet::new(),
            started: None,
            run: None,
            resume: None,
            resume_failed: false,
            avatars: BTreeMap::new(),
            projects: BTreeMap::new(),
            renames: HashMap::new(),
            retags: HashMap::new(),
            retry_models: HashMap::new(),
            model_refusals: HashMap::new(),
            retrying: BTreeSet::new(),
            retry_failed: BTreeMap::new(),
            choices: Choices::new(),
            places: None,
            expanded: BTreeSet::new(),
            finding: None,
            find_notice: None,
            folder_pick_problem: None,
            unlisted: false,
            looked: None,
            chat_at: 0,
            row_at: None,
            landing: None,
            numbered: 0,
            art: art::Art::default(),
            rooms: Default::default(),
            choosing: None,
            key: outbox::new_id,
            avatar: new_avatar,
        }
    }
}

/// The home folder, which the sheet shows folders under as `~`.
fn home() -> Option<String> {
    static HOME: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    HOME.get_or_init(|| dirs::home_dir().and_then(|path| path.into_os_string().into_string().ok()))
        .clone()
}

/// What the app knows of the registry's projects and the fleet.
pub(crate) fn known(s: &App) -> Known {
    Known::read(s.data.projects.registry.as_ref(), &s.data.fleet, home())
}

/// The chats of `scan`, which is the one [`programs::scan`] gives, by the
/// project they go into,
/// each with its row for the project's memories and notes where this
/// computer's Prefrontal takes a project without a chat.
pub(super) fn groups<'a>(
    s: &App,
    opened: &Opened,
    scan: &'a Scan,
    known: &'a Known,
) -> Vec<Group<'a>> {
    let mut groups = with_memories(s, opened, scan, known);
    places::bring(s, opened, &mut groups, known);
    groups
}

fn with_memories<'a>(s: &App, opened: &Opened, scan: &'a Scan, known: &'a Known) -> Vec<Group<'a>> {
    let mut groups = chats::groups(scan, known);
    if s.data.import049.memories_alone {
        memories::offer(
            &mut groups,
            scan,
            &programs::kept_out(s, opened),
            s.data.import049.projects.as_ref(),
            known,
        );
    }
    groups
}

/// Whether Settings and the Projects place offer the sheet: Magic Context's
/// scan found something not yet imported, or an import runs or can resume.
pub(crate) fn offered(s: &App) -> bool {
    let held = &s.data.import049;
    alfonso_core::panes::import049::found::offered(held.scan.as_ref(), held.running().is_some())
        || held.resumable().next().is_some()
}

/// Whether the command list has the row that opens the import. It also has it on
/// a computer without any old chat, because the import's first page says where
/// it looked. The row goes once every chat found has been imported.
pub(crate) fn findable(s: &App) -> bool {
    let nothing_found = matches!(&s.data.import049.scan, Some(Ok(scan)) if scan.chats.is_empty());
    s.data.import049.scan.is_none() || nothing_found || offered(s)
}

pub(super) fn opened(s: &App, which: impl Which) -> Option<&Opened> {
    match s.windows.get(which).dialog.as_ref()? {
        Dialog::Import049(opened) => Some(opened),
        _ => None,
    }
}

pub(super) fn opened_mut(s: &mut App, which: impl Which) -> Option<&mut Opened> {
    match s.windows.get_mut(which).dialog.as_mut()? {
        Dialog::Import049(opened) => Some(opened),
        _ => None,
    }
}

/// The sheet open in the window `which`, also while the dialog that chooses
/// a model covers it.
fn held(s: &App, which: impl Which) -> Option<&Opened> {
    let window = s.windows.get(which);
    window
        .dialog
        .iter()
        .chain(window.covered_dialogs.iter().map(|(dialog, _)| dialog))
        .find_map(|dialog| match dialog {
            Dialog::Import049(opened) => Some(&**opened),
            _ => None,
        })
}

/// What the sheet holds for the Fonso that continues `chat`, for the model
/// dialog over it; none once the sheet is gone or shows another page.
fn held_mut(s: &mut App, which: WindowId) -> Option<&mut Opened> {
    let window = s.windows.get_mut(which);
    window
        .dialog
        .iter_mut()
        .chain(window.covered_dialogs.iter_mut().map(|(dialog, _)| dialog))
        .find_map(|dialog| match dialog {
            Dialog::Import049(opened) => Some(&mut **opened),
            _ => None,
        })
}

/// What the sheet holds for the Fonso that continues `chat`, for the model
/// dialog over it; none once the sheet is gone or shows another page.
pub(super) fn model_choice<'a>(
    s: &'a App,
    which: WindowId,
    chat: &ChatRef,
) -> Option<choose_model::Held<'a>> {
    let sheet = held(s, which)?;
    let Stage::Project(at) = sheet.stage else {
        return None;
    };
    let alfonso = sheet
        .setup
        .projects
        .get(at)?
        .alfonsos
        .iter()
        .find(|one| one.chat == *chat)?;
    let models = &s.data.import049.models;
    let harness = setup::runs_on(alfonso)?;
    Some(choose_model::Held {
        runs_on: choose_model::RunsOn {
            computer: None,
            harness,
        },
        list: match models.get(harness) {
            Some(Listing::Failed(_)) => choose_model::List::Failed,
            _ => setup::offers(models, alfonso).map_or(choose_model::List::Reading, |list| {
                choose_model::List::Read(Offers::Listed(list))
            }),
        },
        model: setup::model_for_picker(models, alfonso),
    })
}

/// Puts `model` on the Fonso that continues `chat`, also under the model
/// dialog. Whether the sheet took it.
pub(super) fn take_model(s: &mut App, which: WindowId, chat: &ChatRef, model: &Selection) -> bool {
    let models = s.data.import049.models.clone();
    let window = s.windows.get_mut(which);
    window
        .dialog
        .iter_mut()
        .chain(window.covered_dialogs.iter_mut().map(|(dialog, _)| dialog))
        .find_map(|dialog| match dialog {
            Dialog::Import049(opened) => Some(opened),
            _ => None,
        })
        .and_then(|sheet| {
            sheet
                .setup
                .projects
                .iter_mut()
                .find_map(|project| project.alfonso_mut(chat))
        })
        .is_some_and(|alfonso| setup::pick(&models, alfonso, model))
}

/// What a window keeps of the sheet it puts away. One that showed an import
/// whose every chat is in has nothing left to come back to, and kept it would
/// stand in the way of importing more. An import that ends while its sheet is
/// away is shown once more.
pub(super) fn kept(sheet: Box<Opened>, imports: &Shown<source::Held>) -> Option<Box<Opened>> {
    let done = sheet
        .run
        .as_deref()
        .and_then(|id| Shown::peek(imports).run(id))
        .is_some_and(|run| run.state == alfonso_core::wire::import_run::RunState::Done);
    (!done).then_some(sheet)
}

/// Opens the sheet in the window `tx` runs in, with the picks this window
/// made before, or at the run going on.
pub(crate) fn open(s: &mut App, tx: &mut Tx) {
    let which = tx.window_key();
    let stashed = s.windows.get_mut(which).import049.take();
    let mut opened = stashed.map_or_else(Opened::new, |held| *held);
    // A picker left open when the sheet closed is put away unused.
    opened.choosing = None;
    opened.returns_to = None;
    opened.resume = None;
    opened.resume_failed = false;
    // An import that waited for a program doesn't start without the sheet:
    // it takes another press on Import.
    if opened.preparing.take().is_some() {
        opened.stage = Stage::Review;
    }
    if opened.retrying.is_empty()
        && opened
            .run
            .as_deref()
            .and_then(|id| s.data.import049.run(id))
            .is_some_and(|run| run.state == alfonso_core::wire::import_run::RunState::Stopped)
    {
        // A service update can make a stopped import retryable. Its watch
        // has ended, so reopening must use the new list, not the last frame.
        opened.stage = Stage::Found;
        opened.run = None;
        opened.projects.clear();
        opened.avatars.clear();
        opened.installed.clear();
        opened.started = None;
    }
    let held = Shown::quiet(&mut s.data.import049);
    held.revisit();
    held.recount();
    if opened.run.is_none()
        && opened.launching.is_none()
        && let Some(run) = s.data.import049.running()
    {
        opened.run = Some(run.import_id.clone());
        opened.installed.clear();
        opened.stage = Stage::Import;
    }
    if opened.stage != Stage::Import {
        Shown::apply(&mut s.data.import049, |held| {
            setup::revisit_models(&mut held.models)
        });
    }
    s.open_dialog(which, Dialog::Import049(Box::new(opened)));
    crate::ui::focus_when_shown(tx, crate::dialog::SURFACE);
    tx.instant();
}

/// Moves the sheet to `stage`, its keyboard to `focus`.
fn go(s: &mut App, stage: Stage, focus: &str, tx: &mut Tx) {
    if matches!(stage, Stage::Project(_))
        && opened(s, tx.window_key()).is_some_and(|sheet| sheet.stage != stage)
    {
        Shown::apply(&mut s.data.import049, |held| {
            setup::revisit_models(&mut held.models)
        });
    }
    if let Some(opened) = opened_mut(s, tx.window_key()) {
        if opened.stage == Stage::Chats && stage != Stage::Chats {
            opened.finding = None;
            opened.find_notice = None;
        }
        opened.stage = stage;
        if matches!(stage, Stage::Found | Stage::Chats) {
            opened.places = None;
        }
        // Another page can change what the next press on Import sends.
        if let Some(launching) = &mut opened.launching
            && launching
                .failure
                .as_ref()
                .is_some_and(|why| why.scan_is_old)
        {
            launching.failure = None;
        }
        // Another page puts the creature picker away unused.
        opened.choosing = None;
        crate::ui::focus_when_shown(tx, focus.to_owned());
        tx.instant();
    }
}

/// Scan again: Magic Context's scan is read anew; the picks stay.
pub(super) fn scan_again(s: &mut App, tx: &mut Tx) {
    if s.data.import049.scanning {
        return;
    }
    if opened(s, tx.window_key()).is_some_and(|sheet| sheet.stage == Stage::Chats) {
        source::rescan_folders(s);
    } else {
        source::scan(s);
    }
    tx.instant();
}

/// Back to the first page after a start that was refused because a chat had
/// come already, with the scan read anew.
pub(super) fn scan_after_refusal(s: &mut App, tx: &mut Tx) {
    source::scan_is_old(s);
    go(s, Stage::Found, crate::dialog::SURFACE, tx);
}

/// Refresh just the selected run. This action neither starts an import nor
/// retries a row, even when only one chat stopped.
fn resume(s: &mut App, id: &str, tx: &mut Tx) {
    if tx.key_repeat()
        || !opened(s, tx.window_key())
            .is_some_and(|o| o.stage == Stage::Found && o.resume.is_none())
        || !s.data.import049.resumable().any(|r| r.import_id == id)
    {
        return;
    }
    let read = source::resume(s, id);
    let sheet = opened_mut(s, tx.window_key()).expect("open import sheet");
    sheet.resume_failed = false;
    sheet.resume = Some(read);
    tx.instant();
}

fn take_resume(s: &mut App, tx: &mut Tx) -> bool {
    let which = tx.window_key();
    if opened(s, which).is_none_or(|sheet| sheet.resume.is_none()) {
        return false;
    }
    let Some(sheet) = opened_mut(s, which) else {
        return false;
    };
    if sheet.stage != Stage::Found {
        sheet.resume = None;
        return false;
    }
    let Some(reply) = sheet.resume.as_mut().and_then(source::Resume::take) else {
        return false;
    };
    sheet.resume = None;
    let Some(run) = reply.filter(|run| {
        wanted(s).follow.is_none()
            && s.data.import049.running().is_none()
            && s.data
                .import049
                .resumable()
                .any(|listed| listed.import_id == run.import_id)
    }) else {
        opened_mut(s, which)
            .expect("open import sheet")
            .resume_failed = true;
        return true;
    };
    let id = run.import_id.clone();
    let projects = run
        .rows
        .iter()
        .filter_map(|row| {
            let project = row.project_id.as_ref()?;
            let name = &s.data.projects.registry.as_ref()?.project(project)?.name;
            Some((project.clone(), name.clone()))
        })
        .collect();
    Shown::apply(&mut s.data.import049, |held| held.followed.take(run));
    let sheet = opened_mut(s, which).expect("open import sheet");
    sheet.run = Some(id);
    sheet.installed.clear();
    sheet.projects = projects;
    sheet.renames.clear();
    sheet.retags.clear();
    sheet.retry_failed.clear();
    go(s, Stage::Import, CLOSE, tx);
    true
}

/// Pick chats: the chats' page, the keyboard on its first row.
pub(super) fn pick_chats(s: &mut App, tx: &mut Tx) {
    let Some(opened) = opened(s, tx.window_key()).filter(|opened| opened.resume.is_none()) else {
        return;
    };
    let first = if places::any_to_pick(s, opened) {
        places::focus_key(&places::order(s, opened).unwrap_or_default(), 0)
    } else {
        BACK.to_owned()
    };
    go(s, Stage::Chats, &first, tx);
}

/// Picks or unpicks a chat.
pub(super) fn toggle(s: &mut App, chat: &ChatRef, tx: &mut Tx) {
    let Some(scan) = opened(s, tx.window_key())
        .and_then(|opened| programs::scan(s, opened))
        .map(Cow::into_owned)
    else {
        return;
    };
    if let Some(opened) = opened_mut(s, tx.window_key())
        && opened.picks.toggle(chat, &scan)
    {
        tx.instant();
    }
}

/// Ticks or unticks the memories and notes of project `key`.
pub(super) fn toggle_memories(s: &mut App, key: &GroupKey, tx: &mut Tx) {
    let which = tx.window_key();
    let Some(sheet) = opened(s, which) else {
        return;
    };
    let Some(scan) = programs::scan(s, sheet).map(Cow::into_owned) else {
        return;
    };
    let known = known(s);
    let groups = groups(s, sheet, &scan, &known);
    let Some(scan) = places::scan(s, sheet).map(Cow::into_owned) else {
        return;
    };
    let folders = places::folders(s, sheet, &scan, &known);
    // An old project's row stands under its folder, which is no project here.
    if let Some(group) = groups
        .iter()
        .chain(&folders.groups)
        .find(|group| group.key == *key && group.memories.is_some())
        .cloned()
        && let Some(opened) = opened_mut(s, which)
        && opened.picks.toggle_memories(&group)
    {
        tx.instant();
    }
}

/// Only change this window's draft. The projects are still prepared by Next.
fn set_all(s: &mut App, select: bool, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let Some(scan) = opened(s, tx.window_key())
        .filter(|opened| opened.stage == Stage::Chats)
        .and_then(|opened| programs::scan(s, opened))
        .map(Cow::into_owned)
    else {
        return;
    };
    let known = known(s);
    let groups =
        opened(s, tx.window_key()).map_or_else(Vec::new, |opened| groups(s, opened, &scan, &known));
    let marked = opened(s, tx.window_key())
        .and_then(|opened| places::scan(s, opened))
        .map(Cow::into_owned);
    let folders = opened(s, tx.window_key())
        .zip(marked.as_ref())
        .map_or_else(Vec::new, |(opened, scan)| {
            places::folders(s, opened, scan, &known).groups
        });
    if let Some(opened) = opened_mut(s, tx.window_key()) {
        opened.picks.set_all(&scan, select);
        opened.picks.set_all_memories(&groups, select);
        let old: Vec<Group> = folders
            .into_iter()
            .filter(|group| group.going.is_some())
            .collect();
        opened.picks.set_all_memories(&old, select);
        crate::ui::focus(tx, if select { DESELECT_ALL } else { SELECT_ALL });
        tx.instant();
    }
}

/// Where the keyboard goes on the page of `project`: its first name field,
/// or without a chat its Workspace menu, or Next when nothing is to choose.
fn page_focus(project: &setup::Project, groups: &[Group]) -> String {
    let kept = || {
        groups
            .iter()
            .find(|group| group.key == project.key)
            .is_some_and(|group| setup::kept_workspace(group).is_some())
    };
    if !project.alone() {
        name_key(0)
    } else if kept() {
        NEXT.into()
    } else {
        WORKSPACE.into()
    }
}

/// Set up the projects: a page for each project the picks reach, each
/// Alfonso with a name field and a new avatar.
pub(super) fn set_up(s: &mut App, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    let focus = fill(s, which);
    // The projects are set up anew from the picks, so no chat was taken off
    // Review yet.
    if let Some(opened) = opened_mut(s, which) {
        opened.taken.clear();
    }
    if let Some(focus) = focus {
        go(s, Stage::Project(0), &focus, tx);
    }
}

/// Sets the project pages of the sheet in `which` up from the picks and what
/// is known of their folders now, and gives the control that the first page
/// starts on. None when there is no page to show.
fn fill(s: &mut App, which: WindowId) -> Option<String> {
    let scan = programs::scan(s, opened(s, which)?)?.into_owned();
    let known = known(s);
    let groups = groups(s, opened(s, which)?, &scan, &known);
    let places = places::now(s, opened(s, which)?);
    let unlisted = s.data.projects.registry.is_none();
    let opened = opened_mut(s, which)?;
    opened.places = Some(places);
    opened.unlisted = unlisted;
    let make = opened.avatar;
    let mut failed = false;
    opened.setup.follow(&groups, &opened.picks, || {
        make().unwrap_or_else(|| {
            failed = true;
            NewAvatar {
                kind: String::new(),
                genome: std::sync::Arc::from([]),
                version: None,
            }
        })
    });
    if failed || opened.setup.projects.is_empty() {
        return None;
    }
    for alfonso in opened.setup.projects.iter().flat_map(|one| &one.alfonsos) {
        opened
            .names
            .entry(alfonso.chat.clone())
            .or_insert_with(|| TextEdit::new(alfonso.name.clone()));
    }
    Some(page_focus(&opened.setup.projects[0], &groups))
}

/// Gives the page of the folder `old` to the project `new`, which it is now,
/// with everything the person set on it.
fn became(sheet: &mut Opened, old: &GroupKey, new: GroupKey) {
    sheet.setup.renamed(old, &new);
    sheet.picks.renamed(old, &new);
    if let Some(field) = sheet.workspaces.remove(old) {
        sheet.workspaces.insert(new, field);
    }
}

/// Without the list of projects every folder has a page as one that isn't a
/// project yet. Once the list is there, the pages of a sheet past the chats
/// are set up from it: a folder that is a project becomes that project, in the
/// workspace the project is in, and each chat keeps its name, model and
/// creature.
fn follow_list(s: &mut App, which: WindowId) -> bool {
    let Some(sheet) = opened(s, which)
        .filter(|sheet| sheet.unlisted && matches!(sheet.stage, Stage::Project(_) | Stage::Review))
    else {
        return false;
    };
    let Some(rows) = s.data.projects.registry.as_ref().map(|list| &list.projects) else {
        return false;
    };
    let mut known = Vec::new();
    for page in &sheet.setup.projects {
        let GroupKey::Folder(path) = &page.key else {
            continue;
        };
        let row = rows.iter().flatten().find(|row| {
            let folders = alfonso_core::panes::projects::folders(row);
            folders.iter().any(|folder| folder.path == path.as_str())
        });
        if let Some(row) = row
            && let Some(id) = row.id()
        {
            let project = GroupKey::Project(id.to_owned());
            known.push((page.key.clone(), project, row.workspace_id.clone()));
        }
    }
    let sheet = opened_mut(s, which).expect("checked the sheet");
    sheet.unlisted = false;
    for (old, new, workspace) in known {
        became(sheet, &old, new.clone());
        let at = sheet.setup.projects.iter().position(|page| page.key == new);
        if let Some(at) = at
            && let Some(workspace) = workspace
        {
            sheet
                .setup
                .pick_workspace(at, Workspace::Existing(workspace));
        }
    }
    // The page in sight, to stay on it.
    let shown = match sheet.stage {
        Stage::Project(at) => sheet.setup.projects.get(at).cloned(),
        _ => None,
    };
    if fill(s, which).is_none() {
        return true;
    }
    let sheet = opened_mut(s, which).expect("checked the sheet");
    let pages = &sheet.setup.projects;
    let at = match shown {
        Some(shown) => {
            let chat = shown.alfonsos.first().map(|one| &one.chat);
            let same = |page: &setup::Project| {
                page.key == shown.key || page.alfonsos.iter().any(|one| Some(&one.chat) == chat)
            };
            Some(pages.iter().position(same).unwrap_or_default())
        }
        // Review can't import a project with no workspace: its page asks.
        None => pages
            .iter()
            .position(|page| page.workspace == Workspace::Unpicked),
    };
    if let Some(at) = at {
        if sheet.stage == Stage::Review {
            sheet.returns_to = Some(WORKSPACE.into());
        }
        sheet.stage = Stage::Project(at);
    }
    true
}

/// Next on a project's page: the next page, or the review after the last.
pub(super) fn next_project(s: &mut App, at: usize, tx: &mut Tx) {
    let Some(opened) = opened(s, tx.window_key()) else {
        return;
    };
    let Some(scan) = programs::scan(s, opened) else {
        return;
    };
    let known = known(s);
    let groups = groups(s, opened, &scan, &known);
    let models = &s.data.import049.models;
    let Some((project, group)) = opened.setup.projects.get(at).and_then(|project| {
        Some((
            project,
            groups.iter().find(|group| group.key == project.key)?,
        ))
    }) else {
        return;
    };
    // While a creature is being chosen, the page waits for Use or Cancel.
    let stands = programs::stands(s, opened);
    if folders::looked_gone(s, project) {
        return;
    }
    if setup::missing(project, group, &opened.setup, models, stands).is_some()
        || opened.choosing.is_some()
    {
        return;
    }
    if let Some(next) = opened.setup.projects.get(at + 1) {
        let focus = page_focus(next, &groups);
        let mut setup = opened.setup.clone();
        setup.start_with_the_last(at + 1, &groups);
        if let Some(sheet) = opened_mut(s, tx.window_key()) {
            sheet.setup = setup;
        }
        go(s, Stage::Project(at + 1), &focus, tx);
    } else {
        go(s, Stage::Review, IMPORT, tx);
        let which = s.windows.id_of(tx.window_key());
        programs::settle(s, which);
    }
}

/// Back: the page before.
pub(super) fn back(s: &mut App, tx: &mut Tx) {
    let Some(stage) = opened(s, tx.window_key()).map(|opened| opened.stage) else {
        return;
    };
    match stage {
        Stage::Chats => go(s, Stage::Found, NEXT, tx),
        Stage::Project(0) => {
            let first = opened(s, tx.window_key())
                .and_then(|sheet| places::order(s, sheet))
                .filter(|order| !order.is_empty())
                .map_or_else(|| BACK.to_owned(), |order| places::focus_key(&order, 0));
            go(s, Stage::Chats, &first, tx);
        }
        Stage::Project(at) => go(s, Stage::Project(at - 1), NEXT, tx),
        Stage::Review => {
            let pages = opened(s, tx.window_key()).map_or(0, |one| one.setup.projects.len());
            match pages.checked_sub(1) {
                Some(last) => go(s, Stage::Project(last), NEXT, tx),
                None => go(s, Stage::Chats, BACK, tx),
            }
        }
        // A program that couldn't be installed: Review again, where the
        // picks can change.
        Stage::Import => {
            if let Some(opened) = opened_mut(s, tx.window_key())
                && opened
                    .preparing
                    .as_ref()
                    .is_some_and(|held| held.installs.failed())
            {
                opened.preparing = None;
                go(s, Stage::Review, IMPORT, tx);
            }
        }
        Stage::Found => {}
    }
}

/// Changes the Alfonso continuing `chat`, on a project's page.
pub(super) fn change_alfonso(
    s: &mut App,
    which: impl Which,
    chat: &ChatRef,
    change: impl FnOnce(&mut setup::Alfonso, &alfonso_core::panes::import049::setup::Models) -> bool,
) -> bool {
    let models = s.data.import049.models.clone();
    let Some(opened) = opened_mut(s, which) else {
        return false;
    };
    opened
        .setup
        .projects
        .iter_mut()
        .find_map(|project| project.alfonso_mut(chat))
        .is_some_and(|alfonso| change(alfonso, &models))
}

/// Changes the project of the page at `at`.
pub(super) fn change_project(
    s: &mut App,
    which: impl Which,
    at: usize,
    change: impl FnOnce(&mut setup::Project) -> bool,
) -> bool {
    opened_mut(s, which)
        .and_then(|opened| opened.setup.projects.get_mut(at))
        .is_some_and(change)
}

/// Changes the workspace of a project's page. A name's field that `change`
/// left without its words, or gave to another page, is made anew from them.
pub(super) fn change_workspace(
    s: &mut App,
    which: impl Which,
    change: impl FnOnce(&mut Setup) -> bool,
) -> bool {
    let Some(opened) = opened_mut(s, which) else {
        return false;
    };
    let changed = change(&mut opened.setup);
    let setup = &opened.setup;
    opened
        .workspaces
        .retain(|key, field| setup.typed(key) == field.text);
    changed
}

/// Another avatar: a new random creature for the Alfonso continuing `chat`.
pub(super) fn another_avatar(s: &mut App, chat: &ChatRef, tx: &mut Tx) {
    let Some(make) = opened(s, tx.window_key()).map(|opened| opened.avatar) else {
        return;
    };
    let Some(avatar) = make() else {
        return;
    };
    if change_alfonso(s, tx.window_key(), chat, |alfonso, _| {
        alfonso.avatar = avatar;
        true
    }) {
        tx.instant();
    }
}

/// What Review shows now, as one press on Import sends it, including edits
/// made after a refused start.
fn reviewed(s: &App, opened: &Opened) -> Option<Launch> {
    let scan = programs::scan(s, opened)?;
    let known = known(s);
    Launch::from_review(
        &opened.setup,
        &groups(s, opened, &scan, &known),
        s.data.projects.registry.as_ref()?,
        &s.data.import049.models,
        opened.key,
        opened.launching.as_ref().map(|held| &held.launch),
        Served {
            together: s.data.import049.registers_together,
            old_projects: s.data.import049.old_projects,
        },
    )
}

/// A routing reply can change a recommendation while the review is open.
/// The button only acts on the model choices shown when it was drawn.
fn review_models(s: &App, opened: &Opened) -> Vec<(ChatRef, Option<Selection>)> {
    let models = &s.data.import049.models;
    opened
        .setup
        .projects
        .iter()
        .flat_map(|project| &project.alfonsos)
        .map(|one| (one.chat.clone(), setup::model(models, one)))
        .collect()
}

/// The one press on Import: the gate lets it through once for everything
/// the review shows now, and for installing the programs its first lines
/// name.
fn import(s: &mut App, tx: &mut Tx, shown_models: &[(ChatRef, Option<Selection>)]) {
    let which = s.windows.id_of(tx.window_key());
    let Some(opened) = opened(s, which) else {
        return;
    };
    if opened.stage != Stage::Review
        || opened.launching.as_ref().is_some_and(|one| one.sending)
        || programs::off_words(s, opened).is_some()
        || review_models(s, opened).as_slice() != shown_models
        || opened
            .setup
            .projects
            .iter()
            .any(|project| folders::looked_gone(s, project))
    {
        return;
    }
    let held = &s.data.harness_programs.programs;
    let installs = Installs::for_import(&opened.setup, held, &opened.missing);
    let left = installs
        .as_ref()
        .map_or_else(Vec::new, |installs| installs.left(held));
    let Some(launch) = reviewed(s, opened) else {
        return;
    };
    if !source::can_call(s) {
        // The press would end in nothing. It isn't kept for later either.
        opened_mut(s, which)
            .expect("the sheet that imported")
            .launching = Some(Launching {
            launch,
            sending: false,
            failure: Some(Refusal::unsent()),
        });
        tx.instant();
        return;
    }
    if !s.allows(IMPORT, &launch.operation_after(&left), tx) {
        return;
    }
    let opened = opened_mut(s, which).expect("the sheet that imported");
    opened.stage = Stage::Import;
    if let Some(installs) = installs {
        // The earlier press's failure no longer stands in Review's foot.
        if let Some(earlier) = &mut opened.launching {
            earlier.failure = None;
        }
        opened.preparing = Some(programs::Preparing { launch, installs });
        programs::step(s, which);
    } else {
        opened.launching = Some(Launching {
            launch: launch.clone(),
            sending: true,
            failure: None,
        });
        source::launch(s, launch);
    }
    crate::ui::focus_when_shown(tx, CLOSE);
    tx.instant();
}

/// Open on a ready row: the Alfonso, in place of the sheet.
pub(super) fn open_alfonso(s: &mut App, agent: &str, tx: &mut Tx) {
    s.close_dialog(tx.window_key());
    s.show_alfonso(agent, tx);
}

/// Open on a project that came without a chat: its memories, in place of the
/// sheet.
fn open_memories(s: &mut App, project: String, tx: &mut Tx) {
    s.close_dialog(tx.window_key());
    crate::magic_context::open_memories(s, project, tx);
}

/// The run as the sheet shows it: each project named as the press on Import
/// sent it, each supervisor by agent id, from the fleet or by the last name
/// this run saw for it. The fleet is only looked up, for the supervisors the
/// rows name.
pub(super) fn run_view(
    s: &App,
    projects: &BTreeMap<String, String>,
    run: &alfonso_core::wire::import_run::Run,
) -> rows::View {
    static NONE: BTreeMap<String, String> = BTreeMap::new();
    let fleet = &s.data.fleet.agents;
    let now = |id: &str| fleet.get(id).map(|agent| agent.display_name.as_str());
    let seen = s
        .data
        .import049
        .supervisors
        .get(&run.import_id)
        .unwrap_or(&NONE);
    let programs = &s.data.harness_programs.programs;
    rows::view(
        run,
        projects,
        rows::Supervisors {
            now: &now,
            seen,
            installable: &|program| programs.installable(program),
            counts: s.data.import049.memories_alone,
            model_name: &|harness, model| {
                setup::retry_label(
                    &s.data.import049.models,
                    harness,
                    model,
                    &s.data.model_names,
                    false,
                )
                .name
            },
        },
    )
}

/// What a run row's button does, by the row's id.
pub(super) fn press_row(s: &mut App, row: &str, tx: &mut Tx) {
    if opened(s, tx.window_key()).is_some_and(|opened| opened.preparing.is_some()) {
        programs::again(s, row, tx);
        return;
    }
    let Some(import) = opened(s, tx.window_key()).and_then(|opened| opened.run.clone()) else {
        return;
    };
    let projects = opened(s, tx.window_key())
        .map(|one| one.projects.clone())
        .unwrap_or_default();
    let Some(run) = s.data.import049.run(&import) else {
        return;
    };
    let view = run_view(s, &projects, run);
    let button = view
        .groups
        .iter()
        .flat_map(|group| &group.lines)
        .find(|line| line.row == row)
        .and_then(|line| line.button.clone());
    match button {
        Some(Button::Open(agent)) => open_alfonso(s, &agent, tx),
        Some(Button::Memories(project)) => open_memories(s, project, tx),
        Some(Button::TryAgain) | None => {}
    }
}

/// Open the Catalog on the package of the row's failed persona install: the
/// sheet closes and the Catalog opens with that package picked under
/// Personas. This changes nothing outside the app, so it passes no gate. The
/// import itself is not cancelled or retried; the window keeps the sheet so
/// Settings and Projects open it again as after any close.
pub(super) fn open_catalog(s: &mut App, row: &str, tx: &mut Tx) {
    let Some(opened) = opened(s, tx.window_key())
        .filter(|opened| opened.stage == Stage::Import && opened.preparing.is_none())
    else {
        return;
    };
    let projects = opened.projects.clone();
    let Some(import) = opened.run.clone() else {
        return;
    };
    let Some(package) = s.data.import049.run(&import).and_then(|run| {
        run_view(s, &projects, run)
            .groups
            .into_iter()
            .flat_map(|group| group.lines)
            .find(|line| line.row == row)
            .and_then(|line| line.catalog_package)
    }) else {
        return;
    };
    crate::panes::catalog::open_package(
        s,
        alfonso_core::panes::catalog::Chip::Personas,
        &package,
        tx,
    );
}

/// The rows the arrows move through on the run's page, in order.
fn run_rows(s: &App, which: impl Which) -> Vec<String> {
    let Some(opened) = opened(s, which) else {
        return Vec::new();
    };
    let run = opened
        .run
        .as_deref()
        .filter(|_| opened.preparing.is_none())
        .and_then(|id| s.data.import049.run(id));
    let rows = run.map(|run| run_view(s, &opened.projects, run).groups);
    programs::steps(s, opened)
        .into_iter()
        .chain(rows.into_iter().flatten().flat_map(|group| group.lines))
        .map(|line| line.row)
        .collect()
}

/// The sheet's keys before what holds the keyboard inside it: on the
/// chats' page the arrows move through the rows and Space picks; on the
/// run's page the arrows move through the rows and Return does what the
/// row's button does.
pub(super) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(stage) = opened(s, tx.window_key()).map(|opened| opened.stage) else {
        return false;
    };
    if avatar::key(s, ev, tx) {
        return true;
    }
    if ev.mods != Mods::default() {
        return false;
    }
    let focused = tx.focused().map(str::to_owned);
    // How many rows a key moves; the ends of a list keep the row inside it.
    let by = match &ev.key {
        Key::Up => Some(-1),
        Key::Down => Some(1),
        Key::PageUp => Some(-PAGE),
        Key::PageDown => Some(PAGE),
        Key::Home => Some(isize::MIN),
        Key::End => Some(isize::MAX),
        _ => None,
    }
    // Only the arrows lead into a list from elsewhere on the page.
    .filter(|by| {
        by.abs_diff(0) == 1
            || focused
                .as_deref()
                .is_some_and(|key| key.starts_with("import049-chat-") || key.starts_with(ROW))
    });
    match stage {
        Stage::Chats => {
            let Some(sheet) = opened(s, tx.window_key()) else {
                return false;
            };
            let Some(order) = places::order(s, sheet) else {
                return false;
            };
            let at = focused
                .as_deref()
                .and_then(|key| places::focused_at(&order, key));
            match &ev.key {
                _ if by.is_some() => {
                    let by = by.unwrap_or_default();
                    let next = chats::step(&order, at.and_then(|at| order.get(at)), by);
                    if let Some(place) =
                        next.and_then(|next| order.iter().position(|one| *one == next))
                    {
                        // A long list builds only the rows near sight, so a
                        // row far off is scrolled to first.
                        tx.scroll_into_view(places::scroll_key(&order, place));
                        crate::ui::focus_when_shown(tx, places::focus_key(&order, place));
                        tx.instant();
                    }
                    true
                }
                Key::Right | Key::Left => {
                    let Some(Place::Goes(project)) = at.and_then(|at| order.get(at)) else {
                        return false;
                    };
                    places::expand(s, project, Some(ev.key == Key::Right), tx)
                }
                Key::Text(text) if text == " " => {
                    let Some(place) = at
                        .and_then(|at| order.get(at))
                        .filter(|place| !matches!(place, Place::Section(_)))
                        .cloned()
                    else {
                        return false;
                    };
                    // Taken here, before the row sees it, so one Space is
                    // one pick whatever the row does with it.
                    if !tx.key_repeat() {
                        match place {
                            Place::Chat(chat) => toggle(s, &chat, tx),
                            Place::Memories(project) => toggle_memories(s, &project, tx),
                            Place::Goes(project) => places::toggle_folder(s, &project, tx),
                            Place::Section(_) => {}
                        }
                    }
                    true
                }
                _ => false,
            }
        }
        Stage::Import => {
            let rows = run_rows(s, tx.window_key());
            let at = focused
                .as_deref()
                .and_then(|key| key.strip_prefix(ROW))
                .and_then(|row| rows.iter().position(|one| one == row));
            match &ev.key {
                _ if by.is_some() && (at.is_some() || by.is_some_and(|by| by.abs_diff(0) == 1)) => {
                    let by = by.unwrap_or_default();
                    let last = rows.len().saturating_sub(1);
                    let next = match at {
                        Some(at) => at.saturating_add_signed(by).min(last),
                        None if by < 0 => last,
                        None => 0,
                    };
                    if let Some(row) = rows.get(next) {
                        crate::ui::focus(tx, row_key(row));
                        tx.instant();
                    }
                    true
                }
                _ => false,
            }
        }
        _ => false,
    }
}

/// Takes the launch's and the retries' answers for the sheet in this
/// window, open or closed.
fn take_answers(s: &mut App, which: WindowId) -> bool {
    if s.data.import049.answers.is_empty() {
        return false;
    }
    let mut changed = false;
    let mut cannot_ask = false;
    let answers = std::mem::take(&mut Shown::quiet(&mut s.data.import049).answers);
    let mut later = Vec::new();
    for answer in answers {
        let current_row = match &answer {
            Answer::Retried(row, Err(RetryFailure::Refused { code, .. }))
                if code == "model_not_allowed" =>
            {
                let sheet = held(s, which);
                sheet
                    .and_then(|sheet| retry_model::row(s, sheet, row))
                    .cloned()
            }
            _ => None,
        };
        let window = s.windows.get_mut(which);
        let sheet = match window.dialog.as_mut() {
            Some(Dialog::Import049(opened)) => Some(&mut **opened),
            _ => window.import049.as_deref_mut(),
        };
        let Some(sheet) = sheet else {
            later.push(answer);
            continue;
        };
        match answer {
            Answer::Launched(launch, result)
                if sheet
                    .launching
                    .as_ref()
                    .is_some_and(|held| held.launch.key == launch.key) =>
            {
                match result {
                    Ok(started) => {
                        sheet.avatars = launch.avatars.clone();
                        sheet.projects = launch.projects.clone();
                        sheet.run = Some(started.import_id.clone());
                        sheet.started = Some((started.import_id, *launch));
                        sheet.launching = None;
                    }
                    Err(refusal) => {
                        cannot_ask |= refusal.cannot_ask;
                        let first = if refusal.scan_is_old { SCAN } else { IMPORT };
                        sheet.launching = Some(Launching {
                            launch: *launch,
                            sending: false,
                            failure: Some(refusal),
                        });
                        sheet.stage = Stage::Review;
                        sheet.returns_to = Some(first.into());
                    }
                }
                changed = true;
            }
            Answer::Retried(row, result) if sheet.retrying.contains(&row) => {
                sheet.retrying.remove(&row);
                if let Some(refused) = current_row {
                    sheet.retry_models.remove(&row);
                    sheet.model_refusals.insert(row.clone(), refused);
                }
                if let Err(failure) = result {
                    let stopped = matches!(
                        failure,
                        RetryFailure::Refused {
                            cannot_ask: true,
                            ..
                        }
                    );
                    cannot_ask |= stopped;
                    sheet.retry_failed.insert(
                        row.clone(),
                        RetryNotice {
                            words: rows::retry_words(&failure),
                            cannot_ask: stopped,
                        },
                    );
                } else {
                    sheet.renames.remove(&row);
                    sheet.retags.remove(&row);
                    sheet.retry_models.remove(&row);
                }
                changed = true;
            }
            other => later.push(other),
        }
    }
    if !later.is_empty() {
        Shown::quiet(&mut s.data.import049).answers.extend(later);
    }
    if cannot_ask {
        // The card gives the settings' advice for a computer that can't ask,
        // which is read anew.
        s.data.operator_prompt_after_refusal(true);
        s.wake_for_poll();
    }
    changed
}

pub(crate) fn drop_cannot_ask(opened: &mut Opened) -> bool {
    let install_stopped = opened
        .preparing
        .as_ref()
        .is_some_and(|preparing| preparing.installs.cannot_ask_step().is_some());
    if install_stopped {
        // The old press already stopped. Return to the review rather than
        // letting the unfinished installation or import run on that press.
        opened.preparing = None;
        opened.stage = Stage::Review;
        opened.returns_to = Some(IMPORT.into());
    }
    let retries = opened.retry_failed.len();
    opened.retry_failed.retain(|_, notice| !notice.cannot_ask);
    let changed = install_stopped || retries != opened.retry_failed.len();
    let Some(launching) = opened.launching.as_mut() else {
        return changed;
    };
    if !launching
        .failure
        .as_ref()
        .is_some_and(|refusal| refusal.cannot_ask)
    {
        return changed;
    }
    // Keep the launch: it records the project changes that already went through.
    launching.failure = launching
        .failure
        .take()
        .and_then(Refusal::after_operator_setup);
    true
}

/// What every window wants read for the sheet.
fn wanted(s: &App) -> source::Wanted {
    use crate::views::Component;
    let mut wanted = source::Wanted::default();
    for window in s.windows.ids() {
        wanted.offering |= s
            .shown_panes(window)
            .iter()
            .any(|(_, component)| matches!(component, Component::Settings | Component::Projects));
        let Some(opened) = opened(s, window) else {
            continue;
        };
        wanted.sheet = true;
        if opened.stage == Stage::Import {
            wanted.follow = wanted.follow.take().or_else(|| opened.run.clone());
            add_lists(&mut wanted.models, retry_model::needed(s, opened).collect());
        }
        if opened.stage == Stage::Found {
            add_lists(&mut wanted.models, found_model_harnesses(s, opened));
        }
        add_lists(&mut wanted.models, setup::models_needed(&opened.setup));
        add_lists(&mut wanted.unmet, unmet(s, opened));
    }
    wanted
}

/// The first page may make a claim about sign-ins only on a routing version
/// that can answer definitively, and only about the programs that can import.
fn found_model_harnesses(s: &App, opened: &Opened) -> Vec<&'static str> {
    let routing = programs::stands(s, opened).routing;
    if alfonso_core::wire::head_model::EmptyReason::definite_no_login_fits(routing)
        && let Some(Ok(scan)) = s.data.import049.fresh_scan()
    {
        return found::model_harnesses(scan, &programs::kept_out(s, opened));
    }
    Vec::new()
}

/// Adds `harnesses` to `lists`, each once, with the runner that routing lists
/// its models for.
fn add_lists(lists: &mut Vec<(&'static str, &'static str)>, harnesses: Vec<&'static str>) {
    for harness in harnesses {
        let runner = if harness == "broca" {
            "broca"
        } else {
            "thalamus-harness"
        };
        if !lists.contains(&(runner, harness)) {
            lists.push((runner, harness));
        }
    }
}

/// The harnesses whose list leaves the project's page that `opened` shows
/// without a model.
fn unmet(s: &App, opened: &Opened) -> Vec<&'static str> {
    let Stage::Project(at) = opened.stage else {
        return Vec::new();
    };
    opened
        .setup
        .projects
        .get(at)
        .map_or_else(Vec::new, |project| {
            no_model_rules::unmet(project, &s.data.import049.models)
        })
}

/// How long until a list that left a page without a model is read again.
pub(crate) fn models_due(s: &App) -> Option<std::time::Duration> {
    let mut lists = Vec::new();
    for window in s.windows.ids() {
        if let Some(opened) = opened(s, window) {
            add_lists(&mut lists, unmet(s, opened));
        }
    }
    source::unmet_due(s, &lists)
}

/// How long until the sheet has something to read again: such a list, or the
/// import after a Try again whose answer got lost.
pub(crate) fn reads_due(s: &App) -> Option<std::time::Duration> {
    let check = source::check_due(s, || wanted(s).follow);
    models_due(s).into_iter().chain(check).min()
}

/// The project list may catch up after the registry writes succeeded but
/// the import didn't start. Follow the new ids without losing the edits or
/// invalidating the dialog on every poll.
fn follow_registrations(s: &mut App, which: WindowId) -> bool {
    let Some(sheet) = opened(s, which) else {
        return false;
    };
    let Some(held) = sheet.launching.as_ref().filter(|attempt| !attempt.sending) else {
        return false;
    };
    let Some(listing) = &s.data.projects.registry else {
        return false;
    };
    let mut changes = Vec::new();
    for (at, project) in sheet.setup.projects.iter().enumerate() {
        let id = match &project.key {
            GroupKey::Folder(path) => held.launch.registered_id(listing, path),
            GroupKey::Project(_) => None,
        };
        let workspace = match &project.workspace {
            Workspace::New(key) => held
                .launch
                .created_workspace_id(listing, sheet.setup.new_name(key)),
            _ => None,
        };
        if id.is_some() || workspace.is_some() {
            changes.push((at, id.map(str::to_owned), workspace.map(str::to_owned)));
        }
    }
    if changes.is_empty() {
        return false;
    }
    let sheet = opened_mut(s, which).expect("the sheet with a refused start");
    for (at, id, workspace) in changes {
        if let Some(id) = id {
            let old = sheet.setup.projects[at].key.clone();
            became(sheet, &old, GroupKey::Project(id));
        }
        if let Some(id) = workspace {
            // Each project that picked it is among the changes.
            sheet.setup.projects[at].workspace = Workspace::Existing(id);
        }
    }
    true
}

/// Applies the import's answers, starts the reads the windows want, gives
/// new chats their first picks and takes drawn avatars. True when the
/// window draws something new.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let which = s.windows.id_of(tx.window_key());
    let wanted = wanted(s);
    let place = numbered::focused_row(s, which, tx);
    let mut changed = source::poll(s, wanted);
    changed |= numbered::follow(s, which, place, tx);
    changed |= take_answers(s, which);
    changed |= programs::nothing_came(s, which, tx);
    changed |= programs::settle(s, which);
    changed |= programs::step(s, which);
    changed |= take_resume(s, tx);
    changed |= retry_model::forget_withdrawn(s, which);
    changed |= visit::land(s, which, tx);
    // The registry's list says which folders are projects already.
    if opened(s, which).is_some() {
        crate::panes::projects::read_list(s);
        changed |= follow_list(s, which);
        changed |= follow_registrations(s, which);
    }
    if let Some(Ok(scan)) = s.data.import049.fresh_scan()
        && opened(s, which).is_some_and(|opened| opened.picks.unseen(scan))
    {
        let scan = scan.clone();
        if let Some(opened) = opened_mut(s, which) {
            opened.picks.seed(&scan);
            changed = true;
        }
    }
    // A model that comes puts the Model menu where the button of the empty list
    // stood. It is another element, so the keyboard is handed to it.
    if changed
        && let Some(at) = (0..page_size(s, which)).find(|at| {
            tx.focused()
                .is_some_and(|focused| focused == model_key(*at))
        })
    {
        crate::ui::focus_when_shown(tx, model_key(at));
    }
    if opened(s, which).is_some_and(|sheet| sheet.returns_to.is_some())
        && let Some(key) = opened_mut(s, which).and_then(|sheet| sheet.returns_to.take())
    {
        crate::ui::focus_when_shown(tx, key);
    }
    folders::look(s, which);
    changed |= keep_row(s, which, tx);
    changed |= refresh_art(s, which);
    changed |= avatar::refresh(s, which);
    if changed {
        tx.instant();
    }
    changed
}

/// How many Fonsos the project's page on screen has; none on another page.
fn page_size(s: &App, which: WindowId) -> usize {
    let Some(sheet) = opened(s, which) else {
        return 0;
    };
    match sheet.stage {
        Stage::Project(at) => sheet
            .setup
            .projects
            .get(at)
            .map_or(0, |project| project.alfonsos.len()),
        _ => 0,
    }
}

/// Notes the row of a list that has the keyboard, so that Tab comes back to
/// it. True when it is another one, which the list then draws as its stop.
fn keep_row(s: &mut App, which: WindowId, tx: &Tx) -> bool {
    let Some(sheet) = opened(s, which) else {
        return false;
    };
    let Some(focused) = tx.focused() else {
        return false;
    };
    match sheet.stage {
        Stage::Chats => {
            let at = focused
                .strip_prefix("import049-chat-")
                .and_then(|at| at.parse().ok());
            let Some(at) = at.filter(|at| *at != sheet.chat_at) else {
                return false;
            };
            if let Some(sheet) = opened_mut(s, which) {
                sheet.chat_at = at;
            }
        }
        Stage::Import => {
            let Some(row) = focused
                .strip_prefix(ROW)
                .filter(|row| !row.starts_with("button-") && sheet.row_at.as_deref() != Some(*row))
                .map(str::to_owned)
            else {
                return false;
            };
            if let Some(sheet) = opened_mut(s, which) {
                sheet.row_at = Some(row);
            }
        }
        _ => return false,
    }
    true
}

/// The avatars the open page shows, at the sizes it shows them.
fn wanted_art(opened: &Opened) -> Vec<(NewAvatar, crate::creatures::PickerSize)> {
    use crate::creatures::PickerSize;
    let size = match opened.stage {
        Stage::Project(_) => PickerSize::Tile,
        Stage::Review | Stage::Import => PickerSize::Earlier,
        Stage::Found | Stage::Chats => return Vec::new(),
    };
    let mut wanted: Vec<_> = if opened.stage == Stage::Import {
        opened.avatars.values().cloned().collect()
    } else {
        opened
            .setup
            .projects
            .iter()
            .flat_map(|project| &project.alfonsos)
            .map(|one| one.avatar.clone())
            .collect()
    };
    wanted.dedup();
    wanted.into_iter().map(|one| (one, size)).collect()
}

/// Takes the avatars drawn since, and starts drawing those the page wants.
fn refresh_art(s: &mut App, which: WindowId) -> bool {
    let Some(opened) = opened(s, which) else {
        return false;
    };
    let arrived = opened.art.arrivals();
    let wanted = wanted_art(opened);
    let scale = s.creatures.drawn_scale();
    if arrived.is_empty() && opened.art.matches(&wanted, scale) {
        return false;
    }
    let wake = s.poll_waker();
    let Some(opened) = opened_mut(s, which) else {
        return false;
    };
    let changed = !arrived.is_empty();
    opened.art.take(arrived);
    opened.art.start(wanted, scale, wake);
    changed
}

/// The name typed into an Alfonso's field, copied into its choices.
pub(super) fn named(s: &mut App, which: WindowId, chat: &ChatRef) {
    let Some(text) = opened(s, which)
        .and_then(|opened| opened.names.get(chat))
        .map(|edit| edit.text.clone())
    else {
        return;
    };
    change_alfonso(s, which, chat, |alfonso, _| {
        if alfonso.name == text {
            return false;
        }
        alfonso.name = text;
        true
    });
}

/// The name typed for a new workspace, copied into the page's choices.
pub(super) fn workspace_named(s: &mut App, which: WindowId, at: usize) {
    let Some(opened) = opened(s, which) else {
        return;
    };
    let Some(key) = opened.setup.named_here(at).cloned() else {
        return;
    };
    let Some(text) = opened.workspaces.get(&key).map(|edit| edit.text.clone()) else {
        return;
    };
    if let Some(opened) = opened_mut(s, which) {
        opened.setup.name_workspace(&key, text);
    }
}
