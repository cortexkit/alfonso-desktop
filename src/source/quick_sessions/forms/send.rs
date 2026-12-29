//! Sending a form's first message: one press, one `session.open`.
//!
//! A review is made by core of exactly what the form shows, on the very link
//! it would go over ([`super::sync`]). The press ([`press`]) passes the
//! input gate once and hands off that one request. A request that never left
//! is kept by core, and the next review is of that same request, with both
//! its ids; every other press makes fresh ones. Nothing is sent again on its
//! own: where no clear answer came, or an error that doesn't prove that
//! nothing started, Check again ([`check_again`]) only reads.
//!
//! How a message ended is core's to say. A session it made opens its chat in
//! the form's own window, and only while that window still shows the form as
//! it was sent ([`follow`]); otherwise the session is only listed.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use alfonso_core::gate::Operation;
use alfonso_core::panes::quick_sessions::{
    OpenDraftId, OpenPress, OpenState, OpenTicket, OwnerKey, RowKey, VersionNotice,
};
use alfonso_core::wire::call_options;
use alfonso_core::wire::conn::{CancelWrite, Write};
use alfonso_core::wire::quick_chat::QuickChatKey;
use alfonso_core::wire::quick_sessions::RefusalCode;
use rune::Tx;
use subc_client_rs::{CallError, CallOptions};

use super::super::area::visit::Updated;
use super::super::area::{self, Showing, showing};
use super::super::readiness::ready_for;
use super::super::{App, Binding, Host, Shown};
use super::reads::same_route;
use super::{Forms, Picks, Refused};

/// The input gate's name for Send, and its key.
pub(crate) const SEND: &str = "quick-form-send";

/// How long an open waits for its answer. The computer starts the chat on
/// its runner before it answers, which takes longer than most requests; one
/// that gives up early would leave the person to check for a session that is
/// only slow.
pub(in crate::source::quick_sessions) const OPEN_WAIT: Duration = Duration::from_secs(60);

/// A form's message, as core reviewed it.
pub(crate) struct Review {
    /// Names this review to the control drawn for it, so a press on one
    /// drawn for an earlier review sends nothing.
    pub(super) number: u64,
    pub(super) press: OpenPress,
    /// Whether it sends a request that never left again, as it was.
    pub(super) again: bool,
    /// The link it was reviewed on.
    pub(super) route: Binding,
}

/// A request handed off, until its link changes.
pub(super) struct Out {
    route: Binding,
    cancel: Arc<CancelWrite>,
}

impl Out {
    /// Keeps the request from leaving once its computer's link is not the
    /// one it was pressed on any more.
    pub(super) fn follow(&self, routes: &BTreeMap<OwnerKey, Binding>) {
        if !routes
            .get(&self.route.owner)
            .is_some_and(|route| same_route(route, &self.route))
        {
            self.cancel.cancel();
        }
    }
}

/// The answer to one request, waiting for the pass, which first hands core
/// the links as they stand now.
pub(super) struct Answer {
    id: OpenDraftId,
    ticket: OpenTicket,
    result: Result<Vec<u8>, CallError>,
}

/// A session a form's message made, for the form's own window to open.
pub(super) struct Opened {
    pub(super) window: u64,
    id: OpenDraftId,
    row: RowKey,
    /// Set when the session started with another version of its persona than
    /// the one reviewed before the press.
    version: Option<VersionNotice>,
}

/// What a press on Send authorises: opening exactly this session, with
/// exactly these words, on exactly this computer.
pub(crate) fn operation(picks: &Picks, words: &str) -> Operation {
    let owner = picks.owner.as_ref().map(OwnerKey::as_str);
    Operation {
        kind: "session.open",
        target: format!(
            "quick-form:{:?}",
            (
                owner,
                &picks.project,
                &picks.folder,
                picks.no_project,
                picks.runner()
            )
        ),
        choice: format!("{:?}", (picks.harness, &picks.model, &picks.persona, words)),
    }
}

/// A press on Send, or a key that sends, on `control` in the window `tx`
/// runs in, drawn for review `review` of form `id`. It passes the input gate
/// once and hands off one `session.open` over the very link that was
/// reviewed. Whether it went.
pub(crate) fn press(s: &mut App, id: OpenDraftId, review: u64, control: &str, tx: &mut Tx) -> bool {
    if showing(s, tx.window_key()) != Some(Showing::Form(id)) || s.live.is_none() {
        return false;
    }
    let host = &s.data.quick_sessions;
    let Some(form) = host.forms.held.get(&id) else {
        return false;
    };
    let words = &form.words.text;
    let stands = form.review.as_ref().is_some_and(|held| {
        held.number == review
            && ready_for(s, &held.route.owner)
                .is_some_and(|ready| same_route(ready.binding, &held.route))
    }) && host
        .engine
        .open_draft(id)
        .is_some_and(|draft| draft.text() == words);
    let operation = operation(&form.picks, words);
    if !stands || !super::can_start(s, &form.picks) || !s.allows(control, &operation, tx) {
        return false;
    }
    let at = s.app_clock_ms();
    let host = &mut s.data.quick_sessions;
    let Some(reviewed) = host
        .forms
        .held
        .get_mut(&id)
        .and_then(|form| form.review.take())
    else {
        return false;
    };
    let ids = (!reviewed.again).then(|| (host.forms.new_id(), host.forms.new_id()));
    let Host { engine, forms, .. } = host;
    let Forms { held, reads, .. } = forms;
    let Some(form) = held.get_mut(&id) else {
        return false;
    };
    let owner = &reviewed.route.owner;
    let snapshots = reads.snapshots(owner, &form.picks);
    // A request that never left goes again under the ids it had.
    let message = ids.as_ref().map(|(_, message)| message.clone());
    let pressed = match ids {
        Some((key, message)) => engine.press_open(id, &reviewed.press, snapshots, &key, &message),
        None => engine.press_open_retry(id, &reviewed.press, snapshots),
    };
    // Whether it went or not, what stood before the press is reviewed anew.
    form.basis = None;
    let Ok((ticket, request)) = pressed else {
        s.wake_for_poll();
        return false;
    };
    let cancel = Arc::<CancelWrite>::default();
    // What was refused before was about the message before this one.
    form.refused = None;
    form.pressed = Some((form.words.text.clone(), form.picks.clone()));
    if let Some(message) = message {
        form.message = Some((message, at));
    }
    form.awaited = true;
    form.out = Some(Out {
        route: reviewed.route.clone(),
        cancel: cancel.clone(),
    });
    let Some(live) = s.live.as_ref() else {
        return false;
    };
    let write = Write::new(reviewed.route.conn, cancel);
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let options = CallOptions {
            timeout: OPEN_WAIT,
            ..call_options()
        };
        let result = write.call(request.op(), request.params(), options).await;
        out.change(move |data| {
            data.quick_sessions
                .forms
                .answers
                .push(Answer { id, ticket, result });
        });
    });
    super::sync(s, id);
    super::note_keys(s);
    tx.instant();
    true
}

/// Check again for form `id`, whose message got no clear answer: its
/// computer's list is read for the session the message would have made.
/// Nothing is written.
pub(crate) fn check_again(s: &mut App, id: OpenDraftId) {
    if s.data.quick_sessions.engine.check_again(id).is_ok() {
        // The driver sends the reads from the poll.
        s.wake_for_poll();
    }
}

impl Host {
    /// Hands core each open's answer, in the order they came. Whether any
    /// settled something.
    pub(in crate::source::quick_sessions) fn answer_opens(&mut self) -> bool {
        let mut changed = false;
        for Answer { id, ticket, result } in std::mem::take(&mut self.forms.answers) {
            // Core keeps a refusal's code, not the sentence that came with
            // it, which a form shows for a code it has no words for.
            let said = match &result {
                Err(CallError::Module(refusal)) => Some(refusal.message.clone()),
                _ => None,
            };
            if !self
                .engine
                .open_reply(&ticket, result.as_ref().map(Vec::as_slice))
            {
                continue;
            }
            changed = true;
            let Some(OpenState::Refused(refusal)) = self.engine.open_state(id) else {
                continue;
            };
            let Some(form) = self.forms.held.get_mut(&id) else {
                continue;
            };
            let refused = match why(&refusal.code, said.clone()) {
                // The form has no project or folder to take back, and none
                // that the words of these could speak of.
                Refused::Project | Refused::NoFolder | Refused::Folder if form.picks.no_project => {
                    Refused::Other(said.filter(|said| !said.trim().is_empty()))
                }
                refused => refused,
            };
            form.awaited = false;
            form.out = None;
            // A refusal of words or choices changed since speaks of others.
            if !form.as_pressed() {
                continue;
            }
            let repeats = !refused.locks();
            let picks = form.picks.clone();
            let next = match refused {
                Refused::Model => {
                    form.fills.models = false;
                    Picks {
                        model: None,
                        ..picks
                    }
                }
                Refused::Project => Picks {
                    project: None,
                    folder: None,
                    ..picks
                },
                Refused::NoFolder | Refused::Folder => Picks {
                    folder: None,
                    ..picks
                },
                _ => picks,
            };
            form.take_back(next, refused);
            // What it refused may have changed since the form read it. A
            // temporary folder or spending check isn't in those lists. Reading
            // them again would change the request that may repeat unchanged.
            if !repeats && let Some(owner) = form.picks.owner.clone() {
                self.forms.reads.see(&owner, form.picks.harness);
                self.refresh.insert(owner);
            }
        }
        changed
    }
}

/// Which choice a refusal by `code` refuses, or what the computer `said` of another
/// reason.
pub(super) fn why(code: &RefusalCode, said: Option<String>) -> Refused {
    match code {
        RefusalCode::ModelUnavailable => Refused::Model,
        RefusalCode::ProjectNotFound => Refused::Project,
        RefusalCode::SessionNeedsFolder => Refused::NoFolder,
        RefusalCode::FolderNotApproved => Refused::Folder,
        RefusalCode::FolderNotFound | RefusalCode::FolderTooBroad => finished(said, false),
        RefusalCode::FolderUnavailable => finished(said, true),
        RefusalCode::SpendingNotChecked => Refused::SpendingNotChecked,
        RefusalCode::PersonaNotInstalled => Refused::PersonaMissing,
        RefusalCode::NotASessionPersona | RefusalCode::SessionDeliveryUnsupported => {
            Refused::PersonaUnfit
        }
        RefusalCode::HostUnavailable => Refused::Runner,
        _ => Refused::Other(said.filter(|said| !said.trim().is_empty())),
    }
}

/// A refusal whose sentence `said` is shown as it is.
fn finished(said: Option<String>, repeats: bool) -> Refused {
    match said.filter(|said| !said.trim().is_empty()) {
        Some(words) => Refused::Said { words, repeats },
        None => Refused::Other(None),
    }
}

/// Acts on the messages of forms `ids` that made a session, or a session
/// that isn't the one asked for. A form whose words or choices changed since
/// the press keeps them. Whether any ended.
pub(super) fn ended(s: &mut App, ids: &[OpenDraftId]) -> bool {
    let mut changed = false;
    for &id in ids {
        let host = &mut s.data.quick_sessions;
        let (row, version, chat) = match host.engine.open_state(id) {
            Some(OpenState::Confirmed {
                row,
                version_notice,
            }) => {
                let chat = QuickChatKey::of_row(&**row);
                (row.id.clone(), version_notice.clone(), chat)
            }
            Some(OpenState::Conflict(_)) => {
                if let Some(form) = host.forms.held.get_mut(&id) {
                    form.awaited = false;
                }
                continue;
            }
            _ => continue,
        };
        let Some(form) = host.forms.held.get_mut(&id).filter(|form| form.awaited) else {
            continue;
        };
        form.awaited = false;
        changed = true;
        // The words stand in the new session's chat from its first frame on, and
        // its list brings them a moment later.
        if let Some((message, at)) = form.message.take()
            && let Some((words, _)) = &form.pressed
        {
            host.chats
                .took(&chat, message, words.clone(), Vec::new(), at);
        }
        let (Some(out), true) = (form.out.take(), form.as_pressed()) else {
            form.pressed = None;
            continue;
        };
        host.forms.opened.push(Opened {
            window: form.window,
            id,
            row: RowKey {
                owner: out.route.owner,
                id: row,
            },
            version,
        });
        // That window opens it in its own frame.
        s.wake_for_poll();
    }
    changed
}

/// Opens, in the window `tx` runs in, the chats of the sessions its forms
/// made: each only while the window still shows that very form as it was
/// sent. A form whose message went is then done; Back never returns to it. A
/// session deleted before its chat could open leaves the form with its words
/// and says so. Whether the window should draw again.
pub(in crate::source::quick_sessions) fn follow(s: &mut App, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    let number = s.windows.number(window);
    let opened = &mut s.data.quick_sessions.forms.opened;
    if opened.is_empty() {
        return false;
    }
    let (mine, others): (Vec<Opened>, Vec<Opened>) = std::mem::take(opened)
        .into_iter()
        .partition(|opened| opened.window == number);
    *opened = others;
    let mut changed = false;
    for Opened {
        id, row, version, ..
    } in mine
    {
        let host = &mut s.data.quick_sessions;
        let Some(form) = host.forms.held.get_mut(&id) else {
            continue;
        };
        if !form.as_pressed() {
            form.pressed = None;
            continue;
        }
        changed = true;
        if host.engine.row(&row).is_none() {
            // Core emptied its copy of the words with the answer.
            let words = form.words.text.clone();
            host.engine.set_open_text(id, words);
            let picks = form.picks.clone();
            form.take_back(picks, Refused::Deleted);
            super::sync(s, id);
            continue;
        }
        let updated = version.map(|version| Updated {
            persona: form.persona_title.clone(),
            version,
        });
        let keyboard = tx.focused().is_none() || tx.focus_within(crate::rail::quick_area::FORM);
        // Only while the window still shows this form: another page, form or
        // chat it went on to stays.
        let shows = s.cover_page(tx, |s, window| area::open_made(s, window, id, &row));
        area::forget_form(s, id);
        let host = &mut s.data.quick_sessions;
        host.forms.drop_form(id);
        host.engine.close_open_draft(id);
        if !shows {
            continue;
        }
        if updated.is_some() {
            area::change(s, window, |visit| {
                visit.updated = updated;
                true
            });
        }
        super::super::select(s, window, &row);
        let chat = area::visit(s, window).map(|visit| (visit.chat_pane(), visit.shown.clone()));
        // The person goes on in the chat's box, unless a dialog or a menu
        // holds the keyboard.
        if keyboard
            && Shown::peek(&s.windows.get(window).dialog).is_none()
            && let Some((pane, shown)) = chat
        {
            crate::ui::focus_when_shown(
                tx,
                crate::chat::composer::chat_words_key(
                    pane,
                    crate::chat::chat_ref::ChatRef::Quick(&shown.chat),
                ),
            );
        }
        tx.instant();
    }
    super::note_keys(s);
    changed
}
