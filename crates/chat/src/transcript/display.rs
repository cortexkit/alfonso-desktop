//! The session's display stream as this app reads it: the reply being
//! written, frame by frame, from `session.display_watch`.
//!
//! While [`super::ordered_feed`] is on, the app asks for the ordered feed
//! (`acceptOrderedFrames`); otherwise it reads the plain feed. On the ordered one, each
//! block of a reply (its reasoning, a passage of text, a tool call, a
//! message written with `say`, a call's result, a file, or a block of a
//! kind apps don't draw) is announced by a `block` frame at its place
//! before any of its content, and every frame of content names the block's
//! message and `order`. A message begins at order 0 and its orders come one
//! by one. Which frames apply where is decided by the live assembly
//! ([`super::live`]); this file only reads the wire.
//!
//! A reply some runners (Pi) stream under an id they mint for it is renamed
//! by a `rekey` frame once it is stored ([`Frame::Rekey`]); which stored
//! message each such reply is, is kept by [`super::identity`].
//!
//! Only a watch that requested ordering gets a `ring`, the identity of the
//! chat's live view. Every notice and frame has a `seq`, which counts within that ring
//! alone. A watch follows the ring of the baseline that opened it, drops
//! frames it has already applied, drops a late notice of a ring it moved
//! on from, and starts over from a fresh baseline when a number is skipped
//! or frames come from a ring whose baseline it hasn't had ([`WatchSeq`]).
//! A numbered `windowExpired` is different: the notice itself marks the
//! missing content and the watch continues.
//!
//! An ordering-aware service also names its live view's `mode` beside its `ring`
//! ([`Mode`]): the ordered feed described above, or the plain feed of a
//! chat whose runner doesn't order its blocks. A ring keeps one mode for
//! its life, so a notice naming another mode for the ring followed starts
//! the watch over.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use serde::{Deserialize, Deserializer};
use serde_json::Value;

use super::{Part, ReplyMethod, RichUi};

/// One frame of a session's display stream.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Frame {
    /// A block of a reply announced at its place, before any of its
    /// content. Announcing the same place again changes what the block is,
    /// never where it stands.
    Block(Box<Announced>),
    /// More of a message's text, or of its reasoning. Without an `order` it
    /// comes from a reply the runner doesn't order, and places nothing.
    Text {
        message_id: String,
        order: Option<u64>,
        reasoning: bool,
        chunk: String,
        rich_ui: Option<RichUi>,
        reply_method: ReplyMethod,
    },
    /// Frames were lost or the reply started over: what the stream showed
    /// and the runner has not stored is gone, and blocks announced after
    /// this place the reply again from its start.
    Gap,
    /// The message is complete. The transcript watch delivers it separately,
    /// possibly later.
    End,
    /// A tool call starting, or ending. Only Occipital sends these, and only
    /// to a watch that asks with `acceptToolFrames`.
    Tool(Box<LiveCall>),
    /// More of a message the agent is writing with `say`, decoded from the
    /// call's arguments as the model writes them. Only Occipital sends
    /// these, and only to a watch that asks with `acceptMessageFrames`.
    Say {
        message_id: String,
        order: Option<u64>,
        call_id: String,
        call_key: Option<String>,
        chunk: String,
        rich_ui: Option<RichUi>,
        reply_method: ReplyMethod,
    },
    /// A `say` message stopped growing: frames of it were lost, so its text
    /// is a correct start that stays shown (`withdrawn` false); or no
    /// message was sent from it, so it goes (`withdrawn` true). It applies
    /// only where it names the block's message, place and call.
    SayEnded {
        message_id: Option<String>,
        order: Option<u64>,
        call_id: String,
        withdrawn: bool,
    },
    /// A reply streamed under `live_id`, an id its runner minted while
    /// writing it, is now stored as `message_id`. Every later frame about
    /// it names `message_id`, and the blocks the stream showed under
    /// `live_id` are the stored message's.
    Rekey { live_id: String, message_id: String },
    /// A frame this app does not know, or a frame without an `order`
    /// missing a member it needs.
    Other,
}

/// A block's announcement: which message it belongs to, its place there,
/// and what it is. A call's block names the call and, once known, its tool.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Announced {
    pub message_id: String,
    pub order: u64,
    pub kind: BlockKind,
    pub call_id: Option<String>,
    pub tool: Option<String>,
}

/// What a block of a reply is, as its announcement names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BlockKind {
    Text,
    Reasoning,
    /// A tool call.
    Tool,
    /// A message written with `say`.
    Message,
    /// A call's result, which belongs to the call's own row.
    ToolResult,
    /// A file the message carries.
    File,
    /// A kind this app doesn't know, and so doesn't draw.
    Other(String),
}

impl BlockKind {
    fn of(name: &str) -> Self {
        match name {
            "text" => Self::Text,
            "reasoning" => Self::Reasoning,
            "tool" => Self::Tool,
            "message" => Self::Message,
            "tool_result" => Self::ToolResult,
            "file" => Self::File,
            other => Self::Other(other.to_string()),
        }
    }
}

/// Where a tool call on the display stream stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phase {
    Running,
    Answered,
    /// It ended without an answer; the call's `unanswered` says why.
    Unanswered,
}

/// A tool call on the display stream, before the transcript holds the
/// message it belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveCall {
    pub message_id: String,
    /// Its block's place in the message; absent for a call of a reply the
    /// runner doesn't order, which only brings a stored call up to date.
    pub order: Option<u64>,
    /// The same id as the stored tool part that later replaces it.
    pub call_id: String,
    pub tool: String,
    /// The call's input as JSON text, cut as the stored part's arguments are.
    pub input: Option<String>,
    pub phase: Phase,
    pub started_at_ms: Option<u64>,
    pub finished_at_ms: Option<u64>,
    pub output_bytes: Option<u64>,
    pub is_error: bool,
    /// Why it ended without an answer, as the runner says; an open set.
    pub unanswered: Option<String>,
    /// The key the stored tool part for this call carries too, when the
    /// frame gives one.
    pub call_key: Option<String>,
    /// The pin of the view the call's runner named for it, the same one
    /// the stored tool part carries: by it the call's tool card is found
    /// while the call still runs. A host that doesn't name its calls sends
    /// none.
    pub schema_pin: Option<String>,
    /// How long it had run when the frame was built, on the computer
    /// running it: `asOfMs - startedAtMs`.
    pub ran_ms: Option<u64>,
    /// When this app received the frame, by its own clock.
    pub received: Option<Instant>,
}

/// A frame's `order`: absent (or null) for content of a reply the runner
/// doesn't order, an error when it is there but no whole number.
fn order_of(value: &Value) -> Result<Option<u64>, String> {
    match value.get("order") {
        None | Some(Value::Null) => Ok(None),
        Some(order) => order
            .as_u64()
            .map(Some)
            .ok_or_else(|| format!("an order this app cannot read: {order}")),
    }
}

impl LiveCall {
    /// The call a tool frame's members describe, or `None` when one it
    /// needs is missing. A tool frame in a baseline's `tools` carries no
    /// `kind`, so it isn't looked at.
    pub(super) fn of(value: &Value) -> Option<Self> {
        let text = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_string);
        let number = |key: &str| value.get(key).and_then(Value::as_u64);
        let phase = match value.get("phase").and_then(Value::as_str)? {
            "running" => Phase::Running,
            "answered" => Phase::Answered,
            "unanswered" => Phase::Unanswered,
            _ => return None,
        };
        let started_at_ms = number("startedAtMs");
        Some(LiveCall {
            message_id: text("messageID")?,
            order: order_of(value).ok()?,
            call_id: text("callId")?,
            tool: text("tool")?,
            input: value.get("input").map(Value::to_string),
            phase,
            started_at_ms,
            finished_at_ms: number("finishedAtMs"),
            output_bytes: number("outputBytes"),
            is_error: value
                .get("isError")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            unanswered: text("unanswered"),
            call_key: text("callKey"),
            schema_pin: text("schemaPin"),
            ran_ms: number("asOfMs")
                .zip(started_at_ms)
                .and_then(|(as_of, started)| as_of.checked_sub(started)),
            received: None,
        })
    }

    /// Whether `part` is this call as its host stored it: the stored tool
    /// part with the call's key when both carry one, and with the call's id
    /// otherwise. A runner that names its calls gives the key on both, and
    /// the key holds across messages. A frame may leave it out, and a call
    /// recorded before its runner gave keys has none, so those are told by
    /// the id the model gave the call. Without that, a call with no key
    /// drew twice while its step stood in for the stored copy: once from
    /// the copy and once from the stream.
    pub fn stored_as(&self, part: &Part) -> bool {
        let Part::Tool {
            call_key, call_id, ..
        } = part
        else {
            return false;
        };
        match (&self.call_key, call_key) {
            (Some(shown), Some(stored)) => shown == stored,
            _ => call_id.as_deref() == Some(self.call_id.as_str()),
        }
    }

    /// Whether the call has ended: answered, or ended without an answer.
    pub fn ended(&self) -> bool {
        self.phase != Phase::Running
    }

    /// How long a running call has run at `now`: what it had run when the
    /// frame was built, plus the time since this app received it, so this
    /// app's clock is never compared with the computer's. None when the
    /// runner recorded no start.
    pub fn running_for(&self, now: Instant) -> Option<Duration> {
        let since = self
            .received
            .map_or(Duration::ZERO, |at| now.saturating_duration_since(at));
        Some(Duration::from_millis(self.ran_ms?) + since)
    }
}

impl<'de> Deserialize<'de> for Frame {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(d)?;
        Frame::of(&value).map_err(serde::de::Error::custom)
    }
}

impl Frame {
    /// The frame `value` describes. Content that names an `order` but
    /// can't be read is an error, since where it stands is then unknown;
    /// anything else this app can't read is [`Frame::Other`].
    fn of(value: &Value) -> Result<Self, String> {
        let text = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_string);
        let rich_ui = || {
            value
                .get("richUi")
                .cloned()
                .and_then(|v| serde_json::from_value(v).ok())
        };
        let order = order_of(value)?;
        // Ordered content missing a member can't be placed, so it fails the
        // notice; the same frame of an unordered reply is just not shown.
        let unplaced = |what: &str| match order {
            Some(_) => Err(format!("an ordered {what} frame missing a member")),
            None => Ok(Frame::Other),
        };
        Ok(match value.get("kind").and_then(Value::as_str) {
            Some("block") => {
                let kind = value.get("blockKind").and_then(Value::as_str);
                match (text("messageID"), order, kind) {
                    (Some(message_id), Some(order), Some(kind)) => {
                        Frame::Block(Box::new(Announced {
                            message_id,
                            order,
                            kind: BlockKind::of(kind),
                            call_id: text("callId"),
                            tool: text("tool"),
                        }))
                    }
                    _ => return Err("a block frame missing its message, order or kind".into()),
                }
            }
            Some("display") if text("partType").as_deref() == Some("message") => {
                match (text("messageID"), text("callId"), text("chunk")) {
                    (Some(message_id), Some(call_id), Some(chunk)) => Frame::Say {
                        message_id,
                        order,
                        call_id,
                        call_key: text("callKey"),
                        chunk,
                        rich_ui: rich_ui(),
                        reply_method: reply_method(value),
                    },
                    _ => return unplaced("message"),
                }
            }
            Some("message") => {
                let set = |key: &str| value.get(key).and_then(Value::as_bool) == Some(true);
                match (text("callId"), set("frozen"), set("withdrawn")) {
                    (Some(call_id), frozen, withdrawn) if frozen || withdrawn => Frame::SayEnded {
                        message_id: text("messageID"),
                        order,
                        call_id,
                        withdrawn,
                    },
                    // A state this app doesn't know changes nothing.
                    (Some(_), _, _) => Frame::Other,
                    (None, _, _) => return unplaced("message state"),
                }
            }
            Some("display") => match (text("messageID"), text("chunk")) {
                (Some(message_id), Some(chunk)) => Frame::Text {
                    message_id,
                    order,
                    reasoning: text("partType").as_deref() == Some("reasoning"),
                    chunk,
                    rich_ui: rich_ui(),
                    reply_method: reply_method(value),
                },
                _ => return unplaced("text"),
            },
            // A rename that can't be read would leave the reply's later
            // frames, which name the stored id, apart from the blocks shown
            // under the live one, so it fails the notice.
            Some("rekey") => match (text("liveID"), text("messageID")) {
                (Some(live_id), Some(message_id))
                    if !live_id.is_empty() && !message_id.is_empty() =>
                {
                    Frame::Rekey {
                        live_id,
                        message_id,
                    }
                }
                _ => return Err("a rekey frame missing its live or stored id".into()),
            },
            Some("display_gap") => Frame::Gap,
            Some("display_end") => Frame::End,
            Some("tool") => match LiveCall::of(value) {
                Some(call) => Frame::Tool(Box::new(call)),
                None => return unplaced("tool"),
            },
            _ => Frame::Other,
        })
    }
}

/// How a live view shows the replies being written, as each notice and
/// read names it beside its `ring`. A ring keeps one mode for its life: a
/// chat whose mode changes gets a new ring.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// `"ordered"`: each block of a reply is announced at its place and its
    /// content names that place.
    Ordered,
    /// `"plain"`: the chat's runner doesn't order its blocks, so its words,
    /// calls and `say` messages stream with no announcements and no places.
    Plain,
}

impl<'de> Deserialize<'de> for Mode {
    /// A mode named but null, or one this app doesn't know, can't be read:
    /// guessing ordered or plain would show the reply wrongly.
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        match Value::deserialize(d)? {
            Value::String(mode) if mode == "ordered" => Ok(Mode::Ordered),
            Value::String(mode) if mode == "plain" => Ok(Mode::Plain),
            // What the mode said isn't repeated: it may be anything at all.
            _ => Err(serde::de::Error::custom(
                "a live view mode this app cannot read",
            )),
        }
    }
}

/// A `session.display_watch` notice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Display {
    /// Where the stream stands when a watch opens: authoritative over
    /// everything the stream showed before it. Boxed, since it is far larger
    /// than a notice of frames.
    Baseline(Box<Baseline>),
    /// The frames after the previous notice, in order.
    Frames(Batch),
    /// A frame or the opening snapshot was too large. Chat Views continues
    /// on the same watch after this sequence number.
    Expired(Expiry),
}

/// A numbered `windowExpired` notice: the watch's number for it, and the
/// ring that number counts in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Expiry {
    pub seq: u64,
    pub ring: Option<String>,
    pub mode: Mode,
    /// It opened the watch's view, standing for a baseline too large to
    /// send, rather than marking a frame lost within the view. Only the
    /// watch can tell ([`WatchSeq::admit`]); as read, it is false.
    pub opens: bool,
}

/// A baseline notice: its frame (a gap, or the end of a reply), each block
/// of the reply still being written with its content so far, and running
/// calls of a reply the runner doesn't order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Baseline {
    pub seq: Option<u64>,
    /// The live view the baseline opens, which its `seq` counts in.
    pub ring: Option<String>,
    pub mode: Mode,
    /// Its frame: a gap, the end of a reply, or on the plain feed the words
    /// of the reply being written from their start.
    pub frame: Frame,
    pub blocks: Vec<BaselineBlock>,
    /// Calls listed in `tools`, which name no `order`: on the ordered feed
    /// they can only bring a stored call up to date.
    pub calls: Vec<LiveCall>,
    /// The `say` messages listed in `messages`, each as its text so far
    /// and, when frames of it were lost, that it won't grow. Only the plain
    /// feed shows them; the ordered feed gives a `say` message as a block.
    pub says: Vec<Frame>,
}

/// One block of a baseline: its announcement and what it holds so far.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BaselineBlock {
    pub block: Announced,
    /// Its text from its start, for text, reasoning and `say` blocks.
    pub text: Option<String>,
    /// A `say` message that won't grow: frames of it were lost.
    pub frozen: bool,
    pub call_key: Option<String>,
    pub rich_ui: Option<RichUi>,
    pub reply_method: ReplyMethod,
    /// The call running in a tool block.
    pub call: Option<LiveCall>,
}

/// A notice of frames: the watch's number for the notice and each frame's,
/// and the ring those numbers count in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Batch {
    pub seq: Option<u64>,
    pub ring: Option<String>,
    pub mode: Mode,
    pub frames: Vec<Sequenced>,
}

/// One frame and the watch's number for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sequenced {
    pub seq: Option<u64>,
    pub frame: Frame,
}

impl Display {
    /// Frames with no numbers, as a test or a sample builds them.
    pub fn frames(frames: Vec<Frame>) -> Self {
        Display::Frames(Batch {
            seq: None,
            ring: None,
            mode: Mode::Ordered,
            frames: frames
                .into_iter()
                .map(|frame| Sequenced { seq: None, frame })
                .collect(),
        })
    }

    /// A baseline of `frame` alone, with no blocks.
    pub fn baseline(frame: Frame) -> Self {
        Display::Baseline(Box::new(Baseline {
            seq: None,
            ring: None,
            mode: Mode::Ordered,
            frame,
            blocks: Vec::new(),
            calls: Vec::new(),
            says: Vec::new(),
        }))
    }

    /// A numbered `windowExpired` with no ring, as a test builds one.
    pub fn expired(seq: u64) -> Self {
        Display::Expired(Expiry {
            seq,
            ring: None,
            mode: Mode::Ordered,
            opens: false,
        })
    }

    /// The ring the notice's numbers count in.
    pub fn ring(&self) -> Option<&str> {
        match self {
            Display::Baseline(baseline) => baseline.ring.as_deref(),
            Display::Frames(batch) => batch.ring.as_deref(),
            Display::Expired(expiry) => expiry.ring.as_deref(),
        }
    }

    /// The mode of the live view the notice belongs to.
    pub fn mode(&self) -> Mode {
        match self {
            Display::Baseline(baseline) => baseline.mode,
            Display::Frames(batch) => batch.mode,
            Display::Expired(expiry) => expiry.mode,
        }
    }

    /// Whether the notice ends a reply: a message's text is complete.
    pub fn ends_a_reply(&self) -> bool {
        match self {
            Display::Baseline(baseline) => baseline.frame == Frame::End,
            Display::Frames(batch) => batch.frames.iter().any(|one| one.frame == Frame::End),
            Display::Expired(_) => false,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawDisplay {
    seq: Option<u64>,
    ring: Option<String>,
    /// Only omission falls back to the request. An explicit null is invalid.
    #[serde(default, deserialize_with = "declared_mode")]
    mode: Option<Mode>,
    frame: Option<Frame>,
    frames: Option<Vec<RawSeqFrame>>,
    /// With a baseline on the ordered feed, the blocks of the reply being
    /// written.
    blocks: Option<Vec<Value>>,
    /// With a baseline, calls still running; on the ordered feed only those
    /// of a reply the runner doesn't order.
    tools: Option<Vec<Value>>,
    /// With a baseline, the `say` messages being written.
    messages: Option<Vec<Value>>,
    window_expired: Option<Value>,
}

#[derive(Deserialize)]
struct RawSeqFrame {
    seq: Option<u64>,
    frame: Frame,
}

fn declared_mode<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Mode>, D::Error> {
    Mode::deserialize(d).map(Some)
}

/// Decode an ordered recording, including recordings from before explicit
/// modes. A live subscription uses [`WatchSeq::receive`] instead.
pub fn display(body: &[u8]) -> Result<Display, String> {
    decode(body, Mode::Ordered)
}

/// `unnamed` is the mode of a notice that names none.
fn decode(body: &[u8], unnamed: Mode) -> Result<Display, String> {
    let raw: RawDisplay = serde_json::from_slice(body)
        .map_err(|error| format!("a display notice this app cannot read: {error}"))?;
    let mode = raw.mode.unwrap_or(unnamed);
    if mode == Mode::Plain && places_anything(&raw) {
        return Err(
            "a plain display notice that places its content, as only an ordered one does".into(),
        );
    }
    match (raw.frame, raw.frames, raw.window_expired) {
        (None, None, Some(_)) => raw
            .seq
            .map(|seq| {
                Display::Expired(Expiry {
                    seq,
                    ring: raw.ring,
                    mode,
                    opens: false,
                })
            })
            .ok_or_else(|| "an expired display window without a sequence number".into()),
        (Some(frame), None, None) => Ok(Display::Baseline(Box::new(Baseline {
            seq: raw.seq,
            ring: raw.ring,
            mode,
            frame,
            blocks: raw
                .blocks
                .unwrap_or_default()
                .iter()
                .map(baseline_block)
                .collect::<Result<_, _>>()?,
            calls: raw
                .tools
                .unwrap_or_default()
                .iter()
                .filter_map(LiveCall::of)
                .filter(|call| call.order.is_none())
                .collect(),
            says: raw
                .messages
                .unwrap_or_default()
                .iter()
                .flat_map(baseline_say)
                .collect(),
        }))),
        (None, Some(frames), None) => Ok(Display::Frames(Batch {
            seq: raw.seq,
            ring: raw.ring,
            mode,
            frames: frames
                .into_iter()
                .map(|one| Sequenced {
                    seq: one.seq,
                    frame: one.frame,
                })
                .collect(),
        })),
        _ => Err("a display notice with neither a baseline nor frames".into()),
    }
}

/// Whether a notice places anything: a block announced or a reply renamed,
/// content, a call or a `say` message naming its `order`, or a baseline
/// listing blocks. Only the ordered feed does.
fn places_anything(raw: &RawDisplay) -> bool {
    let placed = |frame: &Frame| match frame {
        Frame::Block(_) | Frame::Rekey { .. } => true,
        Frame::Text { order, .. } | Frame::Say { order, .. } | Frame::SayEnded { order, .. } => {
            order.is_some()
        }
        Frame::Tool(call) => call.order.is_some(),
        Frame::Gap | Frame::End | Frame::Other => false,
    };
    let ordered = |entry: &Value| entry.get("order").is_some_and(|order| !order.is_null());
    raw.frame.as_ref().is_some_and(placed)
        || raw.frames.iter().flatten().any(|one| placed(&one.frame))
        || raw.blocks.as_ref().is_some_and(|blocks| !blocks.is_empty())
        || raw.tools.iter().chain(&raw.messages).flatten().any(ordered)
}

/// One entry of a baseline's `blocks`. An entry that can't be placed fails
/// the baseline, as a frame of ordered content does.
fn baseline_block(value: &Value) -> Result<BaselineBlock, String> {
    let text = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_string);
    let kind = value.get("blockKind").and_then(Value::as_str);
    let (Some(message_id), Some(order), Some(kind)) = (text("messageID"), order_of(value)?, kind)
    else {
        return Err("a baseline block missing its message, order or kind".into());
    };
    // A running call nests the call's own frame, which may leave out what
    // the block already names.
    let call = match value.get("call") {
        None | Some(Value::Null) => None,
        Some(call) => {
            let mut call = call.clone();
            if let Some(fields) = call.as_object_mut() {
                for (key, member) in [
                    ("messageID", Some(&message_id)),
                    ("callId", text("callId").as_ref()),
                    ("tool", text("tool").as_ref()),
                ] {
                    if let Some(member) = member
                        && !fields.contains_key(key)
                    {
                        fields.insert(key.into(), Value::String(member.clone()));
                    }
                }
                fields.insert("order".into(), Value::from(order));
            }
            Some(LiveCall::of(&call).ok_or("a baseline call this app cannot read")?)
        }
    };
    Ok(BaselineBlock {
        block: Announced {
            message_id,
            order,
            kind: BlockKind::of(kind),
            call_id: text("callId"),
            tool: text("tool"),
        },
        text: text("text"),
        frozen: value.get("frozen").and_then(Value::as_bool) == Some(true),
        call_key: text("callKey"),
        rich_ui: value
            .get("richUi")
            .cloned()
            .and_then(|v| serde_json::from_value(v).ok()),
        reply_method: reply_method(value),
        call,
    })
}

/// The frames one entry of a baseline's `messages` stands for: the `say`
/// message's text from its start, then, when frames of it were lost, that
/// it won't grow. An entry missing a member it needs stands for nothing.
fn baseline_say(value: &Value) -> Vec<Frame> {
    let text = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_string);
    let (Some(message_id), Some(call_id), Some(chunk)) =
        (text("messageID"), text("callId"), text("text"))
    else {
        return Vec::new();
    };
    let frozen = value.get("frozen").and_then(Value::as_bool) == Some(true);
    let ended = frozen.then(|| Frame::SayEnded {
        message_id: Some(message_id.clone()),
        order: None,
        call_id: call_id.clone(),
        withdrawn: false,
    });
    std::iter::once(Frame::Say {
        message_id,
        order: None,
        call_id,
        call_key: text("callKey"),
        chunk,
        rich_ui: value
            .get("richUi")
            .cloned()
            .and_then(|v| serde_json::from_value(v).ok()),
        reply_method: reply_method(value),
    })
    .chain(ended)
    .collect()
}

fn reply_method(value: &Value) -> ReplyMethod {
    ReplyMethod::from_wire(value.get("replyMethod").and_then(Value::as_str))
}

/// What the display stream is asked for: running tool calls
/// (`acceptToolFrames`), the words of a `say` message as the model writes
/// them (`acceptMessageFrames`) and, while [`super::ordered_feed`] is on, the
/// ordered feed (`acceptOrderedFrames`). An Occipital that doesn't know a
/// member refuses the whole watch, so each is asked for only once every
/// Occipital the app reaches serves it.
pub fn display_params(harness: &str, session: &str) -> Value {
    let mut params = serde_json::json!({
        "acceptMessageFrames": true,
        "acceptToolFrames": true,
        "harness": harness,
        "session": session,
    });
    if super::ordered_feed() {
        params["acceptOrderedFrames"] = true.into();
    }
    params
}

/// One display watch's place in its stream. Chat Views numbers frames within
/// a ring, the identity of the chat's live view, so a number means nothing
/// in another ring. The watch follows the ring of the baseline that opened
/// it, or of a numbered `windowExpired` that stood in for a baseline too
/// large to send, and moves to another ring only with that ring's own
/// baseline. A watch reopened starts a new one: numbers are never compared
/// across watches. The view keeps the mode its opening named: a notice of
/// the same ring naming another can't be read in either mode, so the watch
/// starts over rather than read the ring anew.
#[derive(Debug, Default)]
pub struct WatchSeq {
    /// The view followed, once a baseline opened one.
    view: Option<View>,
    /// The rings this watch moved on from, oldest first: a notice still
    /// arriving from one is late, and none of it applies.
    left: VecDeque<Option<String>>,
}

/// The live view a watch follows: its ring, its mode, and the number of the
/// last notice or frame applied from it.
#[derive(Debug)]
struct View {
    ring: Option<String>,
    mode: Mode,
    last: Option<u64>,
}

/// How many rings a watch remembers having left. Chat Views replaces a
/// chat's live view when its runner restarts, rarely more than once while a
/// watch is open, so a few cover every late notice.
const RINGS_LEFT: usize = 8;

/// What a watch applies of a notice ([`WatchSeq::admit`]).
#[derive(Debug, PartialEq, Eq)]
pub struct Admitted {
    /// What to apply: the notice without frames already applied, and
    /// without anything after a lost frame. None when nothing is left.
    pub notice: Option<Display>,
    /// Frames were lost, so what follows is uncertain: the watch starts
    /// over from a fresh baseline.
    pub recover: bool,
}

impl WatchSeq {
    /// Decode and sequence one bare notice from the app's display watch.
    /// Chat Views names the mode wherever it serves the ordered feed, so a
    /// notice without one is plain, whatever the app asked for.
    pub fn receive(&mut self, body: &[u8]) -> Result<Admitted, String> {
        Ok(self.admit(decode(body, Mode::Plain)?))
    }

    /// `notice`, as far as this watch can apply it.
    ///
    /// A baseline is authoritative: it opens its ring's view and sets the
    /// place, unless it is one already applied, delivered again. A notice
    /// from a ring the watch moved on from is late and left out whole.
    /// Frames before any baseline, or from a ring whose baseline the watch
    /// hasn't had, can't be placed, so the watch starts over. Within the
    /// view, a frame numbered at or before the last applied is a repeat and
    /// is left out; a frame past the next number, or one with no number,
    /// means frames were lost, and nothing from it on is applied. A notice
    /// of the ring followed that names another mode than its opening did
    /// contradicts it, so none of it applies and the watch starts over.
    pub fn admit(&mut self, notice: Display) -> Admitted {
        let skip = Admitted {
            notice: None,
            recover: false,
        };
        let ring = notice.ring().map(str::to_owned);
        let mode = notice.mode();
        let followed = self.view.as_ref().is_some_and(|view| view.ring == ring);
        if !followed && self.left.contains(&ring) {
            return skip;
        }
        if followed && self.view.as_ref().is_some_and(|view| view.mode != mode) {
            return Admitted {
                notice: None,
                recover: true,
            };
        }
        match notice {
            Display::Baseline(baseline) => {
                let repeat = self.view.as_ref().is_some_and(|view| {
                    followed
                        && matches!((view.last, baseline.seq), (Some(last), Some(seq)) if seq <= last)
                });
                if repeat {
                    return skip;
                }
                self.open(ring, baseline.seq, mode);
                Admitted {
                    notice: Some(Display::Baseline(baseline)),
                    recover: false,
                }
            }
            Display::Frames(batch) => {
                let Some(view) = self.view.as_mut().filter(|_| followed) else {
                    return Admitted {
                        notice: None,
                        recover: true,
                    };
                };
                let mut kept = Vec::new();
                let mut recover = false;
                for one in batch.frames {
                    let Some(seq) = one.seq else {
                        recover = true;
                        break;
                    };
                    match view.last {
                        Some(last) if seq <= last => continue,
                        Some(last) if last.checked_add(1) != Some(seq) => {
                            recover = true;
                            break;
                        }
                        _ => {
                            view.last = Some(seq);
                            kept.push(one);
                        }
                    }
                }
                Admitted {
                    notice: (!kept.is_empty()).then_some(Display::Frames(Batch {
                        seq: batch.seq,
                        ring: batch.ring,
                        mode: batch.mode,
                        frames: kept,
                    })),
                    recover,
                }
            }
            Display::Expired(mut expiry) => {
                match self.view.as_mut().filter(|_| followed) {
                    Some(view) if view.last.is_some_and(|last| expiry.seq <= last) => {
                        return skip;
                    }
                    Some(view) => view.last = Some(expiry.seq),
                    // A baseline too large to send opens its view all the
                    // same: the watch reads on after it.
                    None => {
                        self.open(ring, Some(expiry.seq), mode);
                        expiry.opens = true;
                    }
                }
                Admitted {
                    notice: Some(Display::Expired(expiry)),
                    recover: false,
                }
            }
        }
    }

    /// Follows the view of `ring`, in `mode`, from `seq` on, leaving the one
    /// followed before when it is another ring.
    fn open(&mut self, ring: Option<String>, seq: Option<u64>, mode: Mode) {
        if let Some(view) = self.view.take()
            && view.ring != ring
        {
            self.left.push_back(view.ring);
            if self.left.len() > RINGS_LEFT {
                self.left.pop_front();
            }
        }
        self.view = Some(View {
            ring,
            mode,
            last: seq,
        });
    }
}
