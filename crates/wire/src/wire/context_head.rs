//! What Magic Context puts ahead of a session's conversation, read for the
//! context parts window (`context.head` and `context.head_section` on
//! `mc-app-read`, samples `mc-app-read-samples-v18`).
//!
//! Magic Context adds up to two user messages before the conversation: a
//! frozen snapshot (`baseline`) and what changed since (`delta`). Each is a
//! list of sections in the order the model reads them. Four rows of the
//! context breakdown open from these sections: Project docs, User profile,
//! Compartments and Memories.
//!
//! A head can be larger than one reply may carry, so it is read in two
//! steps: `context.head` gives an outline (each section's kind, size and
//! pieces, without text), and `context.head_section` gives one section's
//! text, or the memory image's data, in chunks. [`read_part`] reads the
//! outline, then every section the row needs, and [`part`] gathers them
//! into what the window draws. A piece of a section (a doc, a memory) is a
//! byte range of its section's text.
//!
//! Rules the samples pin: a section without `items` is shown whole, since
//! absent means not known rather than empty; text in a section no row
//! places (`other`, or a kind newer than this app) is never hidden, so
//! every row shows it at its end; the memory image has no token count of its
//! own, so none is shown for it; and when the head moves to a newer view
//! while it is read (`head_changed`), what was read is dropped and the
//! outline read again, so the window never mixes two views.

use std::collections::HashMap;
use std::future::Future;
use std::sync::Arc;

use base64::Engine as _;
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest as _, Sha256};
use subc_client_rs::CallError;

use super::conn::Conn;
use super::context::{SessionRef, describe, result_of};
use super::{Op, call_options};
use crate::context_parts::{Block, Body, Entry, EntryBody, Memory, Part, Row, Tokens};

/// The outline `context.head` answers.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Head {
    /// Whether Magic Context manages the session at all. A worker's or
    /// reader's session is managed but has no head.
    pub managed: bool,
    /// Which view the messages are from. Absent for a session Magic Context
    /// doesn't manage.
    pub as_of: Option<AsOf>,
    pub messages: Vec<Message>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct AsOf {
    /// `None` before Magic Context has built any view for the session.
    /// Every section read names it, so all of a window's text is from one
    /// view.
    pub view: Option<u64>,
    /// Whether the runner applied the view. A view not applied yet is what
    /// the next request will carry, not what the last one did.
    pub applied: bool,
    /// When the request the sizes are from was made. Absent when unknown.
    pub at_ms: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Message {
    /// `baseline` or `delta`; a section is read by its message's slot.
    pub slot: String,
    pub sections: Vec<Section>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Section {
    /// Its place in its message; a section is read by it.
    pub index: u32,
    /// Such as `project_docs` or `memory`. A kind this app doesn't know is
    /// shown at the end of every row, like `other`.
    pub kind: String,
    pub tokens: Option<u64>,
    /// The length of its text in UTF-8 bytes.
    pub bytes: u64,
    /// The section's pieces. `None` when Magic Context can't attribute them,
    /// which is not the same as a section without pieces.
    ///
    /// Read piece by piece ([`items_one_by_one`]). The default is for an
    /// absent member only, which `Option` gave before the pieces had a reader
    /// of their own: absent still reads as `None`.
    #[serde(default, deserialize_with = "items_one_by_one")]
    pub items: Option<Vec<Item>>,
    /// The memory image, on a `memory_mural` section.
    pub image: Option<ImageMeta>,
    /// Whose memories a `memory` section holds: `workspace` (every project
    /// in the workspace) or `project`. Absent from modules before v15.
    pub level: Option<String>,
}

/// Reads a section's pieces one at a time. A piece this app can't read is
/// left out and logged, and the rest of the head still reads: a newer Magic
/// Context can add a kind of piece whose members clash with these (a number
/// where a word is read), and one such piece must not cost the person the
/// whole window. The section's text is read separately and is never cut by
/// this, so nothing the model saw goes missing; only that piece's own count
/// does.
fn items_one_by_one<'de, D>(deserializer: D) -> Result<Option<Vec<Item>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let Some(pieces) = Option::<Vec<Value>>::deserialize(deserializer)? else {
        return Ok(None);
    };
    let mut items = Vec::with_capacity(pieces.len());
    for piece in pieces {
        match serde_json::from_value(piece) {
            Ok(item) => items.push(item),
            Err(error) => log_line!("context: left out a piece of the head: {error}"),
        }
    }
    Ok(Some(items))
}

/// One piece of a section. Which members it has depends on the section's
/// kind, so every member is optional.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Item {
    /// What the piece is, where its section holds more than one kind. In a
    /// `history` section a `stretch` is a super summary: one text standing
    /// for a long stretch of the oldest history, in place of that stretch's
    /// summaries. A summary has no kind.
    pub kind: Option<String>,
    /// The first and the last message a `stretch` stands for, by their place
    /// in the chat.
    pub first_message: Option<u64>,
    pub last_message: Option<u64>,
    /// A project doc's file name.
    pub name: Option<String>,
    pub tokens: Option<u64>,
    /// Where its text is in the section's text, in UTF-8 bytes. History
    /// items have no range: a summary is named, not cut out.
    pub start: Option<usize>,
    pub len: Option<usize>,
    /// A memory's category.
    pub category: Option<String>,
    /// The project a shared memory comes from; absent for the Alfonso's own.
    pub source: Option<String>,
    /// On a `memory_updates` line, the level of the memory it changes:
    /// `global` for a user profile line, else `workspace` or `project`.
    /// Absent on a line an older module wrote, and on the lines that change
    /// no one memory: a line marking a memory out of date (`form: "marker"`)
    /// and the line saying more changes were left out (`form: "overflow"`).
    pub level: Option<String>,
    /// On a `memory_updates` line, what the line is: `full` for a memory
    /// added or changed, `marker` for one marked out of date, `overflow` for
    /// the line saying more changes were left out. A history piece has a
    /// member of the same name holding a number, which is not read here.
    #[serde(default, deserialize_with = "word")]
    pub form: Option<String>,
}

/// A member read only when it is a word; any other value reads as absent.
fn word<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::String(word) => Some(word),
        _ => None,
    })
}

/// The memory image, as the outline describes it; its data is read on its
/// own.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct ImageMeta {
    pub media_type: String,
    /// Hex SHA-256 of the decoded bytes.
    pub sha256: String,
    /// The decoded image's size.
    pub bytes: u64,
}

/// A section, by its message's slot and its index there.
pub type Place = (String, u32);

/// The memory image's bytes, or why they can't be shown.
pub type Picture = Result<Arc<[u8]>, String>;

/// The text of each section read, and the memory image, by section.
#[derive(Default)]
pub struct Read {
    pub texts: HashMap<Place, String>,
    pub images: HashMap<Place, Picture>,
}

/// Why the head couldn't be read, in words for the person.
pub fn refused(error: &CallError) -> String {
    match error {
        // After a Magic Context restart, an idle session's runner may not
        // answer in time; reading again asks it again.
        CallError::Module(refusal) if refusal.code == "head_not_ready" => {
            "Magic Context hasn\u{2019}t heard back from this chat\u{2019}s runner yet. Try again \
             in a moment."
                .into()
        }
        CallError::Module(refusal) if refusal.code == "reply_too_large" => concat!(
            "This part is larger than ",
            crate::module_name!(MAGIC_CONTEXT),
            " can send."
        )
        .into(),
        other => describe(other),
    }
}

/// Reads `session`'s head from Magic Context, and what `row` shows of it.
pub async fn fetch(
    conn: &Conn,
    moves: &super::context::SessionMoves,
    session: &SessionRef,
    row: Row,
) -> Result<Part, String> {
    let call = |op: Op, params: Value| async move { conn.call(op, &params, call_options()).await };
    read_part(call, moves, session, row).await
}

/// Reads exactly `session`'s head, and what `row` shows of it. A refusal
/// saying the session has moved ends the read, wherever in it that comes:
/// nothing is asked for under another name. `stands` is asked before each
/// call, and once it says no, no further call is made.
pub async fn fetch_exact(
    conn: &Conn,
    session: &SessionRef,
    row: Row,
    stands: impl Fn() -> bool,
) -> Result<Part, String> {
    let stands = &stands;
    let call = |op: Op, params: Value| async move {
        if !stands() {
            return Err(CallError::NotSent("the read was called off".into()));
        }
        conn.call(op, &params, call_options()).await
    };
    read_part_exact(call, session, row).await
}

/// How many times the head may move to a newer view while one row is read
/// before the window says so instead of reading again.
const ATTEMPTS: usize = 3;

/// A reply, and the name the session answered under when it is followed
/// where it moved.
type Answered = Result<(Vec<u8>, Option<SessionRef>), Unanswered>;

/// Why one call of a head's read got no answer.
struct Unanswered {
    error: CallError,
    /// Whether the whole read ends here, also where the part can be shown
    /// without what this call asked for, as it can without its picture.
    ends: bool,
}

/// Whether `error` says the session is served under another name or by
/// another runner than the one asked for.
fn moved_away(error: &CallError) -> bool {
    matches!(error, CallError::Module(refusal)
        if matches!(refusal.code.as_str(), "session_moved" | "session_runner_mismatch"))
}

/// Reads the outline through `call`, then every section `row` shows, and
/// gathers them ([`part`]). When the head moves to a newer view meanwhile,
/// it starts over, up to [`ATTEMPTS`] times. A session that has moved is
/// followed to its new name.
pub async fn read_part<C, F>(
    call: C,
    moves: &super::context::SessionMoves,
    session: &SessionRef,
    row: Row,
) -> Result<Part, String>
where
    C: Fn(Op, Value) -> F,
    F: Future<Output = Result<Vec<u8>, CallError>>,
{
    let call = &call;
    let read = |op: Op, params: Value| async move {
        moves
            .read_with(op, params, |params| call(op, params))
            .await
            .map_err(|error| Unanswered { error, ends: false })
    };
    read_parts(read, session, row).await
}

/// [`read_part`] of exactly `session`: what `call` answers is the answer, a
/// refusal saying the session has moved as well.
pub async fn read_part_exact<C, F>(call: C, session: &SessionRef, row: Row) -> Result<Part, String>
where
    C: Fn(Op, Value) -> F,
    F: Future<Output = Result<Vec<u8>, CallError>>,
{
    let call = &call;
    let read = |op: Op, params: Value| async move {
        match call(op, params).await {
            Ok(reply) => Ok((reply, None)),
            Err(error) => Err(Unanswered {
                ends: moved_away(&error),
                error,
            }),
        }
    };
    read_parts(read, session, row).await
}

async fn read_parts<R, F>(read: R, session: &SessionRef, row: Row) -> Result<Part, String>
where
    R: Fn(Op, Value) -> F,
    F: Future<Output = Answered>,
{
    for _ in 0..ATTEMPTS {
        let (reply, current) = read(Op::McContextHead, serde_json::json!({ "session": session }))
            .await
            .map_err(|unanswered| refused(&unanswered.error))?;
        let session = current.as_ref().unwrap_or(session);
        let head = head(&result_of(&reply)?)?;
        let mut held = Read::default();
        let view = head.as_of.as_ref().and_then(|of| of.view);
        let mut moved = false;
        if let Some(view) = view {
            for (slot, section) in wanted(&head, row) {
                let at = SectionAt {
                    session,
                    view,
                    slot,
                    section,
                };
                match read_text(&read, &at).await {
                    Ok(text) => {
                        held.texts.insert((slot.to_string(), section.index), text);
                    }
                    Err(Failed::Changed) => {
                        moved = true;
                        break;
                    }
                    Err(Failed::Words(words) | Failed::Ended(words)) => return Err(words),
                }
                if let Some(image) = &section.image {
                    let bytes = match read_image(&read, &at, image).await {
                        Err(Failed::Changed) => {
                            moved = true;
                            break;
                        }
                        Err(Failed::Ended(words)) => return Err(words),
                        Err(Failed::Words(words)) => Err(words),
                        Ok(bytes) => Ok(bytes),
                    };
                    held.images.insert((slot.to_string(), section.index), bytes);
                }
            }
        }
        if !moved {
            return part(&head, &held, row).ok_or_else(|| {
                concat!(
                    "This part isn\u{2019}t ",
                    crate::module_name!(MAGIC_CONTEXT),
                    "\u{2019}s."
                )
                .into()
            });
        }
    }
    Err(concat!(
        crate::module_name!(MAGIC_CONTEXT),
        "\u{2019}s view of this chat kept changing while it was read. Try again."
    )
    .into())
}

/// One section of one view, as a section read names it.
struct SectionAt<'a> {
    session: &'a SessionRef,
    view: u64,
    slot: &'a str,
    section: &'a Section,
}

enum Failed {
    /// The head moved to a newer view; the outline must be read again.
    Changed,
    Words(String),
    /// Nothing more of the head is read ([`Unanswered::ends`]).
    Ended(String),
}

impl SectionAt<'_> {
    fn params(&self, part: &str, offset: Option<u64>) -> Value {
        let mut params = serde_json::json!({
            "session": self.session,
            "view": self.view,
            "slot": self.slot,
            "section": self.section.index,
            "part": part,
        });
        if let Some(offset) = offset {
            params["offset"] = offset.into();
        }
        params
    }
}

#[derive(Deserialize)]
struct Chunk {
    #[serde(alias = "data")]
    text: String,
    next_offset: Option<u64>,
}

/// Every chunk of one part of a section, joined, following `next_offset`.
/// A reply that doesn't move forward, or runs past `limit` bytes, is taken
/// as unreadable rather than read forever.
async fn read_chunks<R, F>(
    read: &R,
    at: &SectionAt<'_>,
    part: &str,
    limit: u64,
) -> Result<String, Failed>
where
    R: Fn(Op, Value) -> F,
    F: Future<Output = Answered>,
{
    let mut joined = String::new();
    let mut offset = None;
    loop {
        let reply = match read(Op::McContextHeadSection, at.params(part, offset)).await {
            // A new chat's view number need not identify the old chat's
            // outline. Start over instead of joining chunks from two chats.
            Ok((_, Some(session))) if &session != at.session => return Err(Failed::Changed),
            Ok((reply, _)) => reply,
            Err(Unanswered {
                error: CallError::Module(refusal),
                ..
            }) if refusal.code == "head_changed" => return Err(Failed::Changed),
            Err(Unanswered { error, ends: true }) => return Err(Failed::Ended(refused(&error))),
            Err(Unanswered { error, .. }) => return Err(Failed::Words(refused(&error))),
        };
        let chunk: Chunk = result_of(&reply)
            .and_then(|inner| {
                serde_json::from_slice(&inner).map_err(|error| {
                    format!(
                        "a {module} reply this app cannot read: {error}",
                        module = crate::module_names::MAGIC_CONTEXT
                    )
                })
            })
            .map_err(Failed::Words)?;
        joined.push_str(&chunk.text);
        let unreadable = || {
            Failed::Words(
                concat!(
                    crate::module_name!(MAGIC_CONTEXT),
                    " sent this part in pieces this app cannot put together."
                )
                .into(),
            )
        };
        match chunk.next_offset {
            None => return Ok(joined),
            Some(next) if offset.is_some_and(|at| next <= at) || next > limit => {
                return Err(unreadable());
            }
            Some(next) => offset = Some(next),
        }
    }
}

/// A section's whole text.
async fn read_text<R, F>(read: &R, at: &SectionAt<'_>) -> Result<String, Failed>
where
    R: Fn(Op, Value) -> F,
    F: Future<Output = Answered>,
{
    let text = read_chunks(read, at, "text", at.section.bytes).await?;
    if text.len() as u64 != at.section.bytes {
        return Err(Failed::Words(
            concat!(
                crate::module_name!(MAGIC_CONTEXT),
                " sent this part\u{2019}s text at another length than it named."
            )
            .into(),
        ));
    }
    Ok(text)
}

/// The memory image's bytes, decoded chunk by chunk and checked against the
/// size and digest the outline named.
async fn read_image<R, F>(
    read: &R,
    at: &SectionAt<'_>,
    image: &ImageMeta,
) -> Result<Arc<[u8]>, Failed>
where
    R: Fn(Op, Value) -> F,
    F: Future<Output = Answered>,
{
    // Base64 holds 3 bytes in 4 characters.
    let limit = image.bytes.div_ceil(3) * 4;
    let data = read_chunks(read, at, "image", limit).await?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(&data)
        .map_err(|_| Failed::Words("its data isn\u{2019}t readable".into()))?;
    if bytes.len() as u64 != image.bytes
        || hex::encode(Sha256::digest(&bytes)) != image.sha256.to_ascii_lowercase()
    {
        return Err(Failed::Words(
            "its data doesn\u{2019}t match its digest".into(),
        ));
    }
    Ok(bytes.into())
}

/// The outline in a `context.head` reply, unwrapped.
pub fn head(body: &[u8]) -> Result<Head, String> {
    serde_json::from_slice(body).map_err(|error| {
        format!(
            "a {module} reply this app cannot read: {error}",
            module = crate::module_names::MAGIC_CONTEXT
        )
    })
}

/// Section kinds a row is made of, in the order the row shows them.
fn kinds(row: Row) -> &'static [&'static str] {
    match row {
        Row::ProjectDocs => &["project_docs"],
        Row::UserProfile => &["user_profile"],
        Row::Compartments => &["history"],
        Row::Memories => &["memory", "memory_mural", "memory_updates"],
        Row::SystemPrompt | Row::ToolDefinitions => &[],
    }
}

/// Whether some row shows sections of `kind`.
fn placed(kind: &str) -> bool {
    [
        Row::ProjectDocs,
        Row::UserProfile,
        Row::Compartments,
        Row::Memories,
    ]
    .iter()
    .any(|row| kinds(*row).contains(&kind))
}

/// The sections `row` shows, with their message's slot: its own kinds, and
/// any no row places.
fn wanted(head: &Head, row: Row) -> Vec<(&str, &Section)> {
    let own = kinds(row);
    if own.is_empty() {
        return Vec::new();
    }
    head.messages
        .iter()
        .flat_map(|message| {
            message
                .sections
                .iter()
                .map(move |section| (message.slot.as_str(), section))
        })
        .filter(|(_, section)| own.contains(&section.kind.as_str()) || !placed(&section.kind))
        .collect()
}

/// What `row` shows of `head`, from the sections `read` holds: its sections
/// from the snapshot, then those from what changed since, then any text no
/// row places. `None` for a row that isn't Magic Context's.
pub fn part(head: &Head, read: &Read, row: Row) -> Option<Part> {
    let own = kinds(row);
    if own.is_empty() {
        return None;
    }
    let mut notes = Vec::new();
    let pending = head.as_of.as_ref().is_some_and(|of| !of.applied);
    if !head.managed {
        notes.push(
            "Magic Context doesn\u{2019}t manage this chat, so it adds nothing ahead of the \
             conversation."
                .into(),
        );
    } else if head.messages.is_empty() {
        // A worker's or reader's chat has no head, nor has a chat before
        // Magic Context's first view; the reply can't tell the two apart.
        notes.push("Magic Context adds nothing ahead of this chat\u{2019}s conversation.".into());
    } else if pending {
        notes.push(
            "Magic Context has made this for the next request. The model hasn\u{2019}t seen it \
             yet."
                .into(),
        );
    }
    let text_of = |slot: &str, section: &Section| -> String {
        read.texts
            .get(&(slot.to_string(), section.index))
            .cloned()
            .unwrap_or_default()
    };
    let (mine, unplaced): (Vec<_>, Vec<_>) = wanted(head, row)
        .into_iter()
        .partition(|(_, section)| own.contains(&section.kind.as_str()));
    let tokens: Option<u64> = mine
        .iter()
        .map(|(_, section)| section.tokens)
        .try_fold(0, |sum, tokens| tokens.map(|t| sum + t));
    let mut count = None;
    let pieces = |slot: &str, section: &Section| -> Option<Vec<(Item, String)>> {
        let text = text_of(slot, section);
        section
            .items
            .as_ref()?
            .iter()
            .map(|item| Some((item.clone(), slice(&text, item)?.to_string())))
            .collect()
    };
    let body = if row == Row::ProjectDocs
        && mine
            .iter()
            .all(|(slot, section)| pieces(slot, section).is_some())
    {
        let mut entries: Vec<Entry> = mine
            .iter()
            .flat_map(|(slot, section)| pieces(slot, section).unwrap_or_default())
            .map(|(item, text)| Entry {
                name: item.name.clone().unwrap_or_else(|| "Untitled".into()),
                tokens: estimate(item.tokens),
                body: EntryBody::Text(unwrap_tag(&text)),
            })
            .collect();
        count = Some(entries.len());
        entries.extend(unplaced.iter().map(|(slot, section)| Entry {
            name: "Not sorted by kind".into(),
            tokens: estimate(section.tokens),
            body: EntryBody::Text(unwrap_tag(&text_of(slot, section))),
        }));
        Body::Entries(entries)
    } else {
        let mut blocks = Vec::new();
        let mut counted = 0;
        let mut known = true;
        // A workspace's memories and a project's come as separate blocks;
        // only when both show does each need to say whose it is.
        let levels: std::collections::BTreeSet<_> = mine
            .iter()
            .filter(|(_, section)| section.kind == "memory")
            .map(|(_, section)| section.level.as_deref())
            .collect();
        for (slot, section) in &mine {
            let caption = (*slot != "baseline").then(|| "Since the snapshot".to_string());
            let text = text_of(slot, section);
            match section.kind.as_str() {
                "memory" => match pieces(slot, section) {
                    Some(pieces) => {
                        counted += pieces.len();
                        blocks.push(Block::Memories {
                            caption: (levels.len() > 1)
                                .then(|| whose(section.level.as_deref()))
                                .flatten(),
                            rows: pieces
                                .iter()
                                .map(|(item, text)| memory(item, text))
                                .collect(),
                        });
                    }
                    // Pieces that can't be cut out of the text: the section
                    // shows whole, and isn't counted.
                    None => {
                        known = false;
                        blocks.push(Block::Text {
                            caption,
                            text: unwrap_tag(&text),
                        });
                    }
                },
                "memory_mural" if section.image.is_some() => {
                    match read.images.get(&(slot.to_string(), section.index)) {
                        Some(Ok(bytes)) => blocks.push(Block::Image {
                            caption: unwrap_tag(&text),
                            mime: section
                                .image
                                .as_ref()
                                .map(|i| i.media_type.clone())
                                .unwrap_or_default(),
                            bytes: bytes.clone(),
                        }),
                        Some(Err(reason)) => blocks.push(Block::Text {
                            caption: Some(format!(
                                "The memory image can\u{2019}t be shown: {reason}"
                            )),
                            text: unwrap_tag(&text),
                        }),
                        None => blocks.push(Block::Text {
                            caption,
                            text: unwrap_tag(&text),
                        }),
                    }
                }
                // Profile edits among the changes show in the profile row
                // instead; the rest stay here.
                "memory_updates" if updates(&text, section).is_some() => {
                    let (_, others) = updates(&text, section).unwrap_or_default();
                    if !others.is_empty() {
                        blocks.push(Block::Text {
                            caption,
                            text: others.join("\n"),
                        });
                    }
                }
                kind => {
                    match &section.items {
                        Some(items) if kind != "memory_updates" => counted += items.len(),
                        None if kind != "memory_updates" => known = false,
                        _ => {}
                    }
                    let text = unwrap_tag(&text);
                    // Profile lines carry their memory ids, as `#12: text`,
                    // since a later update line names the line it changes;
                    // the person reads the words without them, as memories.
                    let text = if kind == "user_profile" {
                        text.lines().map(without_id).collect::<Vec<_>>().join("\n")
                    } else {
                        text
                    };
                    blocks.push(Block::Text { caption, text });
                }
            }
        }
        if row == Row::UserProfile {
            for (slot, section) in head.messages.iter().flat_map(|message| {
                message
                    .sections
                    .iter()
                    .map(move |section| (message.slot.as_str(), section))
            }) {
                if section.kind != "memory_updates" {
                    continue;
                }
                if let Some((profile, _)) = updates(&text_of(slot, section), section) {
                    blocks.push(Block::Text {
                        caption: Some("Since the snapshot".into()),
                        text: profile.join("\n"),
                    });
                }
            }
        }
        if row != Row::UserProfile && known && !mine.is_empty() {
            count = Some(counted);
        }
        if row == Row::Compartments {
            notes.extend(super_summaries(&mine));
        }
        blocks.extend(unplaced.iter().map(|(slot, section)| Block::Text {
            caption: Some("Also in these messages, not sorted by kind".into()),
            text: unwrap_tag(&text_of(slot, section)),
        }));
        Body::Column(blocks)
    };
    Some(Part {
        row,
        tokens: estimate(tokens.filter(|_| !mine.is_empty())),
        count,
        at_ms: head
            .as_of
            .as_ref()
            .and_then(|of| of.at_ms)
            .filter(|_| !pending),
        pending,
        notes,
        body,
    })
}

/// The sentence that tells a reader of the history which of its summaries
/// are super summaries, when it has any. The text reads the same for both
/// kinds (a heading with a span of messages, then prose), so without it a
/// reader can't tell that the first ones each stand for thousands of
/// messages.
fn super_summaries(sections: &[(&str, &Section)]) -> Option<String> {
    let items: Vec<&Item> = sections
        .iter()
        .filter_map(|(_, section)| section.items.as_ref())
        .flatten()
        .collect();
    let is_super = |item: &Item| item.kind.as_deref() == Some("stretch");
    let supers: Vec<&Item> = items
        .iter()
        .copied()
        .filter(|item| is_super(item))
        .collect();
    if supers.is_empty() {
        return None;
    }
    // Magic Context writes them ahead of the summaries. Say "the first" only
    // when that is how this head has them.
    let lead = items.iter().take_while(|item| is_super(item)).count() == supers.len();
    let which = match (supers.len(), lead) {
        (1, true) => "The first one is a super summary. It stands".to_string(),
        (1, false) => "One of these is a super summary. It stands".to_string(),
        (n, true) => format!("The first {n} are super summaries. Each one stands"),
        (n, false) => format!("{n} of these are super summaries. Each one stands"),
    };
    let first = supers.iter().filter_map(|item| item.first_message).min();
    let last = supers.iter().filter_map(|item| item.last_message).max();
    let span = match first.zip(last) {
        Some((first, last)) => format!(
            ": messages {} to {}{}.",
            crate::model::number(first as f64),
            crate::model::number(last as f64),
            if supers.len() > 1 { " in all" } else { "" }
        ),
        None => ".".to_string(),
    };
    Some(format!(
        "{which} for a long stretch of the oldest history{span}"
    ))
}

/// A `memory_updates` section's lines split into profile edits (the lines at
/// `global` level) and the rest, each line as the model read it. `None` when
/// there is no profile edit to move, or when a line can't be cut out of the
/// text; the section then shows whole among the memory changes, as it did
/// before lines named their level.
fn updates(text: &str, section: &Section) -> Option<(Vec<String>, Vec<String>)> {
    let items = section.items.as_ref()?;
    if !items
        .iter()
        .any(|item| item.level.as_deref() == Some("global"))
    {
        return None;
    }
    let mut profile = Vec::new();
    let mut others = Vec::new();
    for item in items {
        let line = slice(text, item)?.trim_end_matches('\n').to_string();
        if item.level.as_deref() == Some("global") {
            profile.push(line);
        } else {
            others.push(line);
        }
    }
    Some((profile, others))
}

/// Whose memories a `memory` section of `level` holds, as its caption.
fn whose(level: Option<&str>) -> Option<String> {
    match level? {
        "workspace" => Some("For every project in this workspace".into()),
        "project" => Some("For this project".into()),
        _ => None,
    }
}

/// The text of `item` in its section's `text`: its byte range, when that
/// range lies in the text on character boundaries.
fn slice<'a>(text: &'a str, item: &Item) -> Option<&'a str> {
    let start = item.start?;
    text.get(start..start.checked_add(item.len?)?)
}

/// Magic Context counts with the session model's counter, an estimate of
/// what the provider bills.
fn estimate(tokens: Option<u64>) -> Option<Tokens> {
    tokens.map(|count| Tokens {
        count,
        exact: false,
    })
}

fn memory(item: &Item, text: &str) -> Memory {
    Memory {
        category: item.category.clone(),
        source: item.source.clone(),
        text: without_id(text.trim_end_matches('\n')).to_string(),
        tokens: estimate(item.tokens),
    }
}

/// A memory line without its leading `#12: ` or `#12 [project]: `, which the
/// window shows in its own column.
fn without_id(line: &str) -> &str {
    let Some(rest) = line.strip_prefix('#') else {
        return line;
    };
    let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    if digits == 0 {
        return line;
    }
    let rest = &rest[digits..];
    let rest = match rest.strip_prefix(" [") {
        Some(sourced) => match sourced.find(']') {
            Some(end) => &sourced[end + 1..],
            None => return line,
        },
        None => rest,
    };
    rest.strip_prefix(": ").unwrap_or(line)
}

/// `text` without the one tag that wraps it whole, such as
/// `<user-profile>` … `</user-profile>`, so the window shows the words
/// under the row's own title. Text that isn't wrapped that way is kept as
/// it is.
pub fn unwrap_tag(text: &str) -> String {
    let trimmed = text.trim_matches('\n');
    let (Some(first), Some(last)) = (trimmed.lines().next(), trimmed.lines().last()) else {
        return text.to_string();
    };
    let name = first
        .strip_prefix('<')
        .and_then(|rest| rest.split([' ', '>']).next())
        .filter(|name| !name.is_empty() && !name.starts_with('/'));
    match name {
        Some(name)
            if first.ends_with('>')
                && last == format!("</{name}>")
                && trimmed.lines().count() >= 2 =>
        {
            let inner = &trimmed[first.len()..trimmed.len() - last.len()];
            inner.trim_matches('\n').to_string()
        }
        _ => text.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// One of Magic Context's recorded samples: its request and its
    /// response as served.
    fn sample(raw: &str) -> (Value, Value) {
        let recorded: Value = serde_json::from_str(raw).unwrap();
        (recorded["request"].clone(), recorded["response"].clone())
    }

    fn served(response: &Value) -> Result<Vec<u8>, CallError> {
        match response.get("error") {
            Some(error) => {
                let mut body = subc_protocol::ErrorBody::new(
                    error["code"].as_str().unwrap(),
                    error["message"].as_str().unwrap(),
                );
                body.detail = error.get("detail").cloned();
                Err(CallError::Module(body))
            }
            None => Ok(serde_json::to_vec(response).unwrap()),
        }
    }

    fn outline(raw: &str) -> Head {
        let (_, response) = sample(raw);
        head(&result_of(&served(&response).unwrap()).unwrap()).unwrap()
    }

    /// A history section as a newer Magic Context sends it: a piece of a
    /// kind this app doesn't know, whose `level` is a number where a memory
    /// line's is a word, before the ordinary summaries.
    #[test]
    fn a_piece_the_app_cannot_read_is_left_out_and_the_head_still_reads() {
        let outline = |items: Value| {
            let body = serde_json::to_vec(&serde_json::json!({ "result": {
                "managed": true,
                "as_of": { "view": 2, "applied": true },
                "messages": [{ "slot": "baseline", "bytes": 1370, "tokens": 488, "sections": [{
                    "index": 0, "kind": "history", "bytes": 1370, "tokens": 488, "items": items,
                }]}],
            }}))
            .unwrap();
            head(&result_of(&body).unwrap())
        };
        let summaries = serde_json::json!([
            { "compartment_id": "96", "tier": 5, "tokens": 15 },
            { "compartment_id": "97", "tier": 5, "tokens": 5 },
        ]);
        let mut with_stretch = summaries.clone();
        with_stretch.as_array_mut().unwrap().insert(
            0,
            serde_json::json!({
                "kind": "stretch", "stretch_index": 1, "first_message": 1,
                "last_message": 14, "level": 2, "tokens": 20,
            }),
        );
        let read = outline(with_stretch).expect("the head reads");
        let section = &read.messages[0].sections[0];
        assert_eq!(
            section.items,
            outline(summaries).unwrap().messages[0].sections[0].items,
            "the pieces it can read are all there, in order"
        );
        assert_eq!(section.tokens, Some(488), "the section keeps its own count");
        // A piece of an unknown kind whose members don't clash is kept.
        let kept = outline(serde_json::json!([{ "kind": "new", "tokens": 7 }])).unwrap();
        assert_eq!(
            kept.messages[0].sections[0].items.as_ref().map(Vec::len),
            Some(1)
        );
        // Absent pieces are still not known, not none.
        let absent = serde_json::to_vec(&serde_json::json!({ "result": {
            "managed": true, "as_of": null,
            "messages": [{ "slot": "baseline", "sections": [{
                "index": 0, "kind": "history", "bytes": 1, "tokens": null,
            }]}],
        }}))
        .unwrap();
        let absent = head(&result_of(&absent).unwrap()).unwrap();
        assert_eq!(absent.messages[0].sections[0].items, None);
    }

    fn run<T>(future: impl Future<Output = T>) -> T {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(future)
    }

    fn session() -> SessionRef {
        SessionRef {
            harness: "opencode2".into(),
            runner: "thalamus-harness".into(),
            session: "s".into(),
        }
    }

    /// A Magic Context that answers from a list of recorded exchanges, each
    /// once, and keeps the requests it got.
    struct Recorded {
        exchanges: RefCell<Vec<(Op, Value, Value)>>,
        asked: RefCell<Vec<(Op, Value)>>,
    }

    impl Recorded {
        fn new(exchanges: Vec<(Op, &str)>) -> Self {
            Self {
                exchanges: RefCell::new(
                    exchanges
                        .into_iter()
                        .map(|(op, raw)| {
                            let (request, response) = sample(raw);
                            (op, request["params"].clone(), response)
                        })
                        .collect(),
                ),
                asked: RefCell::default(),
            }
        }

        fn call(&self, op: Op, params: Value) -> std::future::Ready<Result<Vec<u8>, CallError>> {
            self.asked.borrow_mut().push((op, params));
            let (expected, _, response) = self.exchanges.borrow_mut().remove(0);
            assert_eq!(expected, op);
            std::future::ready(served(&response))
        }

        /// [`Self::call`] as the read of one piece takes it.
        fn answer(&self, op: Op, params: Value) -> std::future::Ready<Answered> {
            let reply = self.call(op, params).into_inner();
            std::future::ready(
                reply
                    .map(|reply| (reply, None))
                    .map_err(|error| Unanswered { error, ends: false }),
            )
        }

        fn ops(&self) -> Vec<Op> {
            self.asked.borrow().iter().map(|(op, _)| *op).collect()
        }
    }

    const MOVED: &str = include_str!(
        "../../../../fixtures/mc-app-read-local-move-samples-v2/session-data-read-session-moved.json"
    );

    /// An exact read asks for every piece of the very session it was given,
    /// and starts over when the head changes, three times in all.
    #[test]
    fn an_exact_read_names_the_session_given_and_starts_over_three_times_at_most() {
        let changed = || {
            [
                (
                    Op::McContextHead,
                    fixture!("mc-app-read-samples-v18/head-text-chunks.json"),
                ),
                (
                    Op::McContextHeadSection,
                    fixture!("mc-app-read-samples-v18/head-changed.json"),
                ),
            ]
        };
        let whole = [
            (
                Op::McContextHead,
                fixture!("mc-app-read-samples-v18/head-text-chunks.json"),
            ),
            (
                Op::McContextHeadSection,
                fixture!("mc-app-read-samples-v18/head-section-text-1.json"),
            ),
            (
                Op::McContextHeadSection,
                fixture!("mc-app-read-samples-v18/head-section-text-2.json"),
            ),
        ];
        let magic = Recorded::new([&changed()[..], &whole[..]].concat());
        let read = |magic: &Recorded| {
            run(read_part_exact(
                |op, params| magic.call(op, params),
                &session(),
                Row::Memories,
            ))
        };
        let part = read(&magic).unwrap();
        assert!(matches!(&part.body, Body::Column(blocks) if !blocks.is_empty()));
        assert_eq!(magic.ops().len(), 5);
        for (_, params) in &*magic.asked.borrow() {
            assert_eq!(params["session"], serde_json::json!(session()));
        }

        let magic = Recorded::new([changed(), changed(), changed(), changed()].concat());
        assert!(read(&magic).unwrap_err().contains("kept changing"));
        assert_eq!(magic.ops().len(), 6, "a fourth head was read");
    }

    /// A session served elsewhere now is a refusal to an exact read, in its
    /// outline, in a section's text and in the picture, without which the
    /// part could otherwise be shown. Nothing is asked for after it.
    #[test]
    fn a_session_that_moved_ends_an_exact_read_at_any_step() {
        let refusal = || {
            let body: Value = serde_json::from_str(MOVED).unwrap();
            CallError::Module(serde_json::from_value(body["refusal"].clone()).unwrap())
        };
        let ends_at = |answered: usize, raws: &[&str]| {
            let asked = RefCell::new(Vec::new());
            let read = run(read_part_exact(
                |op, params: Value| {
                    let at = asked.borrow().len();
                    asked.borrow_mut().push((op, params));
                    std::future::ready(match raws.get(at) {
                        Some(raw) => served(&sample(raw).1),
                        None => Err(refusal()),
                    })
                },
                &session(),
                Row::Memories,
            ));
            assert_eq!(
                read.unwrap_err(),
                "Magic Context couldn\u{2019}t give the context."
            );
            let asked = asked.into_inner();
            assert_eq!(asked.len(), answered + 1, "{asked:?}");
            for (_, params) in &asked {
                assert_eq!(params["session"], serde_json::json!(session()));
            }
        };
        ends_at(0, &[]);
        ends_at(
            1,
            &[fixture!("mc-app-read-samples-v18/head-text-chunks.json")],
        );
        // The recordings give no text for the picture's section, so its
        // outline is made to fit one: what is asked for next is the picture.
        let mut head: Value =
            serde_json::from_str(fixture!("mc-app-read-samples-v18/head-image-chunks.json"))
                .unwrap();
        head["response"]["result"]["messages"][0]["sections"][0]["bytes"] = 4.into();
        let mut text: Value =
            serde_json::from_str(fixture!("mc-app-read-samples-v18/head-section-text-2.json"))
                .unwrap();
        text["response"]["result"]["text"] = "word".into();
        ends_at(2, &[&head.to_string(), &text.to_string()]);
    }

    #[test]
    fn the_outline_is_asked_for_as_magic_context_recorded_it() {
        let (request, _) = sample(fixture!("mc-app-read-samples-v18/head.json"));
        assert_eq!(
            serde_json::json!({ "session": session() }),
            request["params"]
        );
        assert_eq!(
            (Op::McContextHead.module(), Op::McContextHead.name()),
            ("magic-context", request["method"].as_str().unwrap())
        );
        assert_eq!(Op::McContextHeadSection.name(), "context.head_section");
        // A section read names the outline's view, the slot and the index.
        let head = outline(fixture!("mc-app-read-samples-v18/head.json"));
        let at = SectionAt {
            session: &session(),
            view: 7,
            slot: "baseline",
            section: &head.messages[0].sections[0],
        };
        // The recording asks for small chunks and leaves the part at its
        // default; this app asks for the default chunk and names the part.
        let (request, _) = sample(fixture!("mc-app-read-samples-v18/head-section-text-2.json"));
        let mut recorded = request["params"].clone();
        recorded.as_object_mut().unwrap().remove("max_bytes");
        recorded["part"] = "text".into();
        assert_eq!(at.params("text", Some(1023)), recorded);
    }

    #[test]
    fn a_section_read_in_chunks_is_joined_and_checked_against_its_size() {
        let head = outline(fixture!("mc-app-read-samples-v18/head-text-chunks.json"));
        let magic = Recorded::new(vec![
            (
                Op::McContextHeadSection,
                fixture!("mc-app-read-samples-v18/head-section-text-1.json"),
            ),
            (
                Op::McContextHeadSection,
                fixture!("mc-app-read-samples-v18/head-section-text-2.json"),
            ),
        ]);
        let at = SectionAt {
            session: &session(),
            view: 7,
            slot: "baseline",
            section: &head.messages[0].sections[0],
        };
        let text = run(read_text(&|op, params| magic.answer(op, params), &at))
            .ok()
            .unwrap();
        assert_eq!(text.len() as u64, head.messages[0].sections[0].bytes);
        assert!(text.ends_with("\u{e9}bbbbbbbbbbbb"));
        assert_eq!(magic.asked.borrow()[1].1["offset"], 1023);
    }

    #[test]
    fn the_memory_image_is_read_in_chunks_and_checked_against_its_digest() {
        let head = outline(fixture!("mc-app-read-samples-v18/head-image-chunks.json"));
        let section = &head.messages[0].sections[0];
        let image = section.image.clone().unwrap();
        let at = SectionAt {
            session: &session(),
            view: 7,
            slot: "baseline",
            section,
        };
        let exchanges = || {
            Recorded::new(vec![
                (
                    Op::McContextHeadSection,
                    fixture!("mc-app-read-samples-v18/head-section-image-1.json"),
                ),
                (
                    Op::McContextHeadSection,
                    fixture!("mc-app-read-samples-v18/head-section-image-2.json"),
                ),
            ])
        };
        let magic = exchanges();
        let bytes = run(read_image(
            &|op, params| magic.answer(op, params),
            &at,
            &image,
        ))
        .ok()
        .unwrap();
        assert_eq!(bytes.len() as u64, image.bytes);
        assert!(bytes.starts_with(b"<svg"));
        let magic = exchanges();
        let wrong = ImageMeta {
            sha256: "00".repeat(32),
            ..image
        };
        assert!(matches!(
            run(read_image(&|op, params| magic.answer(op, params), &at, &wrong)),
            Err(Failed::Words(words)) if words.contains("digest")
        ));
    }

    #[test]
    fn a_head_that_moved_is_read_again_from_its_outline() {
        let magic = Recorded::new(vec![
            (
                Op::McContextHead,
                fixture!("mc-app-read-samples-v18/head-text-chunks.json"),
            ),
            (
                Op::McContextHeadSection,
                fixture!("mc-app-read-samples-v18/head-changed.json"),
            ),
            (
                Op::McContextHead,
                fixture!("mc-app-read-samples-v18/head-text-chunks.json"),
            ),
            (
                Op::McContextHeadSection,
                fixture!("mc-app-read-samples-v18/head-section-text-1.json"),
            ),
            (
                Op::McContextHeadSection,
                fixture!("mc-app-read-samples-v18/head-section-text-2.json"),
            ),
        ]);
        let part = run(read_part(
            |op, params| magic.call(op, params),
            &Default::default(),
            &session(),
            Row::Memories,
        ))
        .unwrap();
        let ops: Vec<Op> = magic.asked.borrow().iter().map(|(op, _)| *op).collect();
        assert_eq!(ops.iter().filter(|op| **op == Op::McContextHead).count(), 2);
        // The sample's one section is `other`, shown at the end of every row.
        let Body::Column(blocks) = part.body else {
            panic!()
        };
        assert!(matches!(&blocks[0], Block::Text { text, .. } if text.ends_with("bbbb")));
    }

    #[test]
    fn a_refusal_says_what_to_do() {
        for (raw, words) in [
            (
                fixture!("mc-app-read-samples-v18/head-not-ready.json"),
                "Try again",
            ),
            (
                fixture!("mc-app-read-samples-v18/reply-too-large.json"),
                "larger than",
            ),
        ] {
            let (_, response) = sample(raw);
            let Err(error) = served(&response) else {
                panic!()
            };
            assert!(refused(&error).contains(words), "{}", refused(&error));
        }
    }

    /// The texts of `head`'s sections, made to fit the outline: each piece's
    /// range holds `piece N`, and the rest is padding, so a test can see
    /// which bytes a piece took.
    fn texts_for(head: &Head) -> Read {
        let mut read = Read::default();
        for message in &head.messages {
            for section in &message.sections {
                let mut text = vec![b'.'; section.bytes as usize];
                for (n, item) in section.items.iter().flatten().enumerate() {
                    if let (Some(start), Some(len)) = (item.start, item.len) {
                        let label = format!("piece {n}");
                        let fill = label.as_bytes().iter().chain(std::iter::repeat(&b'.'));
                        for (at, byte) in (start..start + len).zip(fill) {
                            text[at] = *byte;
                        }
                    }
                }
                read.texts.insert(
                    (message.slot.clone(), section.index),
                    String::from_utf8(text).unwrap(),
                );
            }
        }
        read
    }

    fn texts(body: &Body) -> Vec<(Option<&str>, &str)> {
        let Body::Column(blocks) = body else {
            panic!("not a column: {body:?}")
        };
        blocks
            .iter()
            .filter_map(|block| match block {
                Block::Text { caption, text } => Some((caption.as_deref(), text.as_str())),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn each_row_takes_its_sections_and_cuts_its_pieces_by_their_ranges() {
        let head = outline(fixture!("mc-app-read-samples-v18/head.json"));
        let read = texts_for(&head);
        let docs = part(&head, &read, Row::ProjectDocs).unwrap();
        let Body::Entries(entries) = &docs.body else {
            panic!("docs are entries")
        };
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["ARCHITECTURE.md", "STRUCTURE.md"]);
        assert!(matches!(&entries[1].body, EntryBody::Text(t) if t.starts_with("piece 1")));
        assert_eq!((docs.count, docs.at_ms), (Some(2), Some(30)));

        // The profile edit among the changes (the `global` update line)
        // shows under the profile, after its snapshot lines.
        let profile = part(&head, &read, Row::UserProfile).unwrap();
        let shown = texts(&profile.body);
        assert_eq!(shown.len(), 2);
        assert_eq!((shown[0].0, shown[1].0), (None, Some("Since the snapshot")));
        assert!(shown[1].1.starts_with("piece 1"), "{shown:?}");

        let compartments = part(&head, &read, Row::Compartments).unwrap();
        assert_eq!(compartments.count, Some(2));

        let memories = part(&head, &read, Row::Memories).unwrap();
        let Body::Column(blocks) = &memories.body else {
            panic!()
        };
        let Block::Memories { rows, .. } = &blocks[0] else {
            panic!("memories first: {blocks:?}")
        };
        assert_eq!(rows[0].category.as_deref(), Some("PROJECT_RULES"));
        assert!(rows[0].text.starts_with("piece 0"));
        assert_eq!(memories.count, Some(1));
        // The other changes stay with the memories, the profile edit gone.
        let changes = texts(&memories.body);
        let changes: Vec<&str> = changes
            .iter()
            .filter(|(caption, _)| *caption == Some("Since the snapshot"))
            .map(|(_, text)| *text)
            .collect();
        assert_eq!(changes.len(), 1);
        assert!(changes[0].starts_with("piece 0") && !changes[0].contains("piece 1"));
        assert!(part(&head, &read, Row::SystemPrompt).is_none());
    }

    /// A workspace's memories and the project's show as two blocks, each
    /// saying whose it is, the workspace's first as the model read them.
    #[test]
    fn workspace_and_project_memories_show_as_named_blocks() {
        let head = outline(fixture!("mc-app-read-samples-v18/head-workspace.json"));
        let read = texts_for(&head);
        let memories = part(&head, &read, Row::Memories).unwrap();
        let Body::Column(blocks) = &memories.body else {
            panic!()
        };
        let named: Vec<(Option<&str>, Option<&str>)> = blocks
            .iter()
            .filter_map(|block| match block {
                Block::Memories { caption, rows } => {
                    Some((caption.as_deref(), rows[0].category.as_deref()))
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            named,
            [
                (
                    Some("For every project in this workspace"),
                    Some("CONSTRAINTS")
                ),
                (Some("For this project"), Some("PROJECT_RULES")),
            ]
        );
        assert_eq!(memories.count, Some(2));
    }

    /// Update lines from a module before lines named their level can't be
    /// told apart, so they all stay with the memory changes, whole.
    #[test]
    fn update_lines_without_levels_stay_whole_with_the_memories() {
        let mut head = outline(fixture!("mc-app-read-samples-v18/head-workspace.json"));
        for item in head
            .messages
            .iter_mut()
            .flat_map(|m| m.sections.iter_mut())
            .flat_map(|s| s.items.iter_mut().flatten())
        {
            item.level = None;
        }
        let read = texts_for(&head);
        let profile = part(&head, &read, Row::UserProfile).unwrap();
        assert_eq!(texts(&profile.body).len(), 1, "a guessed profile edit");
        let memories = part(&head, &read, Row::Memories).unwrap();
        assert!(
            texts(&memories.body)
                .iter()
                .any(|(_, text)| text.contains("piece 0") && text.contains("piece 1")),
            "the changes didn't show whole"
        );
    }

    /// A head from a module before profile edits became memory updates (v13,
    /// which live modules serve until their store upgrade; a session's delta
    /// keeps that shape until Magic Context next rebuilds its snapshot) still
    /// shows its delta's profile section under the profile row.
    #[test]
    fn an_older_heads_delta_profile_shows_in_the_profile_row() {
        let head = outline(fixture!("mc-app-read-samples-v13/head.json"));
        let profile = part(&head, &texts_for(&head), Row::UserProfile).unwrap();
        let shown = texts(&profile.body);
        assert_eq!(shown.len(), 2);
        assert_eq!((shown[0].0, shown[1].0), (None, Some("Since the snapshot")));
    }

    /// Profile lines carry the memory ids an update line names them by; the
    /// row shows the words without them, as the memory rows do.
    #[test]
    fn profile_lines_show_without_their_ids() {
        let head = outline(fixture!("mc-app-read-samples-v18/head.json"));
        let mut read = texts_for(&head);
        let profile = head.messages[0]
            .sections
            .iter()
            .find(|s| s.kind == "user_profile")
            .unwrap();
        read.texts.insert(
            ("baseline".into(), profile.index),
            "<user-profile>\n#5: Prefers tabs.\n#6: Writes in English.\n</user-profile>".into(),
        );
        let part = part(&head, &read, Row::UserProfile).unwrap();
        assert_eq!(texts(&part.body)[0].1, "Prefers tabs.\nWrites in English.");
    }

    #[test]
    fn a_range_off_a_character_boundary_isnt_cut_and_its_section_shows_whole() {
        let head = outline(fixture!("mc-app-read-samples-v18/head-utf8.json"));
        let mut read = texts_for(&head);
        // A memory text whose range would split a two-byte character.
        let memory = head.messages[0]
            .sections
            .iter()
            .find(|s| s.kind == "memory")
            .unwrap();
        let item = &memory.items.as_ref().unwrap()[0];
        let start = item.start.unwrap();
        let mut text = vec![b'.'; memory.bytes as usize];
        text[start - 1] = 0xc3;
        text[start] = 0xa9;
        read.texts.insert(
            ("baseline".into(), memory.index),
            String::from_utf8(text).unwrap(),
        );
        let part = part(&head, &read, Row::Memories).unwrap();
        let Body::Column(blocks) = &part.body else {
            panic!()
        };
        assert!(!blocks.iter().any(|b| matches!(b, Block::Memories { .. })));
        assert_eq!(part.count, None);
    }

    #[test]
    fn a_section_without_its_pieces_still_shows_its_text_and_isnt_counted() {
        let head = outline(fixture!("mc-app-read-samples-v18/head-no-items.json"));
        let read = texts_for(&head);
        let part = part(&head, &read, Row::Compartments).unwrap();
        assert!(!texts(&part.body).is_empty());
        assert_eq!(part.count, None, "counted pieces it doesn't know");
    }

    #[test]
    fn text_no_row_places_shows_in_every_row() {
        let head = outline(fixture!("mc-app-read-samples-v18/head-other.json"));
        let mut read = texts_for(&head);
        let (slot, other) = head
            .messages
            .iter()
            .flat_map(|m| m.sections.iter().map(move |s| (&m.slot, s)))
            .find(|(_, s)| s.kind == "other")
            .expect("the sample has an `other` section");
        read.texts
            .insert((slot.clone(), other.index), "unsorted words".into());
        for row in [
            Row::Memories,
            Row::Compartments,
            Row::UserProfile,
            Row::ProjectDocs,
        ] {
            let part = part(&head, &read, row).unwrap();
            let shown = match &part.body {
                Body::Column(_) => texts(&part.body)
                    .iter()
                    .any(|(_, t)| *t == "unsorted words"),
                Body::Entries(entries) => entries
                    .iter()
                    .any(|e| matches!(&e.body, EntryBody::Text(t) if t == "unsorted words")),
            };
            assert!(shown, "{row:?} hid the unsorted text");
        }
    }

    #[test]
    fn a_view_not_applied_yet_says_it_is_for_the_next_request() {
        let head = outline(fixture!("mc-app-read-samples-v18/head-pending-view.json"));
        let part = part(&head, &texts_for(&head), Row::Memories).unwrap();
        assert!(part.pending);
        assert_eq!(
            part.at_ms, None,
            "a pending view's time is the last request's"
        );
        assert!(part.notes[0].contains("next request"));
    }

    #[test]
    fn a_worker_and_a_suspended_chat_say_why_they_show_nothing() {
        for (raw, words) in [
            (
                fixture!("mc-app-read-samples-v18/head-worker.json"),
                "adds nothing",
            ),
            (
                fixture!("mc-app-read-samples-v18/head-suspended.json"),
                "doesn\u{2019}t manage",
            ),
        ] {
            let head = outline(raw);
            let part = part(&head, &Read::default(), Row::Memories).unwrap();
            assert!(part.body.is_empty());
            assert!(part.notes[0].contains(words), "{:?}", part.notes);
        }
    }

    /// Magic Context's tagged head with one super summary ahead of its
    /// summaries: the reader counts every piece and says which is which.
    #[test]
    fn a_history_with_super_summaries_says_which_they_are() {
        let head = outline(fixture!("mc-app-read-samples-v26/head-stretches.json"));
        let pieces = head.messages[0].sections[0].items.as_ref().unwrap();
        assert_eq!(pieces[0].kind.as_deref(), Some("stretch"));
        assert_eq!(
            (pieces[0].first_message, pieces[0].last_message),
            (Some(1), Some(14))
        );
        assert_eq!(pieces[1].kind, None, "a summary has no kind");
        let part = part(&head, &Read::default(), Row::Compartments).unwrap();
        // Every piece of the history is counted, the super summary among
        // them, in the snapshot and in what changed since.
        let all: usize = head
            .messages
            .iter()
            .flat_map(|message| &message.sections)
            .filter(|section| section.kind == "history")
            .filter_map(|section| section.items.as_ref())
            .map(Vec::len)
            .sum();
        assert_eq!(part.count, Some(all));
        assert_eq!(
            part.notes,
            [
                "The first one is a super summary. It stands for a long stretch of the oldest \
              history: messages 1 to 14."
            ]
        );
        // Another row of the same head says nothing of them.
        let docs = super::part(&head, &Read::default(), Row::ProjectDocs).unwrap();
        assert!(docs.notes.is_empty(), "{:?}", docs.notes);

        let item = |kind: Option<&str>, span: Option<(u64, u64)>| Item {
            kind: kind.map(str::to_owned),
            first_message: span.map(|span| span.0),
            last_message: span.map(|span| span.1),
            name: None,
            tokens: Some(5),
            start: None,
            len: None,
            category: None,
            source: None,
            level: None,
            form: None,
        };
        let says = |items: Vec<Item>| {
            let section = Section {
                index: 0,
                kind: "history".into(),
                tokens: Some(10),
                bytes: 10,
                items: Some(items),
                image: None,
                level: None,
            };
            super_summaries(&[("baseline", &section)])
        };
        assert_eq!(
            says(vec![
                item(Some("stretch"), Some((1, 8_162))),
                item(Some("stretch"), Some((8_163, 300_347))),
                item(None, None),
            ])
            .as_deref(),
            Some(
                "The first 2 are super summaries. Each one stands for a long stretch of the \
                 oldest history: messages 1 to 300,347 in all."
            )
        );
        // Not ahead of the summaries: it doesn't say "the first".
        assert_eq!(
            says(vec![item(None, None), item(Some("stretch"), None)]).as_deref(),
            Some(
                "One of these is a super summary. It stands for a long stretch of the oldest \
                 history."
            )
        );
        assert_eq!(says(vec![item(None, None)]), None);
    }

    #[test]
    fn a_shared_memory_names_its_project_and_loses_its_id() {
        let head = outline(fixture!("mc-app-read-samples-v18/head-shared.json"));
        let memory = head.messages[0]
            .sections
            .iter()
            .find(|s| s.kind == "memory")
            .unwrap();
        let shared = memory
            .items
            .as_ref()
            .unwrap()
            .iter()
            .find(|i| i.source.is_some())
            .unwrap();
        let row = super::memory(shared, "#12 [pi]: Use tabs.\n");
        assert_eq!(
            (row.text.as_str(), row.source.is_some()),
            ("Use tabs.", true)
        );
        assert_eq!(without_id("#7: Keep it.\n  More."), "Keep it.\n  More.");
        assert_eq!(without_id("# Heading"), "# Heading");
    }

    #[test]
    fn a_wrapper_comes_off_only_when_it_wraps_the_whole_text() {
        assert_eq!(unwrap_tag("<a>\nx\n</a>"), "x");
        assert_eq!(unwrap_tag("<file name=\"A.md\">\n# A\n</file>"), "# A");
        assert_eq!(unwrap_tag("<a>\nx\n</b>"), "<a>\nx\n</b>");
        assert_eq!(unwrap_tag("plain"), "plain");
    }
}
