//! A chat as an app keeps it over a restart: the messages it last held and
//! the claim it reads on from, so it opens at once and the reader sends only
//! what changed since. The Alfonso iOS app keeps its chats the same way.
//!
//! This is the form only. Where it is written, how often, and what a chat's
//! file is called are the app's (`alfonso-wire`'s chat cache on a computer).
//!
//! What was saved is only a cache. One this build cannot read is skipped,
//! and a chat the reader no longer vouches for is read again from its newest
//! page, as any kept chat is.

use serde::{Deserialize, Serialize};

use super::{
    Before, Held, Key, Marks, Message, Part, Role, State, Transcript, Transcripts, TurnEnds,
};
use crate::quick_chat::{QuickChatKey, QuickTranscripts};

#[cfg(test)]
mod tests;

/// The most a chat's file may hold. A chat that holds more keeps only the
/// messages its claim covers, the newest page and what followed it, so it
/// can still read on from its claim.
const MOST_BYTES: usize = 512 * 1024;

/// The format of a saved chat. A file of another format is skipped. Format
/// 12 keeps tool pins and bounded input for provider templates. Reading on
/// from an older claim would leave existing calls without that data forever,
/// so an older chat is read fresh. Format
/// 11 keeps a note a chat's host wrote as that note's kind; a chat saved
/// before kept it as the host's own text, drawn only as a notice, and reading
/// on from its claim reads only newer messages, so it is read fresh. Format
/// 10 stores only chat history: whether its runner can be read must be
/// learned from Entorhinal before any requests go to the chat. Format
/// 9 keeps each reasoning passage's part key, by which Magic Context names the
/// reasoning it dropped; a chat saved before would show those drops nowhere,
/// so it is read fresh. Format
/// 8 keeps model fallback claims; reading on from an older saved claim brings
/// only newer messages, so its older replies would lose that fact forever.
/// Format 7 keeps the error a failed reply carries; a chat saved before dropped it,
/// and reading on from where that chat left off reads only newer messages, so
/// its failed replies would never say why; such a chat is read fresh. Format
/// 6 keeps each reply's rich UI stamp (`richUi`). A chat saved before had none.
/// Reopening a saved chat sends its claim (which messages the app already
/// holds), and the host then sends only newer ones, so those older replies
/// would stay plain text; such a chat is read fresh instead. Format
/// 5 saves replies without the tag their model wrote at their start. A chat
/// saved before kept it, and reading on from where that chat left off reads
/// only newer messages, which would leave the tag on every older reply, so it
/// is read fresh. Format 4 keeps wake records and confirmed absences, so a restored row never needs
/// to swap from plain text to a wake card. Format 3 keeps who sent each message
/// ([`Marks`]); a chat saved before it would
/// show a module's messages as the person's, and reading on from its claim
/// reads only newer messages, so it is read fresh instead. Format 2 named
/// Occipital as the host of the sessions a runner hosts; format 1 named
/// Thalamus's reader, which this app no longer reads from, so a chat saved
/// then couldn't be read on from where it left off. Format 13 keeps an
/// agent's `say` messages; a build before it saved them as a part type it
/// didn't know, which would never draw, so such a chat is read fresh. Format
/// 14 keeps the repository, change and files of a change set a `say`
/// carries; a chat saved before kept only its kind, so its card would name
/// no files, and it is read fresh. Format 15 keeps the reader's copy name
/// with the claim. An older file is read fresh instead of claiming a copy
/// the reader cannot identify. Format 16 keeps notice records and confirmed
/// absences. A file saved without asking for them is read fresh when the app
/// starts asking; its claim would otherwise bring back only newer notices.
/// Format 17 keeps entries written by the runner and reasons for model
/// fallbacks. Reading on from an older claim would never recover these facts
/// for the messages it already holds.
/// Format 18 keeps the host code on injected text. A file without it is read
/// fresh because a claim would leave the app treating old wrappers as notices.
/// Format 19 keeps which parts hold separate mid-turn messages. Reading on
/// from an older claim would leave those messages joined in the old rows.
/// Format 20 keeps the call hand-off mark. Reading on from an older claim
/// would leave held hand-offs showing the module's framing in Chat.
/// Format 21 keeps the cards pointed to by wake records. Earlier builds
/// dropped those cards; continuing from their claims would leave them missing.
/// Format 22 keeps a video's size and length from the page. Reading on from
/// an older claim would leave the videos already held without them, each
/// drawn as a file chip until its thumbnail read answers.
/// Format 23 keeps the same facts on a video a `say` message sends. A build
/// before it dropped them, and such a video is drawn as a tile only with
/// them, so reading on from an older claim would leave each held one a file.
/// Format 24 reads the closing lines as Chat Views now serves them. A claim
/// only compares recent messages, so it cannot correct an older cached page.
/// Format 25 keeps reply positions and turn ends. Neither can be inferred
/// from a missing part or recovered by checking only the newest messages.
/// Format 26 keeps recorded reply methods, empty parts that closed a turn,
/// and whether turns with no method sent a message. Checking only the
/// latest messages on reconnect cannot restore these facts on older pages.
///
/// Tests elsewhere in the crate name this constant, never its number, so a
/// new format cannot leave one of them asserting the old one.
pub const FORMAT: u32 = 26;

/// The key and contents of each changed chat, which are then counted as
/// saved. A chat whose history the runner is still taking in waits: its
/// newest page is old, not the chat's latest, and reopened from disk it
/// would read on from the wrong place. It is saved once the intake ends.
pub fn take_changed(all: &mut Transcripts) -> Vec<(Key, Vec<u8>)> {
    let accept_notice_records = all.accept_notice_records;
    changed(all)
        .filter_map(|(key, held)| {
            held.unsaved = false;
            Some((key.clone(), contents(key, held, accept_notice_records)?))
        })
        .collect()
}

/// [`take_changed`] for quick sessions' chats: each changed chat's whole key
/// and its contents, which name the computer and runner too, so the chat is
/// read back under that key. A retired chat is never saved again.
pub fn take_changed_quick(all: &mut QuickTranscripts) -> Vec<(QuickChatKey, Vec<u8>)> {
    let mut writes = Vec::new();
    for (quick, store) in all.stores_mut() {
        let accept_notice_records = store.accept_notice_records;
        let pair = quick.pair();
        writes.extend(
            changed(store)
                .filter(|(key, _)| **key == pair)
                .filter_map(|(key, held)| {
                    held.unsaved = false;
                    let bytes = contents_as(key, Some(quick), held, accept_notice_records)?;
                    Some((quick.clone(), bytes))
                }),
        );
    }
    writes
}

/// The chats in `all` that changed since they were saved and may be saved
/// now. A chat whose history the runner is still taking in waits, as does
/// one whose wake records are still being read.
fn changed(all: &mut Transcripts) -> impl Iterator<Item = (&Key, &mut Transcript)> {
    all.by
        .iter_mut()
        .filter(|(_, held)| held.unsaved && !held.intake && held.wake_pending.is_empty())
        // A failed lookup is plain for this run only. Keep the last reliable
        // snapshot instead of making that failure permanent across restarts.
        .filter(|(_, held)| {
            !held
                .wake_transient
                .iter()
                .any(|id| held.place(id).is_some())
        })
}

/// A saved chat read back from `bytes`. None when it was saved in another
/// format, which can never be used.
pub fn read(bytes: &[u8]) -> Result<Option<Saved>, String> {
    let saved: Saved = serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
    Ok((saved.format == FORMAT).then_some(saved))
}

/// Puts `saved`, newest first, among the transcripts as kept chats, ordered
/// so the one saved longest ago is let go first. A chat a pane already reads
/// keeps what it read.
pub fn restore(all: &mut Transcripts, saved: Vec<Saved>) {
    for saved in saved.into_iter().rev() {
        // A quick session's chat is read back only into its own store, even
        // if its file were found among the ordinary chats.
        if saved.quick.is_none() {
            restore_one(all, saved);
        }
    }
    all.trim();
}

/// [`restore`] for quick sessions' chats: each goes
/// into its own store under the whole key it was saved with. A file that
/// names no computer and runner is not a quick chat's and is skipped, as is
/// a retired chat's. Only messages and claims come back: nothing about a
/// message being written or sent is saved.
pub fn restore_quick(all: &mut QuickTranscripts, saved: Vec<Saved>) {
    for mut saved in saved.into_iter().rev() {
        let Some(quick) = saved.quick.take() else {
            continue;
        };
        let key = QuickChatKey::restored(
            quick.computer,
            quick.runner,
            saved.harness.clone(),
            saved.session.clone(),
        );
        all.restore_with(key, |store| restore_one(store, saved));
    }
}

/// Puts one saved chat among `all`'s kept chats, unless it was saved with
/// other notice records or a pane already reads it.
fn restore_one(all: &mut Transcripts, saved: Saved) {
    let key = (saved.harness.clone(), saved.session.clone());
    if saved.accept_notice_records != all.accept_notice_records || all.by.contains_key(&key) {
        return;
    }
    all.releases += 1;
    let let_go = all.releases;
    all.by.insert(key, saved.into_transcript(let_go));
}

/// `held`'s chat as its file, or none when it holds no messages. A chat over
/// [`MOST_BYTES`] keeps only the messages its claim covers; one that can't
/// keep those is not saved.
fn contents(key: &Key, held: &Transcript, accept_notice_records: bool) -> Option<Vec<u8>> {
    contents_as(key, None, held, accept_notice_records)
}

/// [`contents`], naming the quick session's chat `quick` is when it is one.
fn contents_as(
    key: &Key,
    quick: Option<&QuickChatKey>,
    held: &Transcript,
    accept_notice_records: bool,
) -> Option<Vec<u8>> {
    if held.messages.is_empty() {
        return None;
    }
    let mut saved = Saved::of(
        key,
        held,
        &held.messages,
        held.older.clone(),
        accept_notice_records,
    );
    saved.quick = quick.map(SavedQuick::of);
    let mut bytes = serde_json::to_vec(&saved).ok()?;
    if bytes.len() > MOST_BYTES {
        let claim = held.held.as_ref()?;
        let from = held.place(&claim.floor)?;
        // Older history is read again from before the claim's oldest
        // message, which only a numbered message can say.
        let before = Before::Ordinal(held.messages[from].ordinal?);
        saved = Saved::of(
            key,
            held,
            &held.messages[from..],
            Some(before),
            accept_notice_records,
        );
        saved.quick = quick.map(SavedQuick::of);
        bytes = serde_json::to_vec(&saved).ok()?;
    }
    Some(bytes)
}

/// A chat as saved.
#[derive(Serialize, Deserialize)]
pub struct Saved {
    #[serde(default)]
    wakes: std::collections::HashMap<String, Option<crate::wake::WakeRecord>>,
    #[serde(default)]
    accept_notice_records: bool,
    #[serde(default)]
    notice_records: std::collections::HashMap<String, Option<crate::notices::NoticeRecord>>,
    #[serde(default)]
    turn_ends: TurnEnds,
    format: u32,
    harness: String,
    session: String,
    held: Option<SavedHeld>,
    older: Option<SavedBefore>,
    messages: Vec<SavedMessage>,
    /// The rest of a quick session's chat's key. Left out of every other
    /// chat's file, which so stays as it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    quick: Option<SavedQuick>,
}

/// The computer and runner of a saved quick session's chat, beside the
/// harness and session every saved chat names.
#[derive(Serialize, Deserialize)]
struct SavedQuick {
    computer: String,
    runner: String,
}

impl SavedQuick {
    fn of(key: &QuickChatKey) -> Self {
        Self {
            computer: key.computer().to_owned(),
            runner: key.runner().to_owned(),
        }
    }
}

impl Saved {
    fn of(
        key: &Key,
        held: &Transcript,
        messages: &[Message],
        older: Option<Before>,
        accept_notice_records: bool,
    ) -> Self {
        Saved {
            wakes: messages
                .iter()
                .filter(|row| row.role == Role::User)
                .map(|row| {
                    (
                        row.message_id.clone(),
                        held.wakes.get(&row.message_id).cloned().flatten(),
                    )
                })
                .collect(),
            accept_notice_records,
            notice_records: messages
                .iter()
                .filter_map(|row| {
                    let record = held.notice_records.get(&row.message_id)?;
                    Some((row.message_id.clone(), record.clone()))
                })
                .collect(),
            turn_ends: held.turn_ends.for_rows(messages),
            format: FORMAT,
            harness: key.0.clone(),
            session: key.1.clone(),
            held: held.held.as_ref().map(|held| SavedHeld {
                floor: held.floor(),
                newest: held.newest.clone(),
                version: held.version.clone(),
                copy: held.copy.clone(),
            }),
            older: older.map(|before| match before {
                Before::Ordinal(ordinal) => SavedBefore::Ordinal(ordinal),
                Before::Cursor(cursor) => SavedBefore::Cursor(cursor),
            }),
            messages: messages.iter().map(SavedMessage::of).collect(),
            quick: None,
        }
    }

    /// The chat as a kept transcript, let go at `let_go`, reading nothing
    /// until a pane shows it.
    fn into_transcript(self, let_go: u64) -> Transcript {
        let mut transcript = Transcript {
            wakes: self.wakes,
            notice_records: self.notice_records,
            turn_ends: self.turn_ends,
            messages: self
                .messages
                .into_iter()
                .map(SavedMessage::into_message)
                .collect(),
            state: State::Live,
            older: self.older.map(|before| match before {
                SavedBefore::Ordinal(ordinal) => Before::Ordinal(ordinal),
                SavedBefore::Cursor(cursor) => Before::Cursor(cursor),
            }),
            held: self.held.map(|held| Held {
                floor: held.floor,
                newest: held.newest,
                version: held.version,
                copy: held.copy,
                watched_floor: Default::default(),
            }),
            let_go: Some(let_go),
            ..Transcript::default()
        };
        if let Some(held) = &transcript.held {
            transcript.turn_ends.at_version(Some(&held.version));
        }
        transcript.turn_ends.retain(&transcript.messages);
        transcript.adopt_rows();
        transcript.content_changed();
        transcript
    }
}

#[derive(Serialize, Deserialize)]
struct SavedHeld {
    floor: String,
    newest: String,
    version: String,
    #[serde(rename = "heldCopy", skip_serializing_if = "Option::is_none")]
    copy: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum SavedBefore {
    Ordinal(u64),
    Cursor(String),
}

#[derive(Serialize, Deserialize)]
struct SavedMessage {
    id: String,
    ordinal: Option<u64>,
    role: String,
    #[serde(default)]
    reply_method: super::ReplyMethod,
    parts: Vec<SavedPart>,
    // Each part's place in its message; absent from chats saved before the
    // app kept it, and from messages whose parts carry none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    orders: Vec<Option<u64>>,
    // Older saved chats parse so the format check can discard them quietly.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    host_frames: Vec<super::HostFrame>,
    created_at_ms: Option<i64>,
    client_message_id: Option<String>,
    rich_ui: Option<super::RichUi>,
    // Absent from chats of an older format. The default lets those parse so
    // the format check removes them quietly, rather than as unreadable.
    #[serde(default)]
    marks: Marks,
    // Absent from chats of an older format, as `marks` is.
    #[serde(default)]
    error: Option<super::MessageError>,
    // Older saved chats parse so the format check can discard them quietly.
    #[serde(default)]
    model_fallback: Option<super::ModelFallback>,
    // Older saved chats parse so the format check can discard them quietly.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    runner_entry: Option<super::RunnerEntry>,
}

impl SavedMessage {
    fn of(message: &Message) -> Self {
        SavedMessage {
            id: message.message_id.clone(),
            ordinal: message.ordinal,
            role: match &message.role {
                Role::User => "user".into(),
                Role::Assistant => "assistant".into(),
                Role::Tool => "tool".into(),
                Role::Other(other) => other.clone(),
            },
            reply_method: message.reply_method.for_role(&message.role),
            parts: message.parts.iter().map(SavedPart::of).collect(),
            orders: message.orders.clone(),
            host_frames: message.host_frames.clone(),
            created_at_ms: message.created_at_ms,
            client_message_id: message.client_message_id.clone(),
            rich_ui: message.rich_ui.clone(),
            marks: message.marks.clone(),
            error: message.error.clone(),
            model_fallback: message.model_fallback.clone(),
            runner_entry: message.runner_entry.clone(),
        }
    }

    fn into_message(self) -> Message {
        let role = match self.role.as_str() {
            "user" => Role::User,
            "assistant" => Role::Assistant,
            "tool" => Role::Tool,
            _ => Role::Other(self.role),
        };
        Message {
            message_id: self.id,
            ordinal: self.ordinal,
            reply_method: self.reply_method.for_role(&role),
            role,
            parts: self.parts.into_iter().map(SavedPart::into_part).collect(),
            orders: self.orders,
            host_frames: self.host_frames,
            created_at_ms: self.created_at_ms,
            client_message_id: self.client_message_id,
            rich_ui: self.rich_ui,
            marks: self.marks,
            error: self.error,
            model_fallback: self.model_fallback,
            runner_entry: self.runner_entry,
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum SavedPart {
    ClosingOnly,
    Text {
        text: String,
    },
    Reasoning {
        text: String,
        part_key: Option<String>,
    },
    Injected {
        text: String,
        // Ordinary injected text carries no host code, and older formats
        // must parse before the format check can discard them quietly.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        host_code: Option<String>,
    },
    /// A host's note of a kind this app knows, by its host code.
    HostNote {
        code: String,
    },
    Tool {
        tool: String,
        arguments: Option<String>,
        arguments_truncated: bool,
        output_bytes: Option<u64>,
        status: Option<Box<str>>,
        // These four are absent from chats saved before the app read them;
        // absent there means what the reader leaving them out means: not
        // a failure, and no time or reason recorded.
        #[serde(default)]
        is_error: Option<bool>,
        #[serde(default)]
        started_at_ms: Option<u64>,
        #[serde(default)]
        finished_at_ms: Option<u64>,
        #[serde(default)]
        unanswered: Option<Box<str>>,
        // Absent from chats saved before the app read them.
        #[serde(default)]
        call_key: Option<String>,
        // Absent from chats saved before the app kept it. A call saved
        // without it is told from the stream's by its key alone, as before.
        #[serde(default)]
        call_id: Option<Box<str>>,
        // Older formats parse only so the format check can discard them quietly.
        #[serde(default)]
        schema_pin: Option<String>,
        #[serde(default)]
        input: Option<Box<serde_json::Map<String, serde_json::Value>>>,
        #[serde(default)]
        input_truncated_fields: Vec<String>,
        #[serde(default)]
        part_key: Option<String>,
        // Absent from chats saved before the app read it, and from a call
        // this computer ran: the provider didn't run it.
        #[serde(default)]
        provider_executed: bool,
    },
    File {
        name: Option<String>,
        mime: Option<String>,
        bytes: Option<u64>,
        // Absent from chats saved before the app read them.
        #[serde(default)]
        sha256: Option<String>,
        #[serde(default)]
        width: Option<u32>,
        #[serde(default)]
        height: Option<u32>,
        // Absent from chats saved before the app read a video's facts from
        // the page, and on every file that isn't a video Occipital reads.
        #[serde(default)]
        video: Option<crate::media::VideoFacts>,
    },
    Message {
        said: crate::transcript::SayMessage,
    },
    /// Unreadable parts use `Other { part_type: "unreadable" }` without a
    /// format change, so chats saved by builds that decoded them as Other
    /// also load as `Part::Unreadable`.
    Other {
        part_type: String,
    },
}

impl SavedPart {
    fn of(part: &Part) -> Self {
        match part.clone() {
            Part::ClosingOnly => SavedPart::ClosingOnly,
            Part::Text(text) => SavedPart::Text { text },
            Part::Reasoning { text, part_key } => SavedPart::Reasoning { text, part_key },
            Part::Injected { text, host_code } => SavedPart::Injected { text, host_code },
            Part::HostNote(note) => SavedPart::HostNote {
                code: note.code().into(),
            },
            Part::Tool {
                tool,
                arguments,
                content: _,
                media: _,
                arguments_truncated,
                output_bytes,
                status,
                is_error,
                started_at_ms,
                finished_at_ms,
                unanswered,
                call_key,
                call_id,
                schema_pin,
                input,
                input_truncated_fields,
                part_key,
                provider_executed,
            } => SavedPart::Tool {
                tool,
                arguments,
                arguments_truncated,
                output_bytes,
                status,
                is_error,
                started_at_ms,
                finished_at_ms,
                unanswered,
                call_key,
                call_id,
                schema_pin,
                input,
                input_truncated_fields,
                part_key,
                provider_executed,
            },
            Part::File {
                name,
                mime,
                bytes,
                sha256,
                width,
                height,
                video,
            } => SavedPart::File {
                name,
                mime,
                bytes,
                sha256,
                width,
                height,
                video,
            },
            Part::Message(said) => SavedPart::Message { said: *said },
            Part::Unreadable => SavedPart::Other {
                part_type: "unreadable".into(),
            },
            Part::Other(part_type) => SavedPart::Other { part_type },
        }
    }

    fn into_part(self) -> Part {
        match self {
            SavedPart::ClosingOnly => Part::ClosingOnly,
            SavedPart::Text { text } => Part::Text(text),
            SavedPart::Reasoning { text, part_key } => Part::Reasoning { text, part_key },
            SavedPart::Injected { text, host_code } => Part::Injected { text, host_code },
            // A saved code this app no longer knows reads as nothing said.
            SavedPart::HostNote { code } => match crate::transcript::HostNote::of(&code) {
                Some(note) => Part::HostNote(note),
                None => Part::Injected {
                    text: String::new(),
                    host_code: None,
                },
            },
            SavedPart::Tool {
                tool,
                arguments,
                arguments_truncated,
                output_bytes,
                status,
                is_error,
                started_at_ms,
                finished_at_ms,
                unanswered,
                call_key,
                call_id,
                schema_pin,
                input,
                input_truncated_fields,
                part_key,
                provider_executed,
            } => Part::Tool {
                tool,
                arguments,
                content: None,
                media: Vec::new(),
                arguments_truncated,
                output_bytes,
                status,
                is_error,
                started_at_ms,
                finished_at_ms,
                unanswered,
                call_key,
                call_id,
                schema_pin,
                input,
                input_truncated_fields,
                part_key,
                provider_executed,
            },
            SavedPart::File {
                name,
                mime,
                bytes,
                sha256,
                width,
                height,
                video,
            } => Part::File {
                name,
                mime,
                bytes,
                sha256,
                width,
                height,
                video,
            },
            SavedPart::Message { said } => Part::Message(Box::new(said)),
            SavedPart::Other { part_type } if part_type == "unreadable" => Part::Unreadable,
            SavedPart::Other { part_type } => Part::Other(part_type),
        }
    }
}
