//! Sends the editor's read of what its Tools, Skills and Flows tabs name
//! and what their Add pickers offer (`agent.configuration` for a new
//! persona on its base), and takes its answer into the editor that asked.
//!
//! The read goes out from the window's poll, never from a draw: each poll
//! looks at the editor open in the window, follows the base it builds on
//! now (core's `persona_editor::served`), and sends the read when one is
//! due. Only an editor of this computer's personas reads, over this
//! computer's own connection. An answer for an editor that has closed or
//! been opened again, or for a base it no longer builds on, is dropped.
//! A window drawn with no connection (a scene, a script) sends nothing.

use alfonso_core::panes::persona_authoring::{ComputerId, OpeningToken};
use alfonso_core::panes::persona_editor::served::{About, Ticket, about};
use alfonso_core::wire::Op;
use alfonso_core::wire::agent_configuration::for_new_reply;
use subc_client_rs::CallError;

use crate::dialog::Dialog;
use crate::dialog::persona_editor::{Opened as Editor, held_mut};
use crate::panes::catalog::personas::HERE;
use crate::source::agent_dialogs::Reply as AgentReply;
use crate::state::{App, WindowId};

/// One answer, for the editor of opening `token` in window `window`.
pub(crate) struct Reply {
    window: WindowId,
    token: OpeningToken,
    ticket: Ticket,
    answer: Result<Vec<u8>, CallError>,
}

/// Whether `reply` answers the editor `dialog` is.
pub(crate) fn sent(dialog: &Dialog, reply: &Reply) -> bool {
    matches!(dialog, Dialog::PersonaEditor(opened) if opened.token() == reply.token)
}

/// Whether a read sent now can leave the app.
fn can_send(s: &App) -> bool {
    #[cfg(test)]
    if s.data.agent_dialogs.calls.is_some() {
        return true;
    }
    crate::source::agent_dialogs::here_connected(s)
}

/// What `editor` reads the names for: nothing for an editor of another
/// computer's personas, and nothing before its base is known.
fn wanted(editor: &Editor) -> Option<About> {
    if editor.entry.computer != ComputerId::new(HERE) {
        return None;
    }
    about(editor.draft.builds_on())
}

/// The openings of the editors in window `window`, on top or under a step,
/// whose read has something to do now.
fn due(s: &App, window: WindowId, can_send: bool) -> Vec<OpeningToken> {
    let held = s.windows.get(window);
    held.dialog
        .iter()
        .chain(held.covered_dialogs.iter().map(|(dialog, _)| dialog))
        .filter_map(|dialog| match dialog {
            Dialog::PersonaEditor(editor)
                if editor.inputs_read.due(wanted(editor).as_ref(), can_send) =>
            {
                Some(editor.token())
            }
            _ => None,
        })
        .collect()
}

/// Follows what each editor in window `window` is about, and sends the
/// read that is due. Looks before it writes, so a poll with nothing to do
/// marks nothing to draw again. True when what an editor shows changed.
pub(crate) fn poll(s: &mut App, window: WindowId) -> bool {
    let can_send = can_send(s);
    let mut changed = false;
    for token in due(s, window, can_send) {
        let Some(editor) = held_mut(s, window, token) else {
            continue;
        };
        let about = wanted(editor);
        changed |= editor.inputs_read.follow(about, &mut editor.inputs);
        if !can_send {
            continue;
        }
        let Some(ticket) = editor.inputs_read.issue() else {
            continue;
        };
        changed = true;
        if !call(s, window, token, ticket.clone())
            && let Some(editor) = held_mut(s, window, token)
        {
            // The connection went between the look and the send: the read
            // reads as failed, and Try again offers it once more.
            let unsent = Err("the read couldn\u{2019}t leave the app".to_owned());
            editor
                .inputs_read
                .landed(&ticket, unsent, &mut editor.inputs);
        }
    }
    changed
}

/// Sends `ticket`'s read for the editor of opening `token`. False when
/// nothing could leave the app.
fn call(s: &mut App, window: WindowId, token: OpeningToken, ticket: Ticket) -> bool {
    let params = ticket.params();
    #[cfg(test)]
    if let Some(calls) = &mut s.data.agent_dialogs.calls {
        let answer = calls(Op::CoreAgentConfiguration, params);
        let reply = Reply {
            window,
            token,
            ticket,
            answer,
        };
        s.data
            .agent_dialogs
            .replies
            .push(AgentReply::PersonaLists(Box::new(reply)));
        return true;
    }
    crate::source::agent_dialogs::read_here(s, Op::CoreAgentConfiguration, params, move |answer| {
        AgentReply::PersonaLists(Box::new(Reply {
            window,
            token,
            ticket,
            answer,
        }))
    })
}

/// Takes `reply` into the editor that asked, when it is still open and the
/// read is still its newest. True when what the editor shows changed.
pub(crate) fn landed(s: &mut App, reply: Reply) -> bool {
    let Reply {
        window,
        token,
        ticket,
        answer,
    } = reply;
    if let Err(error) = &answer {
        alfonso_core::log_line!(
            "persona editor: agent.configuration for {} failed: {error:?}",
            ticket.about().logged()
        );
    }
    let Some(editor) = held_mut(s, window, token) else {
        return false;
    };
    // An answer about a persona the editor is no longer about is dropped
    // even before the poll has followed the new one.
    if wanted(editor).as_ref() != Some(ticket.about()) {
        return false;
    }
    let read = for_new_reply(answer);
    let took = editor.inputs_read.landed(&ticket, read, &mut editor.inputs);
    if took && !editor.inputs_read.failed() {
        let options = editor.inputs.base_options.clone();
        editor
            .options
            .set_inherited(ticket.about().inherited(options));
    }
    took
}

/// The person asked the Add picker over the editor of opening `token` to
/// read what may be added once more, after that read failed. The read
/// goes out with the next poll.
pub(crate) fn retry(s: &mut App, window: WindowId, token: OpeningToken) {
    if let Some(editor) = held_mut(s, window, token)
        && editor.inputs_read.can_retry()
    {
        editor.inputs_read.retry();
    }
}
