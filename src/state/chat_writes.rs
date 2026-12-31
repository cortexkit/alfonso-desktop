//! The presses that send a chat message: Send on the draft, a manual
//! Try again on a message that didn't go, Send now on a message waiting
//! behind the running turn, and Send on what the person was writing to a
//! question that closed ([`App::send_closed_draft`]). Each passes the
//! input gate once through [`screen_reader::perform`]. A press from the
//! person's own pointer or keyboard acts at once, as it always has. Any
//! other press (a screen reader's, a key with no physical code behind it)
//! first asks the computer's check, and the message goes only after a
//! confirmed answer, while the window still shows the same message for the
//! same chat, on the same computer and runner, with the same offer to wake
//! the Fonso.
//!
//! Opening, waiting for or ending a check changes nothing: the draft stays
//! in its box and in the drafts file, the outgoing messages stay as they
//! were, and no wake starts. What a send does on screen (the box emptied,
//! the chat scrolled to its end, the keyboard given back to the box) comes
//! with the send itself.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use alfonso_chat::list::shared::{Entry, Held, Kind, State};
use alfonso_core::attachments::Staged;
use alfonso_core::dnd::Sleep;
use alfonso_core::gate::{Operation, Press};
use alfonso_core::model::DndLayer;
use alfonso_core::panes::chat_files::{
    send_in_place_operation, send_operation, send_with_wake, take_back_operation,
};
use alfonso_core::wire::head_model::Selection;
use alfonso_core::wire::outbox::{self, SendState};
use alfonso_core::wire::transcript::Key;
use rune::Tx;

use super::chat_wake::ChatWrite;
use super::{App, WindowId};
use crate::shown::ShownBy;
use crate::source::Data;
use crate::source::reach::{ChatAt, ChatDestination as Destination};
use crate::source::screen_reader::{self, Target};

#[cfg(test)]
mod tests;

/// The words the computer check asks with. They never name the Fonso or
/// the message: they reach places outside the window. A press that also
/// wakes the Fonso says so first.
fn summary(action: &str, wake: bool) -> String {
    if !wake {
        return action.to_owned();
    }
    let mut letters = action.chars();
    let first: String = letters
        .next()
        .into_iter()
        .flat_map(char::to_lowercase)
        .collect();
    format!("Wake the selected Fonso and {first}{}", letters.as_str())
}

/// Whether the pressed control said it would wake the Fonso first, and the
/// facts that offer stood on: whether the Fonso is read from another
/// computer, and the sleep its status row reports. A missing row is told
/// apart from a row with no sleep.
#[derive(PartialEq)]
struct Wake {
    shown: bool,
    elsewhere: bool,
    sleep: Option<Option<DndLayer>>,
}

impl Wake {
    fn of(data: &Data, agent: &str, shown: bool) -> Self {
        Self {
            shown,
            elsewhere: data.elsewhere(agent),
            sleep: ShownBy::peek(&data.residences)
                .rows
                .get(agent)
                .map(|row| Sleep::in_layers(&row.dnd_layers).map(|sleep| sleep.layer().clone())),
        }
    }

    /// Whether the window still offers the wake as pressed, and the data
    /// layer still reports what the offer was made from.
    fn holds(&self, s: &App, agent: &str) -> bool {
        s.person_sleeping(agent) == self.shown && *self == Self::of(&s.data, agent, self.shown)
    }
}

/// Whether the window `window` still shows chat pane `pane` for `agent`.
pub(super) fn shows(s: &App, window: WindowId, pane: u64, agent: &str) -> bool {
    s.shown_chat_panes(window)
        .iter()
        .any(|(shown, subject, _)| *shown == pane && *subject == agent)
}

/// The outgoing message `id` as the outbox holds it now, without a copy.
fn held<'a>(data: &'a Data, id: &str) -> Option<&'a outbox::Sent> {
    data.outbox.sent.iter().find(|sent| sent.id == id)
}

/// Whether the session's transcript names Send as going into the running
/// turn, and whether it takes a message into a turn at all: what decides
/// Send's label and the clock beside it.
///
/// Where a message can go into the turn, it is that turn it goes into: with
/// them stands which one, so that a check whose turn ended doesn't send into the
/// next.
fn modes(data: &Data, key: Option<&Key>) -> Option<(bool, bool, u64)> {
    let key = key?;
    let chat = data.chat_now(key)?;
    let (steers, takes) = (chat.steers(), chat.takes_steer());
    let turn = (steers || takes).then(|| data.chat_turns(key));
    Some((steers, takes, turn.unwrap_or(0)))
}

/// One press on Send, or the key that sends: the draft as the window
/// showed it, by its revision, which moves with every change to the words
/// or the files, an undone edit included.
struct DraftSend {
    agent: String,
    pane: u64,
    to: Destination,
    wake: Wake,
    revision: u64,
    /// Whether the draft had words, which decides whether files alone may go.
    words: bool,
    steer: bool,
    /// Send's label and the clock beside it, as the chat's look showed them.
    look: Option<(bool, bool)>,
    /// The same, as the session's transcript said them at the press.
    modes: Option<(bool, bool, u64)>,
}

impl DraftSend {
    fn holds(&self, s: &App, window: WindowId) -> bool {
        let agent = self.agent.as_str();
        let Some(composer) = ShownBy::peek(&s.chat_composers).get(agent) else {
            return false;
        };
        shows(s, window, self.pane, agent)
            && composer.draft.revision() == self.revision
            && composer.files.can_send(self.words)
            && crate::chat::too_long::agent(s, agent, self.steer).is_none()
            && s.chat_editor(window, agent)
                .is_some_and(|own| own.editor.showed(&composer.draft))
            && s.can_send_draft(agent, &self.to.at)
            && ShownBy::peek(&s.chat_looks)
                .get(agent)
                .map(|look| (look.steers, look.takes_steer))
                == self.look
            && self.wake.holds(s, agent)
            && self.arrived(&s.data)
    }

    fn arrived(&self, data: &Data) -> bool {
        Destination::of(data, &self.agent) == self.to
            && Wake::of(data, &self.agent, self.wake.shown) == self.wake
            && modes(data, self.to.at.key.as_ref()) == self.modes
    }
}

/// A manual press and a model change must compete for the same refusal.
/// A lost receipt, unlike a fresh press, keeps its original model and ids.
pub(super) fn guarded_retry(
    data: &Data,
    agent: &str,
    chat: &Key,
    id: &str,
) -> Result<Option<Selection>, ()> {
    guarded_retry_in(data, &data.outbox, agent, chat, id, || {
        data.chat_model_inputs(agent).0.cloned()
    })
}

pub(crate) fn guarded_retry_in(
    data: &Data,
    outbox: &outbox::Outbox,
    agent: &str,
    chat: &Key,
    id: &str,
    model: impl FnOnce() -> Option<Selection>,
) -> Result<Option<Selection>, ()> {
    let original = outbox.sent.iter().find(|sent| sent.id == id);
    let follow = data.retry_chat(chat);
    if let Some(model) = original.and_then(outbox::Sent::replacing_on) {
        return follow
            .filter(|list| outbox::QuotaRetry::supported(list.held()))
            .map(|_| Some(model.clone()))
            .ok_or(());
    }
    let quota = original.is_some_and(outbox::Sent::quota_refused)
        || data
            .chat_list(chat)
            .is_some_and(|list| outbox::QuotaRetry::refused(list.held(), id));
    let listed = follow
        .and_then(|list| list.held().entry(id))
        .is_some_and(|entry| entry.kind == Kind::Person && entry.state == State::Refused);
    if !quota && !listed {
        return Ok(None);
    }
    let list = follow.ok_or(())?.held();
    if outbox.for_agent(agent).any(|s| s.replacing() == Some(id)) {
        return Err(());
    }
    if !outbox::QuotaRetry::supported(list) {
        if !quota && !says_whether_it_retries(list) {
            return Ok(None);
        }
        return (outbox::QuotaRetry::older_sender(list) && outbox::QuotaRetry::refused(list, id))
            .then_some(None)
            .ok_or(());
    }
    if !list
        .entry(id)
        .is_some_and(outbox::QuotaRetry::can_retry_listed)
    {
        return Err(());
    }
    model().map(Some).ok_or(())
}

/// Whether the chat says about its sender whether it takes a refused message
/// again. An older service doesn't say it, and may say nothing of the sender.
fn says_whether_it_retries(list: &Held) -> bool {
    let sender = list.chat().and_then(|row| row.content.get("sender"));
    sender.is_some_and(|sender| sender.get("retryUnsent").is_some())
}

pub(super) fn offers_listed_retry(data: &Data, agent: &str, chat: &Key) -> bool {
    data.with_quota_chat(agent, |home, list| {
        (home.chat == chat
            && outbox::QuotaRetry::supported(list)
            && data.chat_model_inputs(agent).0.is_some())
        .then_some(())
    })
    .is_some()
}

pub(super) fn can_send_listed(data: &Data, agent: &str, chat: &Key, id: &str, now: i64) -> bool {
    listed_send(data, agent, chat, id, now).is_some()
}

#[derive(Clone, PartialEq)]
enum ListedSend {
    Original {
        log: String,
        rev: u64,
        model: Selection,
        repeat: Option<String>,
    },
    Legacy(String),
}

fn listed_send(data: &Data, agent: &str, chat: &Key, id: &str, now: i64) -> Option<ListedSend> {
    data.with_quota_chat(agent, |home, list| {
        if home.chat != chat || list.is_withdrawn(id) {
            return None;
        }
        if outbox::QuotaRetry::supported(list) {
            let entry = list
                .entry(id)
                .filter(|row| outbox::QuotaRetry::can_retry_listed(row))?;
            let (log, _) = list.resume(alfonso_chat::list::shared::View::Simple)?;
            let model = data.chat_model_inputs(agent).0?.clone();
            let pending = data
                .outbox
                .for_agent(agent)
                .find(|sent| sent.replacing() == Some(id));
            let repeat = match pending {
                Some(sent) => {
                    if !sent.can_repeat_listed_retry(now)
                        || sent.computer.as_deref() != home.computer
                        || (&sent.harness, &sent.session) != (&chat.0, &chat.1)
                        || sent.runner() != home.runner
                        || list.entry(&sent.id).is_some()
                        || list.is_withdrawn(&sent.id)
                    {
                        return None;
                    }
                    Some(sent.id.clone())
                }
                None if data.chat_words_went.contains(id) => return None,
                None => None,
            };
            Some(ListedSend::Original {
                log: log.into(),
                rev: entry.rev,
                model,
                repeat,
            })
        } else if says_whether_it_retries(list) {
            // An explicit refusal to offer guarded retry is not an older sender.
            None
        } else {
            let words = refused_words(data, chat, id)?;
            (guarded_retry(data, agent, chat, id) == Ok(None))
                .then(|| ListedSend::Legacy(words.to_owned()))
        }
    })
}

pub(crate) fn retry_operation(send: Operation, previous: &str, model: &Selection) -> Operation {
    Operation {
        kind: "session.retry_unsent",
        target: send.target,
        choice: serde_json::json!([previous, model, send.choice]).to_string(),
    }
}

/// One press on Try again: the message exactly as it stood, retried in the
/// session and on the runner the press saw.
struct Retry {
    guarded: Option<Selection>,
    agent: String,
    pane: u64,
    /// Any change to the message, a replacement under the same id
    /// included, ends the check.
    sent: outbox::Sent,
    to: Destination,
    key: Key,
    runner: Option<String>,
    wake: Wake,
    /// The press picks up a placement Occipital refused: it also needs the
    /// offer to stand at the press's time, in the chat the message went to.
    placement: bool,
}

impl Retry {
    fn holds(&self, s: &App, window: WindowId) -> bool {
        shows(s, window, self.pane, &self.agent)
            && self.wake.holds(s, &self.agent)
            && self.arrived(&s.data)
            && (!self.placement || self.sent.placement_offer(s.clock.now()).is_some())
    }

    fn arrived(&self, data: &Data) -> bool {
        held(data, &self.sent.id) == Some(&self.sent)
            && guarded_retry(data, &self.agent, &self.key, &self.sent.id).as_ref()
                == Ok(&self.guarded)
            && Destination::of(data, &self.agent) == self.to
            && data.chat_runner(&self.agent, &self.key) == self.runner
            && Wake::of(data, &self.agent, self.wake.shown) == self.wake
            && (!self.placement || data.placement_destination(&self.sent))
    }
}

/// Whether `agent`'s chat at `key` offers Send now on `sent`: the message
/// is that Fonso's, sent to that very session, it waits behind the running
/// turn, and the runner still lists it as one it can move.
fn offers_send_now(data: &Data, agent: &str, sent: &outbox::Sent, key: Option<&Key>) -> bool {
    let Some(key) =
        key.filter(|key| sent.agent == agent && (&sent.harness, &sent.session) == (&key.0, &key.1))
    else {
        return false;
    };
    let entry = data
        .chat_list(key)
        .and_then(|follow| follow.held().entry(&sent.id));
    let may_move = data
        .chat_now(key)
        .is_some_and(|now| now.in_turn() && now.promotable_ids(entry.into_iter()).next().is_some());
    let waits = !sent.steer && sent.state == SendState::Taken;
    let behind = outbox::Behind {
        name: String::new(),
        send_now: may_move,
    };
    waits && outbox::offers_send_now(sent, &behind)
}

/// The chat of `agent` that has message `id` as refused, or as one that nobody
/// can say arrived.
fn refused_in_chat(data: &Data, agent: &str, id: &str) -> Option<Key> {
    let chat = data.chat_of(agent)?;
    let entry = data.chat_list(&chat)?.held().entry(id)?;
    let is_over = matches!(entry.state, State::Refused | State::Unknown);
    (is_over && entry.kind == Kind::Person).then_some(chat)
}

/// One press on Delete or Edit under a message that the chat has as refused.
struct TakeBack {
    /// Editing from a chat withdraws the original on every device. Do not
    /// switch from a local edit to a caption if the local copy disappears.
    edit: Option<EditSource>,
    agent: String,
    to: Destination,
    chat: Key,
    message: String,
}

enum EditSource {
    Local,
    Text(String),
}

impl TakeBack {
    fn holds(&self, data: &Data) -> bool {
        Destination::of(data, &self.agent) == self.to
            && refused_in_chat(data, &self.agent, &self.message).as_ref() == Some(&self.chat)
            && match &self.edit {
                None => true,
                Some(EditSource::Local) => data.outbox.get(&self.message).is_some(),
                Some(EditSource::Text(text)) => {
                    refused_words(data, &self.chat, &self.message) == Some(text.as_str())
                }
            }
    }
}

/// One press on Send again under a message that the chat has as refused and that
/// this app didn't send.
struct WordsAgain {
    pane: u64,
    refused: TakeBack,
    send: ListedSend,
    wake: Wake,
}

impl WordsAgain {
    fn holds(&self, s: &App, window: WindowId) -> bool {
        shows(s, window, self.pane, &self.refused.agent)
            && self.wake.holds(s, &self.refused.agent)
            && self.arrived(&s.data, s.clock.now())
    }

    fn arrived(&self, data: &Data, now: i64) -> bool {
        let agent = &self.refused.agent;
        self.refused.holds(data)
            && listed_send(data, agent, &self.refused.chat, &self.refused.message, now).as_ref()
                == Some(&self.send)
            && Wake::of(data, agent, self.wake.shown) == self.wake
    }
}

/// The words of message `id`, which `chat` has as refused. None for one that may
/// have arrived and for one whose words went again already: they could stand in the
/// chat twice.
fn refused_words<'a>(data: &'a Data, chat: &Key, id: &str) -> Option<&'a str> {
    if data.chat_words_went.contains(id)
        || data
            .outbox
            .sent
            .iter()
            .any(|sent| sent.replacing() == Some(id))
    {
        return None;
    }
    let entry = data.chat_list(chat)?.held().entry(id)?;
    (entry.state == State::Refused)
        .then(|| complete_text(entry).ok())
        .flatten()
}

/// The words of a message that another device sent, when they are all of it.
/// Send again and Edit take the refused message back, so what this app can't
/// send along would be gone: its files are only on the device that sent them,
/// whatever preview the chat shows. The raw parts are read, because the
/// chat's own reader skips a part it doesn't know.
fn complete_text(entry: &Entry) -> Result<&str, &'static str> {
    let parts = entry.content.get("parts");
    let parts = parts.and_then(serde_json::Value::as_array);
    let parts = parts.ok_or(CANT_VERIFY)?;
    if parts.iter().any(|part| part["type"] == "file") {
        return Err(FILES_ELSEWHERE);
    }
    let text = entry.text().filter(|text| !text.trim().is_empty());
    let text = text.ok_or(CANT_VERIFY)?;
    let length = entry.content.get("length");
    if length.is_some_and(|length| length.as_u64() != Some(text.len() as u64)) {
        return Err(CANT_VERIFY);
    }
    match parts.as_slice() {
        [] => Ok(text),
        [part] if part["type"] == "text" && part["text"] == text => Ok(text),
        _ => Err(CANT_VERIFY),
    }
}

const FILES_ELSEWHERE: &str =
    "This computer doesn’t have the original files. Use the device you sent them from.";
const CANT_VERIFY: &str = "This computer can’t verify the complete message.";

/// One press on Send now: the waiting message exactly as it stood, moved
/// into the turn on the computer that queued it.
struct Promotion {
    agent: String,
    pane: u64,
    sent: outbox::Sent,
    to: Destination,
    wake: Wake,
}

impl Promotion {
    fn holds(&self, s: &App, window: WindowId) -> bool {
        shows(s, window, self.pane, &self.agent)
            && !s.withdrawals.busy(&self.agent, &self.sent.id)
            && self.wake.holds(s, &self.agent)
            && self.arrived(&s.data)
    }

    fn arrived(&self, data: &Data) -> bool {
        held(data, &self.sent.id) == Some(&self.sent)
            && Destination::of(data, &self.agent) == self.to
            && Wake::of(data, &self.agent, self.wake.shown) == self.wake
            && offers_send_now(data, &self.agent, &self.sent, self.to.at.key.as_ref())
    }
}

/// A message for a Fonso's own chat that no chat box holds: what the person
/// was writing to a question of that Fonso's when the question closed.
pub(crate) struct ClosedDraft {
    pub(crate) agent: String,
    pub(crate) text: String,
    pub(crate) files: Vec<Staged>,
    /// Whether it joins a running turn or waits for its end.
    pub(crate) steer: bool,
    /// Where the pressed control was drawn to send, and whether it said that
    /// it wakes the Fonso.
    pub(crate) to: Destination,
    pub(crate) wake: bool,
}

/// What a message box says of a Fonso with no chat to write in.
pub(crate) const NO_SESSION: &str = "This Fonso has no session to read.";

/// What Send says while a chat has no runner to take a first message.
pub(crate) const NOT_READY: &str = "You can send this draft when the chat is ready.";

/// What a run on sample data says of a message it doesn't send.
const SAMPLE_SENDS_NOTHING: &str = "This is sample data, so nothing is sent.";

impl App {
    /// Why `agent`'s own chat can't take a message with `files` now, in the
    /// words its message box uses; none while it can. The chat need not be
    /// on screen, so a chat nothing has read is judged by the runner that
    /// holds it.
    pub(crate) fn chat_withholds(&self, agent: &str, files: &[Staged]) -> Option<String> {
        use alfonso_core::wire::transcript::{Readable, readable_for};

        if self.sample() {
            return None;
        }
        let Some(row) = self.agent(agent) else {
            return Some(NO_SESSION.into());
        };
        if let Some(note) = self.data.arrival_note(agent) {
            return Some(note);
        }
        if let Some(away) = self.data.moved_away(agent) {
            return Some(away.title(&row.name));
        }
        if self.data.waiting_to_write(agent) {
            return crate::chat::pane::away_line(self, row);
        }
        let Some(key) = self.data.chat_of(agent) else {
            // A chat on the move takes messages that wait for its new place.
            return (!self.data.outbox.has_move_queue(agent)).then(|| NO_SESSION.into());
        };
        if let Some(words) = self
            .data
            .refusals
            .words(&key, &row.name, sentences::Language::English)
        {
            return Some(words);
        }
        if !self.held_chat(agent).is_some_and(|chat| chat.has_items()) {
            let runner = self.data.chat_runner(agent, &key);
            let words = match readable_for(&key.0, runner.as_deref()) {
                Readable::Ready => None,
                Readable::Unrecorded => Some(NOT_READY.into()),
                other => other.waiting(sentences::Language::English),
            };
            if words.is_some() {
                return words;
            }
        }
        let target = crate::chat::files::target(&self.data, agent);
        files.iter().find_map(|file| target.leaves_out(file))
    }

    /// Sends `draft` to its Fonso's own chat, as [`App::chat_send_bound`]
    /// sends what a chat's box holds: one press through the input gate, one
    /// message in the chat's outbox. `holds` says whether the window still
    /// shows what was pressed. `done` runs once the press is let through:
    /// with Ok when the outbox has the message, and otherwise with why it
    /// went nowhere, and then nothing is kept of it here.
    pub(crate) fn send_closed_draft(
        &mut self,
        draft: ClosedDraft,
        press: Press,
        holds: impl Fn(&App, WindowId) -> bool + 'static,
        tx: &mut Tx,
        done: impl FnOnce(&mut App, Result<(), String>, &mut Tx) + 'static,
    ) {
        let ClosedDraft {
            agent,
            text,
            files,
            steer,
            to,
            wake,
        } = draft;
        if Destination::of(&self.data, &agent) != to {
            return;
        }
        let key = to.at.key.clone();
        let session = key.as_ref().map_or("", |(_, session)| session.as_str());
        let operation = to.at.operation(send_operation(session, &text, &files));
        let Some(operation) = self.chat_write(operation, &agent, wake) else {
            return;
        };
        let (offered, whom) = (Wake::of(&self.data, &agent, wake), agent.clone());
        let (at, of) = (to.clone(), agent.clone());
        let action = if steer {
            "Send the chat message now"
        } else {
            "Send the chat message after this turn"
        };
        #[cfg(test)]
        let recorded = operation.clone();
        screen_reader::perform(
            self,
            tx,
            "chat-send",
            summary(action, wake),
            press,
            Target::new(
                move |s, window| {
                    (holds(s, window)
                        && Destination::of(&s.data, &whom) == to
                        && offered.holds(s, &whom))
                    .then(|| operation.clone())
                },
                move |data, _| Destination::of(data, &of) == at,
            ),
            move |s, tx| {
                #[cfg(test)]
                let connected = s.live.is_some() || s.chat_sends.is_some();
                #[cfg(not(test))]
                let connected = s.live.is_some();
                // Checked here because a chat shows a message it can't send
                // as one of its own, and this one still stands in its box.
                let refused = if connected {
                    s.chat_withholds(&agent, &files)
                } else {
                    Some(SAMPLE_SENDS_NOTHING.into())
                };
                if let Some(reason) = refused {
                    return done(s, Err(reason), tx);
                }
                let until = s.wake_until(wake);
                #[cfg(test)]
                s.chat_send_operations.push(recorded);
                s.send_words(&agent, key, text, files, steer, until);
                done(s, Ok(()), tx);
                // The file takes the message and lets the draft go at once:
                // neither a lost answer nor a restart loses the words, or
                // has them twice.
                s.keep_chat_sent();
                crate::shown::Shown::quiet(&mut s.drafts).flush_pending(false);
                s.show_sent();
            },
        );
    }

    /// The operation a message's press authorises: the message alone, or
    /// with the clear of the person's sleep claim when the control said it
    /// would wake the Fonso (`wake_shown`). None when the window showed a
    /// wake state that no longer holds: a fleet reply can change the hold
    /// while the older control is still on screen, and a press on a send
    /// that didn't say it would wake can't add a clear.
    fn chat_write(&self, operation: Operation, agent: &str, wake_shown: bool) -> Option<Operation> {
        if self.person_sleeping(agent) != wake_shown {
            return None;
        }
        Some(if wake_shown {
            send_with_wake(operation, agent)
        } else {
            operation
        })
    }

    /// Sends what the person wrote to `agent`, from chat pane `pane`, once
    /// the press or key that asked for it passes the input gate: a message
    /// speaks for the person. `control` names what was pressed. With
    /// `steer` the message goes into the turn running now; without, it
    /// waits for that turn to end. `wake_shown` and `shown` are the wake
    /// offer and the destination the control was drawn with.
    ///
    /// Returns whether the message went at once. The words leave the
    /// message box then, the chat's list goes to its end and `sent` runs:
    /// the caller's own part of a send, such as closing a list of names.
    /// A press that waits for the computer check returns false, and all of
    /// that happens only if the check is confirmed and the draft, the chat
    /// and the Fonso are still as the press found them. The drafts file
    /// holds the message, in place of the box's words, before its request
    /// leaves.
    pub(crate) fn chat_send_bound(
        &mut self,
        agent: &str,
        steer: bool,
        (control, pane): (&str, u64),
        (wake_shown, shown): (bool, &ChatAt),
        tx: &mut Tx,
        sent: impl FnOnce(&mut App, &mut Tx) + 'static,
    ) -> bool {
        if self.data.chat_at(agent) != *shown || !self.can_send_draft(agent, shown) {
            return false;
        }
        if crate::chat::slash::unknown_context_command(self, agent) {
            return false;
        }
        if let Some(over) = crate::chat::too_long::agent(self, agent, steer) {
            crate::chat::too_long::notice(over, tx);
            return false;
        }
        let Some(chat) = self.composer(agent) else {
            return false;
        };
        let text = chat.draft.message();
        let words = !text.is_empty();
        if !chat.files.can_send(words) {
            return false;
        }
        // Only what this window showed its person goes: a message another
        // window changed since is drawn here first, and this press sends
        // nothing.
        if !self.showed_chat_draft(tx.window_key(), agent) {
            tx.instant();
            return false;
        }
        let Some(chat) = self.composer(agent) else {
            return false;
        };
        let revision = chat.draft.revision();
        let key = self.data.chat_of(agent);
        let session = key.as_ref().map_or("", |(_, session)| session.as_str());
        let operation = shown.operation(send_operation(session, &text, &chat.files.staged));
        let Some(operation) = self.chat_write(operation, agent, wake_shown) else {
            return false;
        };
        let press = self.press_kind(control, tx);
        let checked = Rc::new(DraftSend {
            agent: agent.to_owned(),
            pane,
            to: Destination::of(&self.data, agent),
            wake: Wake::of(&self.data, agent, wake_shown),
            revision,
            words,
            steer,
            look: ShownBy::peek(&self.chat_looks)
                .get(agent)
                .map(|look| (look.steers, look.takes_steer)),
            modes: modes(&self.data, key.as_ref()),
        });
        let action = if steer {
            "Send the chat message now"
        } else {
            "Send the chat message after this turn"
        };
        let went = Rc::new(Cell::new(false));
        let (current, arrival, done) = (checked.clone(), checked, went.clone());
        let agent = agent.to_owned();
        let reader_focus = tx
            .assistive_press()
            .then(|| tx.focused().map(str::to_owned));
        #[cfg(test)]
        let recorded = operation.clone();
        screen_reader::perform(
            self,
            tx,
            "chat-send",
            summary(action, wake_shown),
            press,
            Target::new(
                move |s, window| current.holds(s, window).then(|| operation.clone()),
                move |data, _| arrival.arrived(data),
            ),
            move |s, tx| {
                // A wake waits for its answer from when the message goes,
                // not from when the computer check opened.
                let wake = s.wake_until(wake_shown);
                #[cfg(test)]
                s.chat_send_operations.push(recorded);
                if s.send_draft(&agent, revision, (text, steer, wake), pane, tx)
                    .is_some()
                {
                    if reader_focus
                        .as_ref()
                        .is_some_and(|then| then.as_deref() == tx.focused())
                    {
                        crate::ui::focus(tx, crate::chat::composer::words_key(pane, &agent));
                    }
                    done.set(true);
                    sent(s, tx);
                }
            },
        );
        went.get()
    }

    /// Sends the words `text` of `agent`'s message box, with its files,
    /// once the press that asked for it has passed the input gate. The
    /// message leaves the box by `sent`, the draft's revision that press
    /// saw, and shows at the end of the chat, where pane `pane` goes. None
    /// when the box is gone and nothing was sent; otherwise the id the message
    /// goes out under, when it goes out (a message there is nowhere to send
    /// shows as not sent, with no id to follow).
    pub(super) fn send_draft(
        &mut self,
        agent: &str,
        sent: u64,
        (text, steer, wake): (String, bool, Option<Instant>),
        pane: u64,
        tx: &mut Tx,
    ) -> Option<Option<String>> {
        let key = self.data.chat_of(agent);
        // The message leaves the box by the revision this press sent, before
        // the files are taken, which moves the revision on.
        self.consume_chat_draft(agent, sent);
        let chat = self.composer_mut(agent)?;
        let files = std::mem::take(&mut chat.files_mut().staged);
        chat.files.sent();
        self.save_chat_draft(agent);
        let id = self.send_words(agent, key, text, files, steer, wake);
        let window = self.windows.id_of(tx.window_key());
        screen_reader::feedback::follow_message(self, window, id.clone());
        // On disk before it leaves: neither a lost answer nor a restart
        // loses a message Occipital hasn't taken. The press passed the
        // input gate, so its window isn't one a script drives.
        self.keep_chat_sent();
        crate::shown::Shown::quiet(&mut self.drafts).flush_pending(false);
        // A search that still looks for a message would take the pane away from
        // the one just sent. A pane that stands at an old place, with more of the
        // chat below it, doesn't have the chat's end among its rows.
        crate::chat::going::scrolled(self, tx.window_key(), pane);
        self.turn_to_chat_end(tx.window_key(), pane, agent);
        // Shown now, in the frame this press draws: the window may draw no
        // other frame for a while, and the words have left the message box.
        self.show_sent();
        tx.scroll_to_bottom_instant(
            crate::chat::subject::Subject::Alfonso(agent.to_owned()).viewport(pane),
        );
        Some(id)
    }

    /// [`App::chat_send_bound`] for a test, with the destination the data
    /// layer gives now and the pane named by its list, `chat-` and the
    /// pane's number.
    #[cfg(test)]
    pub fn chat_send(
        &mut self,
        agent: &str,
        steer: bool,
        control: &str,
        list: &str,
        wake_shown: bool,
        tx: &mut Tx,
    ) -> bool {
        let pane = list
            .strip_prefix("chat-")
            .and_then(|pane| pane.parse().ok())
            .expect("a chat pane's list");
        let shown = self.data.chat_at(agent);
        self.chat_send_bound(
            agent,
            steer,
            (control, pane),
            (wake_shown, &shown),
            tx,
            |_, _| {},
        )
    }

    /// Try again on message `sent`, which `agent`'s chat pane `pane`
    /// showed, pressed as `control`. A message that never reached a session
    /// goes to the one the chat shows now (`shown`); any other goes again
    /// to its own session, and only on the computer and runner it went to.
    /// A message whose file Occipital refused to place picks up that
    /// placement, only in the chat it went to and only while it is offered.
    pub(super) fn retry_sent(
        &mut self,
        pane: u64,
        agent: &str,
        sent: outbox::Sent,
        (wake_shown, shown): (bool, &ChatAt),
        control: &str,
        tx: &mut Tx,
    ) {
        let placement = sent.placement_refusal().is_some();
        let key = if matches!(sent.state, SendState::NotSent(_) | SendState::Moving) && !placement {
            let Some(key) = &shown.key else { return };
            key.clone()
        } else {
            (sent.harness.clone(), sent.session.clone())
        };
        let place = shown.place.clone();
        if placement {
            if shown.key.as_ref() != Some(&key)
                || place.fingerprint() != sent.computer.as_deref()
                || sent.placement_offer(self.clock.now()).is_none()
                || !self.data.placement_destination(&sent)
            {
                return;
            }
        } else if !sent.can_retry_at(place.fingerprint(), &key) {
            return;
        }
        let runner = self.data.chat_runner(agent, &key);
        // A receipt on one runner does not deduplicate an uncertain send on
        // a different runner, even under the same session id.
        if self.data.out_of_reach(&sent) {
            return;
        }
        let send = send_operation(&key.1, &sent.text, &sent.files);
        // One that is over for good goes again as another message. The chat still
        // has the refused one, and the same press takes that back.
        let Ok(guarded) = guarded_retry(&self.data, agent, &key, &sent.id) else {
            return;
        };
        if guarded.is_some()
            && (sent.waiting(|| self.clock.now()) || self.withdrawals.busy(agent, &sent.id))
        {
            return;
        }
        let old = refused_in_chat(&self.data, agent, &sent.id)
            .filter(|_| guarded.is_none() && sent.goes_as_new());
        let operation = match (&old, &guarded) {
            (_, Some(model)) => retry_operation(send, sent.replacing().unwrap_or(&sent.id), model),
            (Some(_), _) => send_in_place_operation(send, &sent.id),
            _ => send,
        };
        let operation = place.operation(Some(&key), operation);
        let Some(operation) = self.chat_write(operation, agent, wake_shown) else {
            return;
        };
        let press = self.press_kind(control, tx);
        let id = sent.id.clone();
        let checked = Rc::new(Retry {
            guarded: guarded.clone(),
            agent: agent.to_owned(),
            pane,
            to: Destination::of(&self.data, agent),
            wake: Wake::of(&self.data, agent, wake_shown),
            key: key.clone(),
            runner: runner.clone(),
            sent,
            placement,
        });
        let (current, arrival) = (checked.clone(), checked);
        let agent = agent.to_owned();
        #[cfg(test)]
        let recorded = operation.clone();
        screen_reader::perform(
            self,
            tx,
            "chat-retry",
            summary("Retry the selected chat message", wake_shown),
            press,
            Target::new(
                move |s, window| current.holds(s, window).then(|| operation.clone()),
                move |data, _| arrival.arrived(data),
            ),
            move |s, _| {
                let wake = s.wake_until(wake_shown);
                let at = (place.fingerprint(), place.number());
                let retry = if let Some(model) = &guarded
                    && let Some(sent) = s.data.outbox.get(&id)
                    && sent.replacing().is_none()
                {
                    s.data.outbox.replace_refusal(&sent, model, s.clock.now())
                } else if placement {
                    let wall = s.clock.now();
                    s.data
                        .outbox
                        .resume_placement(&id, at, &key, runner.as_deref(), wall)
                } else {
                    s.data
                        .outbox
                        .retry_at(&id, at.0, at.1, &key, runner.as_deref())
                };
                if let Some(retry) = retry {
                    #[cfg(test)]
                    s.chat_send_operations.push(recorded);
                    let is_new = retry != id;
                    if is_new {
                        // On disk under its new name before anything leaves.
                        s.keep_chat_sent();
                        crate::shown::Shown::quiet(&mut s.drafts).flush_pending(false);
                    }
                    s.dispatch_after_wake(&agent, wake, ChatWrite::Send(retry));
                    if let Some(chat) = old.filter(|_| is_new) {
                        s.send_take_back(&chat, &id);
                    }
                }
                s.show_sent();
            },
        );
    }

    fn refused_words_of(&self, agent: &str, id: &str) -> Option<String> {
        let chat = refused_in_chat(&self.data, agent, id)?;
        refused_words(&self.data, &chat, id).map(str::to_owned)
    }

    /// Says below the message box why message `id` can't go again or be edited
    /// here, when this app has only a part of it.
    fn says_incomplete(&mut self, agent: &str, chat: &Key, id: &str) {
        let held = self.data.chat_list(chat).map(|list| list.held());
        let entry = held.and_then(|held| held.entry(id));
        let why = entry
            .filter(|entry| entry.state == State::Refused)
            .and_then(|entry| complete_text(entry).err());
        let Some(why) = why else {
            return;
        };
        ShownBy::apply_key(&mut self.chat_composers, agent, |chats| {
            // Only a new note is written: every write counts as a change of the
            // draft, and Send is drawn for one draft exactly.
            let chat = chats.get_mut(agent);
            let new = chat.filter(|chat| chat.files.note.as_deref() != Some(why));
            new.map(|chat| chat.files_mut().note = Some(why.to_owned()))
                .is_some()
        });
    }

    /// Whether the chat of `agent` has message `id` as one that was refused, or
    /// that nobody can say arrived. Chat Views takes only such a message back.
    pub(super) fn chat_has_refused(&self, agent: &str, id: &str) -> bool {
        refused_in_chat(&self.data, agent, id).is_some()
    }

    /// Takes message `id` out of the outbox, and with `edit` its words back into
    /// the message box, after what that holds. Of a message that this app doesn't
    /// hold, the chat has the words.
    pub(super) fn put_away(&mut self, agent: &str, id: &str, edit: bool, tx: &mut Tx) {
        if !edit {
            self.data.outbox.discard(id);
            return;
        }
        let from_chat = self
            .data
            .outbox
            .get(id)
            .is_none()
            .then(|| self.refused_words_of(agent, id))
            .flatten();
        self.data.outbox.edit(id);
        let taken = self.data.outbox.take_editing(agent);
        if let Some(chat) = ShownBy::quiet(&mut self.chat_composers).get_mut(agent) {
            let mut draft = chat.draft.draft().clone();
            for sent in taken {
                // The outbox keeps the composed Markdown, not the fields
                // that made it. Edit appends it as text below any new quotes.
                draft.text = chat.files_mut().restore_editing(&draft.text, &sent);
            }
            if let Some(words) = &from_chat {
                draft.text = alfonso_core::panes::chat_files::after_words(&draft.text, words);
            }
            self.set_chat_draft(agent, draft);
            // The words came back to be edited: the caret of the
            // window that asked stands after them.
            let field = self.chat_draft_field(tx.window_key(), agent, None);
            let end = field.text.len();
            field.set_selection(end, end);
        }
        self.save_chat_draft(agent);
        // The words are back in the box and the message no longer
        // waits beside it: the file takes both at once.
        self.keep_chat_sent();
        let looks_only = self.windows.get(tx.window_key()).gate.looks_only();
        crate::shown::Shown::quiet(&mut self.drafts).flush_pending(looks_only);
    }

    /// Delete, or with `edit` Edit, on message `id` that the chat of `agent` has
    /// as refused: it is taken back from the chat, for every device that shows
    /// it. This app lets go of its own copy at once, and the row goes when the
    /// chat's list says that the message is withdrawn.
    pub(super) fn take_back(
        &mut self,
        agent: &str,
        id: &str,
        edit: bool,
        control: &str,
        tx: &mut Tx,
    ) {
        let Some(chat) = refused_in_chat(&self.data, agent, id) else {
            return;
        };
        let source = if !edit {
            None
        } else if self.data.outbox.get(id).is_some() {
            Some(EditSource::Local)
        } else if let Some(text) = self.refused_words_of(agent, id) {
            Some(EditSource::Text(text))
        } else {
            self.says_incomplete(agent, &chat, id);
            return;
        };
        let place = self.data.write_place(agent);
        let operation = place.operation(Some(&chat), take_back_operation(&chat.1, id));
        let press = self.press_kind(control, tx);
        let checked = Rc::new(TakeBack {
            edit: source,
            agent: agent.to_owned(),
            to: Destination::of(&self.data, agent),
            chat: chat.clone(),
            message: id.to_owned(),
        });
        let (current, arrival) = (checked.clone(), checked);
        let (agent, id) = (agent.to_owned(), id.to_owned());
        #[cfg(test)]
        let recorded = operation.clone();
        screen_reader::perform(
            self,
            tx,
            "chat-take-back",
            "Delete the selected chat message".to_owned(),
            press,
            Target::new(
                move |s, _| current.holds(&s.data).then(|| operation.clone()),
                move |data, _| arrival.holds(data),
            ),
            move |s, tx| {
                #[cfg(test)]
                s.chat_send_operations.push(recorded);
                s.put_away(&agent, &id, edit, tx);
                s.send_take_back(&chat, &id);
                s.show_sent();
            },
        );
    }

    /// Send again on message `id`, which the chat of `agent` has as refused and which
    /// this app doesn't hold: another device sent it, or the drafts file is gone.
    /// Ask Chat Views for the complete original. An older service can only
    /// get a new send when the entire message is available as plain text.
    pub(super) fn send_words_again(
        &mut self,
        pane: u64,
        agent: &str,
        id: &str,
        (wake_shown, shown): (bool, &ChatAt),
        control: &str,
        tx: &mut Tx,
    ) {
        if self.data.chat_at(agent) != *shown || self.data.waiting_to_write(agent) {
            return;
        }
        let Some(chat) = refused_in_chat(&self.data, agent, id) else {
            return;
        };
        let Some(send) = listed_send(&self.data, agent, &chat, id, self.clock.now()) else {
            self.says_incomplete(agent, &chat, id);
            return;
        };
        let operation = match &send {
            ListedSend::Original { model, repeat, .. } => Operation {
                kind: "session.retry_unsent",
                target: chat.1.clone(),
                choice: serde_json::json!([id, model, repeat]).to_string(),
            },
            ListedSend::Legacy(words) => {
                send_in_place_operation(send_operation(&chat.1, words, &[]), id)
            }
        };
        let operation = shown.place.operation(Some(&chat), operation);
        let Some(operation) = self.chat_write(operation, agent, wake_shown) else {
            return;
        };
        let press = self.press_kind(control, tx);
        let checked = Rc::new(WordsAgain {
            pane,
            refused: TakeBack {
                edit: None,
                agent: agent.to_owned(),
                to: Destination::of(&self.data, agent),
                chat: chat.clone(),
                message: id.to_owned(),
            },
            send: send.clone(),
            wake: Wake::of(&self.data, agent, wake_shown),
        });
        let (current, arrival) = (checked.clone(), checked);
        let (agent, id) = (agent.to_owned(), id.to_owned());
        let clock = self.clock.clone();
        #[cfg(test)]
        let recorded = operation.clone();
        screen_reader::perform(
            self,
            tx,
            "chat-words-again",
            summary("Send the selected chat message again", wake_shown),
            press,
            Target::new(
                move |s, window| current.holds(s, window).then(|| operation.clone()),
                move |data, _| arrival.arrived(data, clock.now()),
            ),
            move |s, _| {
                let wake = s.wake_until(wake_shown);
                let retry = match send {
                    ListedSend::Original { repeat, model, .. } => {
                        let at = s.data.write_place(&agent);
                        let runner = s.data.chat_runner(&agent, &chat);
                        let now = s.clock.now();
                        if let Some(repeat) = repeat {
                            let home = outbox::Home {
                                agent: &agent,
                                chat: &chat,
                                runner: runner.as_deref(),
                                computer: at.fingerprint(),
                                binding: at.number(),
                            };
                            if !s.data.outbox.repeat_listed_retry(&repeat, &home, now) {
                                return;
                            }
                            repeat
                        } else {
                            let pending = outbox::new_sent(
                                &agent,
                                &chat,
                                String::new(),
                                Vec::new(),
                                now,
                                false,
                                s.data.chat_stands(&agent, &chat),
                            )
                            .to_computer(at.fingerprint(), at.number())
                            .with_runner(runner.as_deref())
                            .retry_listed(&id, &model);
                            let retry = pending.id.clone();
                            s.data.outbox.sent.push(pending);
                            retry
                        }
                    }
                    ListedSend::Legacy(words) => {
                        if s.send_words(&agent, Some(chat.clone()), words, Vec::new(), false, wake)
                            .is_some()
                        {
                            s.keep_chat_sent();
                            crate::shown::Shown::quiet(&mut s.drafts).flush_pending(false);
                            s.data.chat_words_went.insert(id.clone());
                            s.send_take_back(&chat, &id);
                        }
                        #[cfg(test)]
                        s.chat_send_operations.push(recorded);
                        s.show_sent();
                        return;
                    }
                };
                #[cfg(test)]
                s.chat_send_operations.push(recorded);
                s.data.chat_words_went.insert(id);
                s.keep_chat_sent();
                crate::shown::Shown::quiet(&mut s.drafts).flush_pending(false);
                s.dispatch_after_wake(&agent, wake, ChatWrite::Send(retry));
                s.show_sent();
            },
        );
    }

    /// Asks the chat to let go of message `id`. If that fails, the message says
    /// so, and only another press asks again.
    pub(crate) fn send_take_back(&mut self, chat: &Key, id: &str) {
        self.data.chat_not_deleted.remove(id);
        let Some(live) = crate::shown::Shown::quiet(&mut self.live).as_ref() else {
            return;
        };
        let message = id.to_owned();
        let (of, name) = (chat.clone(), message.clone());
        let went = live.take_back_in_chat_list(
            &mut self.data,
            chat,
            vec![message.clone()],
            move |data, taken| {
                #[cfg(test)]
                if alfonso_core::wire::quick_chat::listed_computer(&of).is_some()
                    && let Ok(gone) = &taken
                {
                    data.quick_sessions
                        .chats
                        .take_back_answers
                        .push(gone.clone());
                }
                if let Err(failure) = taken {
                    let why = data.chat_failure_words(&of, &failure);
                    data.chat_not_deleted.insert(name, why);
                }
            },
        );
        if !went {
            let why = self
                .data
                .chat_failure_words(chat, &alfonso_chat::list::follow::Failure::RouteDead);
            self.data.chat_not_deleted.insert(message, why);
        }
    }

    /// Send now on message `sent`, waiting behind the running turn, which
    /// `agent`'s chat pane `pane` showed, pressed as `control`. Only the
    /// computer that queued the message can move it, and only while the
    /// chat still offers to: a runner that no longer lists the message as
    /// one it can move takes no press, and no check opens for it.
    pub(super) fn promote_sent(
        &mut self,
        pane: u64,
        agent: &str,
        sent: outbox::Sent,
        (wake_shown, shown): (bool, &ChatAt),
        control: &str,
        tx: &mut Tx,
    ) {
        if sent.computer.as_deref() != shown.place.fingerprint()
            || !offers_send_now(&self.data, agent, &sent, shown.key.as_ref())
        {
            return;
        }
        let key = (sent.harness.clone(), sent.session.clone());
        let operation = shown.place.operation(
            Some(&key),
            Operation {
                kind: "session.promote_send",
                target: sent.session.clone(),
                choice: sent.id.clone(),
            },
        );
        let Some(operation) = self.chat_write(operation, agent, wake_shown) else {
            return;
        };
        let press = self.press_kind(control, tx);
        let checked = Rc::new(Promotion {
            agent: agent.to_owned(),
            pane,
            to: Destination::of(&self.data, agent),
            wake: Wake::of(&self.data, agent, wake_shown),
            sent: sent.clone(),
        });
        let (current, arrival) = (checked.clone(), checked);
        let (agent, place) = (agent.to_owned(), shown.place.clone());
        let offered = operation.clone();
        screen_reader::perform(
            self,
            tx,
            "chat-promote",
            summary("Send the selected queued message now", wake_shown),
            press,
            Target::new(
                move |s, window| current.holds(s, window).then(|| offered.clone()),
                move |data, _| arrival.arrived(data),
            ),
            move |s, _| {
                let wake = s.wake_until(wake_shown);
                let sent = sent.to_computer(place.fingerprint(), place.number());
                s.dispatch_chat_promotion(&agent, sent, operation, wake);
                s.show_sent();
            },
        );
    }

    fn dispatch_chat_promotion(
        &mut self,
        agent: &str,
        sent: outbox::Sent,
        operation: Operation,
        wake: Option<Instant>,
    ) {
        let recording = false;
        #[cfg(test)]
        let recording = recording || self.chat_promotions.is_some();
        if !recording && self.live.is_none() {
            return;
        }
        let Some(press) = self.data.outbox.begin_promote(&sent.id) else {
            return;
        };
        self.dispatch_after_wake(
            agent,
            wake,
            ChatWrite::Promote {
                sent: Box::new(sent),
                press,
                operation,
            },
        );
    }
}
