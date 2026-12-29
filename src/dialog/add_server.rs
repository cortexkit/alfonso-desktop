//! Install MCP server…: the window's side of setting up an MCP server, opened
//! from the Catalog, from Settings and from the command list. Its first page
//! holds everything for both types of server, one of which shows at a time: a
//! program run on this computer (`stdio`, which has its own form, fields and
//! later pages), and a server at an address. Switching the type leaves the
//! other one's fields as they were. Core holds one opening's pages and rules
//! (`alfonso_core::panes::catalog::add_server`); this file holds the
//! fields the person types in, opens the dialog, and takes each press. The
//! writes a press starts belong to the app (`source::connections::add_server`),
//! never to the dialog: closing the dialog, or moving it to another window,
//! ends nothing they started, and what they come to reaches only the
//! opening that pressed.
//!
//! One window at most shows the dialog ([`Held::AddMcpServer`]). Opened from
//! another window it moves there when the window holding it can't be
//! brought forward, and arrives as a new opening: the address, the way and
//! the name the person typed, with no approval, no saved key to use again,
//! no key and nothing pasted.
//!
//! The key lives only in the protected key field, a secure editor that
//! never shows it, speaks it or keeps it to undo. The Add server press moves
//! it out of the field into the vault's create, the only place it goes.
//! Changing the address, the way, the header or the imported entry empties
//! the field, and so do cancelling and closing.
//!
//! What the person pastes, or opens as a file, to fill the page in is read and
//! erased at once ([`Import`]): the paste field never holds any of it, since
//! there may be a key in it.
//!
//! A field says what is wrong with it once the person left it or pressed
//! Continue ([`Seen`]). Continue can always be pressed, except while a read
//! the stdio form needs is out or failed, which the page then says where it
//! concerns.
//!
//! Change sandbox… on the side of a program that is installed opens this
//! dialog too, on the page that picks a sandbox (`stdio::server`).

use std::collections::BTreeSet;
use std::io::Read as _;
use std::time::Instant;

use alfonso_core::connect::Need;
use alfonso_core::panes::catalog::add_server::dialog::{
    Blocked, Dialog as Core, Field, Method, Page,
};
use alfonso_core::panes::catalog::add_server::identity::Shows;
use alfonso_core::panes::catalog::add_server::import::{
    Chosen, Import, MAX_BYTES, header_value_ok,
};
use alfonso_core::panes::catalog::add_server::local::LocalApproval;
use alfonso_core::panes::catalog::add_server::picks::{self, Candidate};
use alfonso_core::panes::catalog::add_server::stdio::advanced::Defaults;
use alfonso_core::panes::catalog::add_server::{Approval, Way, reserve::Held as Hold};
use alfonso_core::wire::connections::NotAdded;
use alfonso_core::wire::login::create::KeyText;
use alfonso_core::wire::login::server;
use alfonso_core::wire::mcp_adapter::MODULE_ID;
use rune::{FileDialogOptions, Key, KeyEvent, Mods, TextEdit, Tx};

use super::Dialog;
use super::one_holder::{By, Handed, Held, Landed};
use crate::source::connections::add_server as runtime;
use crate::state::{App, Which, WindowId};

mod draw;
pub(crate) mod local_scenes;
mod page;
pub(crate) mod scenes;
mod server_scenes;
pub(crate) mod stdio;
#[cfg(test)]
tests_in! { add_server: mod tests; }

pub(crate) use draw::{draw, words};

/// The element keys of the dialog's controls.
pub(crate) mod keys {
    use alfonso_core::panes::catalog::add_server::stdio::advanced::Field;
    use alfonso_core::wire::mcp_adapter::Access;

    pub(crate) const STDIO: &str = "add-server-stdio";
    pub(crate) const HTTP: &str = "add-server-http";
    pub(crate) const OPEN_FILE: &str = "add-server-open-file";
    pub(crate) const URL: &str = "add-server-url";
    pub(crate) const BROWSER: &str = "add-server-way-browser";
    pub(crate) const KEY_WAY: &str = "add-server-way-key";
    pub(crate) const NONE: &str = "add-server-way-none";
    pub(crate) const HEADER: &str = "add-server-header";
    pub(crate) const KEY: &str = "add-server-key";
    pub(crate) const PASTE: &str = "add-server-paste";
    pub(crate) const NAME: &str = "add-server-name";
    pub(crate) const BACK: &str = "add-server-back";
    pub(crate) const CANCEL: &str = "add-server-cancel";
    pub(crate) const CONTINUE: &str = "add-server-continue";
    pub(crate) const ADD: &str = "add-server-add";
    pub(crate) const CHECK_ADD: &str = "add-server-check-add";
    pub(crate) const CHECK_KEY: &str = "add-server-check-key";
    pub(crate) const CHECK_LIST: &str = "add-server-check-list";
    pub(crate) const SIGN_IN: &str = "add-server-sign-in";
    pub(crate) const NOT_NOW: &str = "add-server-not-now";
    pub(crate) const DONE: &str = "add-server-done";

    pub(crate) const PROGRAM_NAME: &str = "add-server-program-name";
    pub(crate) const PROGRAM: &str = "add-server-program-command";
    pub(crate) const ADD_ARGUMENT: &str = "add-server-add-argument";
    pub(crate) const WORKING_FOLDER: &str = "add-server-working-folder";
    pub(crate) const CHOOSE_FOLDER: &str = "add-server-choose-folder";
    pub(crate) const CHANGE_SANDBOX: &str = "add-server-change-sandbox";
    pub(crate) const ADVANCED: &str = "add-server-advanced";
    pub(crate) const REMEMBER: &str = "add-server-remember";
    pub(crate) const TRY_NAMES: &str = "add-server-try-names";
    pub(crate) const TRY_SANDBOXES: &str = "add-server-try-sandboxes";
    pub(crate) const TRY_SECRETS: &str = "add-server-try-secrets";
    pub(crate) const ADD_FOLDER: &str = "add-server-add-folder";
    pub(crate) const FOLDER_PATH: &str = "add-server-folder-path";
    pub(crate) const ADD_TYPED: &str = "add-server-add-typed-folder";
    pub(crate) const SANDBOX_CANCEL: &str = "add-server-sandbox-cancel";
    pub(crate) const SANDBOX_DONE: &str = "add-server-sandbox-done";
    pub(crate) const ADD_VARIABLE: &str = "add-server-add-variable";
    pub(crate) const SAVE_PROGRAM: &str = "add-server-save-program";
    pub(crate) const CHECK_SAVE: &str = "add-server-check-save";
    pub(crate) const CHECK_VAULT: &str = "add-server-check-vault";
    pub(crate) const TRY_LOADING: &str = "add-server-try-loading";
    /// The only button left once nothing more can be done from the page.
    pub(crate) const CLOSE: &str = "add-server-close";
    // The change of an installed server's sandbox.
    pub(crate) const APPLY_SANDBOX: &str = "add-server-apply-sandbox";
    pub(crate) const CHECK_SANDBOX: &str = "add-server-check-sandbox";
    pub(crate) const TRY_SETTINGS: &str = "add-server-try-settings";
    pub(crate) const TRY_SERVER: &str = "add-server-try-server";

    /// The field of the argument numbered `id`.
    pub(crate) fn argument(id: u64) -> String {
        format!("add-server-argument-{id}")
    }

    pub(crate) fn remove_argument(id: u64) -> String {
        format!("add-server-remove-argument-{id}")
    }

    /// The field of one of the limits under Advanced.
    pub(crate) fn limit(field: Field) -> &'static str {
        match field {
            Field::Deadline => "add-server-limit-deadline",
            Field::Idle => "add-server-limit-idle",
            Field::Largest => "add-server-limit-largest",
        }
    }

    /// The choice of one sandbox on its page.
    pub(crate) fn sandbox(access: Access) -> String {
        format!("add-server-sandbox-{}", access.word())
    }

    pub(crate) fn remove_folder(folder: &str) -> String {
        format!("add-server-remove-folder-{folder}")
    }

    /// The name's field of the variable numbered `id`.
    pub(crate) fn variable_name(id: u64) -> String {
        format!("add-server-variable-name-{id}")
    }

    /// Its value's field. A secret's is another element than a plain one's,
    /// so nothing of the one's editing state stays for the other.
    pub(crate) fn variable_value(id: u64, secret: bool) -> String {
        if secret {
            format!("add-server-variable-secret-value-{id}")
        } else {
            format!("add-server-variable-value-{id}")
        }
    }

    /// Its Secret.
    pub(crate) fn variable_secret(id: u64) -> String {
        format!("add-server-variable-secret-{id}")
    }

    pub(crate) fn remove_variable(id: u64) -> String {
        format!("add-server-remove-variable-{id}")
    }

    /// The row of the imported entry at `index`.
    pub(crate) fn entry(index: usize) -> String {
        format!("add-server-entry-{index}")
    }

    /// The check of the Alfonso `id` among the picks.
    pub(crate) fn pick(id: &str) -> String {
        format!("add-server-pick-{id}")
    }
}

/// Which fields of one form the person has left, by their keys, and whether
/// they pressed Continue: until then a field says nothing of what is wrong
/// with it.
#[derive(Default)]
struct Seen {
    left: BTreeSet<String>,
    tried: bool,
}

impl Seen {
    /// Whether the field `key` says what is wrong with it. An `empty` one
    /// waits for Continue: the person may have only passed through it.
    fn says(&self, key: &str, empty: bool) -> bool {
        self.tried || (!empty && self.left.contains(key))
    }

    fn leave<K: Into<String>>(&mut self, keys: impl IntoIterator<Item = K>) {
        self.left.extend(keys.into_iter().map(Into::into));
    }
}

/// One opening of the dialog in a window.
pub struct Opened {
    pub(crate) core: Core,
    url: TextEdit,
    header: TextEdit,
    /// The protected key field: secure, so it never shows, speaks or keeps
    /// the key to undo.
    key: TextEdit,
    name: TextEdit,
    /// The name it opened with: that of a program saved before, whose server
    /// is being added.
    named: String,
    /// The field a configuration is pasted in. It holds nothing.
    paste: TextEdit,
    /// What was pasted or opened: the servers to pick from, or what it came to.
    import: Import,
    /// What the fields of a server at an address say.
    seen: Seen,
    /// The pages of a program run on this computer, and the reads they need.
    pub(crate) stdio: stdio::Stdio,
    /// The change of an installed server's sandbox, when that is what the
    /// dialog is open for: then it shows nothing else.
    pub(crate) server: Option<stdio::server::Server>,
    /// Only a scene can show the program entry as ready and Add server
    /// as connected without a daemon link. Neither control gains a press.
    pub(crate) picture: bool,
}

impl Opened {
    /// Whether the person filled in a server that isn't added yet, or picked
    /// who may use one that is and nobody was asked to allow it.
    pub(super) fn holds_changes(&self) -> bool {
        let typed = |edit: &TextEdit| !edit.text.trim().is_empty();
        let address = self.core.added().is_none()
            && !self.core.pending()
            && ([&self.url, &self.header, &self.key].into_iter().any(typed)
                || self.name.text != self.named
                || self.core.picks_changed());
        self.server.is_none() && (address || self.stdio.holds_changes())
    }
}

impl Default for Opened {
    fn default() -> Self {
        Self::new(false, Defaults::default())
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        erase_key(&mut self.key);
        erase(&mut self.paste);
    }
}

/// Empties a field where it lies, so its text is erased, not left behind in
/// memory the field gave up.
fn erase(edit: &mut TextEdit) {
    drop(KeyText::new(std::mem::take(&mut edit.text)));
    *edit = TextEdit::default();
}

/// Empties the protected key field as [`erase`] does, and keeps it secure.
fn erase_key(edit: &mut TextEdit) {
    drop(KeyText::new(std::mem::take(&mut edit.text)));
    *edit = TextEdit::default().secure();
}

impl Opened {
    /// The opening this one becomes in another window at `now`: what the
    /// person typed and picked, and nothing approved, kept or imported.
    fn moved(&self, now: Instant) -> Self {
        let core = self.core.moved();
        let (url, header, name) = (
            TextEdit::new(core.url()),
            TextEdit::new(core.header_name()),
            TextEdit::new(core.name()),
        );
        let mut moved = Self::of(core, url, header, name, self.picture);
        moved.named.clone_from(&self.named);
        moved.stdio = self.stdio.moved(moved.core.opening(), now);
        moved.server = self.server.as_ref().map(stdio::server::Server::moved);
        moved
    }

    /// A new opening on the page for a program, whose limits start at
    /// `limits`; as a picture draws it when `picture`.
    pub(crate) fn new(picture: bool, limits: Defaults) -> Self {
        let mut opened = Self::of(
            Core::default(),
            TextEdit::default(),
            TextEdit::default(),
            TextEdit::default(),
            picture,
        );
        opened.stdio = stdio::Stdio::new(limits);
        opened
    }

    /// A new opening in local mode, at its review, adding `row`; as a
    /// picture draws it when `picture`.
    pub(crate) fn local(row: &NotAdded, picture: bool) -> Self {
        let core = Core::local(row);
        let name = TextEdit::new(core.name());
        Self::of(
            core,
            TextEdit::default(),
            TextEdit::default(),
            name,
            picture,
        )
    }

    /// An opening of `core` with its fields, and the key field empty.
    fn of(core: Core, url: TextEdit, header: TextEdit, name: TextEdit, picture: bool) -> Self {
        Self {
            core,
            url,
            header,
            key: TextEdit::default().secure(),
            named: name.text.clone(),
            name,
            paste: TextEdit::default(),
            import: Import::default(),
            seen: Seen::default(),
            stdio: stdio::Stdio::default(),
            server: None,
            picture,
        }
    }

    /// The type whose form or later pages show.
    fn program(&self) -> bool {
        self.stdio.page().is_some()
    }

    /// Whether the page a server is set up on shows, for either type.
    fn sets_up(&self) -> bool {
        match self.stdio.page() {
            Some(page) => page == stdio::Page::Form,
            None => self.core.page() == Page::Form,
        }
    }

    /// Fills the form with what was imported, and shows its type. A key goes
    /// into its protected field. Nothing is sent.
    fn fill(&mut self, chosen: Chosen) {
        match chosen {
            Chosen::Program(program) => self.stdio.fill(program),
            Chosen::Server(server) => {
                let key = self.core.fill(server);
                self.stdio.set_shown(false);
                self.url = TextEdit::new(self.core.url());
                self.header = TextEdit::new(self.core.header_name());
                self.name = TextEdit::new(self.core.name());
                erase_key(&mut self.key);
                if let Some(mut key) = key {
                    self.key = TextEdit::new(std::mem::take(&mut *key)).secure();
                }
                self.seen.leave([keys::URL, keys::NAME, keys::HEADER]);
            }
        }
    }

    /// The Alfonsos picked: on the page after a program is saved that page's
    /// own picks, which nothing before it asked for.
    fn picks(&self) -> &[Candidate] {
        match self.stdio.install() {
            Some(install) => install.picks(),
            None => self.core.picks(),
        }
    }

    /// `candidates`, in the fleet's order, as the page lists them: who was
    /// picked when the page opened first. The page after a program is saved
    /// opens once, with nobody picked.
    fn listed(&self, candidates: Vec<Candidate>) -> Vec<Candidate> {
        match self.stdio.install() {
            Some(_) => candidates,
            None => self.core.listed(candidates),
        }
    }

    /// The sign-in an added server waits for, while Sign in to ‹name›
    /// shows it and it may still start: the server's exact address, which
    /// the vault signs in to under the id `server::new_id` gives it. The
    /// added server's id only tells this need from another.
    pub(crate) fn sign_in_need(&self) -> Option<Need> {
        if self.core.page() != Page::SignIn {
            return None;
        }
        let identity = self.core.identity()?;
        if !matches!(
            identity.shows(),
            Shows::Waiting | Shows::Unchecked { .. } | Shows::SignIn
        ) {
            return None;
        }
        Some(Need {
            provider: server::PROVIDER.into(),
            connect_ref: identity.connection_id().into(),
            resource: Some(identity.url().into()),
        })
    }

    /// The server's own name in the heading "Sign in to ‹name›", while that
    /// page shows.
    pub(crate) fn sign_in_name(&self) -> Option<&str> {
        if self.core.page() != Page::SignIn {
            return None;
        }
        self.core
            .added()
            .map(|added| added.plan.name.as_str())
            .filter(|name| !name.trim().is_empty())
    }
}

/// How many Alfonsos to offer in the sample picker.
const PICTURE_PICKS: usize = 6;

/// The dialog on top in the window `which`.
pub(crate) fn opened(s: &App, which: impl Which) -> Option<&Opened> {
    match s.windows.get(which).dialog.as_ref()? {
        Dialog::AddServer(opened) => Some(opened),
        _ => None,
    }
}

fn opened_mut(s: &mut App, which: impl Which) -> Option<&mut Opened> {
    match s.windows.get_mut(which).dialog.as_mut()? {
        Dialog::AddServer(opened) => Some(opened),
        _ => None,
    }
}

/// Edit events can still arrive for the fields of a covered dialog, so
/// look for this window's form beneath any dialog opened over it too.
fn held_mut(s: &mut App, which: impl Which) -> Option<&mut Opened> {
    let window = s.windows.get_mut(which);
    let covered = window.covered_dialogs.iter_mut().map(|(dialog, _)| dialog);
    window
        .dialog
        .as_mut()
        .into_iter()
        .chain(covered)
        .find_map(|dialog| match dialog {
            Dialog::AddServer(opened) => Some(&mut **opened),
            _ => None,
        })
}

/// Calls `f` on every open dialog, on top or covered, in every window.
pub(crate) fn each_mut(s: &mut App, mut f: impl FnMut(&mut Opened)) {
    for window in s.windows.ids() {
        if let Some(opened) = held_mut(s, window) {
            f(opened);
        }
    }
}

/// Calls `f` on the dialog of `opening`, if one is still open.
pub(crate) fn with_opening(s: &mut App, opening: u64, f: impl FnOnce(&mut Opened)) {
    for window in s.windows.ids() {
        if let Some(opened) = held_mut(s, window)
            && opened.core.opening() == opening
        {
            f(opened);
            return;
        }
    }
}

/// Calls `f` on every open dialog that may show the stdio pages, on top or
/// covered, and gives what it answers. One in local mode has no such pages,
/// one that changes an installed server's sandbox has reads of its own, and
/// a window a script drives reads nothing for them.
pub(crate) fn each_stdio<T>(s: &App, f: impl Fn(u64, &stdio::Stdio) -> Option<T>) -> Vec<T> {
    let mut found = Vec::new();
    for window in s.windows.ids() {
        let state = s.windows.get(window);
        if state.gate.looks_only() {
            continue;
        }
        for dialog in state
            .dialog
            .as_ref()
            .into_iter()
            .chain(state.covered_dialogs.iter().map(|(dialog, _)| dialog))
        {
            if let Dialog::AddServer(opened) = dialog
                && opened.core.local_mode().is_none()
                && opened.server.is_none()
            {
                found.extend(f(opened.core.opening(), &opened.stdio));
            }
        }
    }
    found
}

/// Whether any open dialog, on top or covered, answers `f`.
pub(crate) fn any(s: &App, f: impl Fn(&Opened) -> bool) -> bool {
    s.windows.ids().into_iter().any(|window| {
        let state = s.windows.get(window);
        state
            .dialog
            .as_ref()
            .into_iter()
            .chain(state.covered_dialogs.iter().map(|(dialog, _)| dialog))
            .any(|dialog| matches!(dialog, Dialog::AddServer(opened) if f(opened)))
    })
}

/// Install MCP server…, wherever it stands: opens the dialog in this window,
/// or brings forward the window that shows it.
pub(crate) fn open(s: &mut App, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let landed = open_by(s, By::Press(tx));
    if matches!(landed, Landed::Here(_)) {
        crate::ui::focus_when_shown(tx, keys::STDIO);
    }
}

/// The same for the command list, which closes before what was picked in it
/// runs.
pub(crate) fn open_picked(s: &mut App, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if matches!(open_by(s, By::Later(window)), Landed::Here(_)) {
        crate::ui::focus_when_shown(tx, keys::STDIO);
    }
}

/// What the adapter that runs local programs does by itself, as far as its
/// settings' schema was read.
fn defaults(s: &App) -> Defaults {
    let schema = s.data.settings.schemas.get(MODULE_ID);
    Defaults::of(schema.and_then(|schema| schema.as_ref().ok()))
}

/// Opens the dialog over the window `by` names, unless another window holds
/// it. A dialog taken from that window arrives as a new opening.
pub(crate) fn open_by(s: &mut App, by: By<'_>) -> Landed {
    // The poll sends the reads the new opening waits for.
    s.wake_for_poll();
    let now = crate::gate::now(s);
    let fresh = Opened::new(false, defaults(s));
    match s.hand_over(&Held::AddMcpServer, by) {
        Handed::Here(here) => {
            s.place_dialog(here, Dialog::AddServer(Box::new(fresh)));
            Landed::Here(here)
        }
        Handed::Moved(here, dialog) => {
            let moved = match &dialog {
                // The person asked to install a server: the change of
                // another one's sandbox ends with its window's dialog.
                Dialog::AddServer(old) if old.server.is_none() => old.moved(now),
                _ => fresh,
            };
            // The old opening, and its key, end here.
            drop(dialog);
            s.place_dialog(here, Dialog::AddServer(Box::new(moved)));
            Landed::Moved(here)
        }
        Handed::There(holder) => Landed::There(holder),
    }
}

/// Add… on the side of a program set up in this computer's MCP server
/// settings that no connection uses yet: opens the dialog at its review in
/// local mode, or brings forward the window that shows the dialog. A press
/// after the overview stopped listing the program opens nothing.
pub(crate) fn open_local(s: &mut App, server: &str, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let Some(row) = crate::panes::catalog::not_installed(s, server).cloned() else {
        return;
    };
    let now = crate::gate::now(s);
    let fresh = || Opened::local(&row, false);
    match s.hand_over(&Held::AddMcpServer, By::Press(tx)) {
        Handed::Here(here) => {
            s.place_dialog(here, Dialog::AddServer(Box::new(fresh())));
            crate::ui::focus_when_shown(tx, keys::NAME);
        }
        Handed::Moved(here, dialog) => {
            // The same program's opening carries over as a new opening;
            // any other ends here, and its key with it.
            let moved = match &dialog {
                Dialog::AddServer(old)
                    if old
                        .core
                        .local_mode()
                        .is_some_and(|local| local.server() == server) =>
                {
                    old.moved(now)
                }
                _ => fresh(),
            };
            drop(dialog);
            s.place_dialog(here, Dialog::AddServer(Box::new(moved)));
        }
        Handed::There(_) => {}
    }
}

/// A type picked: the form shows its fields. What was typed for the other one
/// stays.
fn choose_type(s: &mut App, program: bool, tx: &mut Tx) {
    if let Some(opened) = opened_mut(s, tx.window_key()).filter(|opened| opened.sets_up()) {
        opened.stdio.set_shown(program);
    }
    tx.instant();
}

/// Which way an arrow key alone goes in a list to pick one of: on or back.
fn step(ev: &KeyEvent) -> Option<isize> {
    if ev.mods != Mods::default() {
        return None;
    }
    match ev.key {
        Key::Left | Key::Up => Some(-1),
        Key::Right | Key::Down => Some(1),
        _ => None,
    }
}

/// An arrow key on one of the two types picks the other.
fn type_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let on_type = matches!(tx.focused(), Some(keys::STDIO | keys::HTTP));
    if step(ev).is_none() || !on_type {
        return false;
    }
    let program = tx.focused() == Some(keys::HTTP);
    choose_type(s, program, tx);
    crate::ui::focus(tx, if program { keys::STDIO } else { keys::HTTP });
    true
}

/// The ways to sign in, in the order they stand.
const WAYS: [(&str, Method); 3] = [
    (keys::BROWSER, Method::Browser),
    (keys::KEY_WAY, Method::Key),
    (keys::NONE, Method::Anonymous),
];

/// An arrow key on a way to sign in picks the next one or the one before.
fn way_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let at = WAYS.iter().position(|(key, _)| tx.focused() == Some(*key));
    let (Some(step), Some(at)) = (step(ev), at) else {
        return false;
    };
    let count = WAYS.len().cast_signed();
    let next = (at.cast_signed() + step).rem_euclid(count).cast_unsigned();
    let (key, method) = WAYS[next];
    choose_method(s, method, tx);
    crate::ui::focus(tx, key);
    true
}

/// Back from a review page to the page the server was set up on.
fn back(s: &mut App, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    if stdio::server::back(s, window, tx) {
        tx.instant();
        return;
    }
    let Some(opened) = opened_mut(s, window) else {
        return;
    };
    if opened.program() {
        stdio::saving::back(&mut opened.stdio, tx);
    } else if opened.core.back() {
        crate::ui::focus_when_shown(tx, keys::URL);
    }
    tx.instant();
}

/// The person left the field `key` of a server at an address: from now on it
/// says what is wrong with it. The address names the server after its host
/// unless it has a name of its own.
fn field_left(s: &mut App, which: WindowId, key: &str) {
    let Some(opened) = held_mut(s, which) else {
        return;
    };
    opened.seen.leave([key]);
    if key == keys::URL && opened.core.name_from_url() {
        opened.name = TextEdit::new(opened.core.name());
    }
}

/// The address as typed now; a changed address empties the key field.
fn url_edited(s: &mut App, which: WindowId) {
    if let Some(opened) = held_mut(s, which)
        && opened.core.edit_url(&opened.url.text)
    {
        erase_key(&mut opened.key);
    }
}

/// The header's name as typed now; a changed name empties the key field.
fn header_edited(s: &mut App, which: WindowId) {
    if let Some(opened) = held_mut(s, which)
        && opened.core.edit_header(&opened.header.text)
    {
        erase_key(&mut opened.key);
    }
}

/// The protected key field changed: core hears only whether its text may
/// be sent, never the text.
fn key_edited(s: &mut App, which: WindowId) {
    if let Some(opened) = held_mut(s, which) {
        let ok = header_value_ok(&opened.key.text);
        opened.core.key_edited(ok);
    }
}

fn name_edited(s: &mut App, which: WindowId) {
    if let Some(opened) = held_mut(s, which) {
        opened.core.edit_name(&opened.name.text);
    }
}

/// A way to connect chosen; a change empties the key field.
fn choose_method(s: &mut App, method: Method, tx: &mut Tx) {
    if let Some(opened) = opened_mut(s, tx.window_key())
        && opened.core.choose_method(method)
    {
        erase_key(&mut opened.key);
    }
    tx.instant();
}

/// Continue on the page a server is set up on: its review. While a field
/// stops it, every field says what is wrong with it and the first one takes
/// the keyboard. Nothing is sent.
fn go_on(s: &mut App, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let Some(opened) = opened_mut(s, tx.window_key()).filter(|opened| opened.sets_up()) else {
        return;
    };
    let on = if opened.program() {
        stdio::saving::go_on(&mut opened.stdio, tx)
    } else {
        let on = opened.core.continue_to_review();
        opened.name = TextEdit::new(opened.core.name());
        if on {
            // Coming back to the picks is looking at them again.
            opened.core.picks_reviewed();
            crate::ui::focus_when_shown(tx, keys::NAME);
        } else {
            opened.seen.tried = true;
            let first = opened.core.first_problem().map(|field| match field {
                Field::Url => keys::URL,
                Field::Name => keys::NAME,
                Field::Header => keys::HEADER,
                Field::Key => keys::KEY,
            });
            if let Some(first) = first {
                crate::ui::focus(tx, first);
            }
        }
        on
    };
    if on {
        // The servers of a paste that weren't picked go, with their keys.
        opened.import.clear();
    }
    tx.instant();
}

/// A configuration pasted in its field. The text is read, then erased; the
/// field holds nothing.
fn pasted(s: &mut App, which: WindowId, text: &str) -> bool {
    if let Some(opened) = held_mut(s, which) {
        // Into the erasing string core takes, without a copy left behind.
        if let Some(chosen) = opened.import.paste(text.to_owned().into()) {
            opened.fill(chosen);
        }
        erase(&mut opened.paste);
    }
    true
}

/// Whatever reaches the paste field another way, such as typing, is not
/// kept.
fn paste_typed(s: &mut App, which: WindowId) {
    if let Some(opened) = held_mut(s, which) {
        erase(&mut opened.paste);
    }
}

/// Open file…: the system's chooser, read-only. The file's text, when it
/// comes, is read only by the very opening and revision it was asked for;
/// otherwise it is erased unread. A window a script drives opens no chooser.
fn open_file(s: &mut App, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    if s.windows.get(window).gate.looks_only() {
        return;
    }
    let Some(opened) = opened_mut(s, window).filter(|opened| opened.sets_up()) else {
        return;
    };
    opened.import.clear_picker_problem();
    let ticket = opened.import.file_opened();
    tx.open_file(
        FileDialogOptions {
            title: draw::words::OPEN_FILE.into(),
            ..Default::default()
        },
        move |s: &mut App, answer: rune::FileDialogResult, tx: &mut Tx| {
            use crate::ui::file_dialog::{Kind, answer as opened_file};
            let path = match opened_file(answer, Kind::File, "add server: file picker") {
                Ok(Some(path)) => path,
                Ok(None) => return,
                Err(words) => {
                    if s.windows.has(window)
                        && let Some(opened) =
                            opened_mut(s, window).filter(|opened| opened.sets_up())
                    {
                        opened.import.picker_failed(ticket, words);
                    }
                    return;
                }
            };
            // Room for the most an import reads and one byte more, so the
            // bytes are never moved while they are read, leaving a copy.
            let mut bytes = Vec::with_capacity(MAX_BYTES + 1);
            read_file(&path, &mut bytes);
            match opened_mut(s, window).filter(|opened| opened.sets_up()) {
                Some(opened) => {
                    if let Some(chosen) = opened.import.file_read(ticket, bytes.into()) {
                        opened.fill(chosen);
                    }
                }
                // The page is gone: an opening the file wasn't asked for
                // erases its bytes unread.
                None => drop(Import::default().file_read(ticket, bytes.into())),
            }
            tx.instant();
        },
    );
}

/// Reads the chosen file into `bytes`, at most one byte more than an import
/// reads, so a larger file is told apart without reading it all. A file
/// that can't be read is read as no text, which the importer can't read
/// either.
fn read_file(path: &std::path::Path, bytes: &mut Vec<u8>) {
    let read = std::fs::File::open(path)
        .and_then(|file| file.take(MAX_BYTES as u64 + 1).read_to_end(bytes));
    if let Err(error) = read {
        alfonso_core::log_line!("add server: the chosen file couldn't be read: {error}");
        bytes.fill(0);
        bytes.clear();
    }
}

/// The server at `index` of a pasted configuration picked: it fills the form.
fn choose_entry(s: &mut App, index: usize, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    if let Some(opened) = opened_mut(s, tx.window_key()).filter(|opened| opened.sets_up())
        && let Some(chosen) = opened.import.pick(index)
    {
        opened.fill(chosen);
        // The row that had the keyboard is gone.
        crate::ui::focus(tx, keys::PASTE);
    }
    tx.instant();
}

/// A key pressed in the dialog, before whatever has the keyboard in it. True
/// when the dialog took it.
pub(crate) fn before_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    stdio::before_key(s, ev, tx)
}

/// Picks or unpicks the Alfonso `id`, among those offered now.
fn toggle_pick(s: &mut App, id: &str, tx: &mut Tx) {
    let candidates = runtime::candidates(s);
    if let Some(opened) = opened_mut(s, tx.window_key()) {
        match opened.stdio.install_mut() {
            Some(install) => install.toggle_pick(id, &candidates),
            None => opened.core.toggle_pick(id, &candidates),
        };
    }
    tx.instant();
}

/// How the address's hold shows to an opening reviewing it.
fn hold(s: &App, opened: &Opened) -> Option<Hold> {
    crate::shown::Shown::peek(&s.data.connections)
        .adding
        .held(opened.core.url())
}

/// The Alfonsos the picks offer `opened`: those bound here now. A picture
/// has no daemon link, so no Alfonso is known to be bound to this computer;
/// it offers the sample fleet's first six instead.
pub(crate) fn offered(s: &App, opened: &Opened) -> Vec<Candidate> {
    if !opened.picture {
        return runtime::candidates(s);
    }
    picks::candidates(
        s.model
            .agents
            .iter()
            .take(PICTURE_PICKS)
            .map(|agent| picks::Fact {
                id: &agent.id,
                name: &agent.name,
                workspace: agent.workspace.as_ref().map(|space| space.name.as_str()),
                standing: picks::Standing::Here { binding: 0 },
            }),
    )
}

/// Add server: the gate lets the press through once, for exactly the
/// request the page shows; then the key moves out of its field into the
/// create, or the add goes alone.
fn add(s: &mut App, drawn: &Approval, revision: u64, connection: Option<u64>, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    let Some(opened) = opened(s, window) else {
        return;
    };
    let candidates = runtime::candidates(s);
    let link = runtime::link(s);
    let Ok(approval) = opened.core.approval(hold(s, opened), &candidates, link) else {
        return;
    };
    let Some(link) = link else {
        return;
    };
    // The edit or reconnect can precede the frame that replaces the button.
    if opened.core.revision() != revision || Some(link) != connection || &approval != drawn {
        return;
    }
    if !s.allows(keys::ADD, &approval.operation, tx) {
        return;
    }
    let Some(opened) = opened_mut(s, window) else {
        return;
    };
    let key = matches!(approval.plan.way, Way::NewKey { .. })
        .then(|| KeyText::new(std::mem::take(&mut opened.key.text)));
    erase_key(&mut opened.key);
    let Ok((attempt, step)) = runtime::begin(s, &approval, key) else {
        return;
    };
    if let Some(opened) = opened_mut(s, window) {
        opened.core.pressed(&approval, attempt, link);
    }
    runtime::dispatch(s, step);
    tx.instant();
}

/// Add in local mode: the gate lets the press through once, for exactly
/// the slug, digest, name and picks the page shows, and the add goes once.
/// A press drawn for an earlier revision, link or approval sends nothing.
fn add_local(
    s: &mut App,
    drawn: &LocalApproval,
    revision: u64,
    connection: Option<u64>,
    tx: &mut Tx,
) {
    if tx.key_repeat() {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    let Some(opened) = opened(s, window) else {
        return;
    };
    let candidates = runtime::candidates(s);
    let link = runtime::link(s);
    let Ok(approval) = local_approval(s, opened, &candidates, link) else {
        return;
    };
    // The edit, the new listing or the reconnect can precede the frame
    // that replaces the button.
    if opened.core.revision() != revision || link != connection || &approval != drawn {
        return;
    }
    if !s.allows(keys::ADD, &approval.operation, tx) {
        return;
    }
    let Some(attempt) = runtime::begin_local(s, &approval) else {
        return;
    };
    if let Some(opened) = opened_mut(s, window) {
        opened.core.local_pressed(&approval, attempt);
    }
    runtime::send_local(s, &approval, attempt);
    tx.instant();
}

/// What Add approves in local mode now for `opened`, or why it can't be
/// pressed.
fn local_approval(
    s: &App,
    opened: &Opened,
    candidates: &[Candidate],
    link: Option<u64>,
) -> Result<LocalApproval, Blocked> {
    let held = opened
        .core
        .local_mode()
        .is_some_and(|local| runtime::local_held(s, local.server()));
    opened.core.local_approval(held, candidates, link)
}

/// A press a test keeps to make later.
#[cfg(test)]
pub(crate) type KeptPress = Box<dyn Fn(&mut App, &mut Tx)>;

/// Add in local mode exactly as the dialog in window `which` draws it now,
/// for a test to press later, after the dialog changed under it. Rune
/// never delivers a held release to a button keyed anew, so only this
/// reaches the handler with a stale drawing. None while Add can't be
/// pressed.
#[cfg(test)]
pub(crate) fn add_local_as_drawn(s: &App, which: impl Which) -> Option<KeptPress> {
    let opened = opened(s, which)?;
    let link = runtime::link(s);
    let approval = local_approval(s, opened, &offered(s, opened), link).ok()?;
    let revision = opened.core.revision();
    Some(Box::new(move |s: &mut App, tx: &mut Tx| {
        add_local(s, &approval, revision, link, tx)
    }))
}

/// Check again on an add whose outcome is unknown: one more overview read,
/// never a write.
fn check_add(s: &mut App, tx: &mut Tx) {
    if tx.key_repeat() || s.windows.get(tx.window_key()).gate.looks_only() {
        return;
    }
    let Some(opened) = opened(s, tx.window_key()) else {
        return;
    };
    let url = opened.core.url().to_owned();
    runtime::check_again(s, &url);
    tx.instant();
}

/// Check again after the vault's list couldn't be read for a saved key.
fn check_key(s: &mut App, tx: &mut Tx) {
    if tx.key_repeat() || s.windows.get(tx.window_key()).gate.looks_only() {
        return;
    }
    let read = opened_mut(s, tx.window_key()).and_then(|opened| opened.core.check_saved_key());
    if let Some(read) = read {
        runtime::read_inventory(s, read);
    }
    tx.instant();
}

/// Check again on the sign-in page after its read failed.
fn check_list(s: &mut App, tx: &mut Tx) {
    if tx.key_repeat() || s.windows.get(tx.window_key()).gate.looks_only() {
        return;
    }
    let Some(opened) = opened_mut(s, tx.window_key()) else {
        return;
    };
    if opened.core.check_overview() {
        let opening = opened.core.opening();
        runtime::check_overview(s, opening);
    }
    tx.instant();
}

/// Sign in…: a fresh press starts the added server's browser sign-in, only
/// while the overview shows it waiting for one and the vault offers it.
fn sign_in(s: &mut App, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let Some(opened) = opened(s, tx.window_key()) else {
        return;
    };
    if !opened
        .core
        .identity()
        .is_some_and(|identity| identity.may_sign_in())
    {
        return;
    }
    let Some(need) = opened.sign_in_need() else {
        return;
    };
    crate::panes::sign_ins::connect_sign_in(s, &need, keys::SIGN_IN, tx);
}
