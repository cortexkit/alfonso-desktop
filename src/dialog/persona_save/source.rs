//! Sends the save and deletion steps' calls over this computer's own
//! connection, off the window thread, and hands each answer back where it
//! belongs (`dialog::poll_agent_dialogs`).
//!
//! - The editor's core opening is given what a save rests on when it opens: this
//!   computer's `persona.list`, the `persona.read` of the version it edits or of
//!   the persona it copies, and what the Catalog says is installed. The
//!   Overview, lists, options and instructions of an edit and of a copy are
//!   filled from that read.
//! - A deletion's confirmation reads the list into its own opening.
//! - A write's answer always reaches the app's keeper of writes, even when its
//!   step has closed. A lost answer gets one receipt lookup for the original
//!   write, and one more by itself over each newer connection
//!   ([`check_after_reconnecting`]), which can say that the write never
//!   arrived. Check again asks for another on the person's press. The write is
//!   never sent again.
//! - Each write settled makes the Catalog's list read again, and what every
//!   editor on this computer rests on, in any window, and a confirmation's own
//!   list while its step is open: what they rested on may have changed.
//! - When the connection to this computer is lost, replaced or made again, every
//!   editor and confirmation drops what it read over the earlier one
//!   ([`follow_connection`]); nothing is read while it is down, and each editor
//!   reads again once it is back.
//!
//! An answer for an opening or a step that has closed or been replaced changes
//! only what the keeper of writes holds. A window drawn with no connection (a
//! scene, a script) sends nothing; the scenes stand the samples in for the
//! service's answers.

use alfonso_core::panes::catalog::installed_row;
use alfonso_core::panes::persona_authoring::{
    Answered, CheckTicket, Checked, ComputerId, Dispatch, Landed, ListTicket, OpeningToken,
    OriginalTicket, ReadTicket, WriteTicket,
};
use alfonso_core::panes::persona_editor::save::Stage;
use alfonso_core::panes::persona_editor::{Start, Unread};
use alfonso_core::wire::Op;
use alfonso_core::wire::cloud_catalog::browse::Kind;
use alfonso_core::wire::persona_authoring::private::{
    Confirmed, Content, Installed, KeptVersion, PackageKind, PersonaList, list_params, list_reply,
    read_original_params, read_original_reply, read_params, read_reply,
};
use alfonso_core::wire::persona_authoring::{Failure, PackageName, Refusal};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::{Opened, View, dialog_mut, dialog_of};
use crate::dialog::Dialog;
use crate::dialog::persona_editor::{Opened as Editor, held_mut};
use crate::panes::catalog::personas::HERE;
use crate::shown::Shown;
use crate::source::agent_dialogs::Reply as AgentReply;
use crate::source::persona_list::with_owner;
use crate::state::{App, Which, WindowId};

/// Stands for a step's serial in a receipt lookup that the app starts by itself:
/// no step asked for it, and none has this serial.
const NO_STEP: u64 = 0;

/// One answer, for the window whose step or editor asked.
pub(crate) struct Reply {
    window: WindowId,
    ask: Ask,
    answer: Result<Vec<u8>, CallError>,
}

/// What was asked.
enum Ask {
    /// Step `serial` sent a write under the ticket.
    Write { serial: u64, ticket: WriteTicket },
    /// A shared receipt lookup. `serial` names the step that started it,
    /// not the other steps that may be waiting for its result.
    Check { serial: u64, ticket: CheckTicket },
    /// A list read into an editor's opening or a confirmation's.
    List { to: To, ticket: ListTicket },
    /// A read of the private version an editor's opening edits or copies.
    Read {
        token: OpeningToken,
        ticket: ReadTicket,
    },
    /// A read of the Catalog persona an editor's opening copies.
    Original {
        token: OpeningToken,
        ticket: OriginalTicket,
    },
}

#[derive(Clone, Copy)]
enum To {
    Editor(OpeningToken),
    Confirm(u64),
}

/// Whether `reply` answers what `dialog` asked.
pub(crate) fn sent(dialog: &Dialog, reply: &Reply) -> bool {
    match (&reply.ask, dialog) {
        (
            Ask::Write { serial, .. }
            | Ask::List {
                to: To::Confirm(serial),
                ..
            },
            Dialog::PersonaSave(opened),
        ) => opened.serial == *serial,
        (
            Ask::List {
                to: To::Editor(token),
                ..
            }
            | Ask::Read { token, .. }
            | Ask::Original { token, .. },
            Dialog::PersonaEditor(opened),
        ) => opened.token() == *token,
        _ => false,
    }
}

/// This transport only reaches this computer. Even a new persona with no
/// base, which needs no prior list read, must have a matching destination.
pub(super) fn can_send(s: &App, computer: &ComputerId) -> bool {
    if computer.as_str() != HERE || crate::source::persona_list::down(s) {
        return false;
    }
    #[cfg(test)]
    if s.data.agent_dialogs.calls.is_some() {
        return true;
    }
    crate::source::agent_dialogs::here_connected(s)
        && crate::source::persona_list::transport_current(s)
}

/// Sends `params` as `op` for window `window`, its answer coming back as
/// `ask`'s. False when nothing could leave the app.
fn call(s: &mut App, window: WindowId, ask: Ask, op: Op, params: Value, write: bool) -> bool {
    // While this computer's connection is down, nothing a write rests on is
    // read: the answer would pass for one read over the connection that
    // comes next, though it wasn't. The reads go out again once the
    // connection is back ([`follow_connection`]).
    let rests_on = matches!(
        ask,
        Ask::List { .. } | Ask::Read { .. } | Ask::Original { .. }
    );
    if rests_on && crate::source::persona_list::down(s) {
        return false;
    }
    #[cfg(test)]
    if let Some(calls) = &mut s.data.agent_dialogs.calls {
        let answer = calls(op, params);
        let reply = AgentReply::PersonaSave(Box::new(Reply {
            window,
            ask,
            answer,
        }));
        s.data.agent_dialogs.replies.push(reply);
        return true;
    }
    let reply = move |answer| {
        AgentReply::PersonaSave(Box::new(Reply {
            window,
            ask,
            answer,
        }))
    };
    if write {
        crate::source::agent_dialogs::write_here(s, op, params, reply)
    } else {
        crate::source::agent_dialogs::read_here(s, op, params, reply)
    }
}

// --- What the openings rest on ---------------------------------------------------------

/// Gives the editor of opening `token` what the Catalog says is installed
/// on this computer: the personas, skills and flows a save may pin. Only
/// an opening on this computer takes it.
pub(in crate::dialog) fn give_installed(s: &mut App, window: WindowId, token: OpeningToken) {
    let catalog = &s.data.cloud_catalog;
    let installed: Vec<Installed> = catalog
        .packages
        .iter()
        .flatten()
        .filter_map(|package| {
            let kind = match package.kind {
                Kind::Persona => PackageKind::Persona,
                Kind::Skill => PackageKind::Skill,
                Kind::Flow => PackageKind::Flow,
                _ => return None,
            };
            let row = installed_row(package, catalog.installed.as_ref())?;
            Some(Installed {
                name: PackageName::parse(&package.name)?,
                kind,
                version: row.version.clone(),
            })
        })
        .collect();
    let selection = crate::source::persona_list::selection(s, installed);
    if let Some(editor) = held_mut(s, window, token)
        && editor.entry.computer == ComputerId::new(HERE)
    {
        if let Some(selection) = selection {
            // A refused selection leaves the opening holding none.
            let _ = editor.opening.set_installed(selection);
        } else {
            editor.opening.clear_installed();
        }
    }
}

/// Asks for what the editor of opening `token` in window `which` rests on:
/// this computer's list, and the read of the version it edits or copies.
/// The editor reads only this computer's personas, over its own
/// connection.
pub(in crate::dialog) fn read_for_editor(s: &mut App, which: impl Which, token: OpeningToken) {
    let window = s.windows.id_of(which);
    give_installed(s, window, token);
    let tickets = with_owner(s, |s, owner| {
        let editor = held_mut(s, window, token)?;
        if editor.entry.computer != ComputerId::new(HERE) {
            return None;
        }
        if let Start::Edit { slot, .. } | Start::ForkPrivate { slot, .. } = &editor.entry.start {
            let slot = slot.clone();
            editor.opening.select(Some(slot));
        }
        if editor.unread.is_some() {
            editor.unread = Some(Unread::Reading);
        }
        let list = editor.opening.issue_list(owner);
        let read = editor.opening.issue_read(owner);
        let original = match &editor.entry.start {
            Start::ForkCatalog { release, .. } => editor
                .opening
                .issue_original(&release.name, &release.version),
            Start::New | Start::Edit { .. } | Start::ForkPrivate { .. } => None,
        };
        Some((list, read, original))
    });
    let Some((list, read, original)) = tickets else {
        return;
    };
    if let Some(ticket) = original {
        let params = read_original_params(ticket.name(), ticket.version());
        let ask = Ask::Original {
            token,
            ticket: ticket.clone(),
        };
        if !call(s, window, ask, Op::CorePersonaRead, params, false)
            && let Some(editor) = held_mut(s, window, token)
        {
            let unsent = Failure::Unanswered { maybe_sent: false };
            couldnt_read(editor, &unsent);
            editor.opening.original_landed(&ticket, Err(unsent));
        }
    }
    let ask = Ask::List {
        to: To::Editor(token),
        ticket: list.clone(),
    };
    if !call(s, window, ask, Op::CorePersonaList, list_params(), false)
        && let Some(editor) = held_mut(s, window, token)
    {
        let unsent = Failure::Unanswered { maybe_sent: false };
        editor.opening.list_landed(&list, Err(unsent));
    }
    if let Some(read) = read {
        let params = read_params(read.digest());
        let ask = Ask::Read {
            token,
            ticket: read,
        };
        if !call(s, window, ask, Op::CorePersonaRead, params, false)
            && let Some(editor) = held_mut(s, window, token)
        {
            let unsent = Failure::Unanswered { maybe_sent: false };
            couldnt_read(editor, &unsent);
        }
    }
}

/// The read that fills `editor` came to `failure`: it was refused, lost or
/// never left. Once an earlier read filled it, a failed later one takes
/// nothing away.
fn couldnt_read(editor: &mut Editor, failure: &Failure) {
    if editor.unread.is_some() {
        editor.unread = Some(Unread::after(failure));
    }
}

/// Asks for this computer's list into the own opening of confirmation
/// `serial`.
pub(super) fn read_for_confirm(s: &mut App, window: WindowId, serial: u64) {
    let ticket = with_owner(s, |s, owner| {
        let opening = dialog_mut(s, window, serial)?.own.as_deref_mut()?;
        Some(opening.issue_list(owner))
    });
    let Some(ticket) = ticket else {
        return;
    };
    let ask = Ask::List {
        to: To::Confirm(serial),
        ticket: ticket.clone(),
    };
    if !call(s, window, ask, Op::CorePersonaList, list_params(), false)
        && let Some(opening) = dialog_mut(s, window, serial).and_then(|o| o.own.as_deref_mut())
    {
        let unsent = Failure::Unanswered { maybe_sent: false };
        opening.list_landed(&ticket, Err(unsent));
    }
}

/// What the persona a copy starts from is made of, once it was read.
pub(super) fn source_of(editor: &Editor) -> Option<&Content> {
    match &editor.entry.start {
        Start::ForkCatalog { release, .. } => {
            editor.opening.original(&release.name, &release.version)
        }
        Start::ForkPrivate { .. } => editor.opening.loaded().map(|loaded| &**loaded),
        Start::New | Start::Edit { .. } => None,
    }
}

/// Fills an editor's Overview, lists, options and instructions from what
/// its opening read: the version it edits, or the persona it copies. Only
/// what isn't known yet is filled, so nothing the person typed is replaced.
fn load_editor(editor: &mut Editor) {
    let content = if matches!(editor.entry.start, Start::Edit { .. }) {
        let Some(base) = editor.opening.loaded().cloned() else {
            return;
        };
        editor.draft.load(&base);
        editor.baseline.overview.load(&base);
        (*base).clone()
    } else {
        let Some(source) = source_of(editor).cloned() else {
            return;
        };
        editor.draft.load_source(&source);
        editor.baseline.overview.load_source(&source);
        source
    };
    editor.unread = None;
    editor.show_draft();
    editor.lists.load(content.body());
    editor.options.load(content.body());
    editor.instructions.load(content.prompt());
    editor.baseline.load_body(content.body());
    editor.baseline.load_prompt(content.prompt());
}

/// Every editor open on this computer's personas, in any window, on top or
/// under a step.
fn editors_here(s: &App) -> Vec<(WindowId, OpeningToken)> {
    let here = ComputerId::new(HERE);
    let mut found = Vec::new();
    for window in s.windows.ids() {
        let held = s.windows.get(window);
        let covered = Shown::peek(&held.covered_dialogs)
            .iter()
            .map(|(dialog, _)| dialog);
        for dialog in Shown::peek(&held.dialog).iter().chain(covered) {
            if let Dialog::PersonaEditor(editor) = dialog
                && editor.entry.computer == here
            {
                found.push((window, editor.token()));
            }
        }
    }
    found
}

/// Whether any window holds a persona editor or an open persona deletion's
/// confirmation on this computer, on top or under another step. Those
/// dialogs show (or decide from) this computer's `persona.list`, so they keep
/// the watch of that list open.
pub(crate) fn watch_lists_wanted(s: &App) -> bool {
    let here = ComputerId::new(HERE);
    for window in s.windows.ids() {
        let held = s.windows.get(window);
        let covered = Shown::peek(&held.covered_dialogs)
            .iter()
            .map(|(dialog, _)| dialog);
        for dialog in Shown::peek(&held.dialog).iter().chain(covered) {
            match dialog {
                Dialog::PersonaEditor(editor) if editor.entry.computer == here => return true,
                Dialog::PersonaSave(opened)
                    if opened.deletes()
                        && opened
                            .own
                            .as_deref()
                            .is_some_and(|own| own.binding().computer == here) =>
                {
                    return true;
                }
                _ => {}
            }
        }
    }
    false
}

/// Gives a list from `persona.list_watch` (or a hint read of its own) to the
/// opening of every persona editor and open deletion confirmation on this
/// computer over the current connection. Only openings whose list actually
/// changed have their window's dialog cell written; text typed in an editor
/// and its cursor are never touched (`Opening::list_from_watch`). True when
/// anything changed.
pub(crate) fn watch_list_landed(s: &mut App, list: &PersonaList) -> bool {
    let held = Shown::peek(&s.data.persona_list);
    let (owner, generation) = (&held.owner, held.generation);
    let here = ComputerId::new(HERE);
    let mut changed = false;
    for window in s.windows.ids() {
        let win = s.windows.get_mut(window);
        let into = |dialog: &mut Dialog,
                    owner: &alfonso_core::panes::persona_authoring::WriteOwner| {
            match dialog {
                Dialog::PersonaEditor(editor) => {
                    let binding = editor.opening.binding();
                    binding.computer == here
                        && binding.generation == generation
                        && editor.opening.list_from_watch(owner, list.clone())
                }
                Dialog::PersonaSave(opened) => opened.own.as_deref_mut().is_some_and(|own| {
                    own.binding().computer == here
                        && own.binding().generation == generation
                        && own.list_from_watch(owner, list.clone())
                }),
                _ => false,
            }
        };
        let mut top_changed = false;
        Shown::apply(&mut win.dialog, |dialog| {
            top_changed = dialog.as_mut().is_some_and(|dialog| into(dialog, owner));
            top_changed
        });
        let mut covered_changed = false;
        Shown::apply(&mut win.covered_dialogs, |covered| {
            for (dialog, _) in covered.iter_mut() {
                covered_changed |= into(dialog, owner);
            }
            covered_changed
        });
        changed |= top_changed | covered_changed;
    }
    changed
}

/// Asks again for what every editor on this computer rests on, in every
/// window: what it held was read before a write settled or before the
/// connection changed, and backs nothing now. The text typed in each stays,
/// and so does the version each edits.
fn reread_editors(s: &mut App) {
    for (window, token) in editors_here(s) {
        read_for_editor(s, window, token);
    }
}

/// Brings the core opening of every editor and deletion open on this
/// computer onto the connection to it the app counts now, when that moved:
/// a connection lost, replaced or made again, whether the link's label or
/// the transport told of it. What each held or asked over the earlier
/// connection is dropped with its reservations, so a review or a
/// confirmation made on it sends nothing; its typed text and the version
/// it edits stay. Once the connection is up, each editor reads its list
/// and its version again. A deletion's confirmation says it changed and is
/// opened again from its card instead. True when anything was brought
/// over.
pub(crate) fn follow_connection(s: &mut App) -> bool {
    let Some((generation, down)) = crate::source::persona_list::moved(s) else {
        return false;
    };
    for (window, token) in editors_here(s) {
        if let Some(editor) = held_mut(s, window, token) {
            editor.opening.reconnect(generation);
        }
    }
    let reconnect = |dialog: &mut Dialog| match dialog {
        Dialog::PersonaSave(opened) => super::delete::reconnected(opened, generation),
        _ => false,
    };
    for window in s.windows.ids() {
        let held = s.windows.get_mut(window);
        // Merely looking for a persona deletion must not redraw panes that
        // track the window's dialog, even when no dialog is open.
        crate::shown::Shown::apply(&mut held.dialog, |dialog| {
            dialog.as_mut().is_some_and(reconnect)
        });
        crate::shown::Shown::apply(&mut held.covered_dialogs, |covered| {
            let mut changed = false;
            for (dialog, _) in covered {
                changed |= reconnect(dialog);
            }
            changed
        });
    }
    if !down {
        reread_editors(s);
    }
    true
}

// --- Writes --------------------------------------------------------------------------

/// A step can receive its answer under another dialog without closing that dialog.
fn held_step_mut(s: &mut App, window: WindowId, serial: u64) -> Option<&mut Opened> {
    let is_step =
        |dialog: &Dialog| matches!(dialog, Dialog::PersonaSave(opened) if opened.serial == serial);
    let held = s.windows.find_mut(window)?;
    let dialog = if held.dialog.as_ref().is_some_and(is_step) {
        held.dialog.as_mut()?
    } else {
        let at = held
            .covered_dialogs
            .iter()
            .position(|(dialog, _)| is_step(dialog))?;
        &mut held.covered_dialogs[at].0
    };
    match dialog {
        Dialog::PersonaSave(opened) => Some(opened),
        _ => None,
    }
}

/// Sends `dispatch`'s write for step `serial` once. If no task started,
/// settle the reservation just as for a proven unsent transport reply.
pub(super) fn send_write(s: &mut App, window: WindowId, serial: u64, dispatch: Dispatch) {
    let write = dispatch.write();
    let ask = Ask::Write {
        serial,
        ticket: dispatch.ticket().clone(),
    };
    if can_send(s, dispatch.ticket().computer())
        && call(s, window, ask, write.op(), write.params(), true)
    {
        return;
    }
    let ticket = dispatch.ticket();
    let answered = with_owner(s, |_, owner| owner.write_not_started(ticket));
    write_landed(s, window, serial, ticket, answered);
}

/// Starts the receipt lookup for this write, or joins the one already out
/// over this connection. Every step that shows the write as unconfirmed waits
/// for it. With no connection nothing is asked and they remain unconfirmed.
pub(super) fn check(s: &mut App, window: WindowId, serial: u64, write: &WriteTicket) {
    let computer = write.computer();
    if !can_send(s, computer) {
        return;
    }
    let generation = crate::shown::Shown::peek(&s.data.persona_list).generation;
    let Some((ticket, params)) = with_owner(s, |_, owner| {
        if owner.unresolved_ticket(computer).as_ref() != Some(write) {
            return None;
        }
        owner.issue_check(computer, generation)
    }) else {
        return;
    };
    for (window, serial, next) in steps(s, |view| match view {
        View::Write { stage, .. } => stage.checking(ticket.clone()),
        _ => None,
    }) {
        if let Some(opened) = held_step_mut(s, window, serial)
            && let View::Write { stage, .. } = &mut opened.view
        {
            *stage = next;
        }
    }
    let Some(params) = params else {
        return;
    };
    let ask = Ask::Check {
        serial,
        ticket: ticket.clone(),
    };
    if !call(s, window, ask, Op::CorePersonaRequestStatus, params, false) {
        checked(s, window, serial, ticket, None);
    }
}

/// Once this computer is connected again, looks up what became of a write
/// whose answer was lost over an earlier connection: once per connection, and
/// also when its step has closed, so that no lost write keeps this computer's
/// personas from being changed. True when a lookup started.
pub(crate) fn check_after_reconnecting(s: &mut App) -> bool {
    let here = ComputerId::new(HERE);
    let held = crate::shown::Shown::peek(&s.data.persona_list);
    if !held.owner.check_due(&here, held.generation) || !can_send(s, &here) {
        return false;
    }
    let Some(write) = held.owner.unresolved_ticket(&here) else {
        return false;
    };
    let window = s.windows.first_id();
    check(s, window, NO_STEP, &write);
    true
}

/// The save and deletion steps in any window, on top or under another
/// dialog, for which `next` gives a stage, with that stage.
fn steps(s: &App, next: impl Fn(&View) -> Option<Stage>) -> Vec<(WindowId, u64, Stage)> {
    let mut found = Vec::new();
    for window in s.windows.ids() {
        let held = s.windows.get(window);
        let covered = held.covered_dialogs.iter().map(|(dialog, _)| dialog);
        for dialog in held.dialog.iter().chain(covered) {
            if let Dialog::PersonaSave(opened) = dialog
                && let Some(next) = next(&opened.view)
            {
                found.push((window, opened.serial, next));
            }
        }
    }
    found
}

/// The step `serial` closes: what it wrote was made. A save's editor under
/// it closes with it only while the editor holds exactly what the save
/// carried; text that reached it after the press wasn't saved, and stays.
fn finish(s: &mut App, window: WindowId, serial: u64) {
    let Some(opened) = dialog_of(s, window, serial) else {
        return;
    };
    let (token, deletes) = (opened.token, opened.deletes());
    let saved = !deletes && super::holds_as_carried(s, window, opened);
    let page = saved
        .then(|| super::saved::after(s, window, opened))
        .flatten();
    s.close_dialog(window);
    let editor_on_top = matches!(
        s.windows.get(window).dialog.as_ref(),
        Some(Dialog::PersonaEditor(editor)) if editor.token() == token
    );
    if saved && editor_on_top {
        s.close_dialog(window);
        if let Some(page) = page {
            s.open_dialog(window, Dialog::PersonaSave(Box::new(page)));
        }
    }
}

/// Closes a confirmed original step once it is on top again. The editor's
/// draft is compared at that time, in case its text has changed meanwhile.
pub(crate) fn finish_visible(s: &mut App, window: WindowId) -> bool {
    let Some(Dialog::PersonaSave(opened)) =
        s.windows.find(window).and_then(|held| held.dialog.as_ref())
    else {
        return false;
    };
    if !matches!(
        opened.view,
        View::Write {
            stage: Stage::Made,
            earlier: false,
            ..
        }
    ) {
        return false;
    }
    let serial = opened.serial;
    finish(s, window, serial);
    true
}

/// A write of step `serial` settled: the Catalog's list is read again, and
/// so is what every editor on this computer rests on, in any window, and
/// the list of a deletion's confirmation while its step is open, since the
/// write may have changed them. A step whose own write was made has closed
/// by then ([`finish`]), and its editor with it.
fn settled(s: &mut App, window: WindowId, serial: u64) {
    crate::source::persona_list::reread(s);
    if dialog_of(s, window, serial).is_some_and(|opened| opened.deletes()) {
        read_for_confirm(s, window, serial);
    }
    reread_editors(s);
}

fn write_landed(
    s: &mut App,
    window: WindowId,
    serial: u64,
    ticket: &WriteTicket,
    answered: Answered,
) -> bool {
    let mut made = false;
    let saved = match &answered {
        Answered::Confirmed(Confirmed::Saved(receipt)) => Some(receipt.slot().clone()),
        _ => None,
    };
    if let Some(opened) = held_step_mut(s, window, serial) {
        let next = match &opened.view {
            View::Write { stage, .. } => stage.answered(ticket, answered.clone()),
            _ => None,
        };
        if let Some(next) = next {
            made = next == Stage::Made;
            if made {
                opened.saved_slot.clone_from(&saved);
            }
            match &next {
                Stage::Refused(Refusal::InUse { agents, slots }) if opened.deletes() => {
                    opened.view = super::delete::in_use_view(opened, agents, slots.len());
                }
                _ => {
                    if let View::Write { stage, .. } = &mut opened.view {
                        *stage = next;
                    }
                }
            }
        }
    }
    match answered {
        Answered::Unresolved => check(s, window, serial, ticket),
        Answered::Confirmed(_) | Answered::Refused(_) | Answered::NotSent => {
            if let Answered::Refused(ref refusal) = answered
                && let Some((tab, field)) = super::rules::refusal_field(refusal)
                && let Some(opened) = dialog_of(s, window, serial)
                && !opened.deletes()
                && super::holds_as_carried(s, window, opened)
                && let View::Write { asked, .. } = opened.view
            {
                let token = opened.token;
                let words = super::rules::refused(
                    refusal,
                    asked,
                    &opened.title,
                    opened.computer.as_deref(),
                );
                s.close_dialog(window);
                if let Some(editor) = held_mut(s, window, token) {
                    editor.show_problem(tab, field, words);
                }
            }
            if let (true, Some(slot)) = (made, saved) {
                crate::source::persona_list::pick_when_listed(s, window, slot);
            }
            if made {
                finish(s, window, serial);
            }
            settled(s, window, serial);
        }
        Answered::Stale => return false,
    }
    true
}

/// A lookup that says what became of the write also settles matching steps
/// that weren't waiting for it. An inconclusive reply affects only its
/// waiters.
fn after_check(view: &View, ticket: &CheckTicket, checked: Checked) -> Option<Stage> {
    let settled = match checked {
        Checked::Made => Some(Stage::Made),
        Checked::NotMade => Some(Stage::NotMade),
        Checked::Unknown | Checked::Stale => None,
    };
    match view {
        View::Write { stage, .. } => settled
            .filter(|_| stage.unconfirmed_write() == Some(ticket.write()))
            .or_else(|| stage.checked(ticket, checked)),
        View::Blocked { check, .. } => settled.filter(|_| check.as_ref() == Some(ticket.write())),
        _ => None,
    }
}

fn checked(
    s: &mut App,
    window: WindowId,
    serial: u64,
    ticket: CheckTicket,
    answer: Option<Result<Vec<u8>, CallError>>,
) -> bool {
    let answer = answer.as_ref().map(Result::as_deref);
    let (checked, receipt) = with_owner(s, |_, owner| {
        let (checked, receipt) = owner.check_landed_with_receipt(&ticket, answer);
        if checked == Checked::Stale
            && owner.unresolved_ticket(ticket.computer()).as_ref() == Some(ticket.write())
        {
            // A retired lookup proves nothing; release any step still waiting on it.
            (Checked::Unknown, None)
        } else {
            (checked, receipt)
        }
    });
    if checked == Checked::Stale {
        return false;
    }
    let matching = steps(s, |view| after_check(view, &ticket, checked));
    let changed = !matching.is_empty();
    let saved = match receipt {
        Some(Confirmed::Saved(receipt)) => Some(receipt.slot().clone()),
        _ => None,
    };
    for (window, serial, next) in matching {
        let Some(opened) = held_step_mut(s, window, serial) else {
            continue;
        };
        match &mut opened.view {
            View::Write { stage, earlier, .. } => {
                let finish_now = next == Stage::Made && !*earlier;
                *stage = next;
                if finish_now {
                    opened.saved_slot.clone_from(&saved);
                    if let Some(slot) = &saved {
                        crate::source::persona_list::pick_when_listed(s, window, slot.clone());
                    }
                    finish(s, window, serial);
                }
            }
            View::Blocked { asked, .. } => {
                opened.view = View::Write {
                    asked: *asked,
                    persona: opened.title.clone(),
                    stage: next,
                    earlier: true,
                };
            }
            _ => {}
        }
    }
    let free = matches!(checked, Checked::Made | Checked::NotMade);
    if free {
        settled(s, window, serial);
    }
    changed || free
}

/// Gives `reply` to the keeper of writes and to what asked, when that is
/// still open. True when what a window shows may have changed.
pub(crate) fn landed(s: &mut App, reply: Reply) -> bool {
    let Reply {
        window,
        ask,
        answer,
    } = reply;
    match ask {
        Ask::Write { serial, ticket } => {
            let answered = with_owner(s, |_, owner| {
                owner.write_answered(&ticket, answer.as_deref())
            });
            write_landed(s, window, serial, &ticket, answered)
        }
        Ask::Check { serial, ticket } => checked(s, window, serial, ticket, Some(answer)),
        Ask::List { to, ticket } => {
            let list = list_reply(answer.as_deref());
            let landed = match to {
                To::Editor(token) => held_mut(s, window, token)
                    .map(|editor| editor.opening.list_landed(&ticket, list)),
                To::Confirm(serial) => dialog_mut(s, window, serial)
                    .and_then(|opened| opened.own.as_deref_mut())
                    .map(|opening| opening.list_landed(&ticket, list)),
            };
            landed.is_some_and(|landed| landed != Landed::Stale)
        }
        Ask::Read { token, ticket } => {
            let read = read_reply(ticket.digest(), answer.as_deref());
            let Some(editor) = held_mut(s, window, token) else {
                return false;
            };
            let failed = read.as_ref().err().cloned();
            let landed = editor.opening.read_landed(&ticket, read);
            if landed == Landed::Installed {
                load_editor(editor);
            } else if let Some(failure) = failed
                && landed != Landed::Stale
            {
                couldnt_read(editor, &failure);
            }
            landed != Landed::Stale
        }
        Ask::Original { token, ticket } => {
            if let Err(error) = &answer {
                alfonso_core::log_line!(
                    "persona editor: reading {} {} failed: {error:?}",
                    ticket.name().as_str(),
                    ticket.version().as_str()
                );
            }
            let read = read_original_reply(ticket.name(), ticket.version(), answer.as_deref());
            let Some(editor) = held_mut(s, window, token) else {
                return false;
            };
            let failed = read.as_ref().err().cloned();
            let landed = editor.opening.original_landed(&ticket, read);
            if landed == Landed::Installed {
                load_editor(editor);
            } else if let Some(failure) = failed
                && landed != Landed::Stale
            {
                couldnt_read(editor, &failure);
            }
            landed != Landed::Stale
        }
    }
}

// --- Sample states ---

/// The sentence the sample's new version of Reviewer adds to what was read.
pub(super) const ADDED_SENTENCE: &str = "Suggest a test for each finding.";

/// The tool group the sample's new version adds, as optional.
const ADDED_TOOL: &str = "chat.ask/v1";

/// A `persona.read` reply standing in for the service's answer for Reviewer's
/// version 1, shaped as the pinned persona-authoring-v1.1 read sample: the
/// sample's Reviewer, read before the person added the sentence and the tool.
fn reviewer_read() -> Vec<u8> {
    let (mut body, _) = crate::dialog::persona_lists::reviewer_sample();
    body.capabilities
        .retain(|capability| capability.capability() != ADDED_TOOL);
    let slot = crate::panes::catalog::persona_scenes::reviewer();
    let reply = json!({"result": {
        "body": body, "created_at_ms": 0, "digest": slot.digest.as_str(),
        "edited_from": null, "extends": null,
        "forked_from": {"name": crate::panes::catalog::persona_scenes::CODE, "version": "2.0.0"},
        "latest": true, "lineage": "<lineage>", "message_tool_snapshot": {},
        "name": "local:persona-reviewer",
        "prompt": crate::dialog::persona_instructions::REVIEWER_PROMPT,
        "requires": {"packages": {
            "@cortexkit/flow-tidy-board": "1.0.0",
            "@cortexkit/skill-review-changes": "1.0.0",
        }},
        "summary": "Checks changes against project guidelines.", "title": "Reviewer",
        "updated_at_ms": 0, "version": 1,
    }});
    serde_json::to_vec(&reply).expect("a reply encodes")
}

/// Lands the scene's list and read of Reviewer in the editor of opening
/// `token`, as the service's answers would land, and fills the edit from
/// them. Nothing is sent.
pub(super) fn land_scene_reads(s: &mut App, window: WindowId, token: OpeningToken) {
    let list = crate::panes::catalog::persona_scenes::private_list();
    let digest = crate::panes::catalog::persona_scenes::reviewer().digest;
    let read = read_reply(&digest, Ok(&reviewer_read())).expect("the sample read");
    land_scene(s, window, token, list, read);
}

/// Lands `list` and `read`, a scene's own, in the editor of opening `token`,
/// which edits the version read, as the service's answers would land. Nothing
/// is sent.
pub(in crate::dialog) fn land_scene(
    s: &mut App,
    window: WindowId,
    token: OpeningToken,
    list: PersonaList,
    read: KeptVersion,
) {
    with_owner(s, |s, owner| {
        let editor = held_mut(s, window, token)?;
        editor.opening.select(Some(read.base().slot()));
        let ticket = editor.opening.issue_list(owner);
        editor.opening.list_landed(&ticket, Ok(list));
        let ticket = editor.opening.issue_read(owner)?;
        if editor.opening.read_landed(&ticket, Ok(read)) == Landed::Installed {
            load_editor(editor);
        }
        Some(())
    });
}

/// Lands the scene's list in the own opening of confirmation `serial`.
pub(super) fn land_scene_list(s: &mut App, window: WindowId, serial: u64) {
    let list = crate::panes::catalog::persona_scenes::private_list();
    with_owner(s, |s, owner| {
        let opening = dialog_mut(s, window, serial)?.own.as_deref_mut()?;
        let ticket = opening.issue_list(owner);
        opening.list_landed(&ticket, Ok(list));
        Some(())
    });
}
