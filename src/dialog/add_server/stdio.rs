//! Install MCP server · stdio: the window's side of setting up a program that
//! runs on this computer. Core holds the form, the sandboxes, the limits and
//! the variables, with every rule and sentence
//! (`alfonso_core::panes::catalog::add_server::stdio`); this file holds the
//! fields the person types in and takes each press.
//!
//! The form needs four reads: which sandboxes this computer offers, the
//! names in use in the settings and in Service Connections' overview, and
//! whether a program can be given a saved key. An opening says here which of
//! them are due ([`Stdio::due`]); the app sends them from its poll and hands
//! the answers back (`source::connections::add_server::stdio`). They are due
//! when the dialog opens, and again on a new daemon link and on Try again.
//! The form can be filled in meanwhile: only Continue waits for them.
//!
//! The sandbox page works on a copy that Done puts into the form, so Cancel
//! and Escape leave everything as it was.
//!
//! A secret's text lives only in its row's protected field, a secure editor
//! that never shows it, speaks it or keeps it to undo. It is erased when the
//! row goes, when Secret is unticked, when this computer turns out to keep no
//! secret for a program, once the program is saved, and when the dialog
//! closes or moves. Save program hands the vault's create a copy, so that a
//! save that stopped can be pressed again.
//!
//! The review and the page after it, with their presses, are in [`saving`].
//! The sandbox page also changes the sandbox of a program that is installed
//! already ([`server`]), which has its own reads, its own review and nothing
//! else of these pages.

use alfonso_core::panes::catalog::add_server::import;
use alfonso_core::panes::catalog::add_server::stdio::advanced::{Defaults, Field};
use alfonso_core::panes::catalog::add_server::stdio::choices::{Offered, Sandbox};
use alfonso_core::panes::catalog::add_server::stdio::form::Form;
use alfonso_core::panes::catalog::add_server::stdio::install::{self, Install};
use alfonso_core::panes::catalog::add_server::stdio::save::Saving;
use alfonso_core::panes::catalog::add_server::stdio::variables::{
    self, RowId, StatusTaken, Variables,
};
use alfonso_core::panes::catalog::add_server::stdio::{Asked, Reading, entry};
use alfonso_core::wire::mcp_adapter::{Access, List};
use alfonso_core::wire::settings::Show;
use rune::{FileDialogOptions, FileDialogResult, Key, KeyEvent, Mods, TextEdit, Tx};
use std::time::Instant;

use super::draw::words;
use super::{Seen, erase_key, held_mut, keys, opened_mut};
use crate::state::{App, WindowId};
use crate::ui::focus_when_shown;

mod draw;
pub(super) mod saving;
pub(crate) mod scenes;
pub(crate) mod server;

#[cfg(test)]
pub(super) use draw::heading;
pub(super) use draw::server::draw as draw_server;
pub(super) use draw::{draw, sections};

/// The stdio pages of one opening.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Page {
    /// The page the program is set up on.
    Form,
    /// Server sandbox, opened from the form.
    Sandbox,
    /// Review program and sandbox, with Save program.
    Review,
    /// The page after the save: who may use the program, and Install server.
    Install,
}

/// The reads an opening waits to have sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Due {
    /// The adapter's list, for the sandboxes this computer offers.
    pub(crate) sandboxes: bool,
    /// The adapter's settings, for the names in use.
    pub(crate) settings: bool,
    /// Service Connections' overview, for the names in use.
    pub(crate) overview: bool,
    /// Whether settings changes need approval here, which decides whether a
    /// program can be given a saved key.
    pub(crate) status: bool,
    /// The vault's list, for a key that a save which stopped has kept.
    pub(crate) vault: bool,
    /// What says that a saved program is loaded ([`Install::reads`]).
    pub(crate) install: bool,
}

impl Due {
    const NONE: Self = Self {
        sandboxes: false,
        settings: false,
        overview: false,
        status: false,
        vault: false,
        install: false,
    };
    /// What the form needs when it opens.
    const FORM: Self = Self {
        sandboxes: true,
        settings: true,
        overview: true,
        status: true,
        ..Self::NONE
    };
}

/// An argument's field. Its number stays with it while others come and go,
/// so the keyboard stays where the person put it.
struct Argument {
    id: u64,
    edit: TextEdit,
}

/// The fields of one variable's row.
pub(super) struct Fields {
    pub(super) id: u64,
    row: RowId,
    /// Whether the value's editor is the protected one.
    pub(super) secret: bool,
    pub(super) name: TextEdit,
    pub(super) value: TextEdit,
}

impl Fields {
    /// Holds `text` in place of the value, whose own text is erased. It is
    /// moved here, so a secret leaves no copy behind.
    fn hold(&mut self, secret: bool, text: String) {
        erase_key(&mut self.value);
        let edit = TextEdit::new(text);
        self.value = if secret { edit.secure() } else { edit };
        self.secret = secret;
    }
}

impl Drop for Fields {
    fn drop(&mut self) {
        erase_key(&mut self.value);
    }
}

/// The sandbox page while it is open: a copy of the form's sandbox, and the
/// folder being typed.
struct Changing {
    sandbox: Sandbox,
    typed: Typed,
}

/// The folder being typed on the sandbox page.
#[derive(Default)]
struct Typed {
    edit: TextEdit,
    /// It can't be a folder, as said when the person tried to add it.
    refused: bool,
}

/// The stdio side of one opening of the dialog.
pub(crate) struct Stdio {
    pub(super) form: Form,
    pub(super) variables: Variables,
    /// The page shown, or none while a server at an address is set up.
    page: Option<Page>,
    /// Changes with each page shown, so a folder picker's answer reaches only
    /// the page that asked for it.
    visit: u64,
    picker_problem: Option<&'static str>,
    due: Due,
    /// The adapter said that it serves its watch, whose events say when to
    /// read its list again.
    watched: bool,
    name: TextEdit,
    program: TextEdit,
    arguments: Vec<Argument>,
    working_folder: TextEdit,
    pub(super) fields: Vec<Fields>,
    /// The numbers under Advanced, in the order of [`Field::ALL`].
    limits: [TextEdit; 3],
    /// Advanced is open.
    advanced: bool,
    /// What the form's fields say.
    seen: Seen,
    changing: Option<Changing>,
    /// Save program, as this opening has it.
    saving: Saving,
    /// The app's own copy of the vault's list as it stood when a stopped
    /// save's key was last looked for in it: a change there means that the
    /// key may be gone, so the vault is read again.
    vault_seen: Option<Option<u64>>,
    /// The page after the save, once this opening saved its program.
    install: Option<Install>,
    /// The number the next argument's or variable's fields get.
    next: u64,
}

impl Default for Stdio {
    fn default() -> Self {
        Self {
            form: Form::default(),
            variables: Variables::default(),
            page: None,
            visit: 0,
            picker_problem: None,
            due: Due::FORM,
            watched: false,
            name: TextEdit::default(),
            program: TextEdit::default(),
            arguments: Vec::new(),
            working_folder: TextEdit::default(),
            fields: Vec::new(),
            limits: Default::default(),
            advanced: false,
            seen: Seen::default(),
            changing: None,
            saving: Saving::default(),
            vault_seen: None,
            install: None,
            next: 0,
        }
    }
}

impl Stdio {
    /// The page for a new program, whose limits start at `limits`.
    pub(super) fn new(limits: Defaults) -> Self {
        let mut stdio = Self {
            form: Form::new(limits),
            page: Some(Page::Form),
            ..Self::default()
        };
        stdio.refill();
        stdio
    }

    /// The new opening this one becomes in another window at `now`, numbered
    /// `opening`: what the person typed and picked, with no secret, and every
    /// read due again. A save still out ends with the old
    /// opening; a program that is saved goes on from the page after the save.
    pub(super) fn moved(&self, opening: u64, now: Instant) -> Self {
        if let Some(install) = &self.install {
            return Self {
                install: Some(install.moved(opening, now)),
                page: Some(Page::Install),
                due: Due {
                    install: true,
                    ..Due::NONE
                },
                ..Self::default()
            };
        }
        let mut moved = Self {
            form: self.form.moved(),
            variables: self.variables.moved(),
            page: self.page.map(|_| Page::Form),
            advanced: self.advanced,
            ..Self::default()
        };
        moved.refill();
        moved
    }

    /// Makes every field anew from what core holds; the secrets' fields come
    /// out empty.
    fn refill(&mut self) {
        self.name = TextEdit::new(self.form.name());
        self.program = TextEdit::new(self.form.program());
        self.working_folder = TextEdit::new(self.form.working_folder());
        self.limits = Field::ALL.map(|field| TextEdit::new(self.form.advanced().text(field)));
        self.arguments = Vec::new();
        for argument in self.form.args() {
            self.next += 1;
            self.arguments.push(Argument {
                id: self.next,
                edit: TextEdit::new(argument.as_str()),
            });
        }
        self.fields = Vec::new();
        for row in self.variables.rows() {
            self.next += 1;
            let value = TextEdit::new(row.value().unwrap_or_default());
            self.fields.push(Fields {
                id: self.next,
                row: row.id(),
                secret: row.secret(),
                name: TextEdit::new(row.name()),
                value: if row.secret() { value.secure() } else { value },
            });
        }
    }

    /// Whether the person filled in a program that isn't saved yet.
    pub(super) fn holds_changes(&self) -> bool {
        let typed = |edit: &TextEdit| !edit.text.trim().is_empty();
        self.install.is_none()
            && ([&self.name, &self.program, &self.working_folder]
                .into_iter()
                .chain(self.arguments.iter().map(|argument| &argument.edit))
                .chain((self.fields.iter()).flat_map(|fields| [&fields.name, &fields.value]))
                .chain(self.changing.iter().map(|changing| &changing.typed.edit))
                .any(typed))
    }

    pub(crate) fn page(&self) -> Option<Page> {
        self.page
    }

    fn show(&mut self, page: Page) {
        self.page = Some(page);
        self.picker_problem = None;
        self.visit += 1;
    }

    /// Shows the page for a program, or leaves the place to a server at an
    /// address. What was typed stays.
    pub(super) fn set_shown(&mut self, shown: bool) {
        self.page = shown.then_some(Page::Form);
        self.picker_problem = None;
    }

    /// What of the variables stops Continue, found with the name and the
    /// settings as they are now.
    fn variables_problem(&self) -> Option<variables::Blocked> {
        let none = serde_json::Map::new();
        let servers = self
            .form
            .settings()
            .map_or(&none, |settings| settings.servers());
        self.variables
            .check(&entry::slug(self.form.name()), servers)
            .err()
    }

    /// Whether core lets this form be reviewed as it stands.
    pub(crate) fn may_review(&self) -> bool {
        self.form.check().is_ok() && self.variables_problem().is_none()
    }

    /// Whether Continue waits for a read, which the form says where it
    /// concerns.
    pub(super) fn waits(&self) -> bool {
        self.form.waits() || self.variables.waits(self.variables_problem())
    }

    /// The field, or the button beside what is wrong, of the first thing that
    /// stops Continue, in the order they stand.
    fn first_problem(&self) -> Option<String> {
        let form = &self.form;
        if form.name_problem().is_some() {
            return Some(keys::PROGRAM_NAME.into());
        }
        if form.program_problem().is_some() {
            return Some(keys::PROGRAM.into());
        }
        if form.working_folder_problem().is_some() {
            return Some(keys::WORKING_FOLDER.into());
        }
        if let Some(problem) = self.variables_problem() {
            let fields = self
                .fields
                .iter()
                .find(|fields| problem.row() == Some(fields.row));
            return Some(match (fields, problem) {
                (Some(fields), variables::Blocked::ValueEmpty(_)) => {
                    keys::variable_value(fields.id, fields.secret)
                }
                (Some(fields), _) => keys::variable_name(fields.id),
                (None, variables::Blocked::NameHoldsNoKey) => keys::PROGRAM_NAME.into(),
                (None, _) => keys::ADD_VARIABLE.into(),
            });
        }
        if form.sandbox_problem().is_some() {
            return Some(keys::CHANGE_SANDBOX.into());
        }
        Field::ALL
            .into_iter()
            .find(|field| form.limit_problem(*field).is_some())
            .map(|field| keys::limit(field).into())
    }

    /// Takes the rows that were left entirely empty away: the person added
    /// one and didn't want it.
    fn drop_empty_rows(&mut self) {
        let Self {
            fields, variables, ..
        } = self;
        fields.retain(|one| {
            let empty = one.name.text.is_empty() && one.value.text.is_empty();
            if empty {
                variables.remove(one.row);
            }
            !empty
        });
    }

    /// The reads due, which the caller sends now.
    pub(crate) fn take_due(&mut self) -> Due {
        std::mem::replace(&mut self.due, Due::NONE)
    }

    pub(crate) fn any_due(&self) -> bool {
        self.due != Due::NONE
    }

    pub(crate) fn watched(&self) -> bool {
        self.watched
    }

    /// The adapter's watch said that its list changed. After the save only
    /// the page that waits for the program needs it: what comes back is what
    /// that page reads now.
    pub(crate) fn list_changed(&mut self) -> install::Reads {
        match &mut self.install {
            Some(install) => install.list_changed(),
            None => {
                self.due.sandboxes = true;
                install::Reads::default()
            }
        }
    }

    pub(crate) fn ask_list(&mut self) -> Asked {
        self.form.ask_choices()
    }

    pub(crate) fn list_answered(&mut self, asked: Asked, list: Option<&List>) -> bool {
        self.watched |= list.is_some_and(|list| list.watch);
        // Each takes only the answer to its own read.
        let form = self.form.choices_answered(asked, list);
        let install = self.install.as_mut();
        form | install.is_some_and(|install| install.list_answered(asked, list))
    }

    pub(crate) fn ask_settings(&mut self) -> Asked {
        self.form.ask_settings()
    }

    pub(crate) fn settings_answered(&mut self, asked: Asked, show: Option<&Show>) -> bool {
        let form = self.saving.settings_answered(&mut self.form, asked, show);
        let install = self.install.as_mut();
        form | install.is_some_and(|install| install.settings_answered(asked, show))
    }

    pub(crate) fn ask_status(&mut self) -> Asked {
        self.variables.ask_status()
    }

    /// The form, for the overviews that say which names are in use.
    pub(crate) fn names(&mut self) -> &mut Form {
        &mut self.form
    }

    /// Applies an answer about saved keys, as `take` hands it to core. Where
    /// a row stopped being secret, or is secret again, its field is erased
    /// and becomes the kind the row needs. True when anything shown changed.
    pub(crate) fn status_answered(
        &mut self,
        take: impl FnOnce(&mut Variables) -> StatusTaken,
    ) -> bool {
        let taken = take(&mut self.variables);
        for fields in &mut self.fields {
            let Some(row) = self.variables.rows().iter().find(|r| r.id() == fields.row) else {
                continue;
            };
            if taken.erased.contains(&fields.row) || row.secret() != fields.secret {
                let value = row.value().unwrap_or_default().to_owned();
                fields.hold(row.secret(), value);
            }
        }
        taken.changed
    }

    /// The daemon link changed or went at `now`: every read this page needs
    /// is due again on the new one, and so is the watch.
    pub(crate) fn link_changed(&mut self, now: Instant) {
        self.watched = false;
        if let Some(install) = &mut self.install {
            install.link_changed(now);
            self.due.install = true;
            return;
        }
        self.form.link_changed();
        self.variables.link_changed();
        self.due = Due {
            vault: self.variables.needs_vault(),
            ..Due::FORM
        };
    }

    /// Fills the form and the variables from an imported program, and shows
    /// them. What the configuration has wrong is said at once.
    pub(super) fn fill(&mut self, review: import::ReviewedProgram) {
        let import::ReviewedProgram { name, program } = review;
        self.form.fill(
            &name,
            &program.command,
            &program.args,
            program.cwd.as_deref().unwrap_or_default(),
        );
        let texts = self.variables.import(program.env);
        self.refill();
        for (row, mut text) in texts {
            if let Some(fields) = self.fields.iter_mut().find(|fields| fields.row == row) {
                fields.hold(true, std::mem::take(&mut *text));
            }
        }
        self.seen
            .leave([keys::PROGRAM_NAME, keys::PROGRAM, keys::WORKING_FOLDER]);
        self.set_shown(true);
    }
}

/// The stdio side of the opening on top in the window `tx` runs in, while it
/// shows one of these pages.
fn shown<'a>(s: &'a mut App, tx: &Tx) -> Option<&'a mut Stdio> {
    opened_mut(s, tx.window_key())
        .map(|opened| &mut opened.stdio)
        .filter(|stdio| stdio.page.is_some())
}

/// The same of the opening in `window`, on top or covered: a field's edit can
/// arrive while another dialog stands over it.
fn held(s: &mut App, window: WindowId) -> Option<&mut Stdio> {
    held_mut(s, window).map(|opened| &mut opened.stdio)
}

/// The folder being typed on the sandbox page in `window`, whichever sandbox
/// that page changes.
fn typed(s: &mut App, window: WindowId) -> Option<&mut Typed> {
    let opened = held_mut(s, window)?;
    match &mut opened.server {
        Some(server) => Some(&mut server.typed),
        None => opened
            .stdio
            .changing
            .as_mut()
            .map(|changing| &mut changing.typed),
    }
}

/// Changes the sandbox that the page in `window` shows as `edit` says, which
/// also gets what this computer offers: the copy of the form's, or the one
/// picked for an installed server.
fn edit_sandbox(s: &mut App, window: WindowId, edit: impl FnOnce(&mut Sandbox, &Offered)) {
    let Some(opened) = held_mut(s, window) else {
        return;
    };
    if opened.server.is_some() {
        server::edit_sandbox(s, edit);
        return;
    }
    let Stdio { changing, form, .. } = &mut opened.stdio;
    if let Some(changing) = changing {
        edit(&mut changing.sandbox, form.offered());
    }
}

/// Adds the folder typed on the sandbox page in `window` and empties the
/// field. A path that can't be a folder stays in it, and false comes back.
fn add_typed(s: &mut App, window: WindowId) -> bool {
    let Some(typed) = typed(s, window).filter(|typed| !typed.edit.text.is_empty()) else {
        return true;
    };
    if !entry::folder_ok(&typed.edit.text) {
        typed.refused = true;
        return false;
    }
    let folder = std::mem::take(&mut typed.edit.text);
    *typed = Typed::default();
    // One that is there already is kept once.
    edit_sandbox(s, window, |sandbox, _| {
        sandbox.add_folder(&folder);
    });
    true
}

/// The fields of the variable numbered `id` of the opening in `window`.
fn fields(s: &mut App, window: WindowId, id: u64) -> Option<&mut Fields> {
    held(s, window)?.fields.iter_mut().find(|one| one.id == id)
}

/// The person left the field `key`: from now on it says what is wrong with it.
fn field_left(s: &mut App, window: WindowId, key: &str) {
    if let Some(stdio) = held(s, window) {
        stdio.seen.leave([key]);
    }
}

/// Escape on the sandbox page goes back to it, as Cancel does
/// there; everywhere else the dialog's own Escape closes it. The dialog asks
/// before the focused control does, because a text field passes Escape on to
/// no one but the dialog's closing.
pub(super) fn before_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.key != Key::Escape || ev.mods != Mods::default() {
        return false;
    }
    match shown(s, tx).and_then(|stdio| stdio.page) {
        Some(Page::Sandbox) => leave_sandbox(s, tx),
        _ => return false,
    }
    true
}

fn name_edited(s: &mut App, window: WindowId) {
    if let Some(stdio) = held(s, window) {
        stdio.form.edit_name(&stdio.name.text);
    }
}

fn program_edited(s: &mut App, window: WindowId) {
    if let Some(stdio) = held(s, window) {
        stdio.form.edit_program(&stdio.program.text);
    }
}

fn working_folder_edited(s: &mut App, window: WindowId) {
    if let Some(stdio) = held(s, window) {
        stdio.picker_problem = None;
        stdio.form.edit_working_folder(&stdio.working_folder.text);
    }
}

/// One of the numbers under Advanced changed.
fn limit_edited(s: &mut App, window: WindowId, field: Field) {
    if let Some(stdio) = held(s, window) {
        let Stdio { limits, form, .. } = stdio;
        for (one, edit) in Field::ALL.into_iter().zip(limits) {
            if one == field {
                form.advanced_mut().edit(field, &edit.text);
            }
        }
    }
}

/// The editor of one of those numbers.
fn limit_mut(stdio: &mut Stdio, field: Field) -> Option<&mut TextEdit> {
    let at = Field::ALL.into_iter().position(|one| one == field)?;
    stdio.limits.get_mut(at)
}

/// Advanced opens or closes.
fn toggle_advanced(s: &mut App, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    if let Some(stdio) = shown(s, tx) {
        stdio.advanced = !stdio.advanced;
    }
    tx.instant();
}

fn toggle_remember(s: &mut App, tx: &mut Tx) {
    if let Some(stdio) = shown(s, tx) {
        let remember = stdio.form.advanced().remember();
        stdio.form.advanced_mut().set_remember(!remember);
    }
    tx.instant();
}

fn argument_edited(s: &mut App, window: WindowId, id: u64) {
    if let Some(stdio) = held(s, window)
        && let Some(index) = stdio.arguments.iter().position(|one| one.id == id)
    {
        stdio
            .form
            .edit_arg(index, &stdio.arguments[index].edit.text);
    }
}

/// The person pressed + Add argument: one more field, which takes the keyboard.
fn add_argument(s: &mut App, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    if let Some(stdio) = shown(s, tx) {
        stdio.next += 1;
        let id = stdio.next;
        stdio.form.add_arg();
        stdio.arguments.push(Argument {
            id,
            edit: TextEdit::default(),
        });
        focus_when_shown(tx, keys::argument(id));
    }
    tx.instant();
}

/// Removes an argument with its field. The keyboard goes on to the next one,
/// or after the last to the button that adds one.
fn remove_argument(s: &mut App, id: u64, tx: &mut Tx) {
    if let Some(stdio) = shown(s, tx)
        && let Some(index) = stdio.arguments.iter().position(|one| one.id == id)
    {
        stdio.form.remove_arg(index);
        stdio.arguments.remove(index);
        match stdio.arguments.get(index) {
            Some(next) => focus_when_shown(tx, keys::argument(next.id)),
            None => focus_when_shown(tx, keys::ADD_ARGUMENT),
        }
    }
    tx.instant();
}

/// What a folder picked in the system's picker is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Picks {
    WorkingFolder,
    SandboxFolder,
}

/// Choose… and Add folder…: the system's folder picker, whose answer, a frame
/// or more later, goes only to the page that asked, while it still shows. A
/// window a script drives opens no picker.
fn pick_folder(s: &mut App, picks: Picks, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if tx.key_repeat() || s.windows.get(window).gate.looks_only() {
        return;
    }
    let Some(opened) = opened_mut(s, window) else {
        return;
    };
    opened.stdio.picker_problem = None;
    let (opening, visit) = (opened.core.opening(), opened.stdio.visit);
    let title = match picks {
        Picks::WorkingFolder => words::WORKING_FOLDER,
        Picks::SandboxFolder => words::ADD_FOLDER,
    };
    tx.open_folder(
        FileDialogOptions {
            title: title.into(),
            ..Default::default()
        },
        move |s: &mut App, answer: FileDialogResult, tx: &mut Tx| {
            use crate::ui::file_dialog::{Kind, answer as picked};
            let answer = picked(answer, Kind::Folder, "add server: the folder picker failed");
            if !s.windows.has(window) {
                return;
            }
            let stdio = opened_mut(s, window)
                .filter(|opened| (opened.core.opening(), opened.stdio.visit) == (opening, visit))
                .map(|opened| &mut opened.stdio);
            // A path that isn't text can't be written in the settings.
            let path = match answer {
                Ok(path) => path.and_then(|path| path.into_os_string().into_string().ok()),
                Err(words) => {
                    if let Some(stdio) = stdio {
                        stdio.picker_problem = Some(words);
                    }
                    return;
                }
            };
            let Some(path) = path else {
                return;
            };
            match (picks, stdio) {
                (Picks::WorkingFolder, Some(stdio)) => {
                    stdio.form.edit_working_folder(&path);
                    stdio.working_folder = TextEdit::new(&path);
                }
                (Picks::SandboxFolder, Some(_)) => edit_sandbox(s, window, |sandbox, _| {
                    sandbox.add_folder(&path);
                }),
                (_, None) => {}
            }
            tx.instant();
        },
    );
}

/// Change… beside the sandbox: its own page, on a copy of the form's.
fn change_sandbox(s: &mut App, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    if let Some(stdio) = shown(s, tx)
        && stdio.page == Some(Page::Form)
    {
        let sandbox = stdio.form.sandbox().clone();
        let offered = stdio.form.offered();
        // The one picked, unless it can't be: then the first that can.
        let first = sandbox
            .picked()
            .into_iter()
            .chain(draw::IN_ORDER)
            .find(|access| offered.available(*access));
        stdio.changing = Some(Changing {
            sandbox,
            typed: Typed::default(),
        });
        stdio.show(Page::Sandbox);
        focus_when_shown(
            tx,
            first.map_or(keys::SANDBOX_CANCEL.to_owned(), keys::sandbox),
        );
    }
    tx.instant();
}

/// Cancel on the sandbox page: the form's sandbox stays as it was.
fn leave_sandbox(s: &mut App, tx: &mut Tx) {
    if let Some(stdio) = shown(s, tx)
        && stdio.changing.take().is_some()
    {
        stdio.show(Page::Form);
        focus_when_shown(tx, keys::CHANGE_SANDBOX);
    }
    tx.instant();
}

/// Done on the sandbox page: the copy takes the place of the form's sandbox.
/// A folder typed and not added yet is added first; one that can't be a
/// folder keeps the page open, with the reason under it.
fn keep_sandbox(s: &mut App, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    if let Some(changing) = shown(s, tx).and_then(|stdio| stdio.changing.as_ref()) {
        let folders = changing.sandbox.picked().is_some_and(Access::limited);
        if folders && !add_typed(s, window) {
            focus_when_shown(tx, keys::FOLDER_PATH);
        } else if let Some(stdio) = shown(s, tx)
            && let Some(changing) = &stdio.changing
        {
            let sandbox = changing.sandbox.clone();
            stdio.form.set_sandbox(sandbox);
            leave_sandbox(s, tx);
        }
    }
    tx.instant();
}

/// A sandbox picked on its page. Core takes only one this computer offers.
fn pick_sandbox(s: &mut App, access: Access, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    edit_sandbox(s, window, |sandbox, offered| {
        sandbox.choose(access, offered);
    });
    tx.instant();
}

fn typed_folder_edited(s: &mut App, window: WindowId) {
    if let Some(typed) = typed(s, window) {
        typed.refused = false;
    }
}

/// Add beside the folder typed, or Return in its field. The keyboard stays
/// in the field for the next folder.
fn add_typed_folder(s: &mut App, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    add_typed(s, s.windows.id_of(tx.window_key()));
    focus_when_shown(tx, keys::FOLDER_PATH);
    tx.instant();
}

/// Removes a selected folder. The keyboard goes on to the next one's button,
/// or to Add folder… after the last.
fn remove_folder(s: &mut App, folder: &str, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    edit_sandbox(s, window, |sandbox, _| {
        if let Some(index) = sandbox.folders().iter().position(|held| held == folder) {
            sandbox.remove_folder(index);
            match sandbox.folders().get(index) {
                Some(next) => focus_when_shown(tx, keys::remove_folder(next)),
                None => focus_when_shown(tx, keys::ADD_FOLDER),
            }
        }
    });
    tx.instant();
}

/// The person pressed + Add variable: one more row, whose name takes the
/// keyboard.
fn add_variable(s: &mut App, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    if let Some(stdio) = shown(s, tx) {
        let row = stdio.variables.add();
        let secret = stdio
            .variables
            .rows()
            .iter()
            .any(|one| one.id() == row && one.secret());
        stdio.next += 1;
        let id = stdio.next;
        let value = TextEdit::default();
        stdio.fields.push(Fields {
            id,
            row,
            secret,
            name: TextEdit::default(),
            value: if secret { value.secure() } else { value },
        });
        focus_when_shown(tx, keys::variable_name(id));
    }
    tx.instant();
}

/// Removes a variable, and erases its value. The keyboard goes on to the next
/// one, or after the last to the button that adds one.
fn remove_variable(s: &mut App, id: u64, tx: &mut Tx) {
    if let Some(stdio) = shown(s, tx)
        && let Some(index) = stdio.fields.iter().position(|one| one.id == id)
    {
        let fields = stdio.fields.remove(index);
        stdio.variables.remove(fields.row);
        match stdio.fields.get(index) {
            Some(next) => focus_when_shown(tx, keys::variable_name(next.id)),
            None => focus_when_shown(tx, keys::ADD_VARIABLE),
        }
    }
    tx.instant();
}

/// The person clicked Secret. Core says what the field holds from then on:
/// unticking erases a secret's text.
fn toggle_secret(s: &mut App, id: u64, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    if let Some(stdio) = shown(s, tx)
        && let Some(fields) = stdio.fields.iter_mut().find(|one| one.id == id)
        && let Some(mut text) = stdio.variables.set_secret(fields.row, !fields.secret)
    {
        let secret = !fields.secret;
        fields.hold(secret, std::mem::take(&mut *text));
    }
    tx.instant();
}

fn variable_name_edited(s: &mut App, window: WindowId, id: u64) {
    if let Some(stdio) = held(s, window)
        && let Some(fields) = stdio.fields.iter().find(|one| one.id == id)
    {
        stdio.variables.edit_name(fields.row, &fields.name.text);
    }
}

/// A value changed. Core keeps a plain one, and of a secret only whether it
/// is empty.
fn variable_value_edited(s: &mut App, window: WindowId, id: u64) {
    if let Some(stdio) = held(s, window)
        && let Some(fields) = stdio.fields.iter().find(|one| one.id == id)
    {
        if fields.secret {
            stdio.variables.key_edited(fields.row, &fields.value.text);
        } else {
            stdio.variables.edit_value(fields.row, &fields.value.text);
        }
    }
}

/// Which failed read a Try again sends once more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Retry {
    /// The names in use: the settings, the overview, or both.
    Names,
    Sandboxes,
    Secrets,
    /// The vault's list, for a key that a save which stopped has kept.
    Vault,
}

/// Try again: only the reads that failed go again, from the app's poll. A
/// window a script drives reads nothing.
fn try_again(s: &mut App, retry: Retry, tx: &mut Tx) {
    if tx.key_repeat() || s.windows.get(tx.window_key()).gate.looks_only() {
        return;
    }
    if retry == Retry::Sandboxes && server::read_again(s, tx, true, false) {
        return;
    }
    if let Some(stdio) = shown(s, tx) {
        match retry {
            Retry::Names => {
                stdio.due.settings |= stdio.form.settings_reading() == Reading::Failed;
                stdio.due.overview |= stdio.form.overview_reading() == Reading::Failed;
            }
            Retry::Sandboxes => {
                stdio.due.sandboxes |= stdio.form.offered().reading() == Reading::Failed;
            }
            Retry::Secrets => {
                stdio.due.status |= stdio.variables.secrets() == variables::Secrets::Unchecked;
            }
            Retry::Vault => {
                stdio.due.vault |= matches!(
                    stdio.variables_problem(),
                    Some(variables::Blocked::KeyUnchecked(_))
                );
            }
        }
        s.wake_for_poll();
    }
    tx.instant();
}
