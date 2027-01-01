//! A message pressed for in a quick session's chat, from the press to its
//! answer.
//!
//! One press on Send, or a key that sends, is one write. It passes the input
//! gate once, naming the chat's whole key, the words and each file
//! ([`operation`]). A message with files first uploads each into the prompt
//! (`upload.begin`, its chunks, `upload.finish`) and then sends
//! `session.enqueue_user_message` naming them: those are steps of that one
//! press, never presses of their own, and attaching a file writes nothing.
//!
//! Each step is handed off on the app's thread, and only while everything the
//! press was reviewed on still stands: the chat's owner and that owner's very
//! link, the window that pressed (still open, not one a script drives, and
//! still on the visit it pressed in), the proof that the session's row names
//! this chat, unbroken since the press, the chat's session, and the
//! attempt's own press. A step is marked as
//! handed off in the same moment it goes ([`dispatch_step`]), and one already
//! handed off in this press never goes again. Its answer comes back to the
//! app's thread, and the next step goes from the next poll ([`advance`]), so
//! a step delayed behind an upload is checked again before it goes. Once
//! anything the press stood on has changed, nothing more is written: a
//! message no step of which went is not sent, one some step of which went may
//! have arrived, and either needs a new press.
//!
//! The message keeps the id it first went out under for every press of the
//! same attempt, so the session takes it at most once; each press has its
//! own steps, and an answer to an earlier press's step changes nothing.

use std::sync::Arc;

use alfonso_core::attachments::Staged;
use alfonso_core::drafts::Draft as Words;
use alfonso_core::gate::Operation;
use alfonso_core::wire::conn::Write;
use alfonso_core::wire::outbox::{ID_FOR_SIZE, size};
use alfonso_core::wire::quick_chat::QuickChatKey;
use alfonso_core::wire::transcript::{FOLDER_GONE, ModelGone, Naming, Whose, folder_gone};
use alfonso_core::wire::{Op, call_options};
use rune::Tx;
use serde::Deserialize;
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::{Attempt, Chats, PendingSend, QuickAt, begin_send, retry, review};
use crate::shown::Shown;
use crate::source::Data;
use crate::source::reach::{QuickReached, reach_quick_chat};
use crate::state::App;

/// The input gate's name for the quick chat's Send button.
pub(crate) const SEND: &str = "quick-chat-send";

/// One step of a message's press, in the order they go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    /// `upload.begin` of the message's file at this place.
    Begin(usize),
    /// `upload.chunk` of that file's bytes from this offset.
    Chunk(usize, u64),
    /// `upload.finish` of that file.
    Finish(usize),
    /// `session.enqueue_user_message`, naming every file uploaded.
    Send,
}

/// A file's upload, as far as it got.
#[derive(Clone, Debug)]
struct Upload {
    id: String,
    /// How many bytes each chunk carries.
    chunk: u64,
    /// How many bytes from the start the session holds.
    committed: u64,
    /// The id the message names the file by, once the upload is finished.
    attachment: Option<String>,
}

/// How far one press of a message got.
#[derive(Default)]
pub(crate) struct Progress {
    uploads: Vec<Upload>,
    /// The step handed off and not yet answered.
    out: Option<Step>,
    /// Every step this press handed off, so none goes twice.
    handed: Vec<Step>,
}

impl Progress {
    /// The step handed off and not yet answered.
    pub(super) fn out(&self) -> Option<&Step> {
        self.out.as_ref()
    }

    /// The press is over with its message unsent: the files that went up
    /// whole stay the message's, and the next press goes on after them.
    pub(super) fn keep_uploaded(&mut self) {
        self.uploads.retain(|upload| upload.attachment.is_some());
        self.out = None;
        self.handed.clear();
    }
}

/// How a message pressed for ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Ended {
    Accepted,
    /// Refused, for this reason, which the box says.
    Refused(String),
    TooLong(size::TooLong),
    /// The message itself never reached the link.
    NotSent,
    /// A step reached the link and its message may have arrived.
    PossiblyReceived,
}

/// A step's request.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Request {
    pub(crate) op: Op,
    pub(crate) params: Value,
    /// A chunk's bytes, which go beside its request.
    pub(crate) payload: Option<Vec<u8>>,
}

/// The input gate's name for what `chat` is: its whole key, so a press in
/// one computer's chat never authorizes a write to another's.
pub(crate) fn target(chat: &QuickChatKey) -> String {
    format!(
        "quick:{:?}",
        (
            chat.computer(),
            chat.runner(),
            chat.harness(),
            chat.session()
        )
    )
}

/// What a press on Send authorizes: sending exactly these words and files
/// to `chat`.
pub(crate) fn operation(chat: &QuickChatKey, words: &Words, files: &[Staged]) -> Operation {
    outgoing_operation(chat, &words.message(), files)
}

pub(super) fn outgoing_operation(chat: &QuickChatKey, words: &str, files: &[Staged]) -> Operation {
    let mut operation =
        alfonso_core::panes::chat_files::send_operation(chat.session(), words, files);
    operation.target = target(chat);
    operation
}

/// Whether `file` is one `accepts`, the types the chat's model takes, names.
pub(crate) fn accepted(file: &Staged, accepts: &[String]) -> bool {
    let images = accepts.iter().any(|kind| kind.starts_with("image/"));
    accepts.contains(&file.mime) || (file.mime.starts_with("image/") && images)
}

/// Whether window `which`'s box over `chat` can't send what it holds: the
/// chat's details must let a message start a turn, and the model must take
/// every file, and as many of them as there are, as far as the chat says.
pub(crate) fn held_back(s: &App, which: impl crate::state::Which, chat: &QuickChatKey) -> bool {
    let chats = &s.data.quick_sessions.chats;
    let window = s.windows.number(which);
    let Some(draft) = chats.draft(window, chat) else {
        return true;
    };
    if !chats
        .details(chat)
        .is_some_and(super::details::Details::starts_turns)
    {
        return true;
    }
    // Typing during an upload gives the draft a new revision. It is still
    // the same box, so Return must wait for the same reply as the button.
    chats.sending(window, chat)
        || draft.waits_for_file()
        || !draft.files.lost.is_empty()
        || unfit(s, which, chat)
}

/// Whether window `which`'s box over `chat` holds files the chat's model
/// doesn't take, or more of them than it takes in one message.
pub(crate) fn unfit(s: &App, which: impl crate::state::Which, chat: &QuickChatKey) -> bool {
    let chats = &s.data.quick_sessions.chats;
    let Some(draft) = chats
        .draft(s.windows.number(which), chat)
        .filter(|draft| !draft.files.staged.is_empty())
    else {
        return false;
    };
    let Some(accepts) = s.data.chat_accepts(&chat.listed()) else {
        return true;
    };
    let files = &draft.files.staged;
    let images = files
        .iter()
        .filter(|file| file.mime.starts_with("image/"))
        .count() as u64;
    let limits = chats.details(chat).and_then(|details| details.attachments);
    let too_many = limits.is_some_and(|limits| {
        files.len() as u64 > limits.max_files
            || images > limits.max_images
            || limits.image_bytes.is_some_and(|most| {
                files
                    .iter()
                    .any(|file| file.mime.starts_with("image/") && file.bytes.len() as u64 > most)
            })
    });
    too_many || !files.iter().all(|file| accepted(file, accepts))
}

pub(crate) fn too_long(
    s: &App,
    which: impl crate::state::Which,
    chat: &QuickChatKey,
) -> Option<size::TooLong> {
    let window = s.windows.number(which);
    let chats = &s.data.quick_sessions.chats;
    let draft = chats.draft(window, chat)?;
    let rev = chats.revision(window, chat);
    let id = chats
        .pending(chat)
        .find(|pending| pending.from == rev)
        .map(|p| p.client_id.as_str());
    #[cfg(test)]
    let id = id.or_else(|| chats.next_ids.front().map(String::as_str));
    let words = &draft.words;
    let bound = crate::chat::too_long::text_bound(
        words.after.text.len(),
        words
            .quotes
            .iter()
            .map(|q| (q.before.text.len(), q.quote.len())),
    );
    let max = reach_quick_chat(s, chat).map_or(size::DEFAULT_LIMIT, |route| {
        s.data.chat_limit_on(&route.conn, s.clock.now())
    });
    size::preview(
        (chat.harness(), chat.session()),
        id.unwrap_or(ID_FOR_SIZE),
        false,
        bound,
        max,
        || {
            draft
                .measure
                .bytes(draft.words_revision, || words.saved().message())
        },
    )
}

/// A press on Send, or a key that sends, on `control` in the window `tx`
/// runs in, over the box drawn as `at`. It passes the input gate once, for
/// exactly what the box shows, and hands off its first step at once; the
/// rest follow from the poll. Words never sent before get a new message;
/// words a press found not sent go again as that same message. Returns
/// whether a step went.
pub(crate) fn press_send(s: &mut App, at: &QuickAt, control: &str, tx: &mut Tx) -> bool {
    let which = s.windows.id_of(tx.window_key());
    let Some((from, route)) = review(s, which, at) else {
        return false;
    };
    if held_back(s, which, &from.chat) {
        return false;
    }
    let chats = &s.data.quick_sessions.chats;
    let Some(draft) = chats.draft(from.window, &from.chat) else {
        return false;
    };
    if let Some(super::Outcome::TooLong(over)) = draft.outcome
        && over.bytes > s.data.chat_limit_on(&route.conn, s.clock.now())
    {
        tx.announce(over.not_sent(), rune::LiveRegion::Polite);
        tx.instant();
        return false;
    }
    if let Some(over) = too_long(s, which, &from.chat) {
        crate::chat::too_long::notice(over, tx);
        return false;
    }
    let operation = operation(&from.chat, &draft.words.saved(), &draft.files.staged);
    let unsent = chats.unsent(&from);
    if !s.allows(control, &operation, tx) {
        return false;
    }
    let attempt = match unsent {
        Some(unsent) => retry(s, &unsent, &route),
        None => begin_send(s, &from, &route),
    };
    let Some(attempt) = attempt else {
        return false;
    };
    if tx.assistive_press() && tx.focused().is_none_or(|key| key == SEND) {
        // Unlike an ordinary chat, a quick session holds the draft until
        // the reply, but disables Send straight away. Hand its focus to
        // the busy message box now; a refusal leaves the draft there too.
        use crate::chat::chat_ref::ChatRef;
        crate::ui::focus(
            tx,
            crate::chat::composer::chat_words_key(0, ChatRef::Quick(&from.chat)),
        );
    }
    if s.data
        .quick_sessions
        .chats
        .pending(&from.chat)
        .find(|pending| pending.attempt == attempt)
        .is_some_and(|pending| !pending.files.is_empty())
    {
        crate::source::screen_reader::feedback::queue(
            s,
            which,
            crate::source::screen_reader::feedback::WAITING,
        );
    }
    tx.instant();
    let went = go(s, &attempt);
    crate::source::quick_sessions::look::refresh_window(s, which);
    went
}

/// The chat's route for the next step of `attempt` (an upload's or the
/// send's own) and that step's request, marking the step as handed off in
/// this very call. None, and nothing may be written, once the attempt is
/// settled, the step is not the one due next, it was handed off already in
/// this press, the window that pressed closed or became look-only, or the
/// chat's route is no longer the one it was pressed on. Then it settles: as
/// never sent if no step went before, else as possibly received. Nor may
/// anything be written once the window left the visit it was pressed in, or
/// the proof of the session's row went since; then the message, which never
/// went, is settled as not sent.
pub(crate) fn dispatch_step(
    s: &mut App,
    attempt: &Attempt,
    step: &Step,
) -> Option<(QuickReached, Request)> {
    let now = reach_quick_chat(s, &attempt.chat);
    let writes = s
        .data
        .quick_sessions
        .chats
        .pending
        .iter()
        .find(|pending| &pending.attempt == attempt)
        .is_some_and(|pending| window_writes(s, pending.from.window));
    let chats = &mut s.data.quick_sessions.chats;
    chats.route_changed(&attempt.chat, now.as_ref());
    if !writes {
        let ended = chats
            .pending
            .iter()
            .find(|pending| &pending.attempt == attempt && !pending.not_sent)
            .map(|pending| {
                if pending.captured {
                    Ended::PossiblyReceived
                } else {
                    Ended::NotSent
                }
            });
        if let Some(ended) = ended {
            chats.settle(attempt, ended);
        }
        return None;
    }
    let pressed = s
        .data
        .quick_sessions
        .chats
        .pending
        .iter()
        .find(|pending| &pending.attempt == attempt)
        .map(|pending| (pending.from.window, pending.authority))?;
    let stands = super::authority_in(s, pressed.0, &attempt.chat)
        .is_some_and(|(authority, _)| authority == pressed.1);
    let chats = &mut s.data.quick_sessions.chats;
    if !stands {
        chats.stop_short(attempt);
        return None;
    }
    chats.dispatch(attempt, step)
}

/// Whether window number `window` may still write: it is open, and no
/// script drives it.
fn window_writes(s: &App, window: u64) -> bool {
    s.windows
        .numbered()
        .any(|(number, state)| number == window && !state.gate.looks_only())
}

/// Hands off the next step of `attempt`, if one is due and everything the
/// press stood on stands. Its answer comes back on the app's thread.
/// Returns whether a step went.
fn go(s: &mut App, attempt: &Attempt) -> bool {
    if s.live.is_none() {
        return false;
    }
    let Some(step) = s.data.quick_sessions.chats.next_step(attempt) else {
        return false;
    };
    let Some((route, request)) = dispatch_step(s, attempt, &step) else {
        return false;
    };
    let write = Write::new(route.conn.clone(), Arc::default());
    let limit = matches!(step, Step::Send).then(|| s.data.chat_limit_for_send(&route.conn));
    let clock = s.clock.clone();
    let Some(live) = s.live.as_ref() else {
        return false;
    };
    let (out, attempt) = (live.out.clone(), attempt.clone());
    live.runtime.spawn(async move {
        if let Some(limit) = limit {
            let result = size::send(&write, &request.params, &limit, || clock.now()).await;
            out.change(move |data| {
                data.publish_chat_limits();
                match result {
                    Ok(result) => answered(data, &attempt, &step, result),
                    Err(over) => {
                        let chats = &mut data.quick_sessions.chats;
                        chats.answer_too_long(&attempt, over);
                    }
                }
            });
            return;
        }
        let result = match request.payload {
            Some(payload) => {
                write
                    .framed(request.op, &request.params, payload, call_options())
                    .await
            }
            None => {
                write
                    .call(request.op, &request.params, call_options())
                    .await
            }
        };
        out.change(move |data| answered(data, &attempt, &step, result));
    });
    true
}

/// The answer to `step` of `attempt`, for the box to word with the names that the
/// app has.
fn answered(data: &mut Data, attempt: &Attempt, step: &Step, result: Result<Vec<u8>, CallError>) {
    let computer = super::serving_within(data, &attempt.chat);
    let naming = Naming {
        whose: Whose::Session,
        computer: computer.as_deref(),
        models: Some(Shown::peek(&data.model_names)),
    };
    let chats = &mut data.quick_sessions.chats;
    chats.answer(attempt, step, result, naming);
}

/// Hands off the next step of every message whose last step was answered,
/// from the poll. Returns whether any went.
pub(crate) fn advance(s: &mut App) -> bool {
    let due: Vec<Attempt> = s
        .data
        .quick_sessions
        .chats
        .pending
        .iter()
        .filter(|pending| {
            !pending.not_sent
                && pending.progress.out.is_none()
                && !pending.progress.handed.is_empty()
        })
        .map(|pending| pending.attempt.clone())
        .collect();
    let mut went = false;
    for attempt in due {
        went |= go(s, &attempt);
    }
    went
}

impl Chats {
    fn answer_too_long(&mut self, attempt: &Attempt, over: size::TooLong) {
        if self.pending.iter().any(|pending| {
            &pending.attempt == attempt
                && !pending.not_sent
                && pending.progress.out == Some(Step::Send)
        }) {
            self.settle(attempt, Ended::TooLong(over));
        }
    }
    /// The step due next in `attempt`'s current press, while none is out.
    pub(crate) fn next_step(&self, attempt: &Attempt) -> Option<Step> {
        let pending = self
            .pending
            .iter()
            .find(|pending| &pending.attempt == attempt && !pending.not_sent)?;
        due(pending)
    }

    /// Marks `step` of `attempt` as handed off and gives its route and
    /// request: only the step due next, only once in this press, and only
    /// while the attempt is unsettled.
    fn dispatch(&mut self, attempt: &Attempt, step: &Step) -> Option<(QuickReached, Request)> {
        let pending = self
            .pending
            .iter_mut()
            .find(|pending| &pending.attempt == attempt && !pending.not_sent)?;
        if due(pending).as_ref() != Some(step) || pending.progress.handed.contains(step) {
            return None;
        }
        let request = request(pending, step)?;
        pending.captured = true;
        pending.progress.out = Some(step.clone());
        pending.progress.handed.push(step.clone());
        Some((pending.route.clone(), request))
    }

    /// The answer to `step` of `attempt`. One to a press since replaced, to
    /// a step not out, or to an attempt already settled changes nothing.
    pub(super) fn answer(
        &mut self,
        attempt: &Attempt,
        step: &Step,
        result: Result<Vec<u8>, CallError>,
        naming: Naming<'_>,
    ) {
        let Some(pending) = self
            .pending
            .iter_mut()
            .find(|pending| &pending.attempt == attempt && !pending.not_sent)
        else {
            return;
        };
        if pending.progress.out.as_ref() != Some(step) {
            return;
        }
        pending.progress.out = None;
        let first = pending.progress.handed.len() == 1;
        let ended = match result {
            Ok(bytes) => match took(pending, step, &bytes) {
                Ok(true) => Some(Ended::Accepted),
                // A file's step answered after its window left the session:
                // the message it was for never goes.
                Ok(false) if pending.stopped => Some(Ended::NotSent),
                Ok(false) => None,
                Err(ended) => Some(ended),
            },
            Err(CallError::Module(refusal)) => Some(Ended::Refused(
                needs_program(refusal.detail.as_ref(), &refusal.message)
                    .or_else(|| its_folder_is_gone(refusal.detail.as_ref()))
                    .or_else(|| model_gone(refusal.detail.as_ref(), naming))
                    .unwrap_or_else(|| refused(&refusal.code)),
            )),
            Err(error) if first && !alfonso_core::wire::maybe_sent(&error) => Some(Ended::NotSent),
            Err(_) => Some(Ended::PossiblyReceived),
        };
        if let Some(ended) = ended {
            self.settle(attempt, ended);
        }
    }
}

/// The step due next in `pending`'s current press: each file's upload in
/// turn, then the send. None while a step is out, and once the send went.
fn due(pending: &PendingSend) -> Option<Step> {
    let progress = &pending.progress;
    if progress.out.is_some() {
        return None;
    }
    for (at, file) in pending.files.iter().enumerate() {
        let Some(upload) = progress.uploads.get(at) else {
            return Some(Step::Begin(at));
        };
        if upload.committed < file.bytes.len() as u64 {
            return Some(Step::Chunk(at, upload.committed));
        }
        if upload.attachment.is_none() {
            return Some(Step::Finish(at));
        }
    }
    (!progress.handed.contains(&Step::Send)).then_some(Step::Send)
}

/// The request of `step` of `pending`.
fn request(pending: &PendingSend, step: &Step) -> Option<Request> {
    let chat = &pending.attempt.chat;
    let uploads = &pending.progress.uploads;
    let (op, params, payload) = match step {
        Step::Begin(at) => {
            let file = pending.files.get(*at)?;
            let params = json!({
                "harness": chat.harness(),
                "mime": file.mime,
                "name": file.name,
                "prompt": true,
                "session": chat.session(),
                "sha256": alfonso_core::wire::upload::sha256(&file.bytes),
                "size": file.bytes.len(),
            });
            (Op::OccipitalUploadBegin, params, None)
        }
        Step::Chunk(at, offset) => {
            let (file, upload) = (pending.files.get(*at)?, uploads.get(*at)?);
            let start = usize::try_from(*offset).ok()?;
            let end = start
                .checked_add(usize::try_from(upload.chunk).ok()?)?
                .min(file.bytes.len());
            let params = json!({ "offset": offset, "upload_id": upload.id });
            let piece = file.bytes.get(start..end)?.to_vec();
            (Op::OccipitalUploadChunk, params, Some(piece))
        }
        Step::Finish(at) => {
            let params = json!({ "upload_id": uploads.get(*at)?.id });
            (Op::OccipitalUploadFinish, params, None)
        }
        Step::Send => {
            let mut params = size::params(
                chat.harness(),
                chat.session(),
                &pending.client_id,
                &pending.words.message(),
                false,
            );
            if !pending.files.is_empty() {
                let parts: Vec<Value> = pending
                    .files
                    .iter()
                    .zip(uploads)
                    .map(|(file, upload)| {
                        json!({
                            "attachment_id": upload.attachment,
                            "filename": file.name,
                            "mime": file.mime,
                            "type": "file",
                        })
                    })
                    .collect();
                params["parts"] = parts.into();
            }
            (Op::OccipitalSendMessage, params, None)
        }
    };
    Some(Request {
        op,
        params,
        payload,
    })
}

/// The reply inside an answer, whether it comes bare or wrapped in
/// `{"result": …}`, read as `T`. None when it can't be read so.
fn reply<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Option<T> {
    let mut reply: Value = serde_json::from_slice(bytes).ok()?;
    if let Some(result) = reply.get_mut("result") {
        reply = result.take();
    }
    serde_json::from_value(reply).ok()
}

/// The answer to `upload.begin`.
#[derive(Deserialize)]
struct Begun {
    upload_id: String,
    /// How many bytes each chunk carries. None is never coerced to some.
    chunk_bytes: u64,
    /// `prompt` when the file goes into the message's prompt.
    #[serde(default)]
    destination: Option<String>,
}

/// The answer to `upload.chunk`: how many bytes from the start the session
/// holds.
#[derive(Deserialize)]
struct Holds {
    committed: u64,
}

/// The answer to `upload.finish` for a file held for the prompt.
#[derive(Deserialize)]
struct Attached {
    attachment_id: String,
}

/// The receipt of `session.enqueue_user_message`. An accepted one says
/// `ok: true` and names the message's own `clientMessageId`, whether the
/// runner took it at once, held it or had taken it already; a refusal for
/// good says `ok: false`, `terminal: true` and why, and names no message.
#[derive(Deserialize)]
struct Receipt {
    ok: bool,
    #[serde(default, rename = "clientMessageId")]
    client_message_id: Option<String>,
    #[serde(default)]
    code: Option<String>,
    #[serde(default)]
    terminal: bool,
}

/// The refusals that end a message for good: it never reached the session's
/// host, and the same id can never succeed, so its words go again only as a
/// new message.
const ENDED_FOR_GOOD: [&str; 3] = ["not_delivered", "superseded", "template_part_gone"];

/// Takes the answer to `step` into `pending`'s press. Ok(true) when the
/// message was accepted, Ok(false) when the next step is due, and how the
/// message ended when this answer ends it. An answer that can't be read,
/// or says something no session says, ends it as possibly received: a step
/// went, and nothing more goes on its word.
fn took(pending: &mut PendingSend, step: &Step, bytes: &[u8]) -> Result<bool, Ended> {
    use Ended::PossiblyReceived as Unconfirmed;
    match step {
        Step::Begin(at) => {
            let begun: Begun = reply(bytes).ok_or(Unconfirmed)?;
            if begun.upload_id.is_empty()
                || begun.chunk_bytes == 0
                || pending.progress.uploads.len() != *at
            {
                return Err(Unconfirmed);
            }
            // A quick session has no project folder: a file goes into the
            // prompt or not at all.
            if begun.destination.as_deref() != Some("prompt") {
                return Err(Ended::Refused(refused("media_unsupported")));
            }
            pending.progress.uploads.push(Upload {
                id: begun.upload_id,
                chunk: begun.chunk_bytes,
                committed: 0,
                attachment: None,
            });
            Ok(false)
        }
        Step::Chunk(at, offset) => {
            let holds: Holds = reply(bytes).ok_or(Unconfirmed)?;
            let size = pending.files.get(*at).ok_or(Unconfirmed)?.bytes.len() as u64;
            let upload = pending.progress.uploads.get_mut(*at).ok_or(Unconfirmed)?;
            // The session holds more than before this chunk and no more
            // than its end: the next piece starts where its bytes end, and
            // one that took none would only go again.
            let sent_to = offset.saturating_add(upload.chunk).min(size);
            if holds.committed <= *offset || holds.committed > sent_to {
                return Err(Unconfirmed);
            }
            upload.committed = holds.committed;
            Ok(false)
        }
        Step::Finish(at) => {
            let attached: Attached = reply(bytes).ok_or(Unconfirmed)?;
            let upload = pending.progress.uploads.get_mut(*at).ok_or(Unconfirmed)?;
            if attached.attachment_id.is_empty() {
                return Err(Unconfirmed);
            }
            upload.attachment = Some(attached.attachment_id);
            Ok(false)
        }
        Step::Send => match reply::<Receipt>(bytes).ok_or(Unconfirmed)? {
            Receipt {
                ok: true,
                client_message_id: Some(id),
                code: None,
                ..
            } if id == pending.client_id => Ok(true),
            Receipt {
                ok: false,
                client_message_id: None,
                code: Some(code),
                terminal: true,
            } if ENDED_FOR_GOOD.contains(&code.as_str()) => Err(Ended::Refused(refused(&code))),
            // Another message's receipt, or one that contradicts itself.
            _ => Err(Unconfirmed),
        },
    }
}

/// The runner's own sentence for a refusal over the program the session runs
/// in, such as Claude Code: it isn't installed there, or doesn't work.
fn needs_program(detail: Option<&Value>, message: &str) -> Option<String> {
    let code = detail?.get("runnerCode")?.as_str()?;
    if code == "harness_broken"
        && detail?.get("cause").and_then(Value::as_str) == Some("switched_off")
    {
        return Some(
            "The program for this chat is switched off in Settings → Third-Party Harnesses."
                .to_owned(),
        );
    }
    let message = message.trim();
    (matches!(code, "harness_not_installed" | "harness_broken") && !message.is_empty())
        .then(|| message.to_owned())
}

/// What the box says when the folder the session works in isn't there.
fn its_folder_is_gone(detail: Option<&Value>) -> Option<String> {
    let said = |member: &str| detail?.get(member)?.as_str();
    (said("cause") == Some(FOLDER_GONE))
        .then(|| folder_gone(said("path"), sentences::Language::English))
}

/// Why no model answers the session any more, where its runner refused the
/// message for that.
fn model_gone(detail: Option<&Value>, naming: Naming<'_>) -> Option<String> {
    let code = detail?.get("runnerCode")?.as_str()?;
    let gone = ModelGone::of(Some(code), detail)?;
    Some(gone.sentence(naming.whose, naming, sentences::Language::English))
}

/// What the box says of a message the session refused with `code`.
fn refused(code: &str) -> String {
    match code {
        "enqueue_not_authorized" => "This session\u{2019}s runner refused the message.",
        "media_unsupported" | "media_too_large" | "files_need_text" => {
            "The model can\u{2019}t take a file in this message."
        }
        "session_released" | "not_found" | "session_unknown" | "unknown_session" => {
            "This session no longer takes messages."
        }
        "not_delivered" | "superseded" | "template_part_gone" => {
            "The message didn\u{2019}t reach the session. Send sends the words again as a new message."
        }
        _ => "The message wasn\u{2019}t accepted.",
    }
    .to_owned()
}
