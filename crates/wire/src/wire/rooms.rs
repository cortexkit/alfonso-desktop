//! The rooms the person can see, from Prefrontal's `rooms.list_for_user`,
//! followed by its snapshot watch `rooms.watch_for_user` (see
//! [`super::snapshot`]).
//!
//! Each row carries the person's read state as Prefrontal keeps it: how many
//! events wait unread and how many of them name the person. The app moves
//! that read position with `rooms.mark_read` when the person has the room's
//! newest event in front of them. A Prefrontal that sends no counts leaves the
//! app to its own record of what it has shown.

use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::Value;
use subc_client_rs::{CallError, SubcConsumer};

use alfonso_chat::words::Machine;

use super::outbox::SendState;
use super::snapshot::{Keyed, Snapshot, Source, Update};
pub use super::unsent::Wait;
use super::unsent::{MARK_AFTER, resend_wait};
use super::{Op, call_options, decode, describe_core, request};

/// Additional reply fields for rooms shared between computers.
pub mod shared;
pub mod shared_live;
pub use shared_live::*;

/// One room as the list shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Room {
    pub id: String,
    /// Its id when it has no title.
    pub title: String,
    /// "channel" or "meeting"; open, so a new word arrives as it is.
    pub mode: String,
    /// Such as "active", "convened" or "adjourned"; open in the same way.
    pub state: String,
    /// Absent when Prefrontal does not give a count, which is not a count
    /// of zero.
    pub member_count: Option<u64>,
    /// Whether the person may post and signal here now.
    pub can_post: bool,
    /// The sequence of the room's newest event.
    pub head_seq: u64,
    /// When the room last changed, when Prefrontal says.
    pub updated_at: Option<i64>,
    /// Events the person has not read yet, `@all` posts included; absent
    /// when Prefrontal keeps no count, which is not a count of zero.
    pub unread: Option<u64>,
    /// How many of those name the person; `@all` alone does not.
    pub mentions: Option<u64>,
    /// Damage in this computer's copy, if Prefrontal reported it.
    pub hub_fault: Option<shared::HubFault>,
}

impl Keyed for Room {
    fn key(&self) -> &str {
        &self.id
    }
}

/// The rooms by id.
pub type Rooms = Snapshot<Room>;

/// One row of the list, or a line saying why this app cannot read it.
pub fn row(value: Value) -> Result<Room, String> {
    let room = value.get("room").ok_or("a room row without its room")?;
    let text = |from: &Value, key: &str| from.get(key).and_then(Value::as_str).map(str::to_string);
    let id = text(room, "roomId").ok_or("a room without an id")?;
    let field = |key: &str| text(room, key).ok_or_else(|| format!("room {id} has no {key}"));
    Ok(Room {
        title: text(room, "title").unwrap_or_else(|| id.clone()),
        mode: field("mode")?,
        state: field("state")?,
        member_count: value.get("memberCount").and_then(Value::as_u64),
        can_post: value
            .get("canPost")
            .and_then(Value::as_bool)
            .ok_or_else(|| format!("room {id} has no canPost"))?,
        head_seq: value
            .get("headSeq")
            .and_then(Value::as_u64)
            .ok_or_else(|| format!("room {id} has no headSeq"))?,
        updated_at: room.get("updatedAt").and_then(Value::as_i64),
        unread: value.get("unreadCount").and_then(Value::as_u64),
        mentions: value.get("mentionCount").and_then(Value::as_u64),
        hub_fault: shared::list_row_fault(&value)?,
        id,
    })
}

/// A full read's reply body: an envelope with the room rows.
fn full(bytes: &[u8]) -> Result<Update<Room>, String> {
    let mut body: Value =
        decode(bytes).map_err(|error| format!("a reply this app cannot read: {error}"))?;
    let Some(Value::Array(rows)) = body.get_mut("rooms").map(Value::take) else {
        return Err("a room list without its rooms".into());
    };
    let mut rooms = Vec::new();
    for value in rows {
        match row(value) {
            Ok(room) => rooms.push(room),
            Err(line) => log_line!("rooms: skipped {line}"),
        }
    }
    log_line!("rooms: {}", rooms.len());
    // The list carries no point in Prefrontal's feed, so the watch's next
    // notice decides each row it names.
    Ok(Update::All {
        rows: rooms,
        at: None,
    })
}

/// Prefrontal's watch of the rooms the person can see, for
/// [`super::snapshot::follow`].
pub fn source() -> Source<Room> {
    Source {
        label: "rooms",
        what: "the rooms",
        watch: Op::CoreRoomsWatch,
        read: Op::CoreRoomsList,
        full,
        row,
        key: "roomId",
    }
}

impl Snapshot<Room> {
    /// Takes the unread and mention counts Prefrontal answered a read
    /// mark with. Returns whether a listed room's counts changed.
    pub fn set_counts(&mut self, room: &str, unread: u64, mentions: u64) -> bool {
        let Some(row) = self.rows.get_mut(room) else {
            return false;
        };
        if (row.unread, row.mentions) == (Some(unread), Some(mentions)) {
            return false;
        }
        row.unread = Some(unread);
        row.mentions = Some(mentions);
        true
    }
}

/* ----------------------------------------------------------- one room */

/// Who did something in a room: a member's identity there.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Deserialize)]
pub struct Identity {
    pub harness: String,
    #[serde(rename = "sessionId")]
    pub session: String,
}

/// A room event keeps its original session even after the member moves.
/// Keep the stable agent id and the name at the time of the event separate
/// from the session address used to check which members have entered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EventMember {
    pub identity: Identity,
    pub agent: Option<String>,
    pub label: Option<String>,
}

impl From<Identity> for EventMember {
    fn from(identity: Identity) -> Self {
        Self {
            identity,
            agent: None,
            label: None,
        }
    }
}

/// A member of a room.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    pub identity: Identity,
    pub name: String,
    /// The registry agent the member is, when Prefrontal says.
    pub agent: Option<String>,
    /// "chair" or "member"; open.
    pub role: String,
    /// Whether the member is in the room now.
    pub entered: bool,
}

/// The person's words, checked by Prefrontal and frozen into a post when
/// it was sent.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum VerifiedWords {
    Ask {
        ask_id: String,
        question: String,
        options: Vec<VerifiedOption>,
        answer: String,
        answered_at: i64,
        /// Older answers did not record the device they came from.
        #[serde(default)]
        channel: Option<AnswerChannel>,
    },
    AskClarification {
        ask_id: String,
        question: String,
        text: String,
        clarified_at: i64,
        /// Prefrontal does not currently record where a clarification
        /// came from.
        #[serde(default)]
        channel: Option<AnswerChannel>,
    },
    UserMessage {
        message_id: String,
        part_index: u64,
        text: String,
    },
}

/// An option as it was offered with the question.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct VerifiedOption {
    pub label: String,
    /// An option need not have supporting text.
    #[serde(default)]
    pub description: Option<String>,
    /// Prefrontal omits the flag when no recommendation was recorded.
    #[serde(default)]
    pub recommended: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnswerChannel {
    Phone,
    DesktopApp,
    Apps,
}

/// What happened in a room.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Happening {
    Post {
        text: String,
        reply_to: Option<u64>,
        /// The poster asked to wake every member at once.
        urgent: bool,
        verified_words: Vec<VerifiedWords>,
    },
    Entered,
    Joined,
    /// Someone was invited, when Prefrontal names them.
    Invited(Option<EventMember>),
    /// Someone left, with Prefrontal's reason when it gives one.
    Left(Option<String>),
    /// A reaction such as agreement (`ACK_AGREE`), with the note it
    /// carried. `target` is the post it answers, when the person who gave it
    /// named one (Prefrontal's `targetSeq`). A reaction from an older
    /// computer, or from before reactions named posts, has none: it answers
    /// the room, whatever beat Prefrontal filed it under.
    Signal {
        kind: String,
        target: Option<u64>,
        note: Option<String>,
    },
    /// A kind of event this app does not show in words.
    Other(String),
}

/// One event in a room.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomEvent {
    pub seq: u64,
    /// Present when Prefrontal echoes the request's deduplication key.
    pub send_id: Option<String>,
    /// When it happened, when Prefrontal says.
    pub at: Option<i64>,
    pub author: Option<EventMember>,
    /// The computer the author was on when it wrote this. Absent where that
    /// isn't known, and on the person's own posts.
    pub written_on: Option<Machine>,
    pub what: Happening,
    /// For a post mentioning the person, where Prefrontal sent it: absent on
    /// any other event.
    pub deliver: Option<super::delivery::Deliver>,
}

/// What the app has read of one room.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomRead {
    /// Oldest first.
    pub events: Vec<RoomEvent>,
    pub members: Vec<Member>,
    /// Whether the person may post here now.
    pub can_post: bool,
    /// The sequence the read covers up to.
    pub served: u64,
}

impl RoomRead {
    /// Whether the room's first event is held, so there is nothing older to
    /// read.
    pub fn has_start(&self) -> bool {
        self.events.first().is_none_or(|event| event.seq <= 1)
    }

    /// Adds `events` in sequence order, keeping each event once.
    fn merge(&mut self, events: Vec<RoomEvent>) {
        for event in events {
            if let Err(at) = self
                .events
                .binary_search_by_key(&event.seq, |held| held.seq)
            {
                self.events.insert(at, event);
            }
        }
    }

    /// Puts the events of an earlier window before those held.
    fn prepend(&mut self, earlier: RoomRead) {
        self.merge(earlier.events);
    }

    /// Adds what a later read says, and takes its members and permission.
    fn extend(&mut self, later: RoomRead) {
        self.merge(later.events);
        self.members = later.members;
        self.can_post = later.can_post;
        self.served = self.served.max(later.served);
    }
}

/// Read citations independently: a bad citation must not hide the post or its
/// other citations. An ordinary post has no list at all.
fn verified_words(body: Option<&Value>, seq: u64) -> Vec<VerifiedWords> {
    let Some(value) = body.and_then(|body| body.get("verifiedWords")) else {
        return Vec::new();
    };
    let Some(entries) = value.as_array() else {
        log_line!("rooms: skipped verified words in post {seq}: not a list");
        return Vec::new();
    };
    entries
        .iter()
        .filter_map(|entry| match serde_json::from_value(entry.clone()) {
            Ok(words) => Some(words),
            Err(error) => {
                log_line!("rooms: skipped verified words in post {seq}: {error}");
                None
            }
        })
        .collect()
}

/// One event, or a line saying why this app cannot read it.
fn event(value: &Value) -> Result<RoomEvent, String> {
    let seq = value
        .get("seq")
        .and_then(Value::as_u64)
        .ok_or("a room event without a sequence")?;
    let body = value.get("body");
    let text = |key: &str| {
        body.and_then(|b| b.get(key))
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    let who = |participant: Option<&Value>, label: &str| {
        let participant = participant?;
        let nonempty = |v: &Value| {
            v.as_str()
                .filter(|s| !s.trim().is_empty())
                .map(str::to_owned)
        };
        Some(EventMember {
            identity: serde_json::from_value(participant.clone()).ok()?,
            agent: participant.get("agentId").and_then(nonempty),
            label: value.get(label).and_then(nonempty),
        })
    };
    let kind = value
        .get("kind")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("room event {seq} has no kind"))?;
    let what = match kind {
        "post" => Happening::Post {
            text: text("text").ok_or_else(|| format!("post {seq} has no text"))?,
            reply_to: body
                .and_then(|b| b.get("replyToSeq"))
                .and_then(Value::as_u64),
            urgent: body
                .and_then(|b| b.get("urgent"))
                .and_then(Value::as_bool)
                .unwrap_or(false),
            verified_words: verified_words(body, seq),
        },
        "enter" => Happening::Entered,
        "joined" => Happening::Joined,
        "invite" => Happening::Invited(who(body.and_then(|b| b.get("target")), "targetLabel")),
        "leave" => Happening::Left(text("reason")),
        "signal" => Happening::Signal {
            kind: text("kind").ok_or_else(|| format!("signal {seq} has no kind"))?,
            // Prefrontal writes the post on the event and in its body alike.
            target: value
                .get("targetSeq")
                .or_else(|| body.and_then(|b| b.get("targetSeq")))
                .and_then(Value::as_u64)
                .filter(|&seq| seq > 0),
            note: text("note").filter(|note| !note.is_empty()),
        },
        other => Happening::Other(other.to_string()),
    };
    Ok(RoomEvent {
        seq,
        send_id: text("sendId"),
        at: value.get("createdAt").and_then(Value::as_i64),
        author: who(value.get("author"), "authorLabel"),
        written_on: value
            .get("author")
            .and_then(|author| author.get("computer"))
            .and_then(machine),
        what,
        deliver: value
            .get("deliver")
            .and_then(Value::as_str)
            .and_then(super::delivery::Deliver::of),
    })
}

/// The computer beside a post's author. One without an id says nothing.
fn machine(value: &Value) -> Option<Machine> {
    let text = |key| value.get(key).and_then(Value::as_str);
    let id = text("id").filter(|id| !id.is_empty())?;
    Some(Machine {
        id: id.to_owned(),
        name: text("name").map(str::to_owned),
    })
}

/// The members a room snapshot lists, each marked entered when the snapshot
/// says it is in the room, with a line in `unreadable` for each member this
/// app cannot read.
///
/// A member can come without a display name: Prefrontal has none for a
/// session from outside the fleet that was invited without a display name.
/// Such a member is still in the room, so it is listed under the only name
/// there is for it, its agent id or else its session id.
fn members_of(snapshot: Option<&Value>, unreadable: &mut Vec<String>) -> Vec<Member> {
    let entered: Vec<Identity> = snapshot
        .and_then(|s| s.get("enteredMembers"))
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    let mut members = Vec::new();
    for value in snapshot
        .and_then(|s| s.get("members"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let identity: Option<Identity> = value
            .get("identity")
            .and_then(|v| serde_json::from_value(v.clone()).ok());
        let text = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_string);
        match identity {
            Some(identity) => members.push(Member {
                entered: entered.contains(&identity),
                name: text("displayName")
                    .or_else(|| text("agentId"))
                    .unwrap_or_else(|| identity.session.clone()),
                agent: text("agentId"),
                role: text("role").unwrap_or_else(|| "member".into()),
                identity,
            }),
            None => unreadable.push(format!("a member this app cannot read: {value}")),
        }
    }
    members
}

/// A `rooms.read_for_user` reply, as served inside its success body, with a
/// line for each event or member this app cannot read.
fn room_read(reply: &Value) -> Result<(RoomRead, Vec<String>), String> {
    let mut unreadable = Vec::new();
    let mut events = Vec::new();
    for value in reply
        .get("events")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        match event(value) {
            Ok(event) => events.push(event),
            Err(line) => unreadable.push(line),
        }
    }
    events.sort_by_key(|e| e.seq);
    let members = members_of(reply.get("snapshot"), &mut unreadable);
    let served = reply
        .get("servedSeq")
        .and_then(Value::as_u64)
        .ok_or("a room read without its served sequence")?;
    let can_post = reply
        .get("canPost")
        .and_then(Value::as_bool)
        .ok_or("a room read without canPost")?;
    Ok((
        RoomRead {
            events,
            members,
            can_post,
            served,
        },
        unreadable,
    ))
}

/// How many of a room's newest events opening it reads. Prefrontal's read
/// returns everything after a sequence, so a long-quiet room is read anew
/// rather than caught up when it fell this far behind.
const NEWEST: u64 = 50;

/// One immutable room write, held until Prefrontal shows it or the person
/// discards it.
#[derive(Clone, Debug)]
pub struct PendingSend {
    pub id: String,
    pub room: String,
    pub op: Op,
    pub params: Value,
    pub state: SendState,
    /// The event Prefrontal assigned, once a receipt has arrived.
    pub event_id: Option<String>,
    receipt: Option<shared::WriteState>,
    /// A failed retry cannot prove that an earlier attempt did not arrive.
    uncertain: bool,
    /// The newest sequence held before the first send, never advanced on retry.
    after: Option<u64>,
    /// Set while a post waits for a module that couldn't take it for now,
    /// through every try the app makes by itself, until one settles it.
    waiting: Option<Waiting>,
    /// When a waiting post goes again by itself, in seconds on the clock
    /// the caller of [`RoomWrites::due_retries`] passes.
    retry_at: Option<f64>,
}

/// Why a post waits and how long it has: what its mark says once it has
/// waited [`MARK_AFTER`], and when it goes again.
#[derive(Clone, Debug)]
struct Waiting {
    /// The module or this computer couldn't be reached, rather than being
    /// busy or starting.
    unreachable: bool,
    /// How long the module last asked to be left alone, when it said.
    retry_after: Option<Duration>,
    /// When the post first waited, on the caller's clock.
    since: Option<f64>,
    /// It has waited long enough for its mark to show.
    marked: bool,
    /// It goes only once the waiting post before it in its room has.
    behind: bool,
}

impl PendingSend {
    /// Whether the room's later posts go only after it: it waits, or is on a
    /// try the app made by itself.
    fn goes_first(&self) -> bool {
        self.waiting.is_some() && matches!(self.state, SendState::TryLater(_) | SendState::Sending)
    }

    /// Whether the person may send it again under its first request: it
    /// may not have arrived, or the module couldn't take it for now. A
    /// refused post, one on its way, or one taken, may not.
    pub fn may_retry(&self) -> bool {
        matches!(self.state, SendState::Unknown(_) | SendState::TryLater(_))
    }

    /// Whether its mark says it waits for the module, and whether that is
    /// because the module couldn't be reached; none while it hasn't waited
    /// [`MARK_AFTER`] yet, or doesn't wait.
    pub fn waits(&self) -> Option<bool> {
        let waiting = self.waiting.as_ref().filter(|waiting| waiting.marked)?;
        matches!(self.state, SendState::TryLater(_) | SendState::Sending)
            .then_some(waiting.unreachable)
    }

    fn arrived(&self, event: &RoomEvent) -> bool {
        if !event.author.as_ref().is_some_and(|author| {
            author.identity.harness == "ck-operator" && author.identity.session == "operator"
        }) {
            return false;
        }
        if let Some(id) = &event.send_id {
            return id == &self.id
                && matches!(
                    (&event.what, self.op),
                    (Happening::Post { .. }, Op::CoreRoomPost)
                        | (Happening::Signal { .. }, Op::CoreRoomSignal)
                );
        }
        // When an event omits sendId, only the operator's matching post or
        // signal after the original send can stand in for the id. Without a
        // held sequence, a post's timestamp provides the lower bound.
        let newer = self.after.map_or_else(
            || {
                self.params["now"]
                    .as_i64()
                    .zip(event.at)
                    .is_some_and(|(sent, at)| at >= sent)
            },
            |after| event.seq > after,
        );
        if !newer {
            return false;
        }
        match &event.what {
            Happening::Post { text, .. } => {
                self.op == Op::CoreRoomPost && self.params["text"].as_str() == Some(text)
            }
            Happening::Signal { kind, target, .. } => {
                self.op == Op::CoreRoomSignal
                    && self.params["kind"].as_str() == Some(kind)
                    && self.params["seq"].as_u64() == *target
            }
            _ => false,
        }
    }
}

/// The room shown, as far as the app has read it.
#[derive(Default)]
pub struct RoomFeed {
    pub room: Option<String>,
    pub read: Option<Result<RoomRead, String>>,
    /// Why the person's last signal did not go through.
    pub unsignalled: Option<String>,
    /// How the person's last invite or removal went.
    pub membership: Option<String>,
    /// The name of the Alfonso proposed for adding, if any.
    pub inviting: Option<String>,
    /// Counts every proposal of an Alfonso for adding and every drop of
    /// one, so an invitation the person confirms names the very proposal
    /// they saw, never a later one that names the same Alfonso. Kept in
    /// memory only.
    pub proposal: u64,
    /// How the person's last join, leave or adjournment of the room went.
    pub acted: Option<String>,
    shared: DetailState,
    /// A read is on its way.
    reading: bool,
    /// A read of the events before those held is on its way.
    pub reading_older: bool,
    /// Why the last read of the events before those held failed.
    pub older_failed: Option<String>,
    /// When a read of the room's events, or of those before them, that
    /// failed may be tried again ([`Retry`]).
    retry: Option<Retry>,
    older_retry: Option<Retry>,
}

/// When a read that failed may go out again, and how long the next failure
/// waits: a second at first, doubling to a minute, and none once a read
/// goes through. The room pane asks on every draw and again after every
/// read, and while the module that serves rooms isn't running, Subconscious
/// refuses each read at once, so with no wait the app asked thousands of
/// times a second. The reader waits the same for a code change's files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Retry {
    at: Instant,
    wait: Duration,
}

impl Retry {
    const FIRST: Duration = Duration::from_secs(1);
    pub const MOST: Duration = Duration::from_secs(60);

    /// The longest wait, from `now`.
    pub fn longest(now: Instant) -> Retry {
        Retry {
            at: now + Self::MOST,
            wait: Self::MOST,
        }
    }

    /// How long `self` still waits at `now`.
    pub fn left(self, now: Instant) -> Duration {
        self.at.saturating_duration_since(now)
    }

    /// The wait after one more failure at `now`, following `last`.
    pub fn after(last: Option<Retry>, now: Instant) -> Retry {
        let wait = last.map_or(Self::FIRST, |last| (last.wait * 2).min(Self::MOST));
        Retry {
            at: now + wait,
            wait,
        }
    }

    /// Whether `retry` still holds reads back at `now`.
    pub fn waits(retry: Option<Retry>, now: Instant) -> bool {
        retry.is_some_and(|retry| now < retry.at)
    }
}

impl RoomFeed {
    /// A feed that shows `room`, with what was `read` of it, for tests
    /// outside this crate.
    #[cfg(any(test, feature = "test-support"))]
    pub fn showing(room: &str, read: Option<RoomRead>) -> Self {
        Self {
            room: Some(room.into()),
            read: read.map(Ok),
            ..Self::default()
        }
    }

    /// The room shown and the params reading the window of events before the
    /// oldest held, unless the room's first event is held or such a read is
    /// on its way. Changes nothing.
    pub fn older_request(&self) -> Option<(String, Value)> {
        let (Some(room), Some(Ok(read))) = (self.room.clone(), self.read.as_ref()) else {
            return None;
        };
        if self.reading_older || read.has_start() || Retry::waits(self.older_retry, Instant::now())
        {
            return None;
        }
        let oldest = read.events.first().map(|e| e.seq)?;
        // The read returns events after `sinceSeq`, oldest first, so the
        // window just before the oldest held starts this far back.
        let take = OLDER.min(oldest - 1);
        let params =
            serde_json::json!({ "roomId": room, "sinceSeq": oldest - 1 - take, "limit": take });
        Some((room, params))
    }

    /// Applies a read of older events in `room`, if the feed still shows it.
    pub fn apply_older(
        &mut self,
        writes: &mut RoomWrites,
        room: &str,
        mut result: Result<DetailRead, String>,
    ) {
        if self.room.as_deref() != Some(room) {
            return;
        }
        self.reading_older = false;
        self.older_retry = match &result {
            Ok(_) => None,
            Err(_) => Some(Retry::after(self.older_retry, Instant::now())),
        };
        if let Ok(detail) = &mut result {
            self.set_hub_state(detail.extras.hub.take());
            self.add_event_ids(std::mem::take(&mut detail.extras.event_ids));
            self.older_failed = None;
        }
        match (result, self.read.as_mut()) {
            (Ok(detail), Some(Ok(held))) => {
                log_unreadable(&detail.unreadable);
                held.prepend(detail.read);
            }
            (Err(reason), _) => {
                log_line!("rooms: {reason}");
                self.older_failed = Some(reason);
            }
            _ => {}
        }
        writes.clear_arrived(self);
    }

    /// When the app may read the events before those held again by itself,
    /// after a read of them failed.
    pub fn older_retry_at(&self) -> Option<Instant> {
        self.older_retry.map(|retry| retry.at)
    }

    /// The person asked for the events before those held: the pause after a
    /// failed read is only for what the app tries by itself.
    pub fn older_at_once(&mut self) {
        self.older_retry = None;
    }

    /// What showing `room` needs read: `None` when nothing (the feed shows
    /// it and holds through its newest event, or a read is on its way), else
    /// whether to catch up from the events held, and the params. The newest
    /// [`NEWEST`] events are read when the room is new to the feed or fell
    /// that far behind. Changes nothing.
    pub fn follow_request(&self, room: &Room) -> Option<(Option<u64>, Value)> {
        self.follow_request_at(room, Instant::now())
    }

    /// [`Self::follow_request`] at `now`: a read of the room shown that
    /// failed waits out its [`Retry`] first.
    fn follow_request_at(&self, room: &Room, now: Instant) -> Option<(Option<u64>, Value)> {
        let same = self.room.as_deref() == Some(room.id.as_str());
        if same && Retry::waits(self.retry, now) {
            return None;
        }
        let held = same
            .then(|| {
                self.read
                    .as_ref()
                    .and_then(|r| r.as_ref().ok())
                    .map(|r| r.served)
            })
            .flatten();
        if same && (self.reading || held.is_some_and(|served| served >= room.head_seq)) {
            return None;
        }
        let catch_up = held.filter(|&served| room.head_seq - served <= NEWEST);
        let since = catch_up.unwrap_or(room.head_seq.saturating_sub(NEWEST));
        Some((
            catch_up,
            serde_json::json!({ "roomId": room.id, "sinceSeq": since }),
        ))
    }

    /// Records a read of `room` as under way, starting the feed afresh when
    /// it showed another room.
    pub fn begin_follow(&mut self, writes: &mut RoomWrites, room: &Room) {
        if self.room.as_deref() != Some(room.id.as_str()) {
            *self = RoomFeed {
                room: Some(room.id.clone()),
                ..RoomFeed::default()
            };
            self.shared.hub_fault = room.hub_fault.clone();
        }
        self.reading = true;
        self.shared.write_refresh_in_flight = std::mem::take(&mut self.shared.write_refresh_queued);
        writes.restore_refused(self);
    }

    /// Applies a read of `room` that `catch_up` said adds to the events
    /// held, if the feed still shows that room. What was read before stays
    /// when it fails; a room never read says why.
    pub fn apply_follow(
        &mut self,
        writes: &mut RoomWrites,
        room: &str,
        result: Result<(RoomRead, Vec<String>), String>,
        catch_up: Option<u64>,
    ) {
        if self.room.as_deref() != Some(room) {
            return;
        }
        self.reading = false;
        self.shared.write_refresh_in_flight = false;
        self.retry = match &result {
            Ok(_) => None,
            Err(_) => Some(Retry::after(self.retry, Instant::now())),
        };
        match (result, self.read.as_mut(), catch_up) {
            (Ok((later, unreadable)), Some(Ok(held)), Some(_)) => {
                log_unreadable(&unreadable);
                held.extend(later);
            }
            (Ok((read, unreadable)), _, _) => {
                log_unreadable(&unreadable);
                self.read = Some(Ok(read));
                writes.clear_passed(self);
            }
            (Err(reason), Some(Ok(_)), _) => log_line!("rooms: {reason}"),
            (Err(reason), _, _) => self.read = Some(Err(reason)),
        }
        writes.clear_arrived(self);
    }

    /// When a read of the room shown that failed may go out again, if one is
    /// waiting; the app reads again then, as nothing else may draw the room.
    pub fn retry_at(&self) -> Option<Instant> {
        self.retry.map(|retry| retry.at)
    }
}

/// Writes outlive the view that sent them. Keep their original operation and
/// parameters by room so leaving a room cannot lose a reply or alter a retry.
#[derive(Default)]
pub struct RoomWrites {
    pending: std::collections::HashMap<String, Vec<PendingSend>>,
    repair: std::collections::HashMap<String, RepairStatus>,
}

impl RoomWrites {
    pub fn pending(&self, room: &str) -> &[PendingSend] {
        self.pending.get(room).map_or(&[], Vec::as_slice)
    }

    fn retain(&mut self, room: &str, keep: impl FnMut(&PendingSend) -> bool) {
        let std::collections::hash_map::Entry::Occupied(mut entry) =
            self.pending.entry(room.into())
        else {
            return;
        };
        entry.get_mut().retain(keep);
        if entry.get().is_empty() {
            entry.remove();
        }
    }

    /// Holds the exact request before sending, so a lost answer cannot turn
    /// a later explicit retry into a second post or agreement.
    pub fn begin_send(&mut self, feed: &mut RoomFeed, op: Op, params: Value) -> String {
        let room = params["roomId"]
            .as_str()
            .expect("room request has a room")
            .to_string();
        let id = params["sendId"]
            .as_str()
            .expect("room request has an id")
            .to_string();
        let after = (feed.room.as_deref() == Some(room.as_str()))
            .then(|| {
                feed.read
                    .as_ref()
                    .and_then(|read| read.as_ref().ok())
                    .map(|read| {
                        read.events
                            .last()
                            .map_or(read.served, |event| read.served.max(event.seq))
                    })
            })
            .flatten();
        if feed.room.as_deref() == Some(room.as_str()) && op != Op::CoreRoomPost {
            feed.unsignalled = None;
        }
        self.pending
            .entry(room.clone())
            .or_default()
            .push(PendingSend {
                id: id.clone(),
                room,
                op,
                params,
                after,
                uncertain: false,
                state: SendState::Sending,
                event_id: None,
                receipt: None,
                waiting: None,
                retry_at: None,
            });
        id
    }

    /// A post that failed stays among the room's posts, marked, under its
    /// first request: one the module couldn't take for now, or whose answer
    /// was lost, waits and goes again by itself ([`Self::due_retries`]), and
    /// a refused one never does. Only an agreement leaves, for the line over
    /// the message box; one whose answer was lost goes again only on a press.
    fn post_failed(&mut self, feed: &mut RoomFeed, room: &str, id: &str, failure: EventFailure) {
        let Some(pending) = self.find_mut(room, id) else {
            return;
        };
        pending.retry_at = None;
        // Prefrontal keys a post by its sendId: a repeat under it returns
        // the first receipt and never posts twice. So a post whose answer
        // was lost waits and goes again under it, like one that never left.
        let failure = match failure {
            EventFailure::Unknown(reason) if pending.op == Op::CoreRoomPost => {
                EventFailure::TryLater(Wait {
                    reason,
                    unreachable: true,
                    retry_after: None,
                })
            }
            other => other,
        };
        pending.state = match failure {
            EventFailure::Unknown(reason) => {
                pending.uncertain = true;
                SendState::Unknown(reason)
            }
            EventFailure::NotSent(reason) if pending.uncertain => SendState::Unknown(reason),
            EventFailure::TryLater(wait) if pending.uncertain => SendState::Unknown(wait.reason),
            // An agreement never goes again by itself: the line over the
            // message box says why it wasn't sent.
            EventFailure::TryLater(wait) if pending.op != Op::CoreRoomPost => {
                SendState::NotSent(wait.reason)
            }
            EventFailure::TryLater(wait) => {
                let waiting = pending.waiting.get_or_insert(Waiting {
                    unreachable: wait.unreachable,
                    retry_after: None,
                    since: None,
                    marked: false,
                    behind: false,
                });
                waiting.unreachable = wait.unreachable;
                waiting.retry_after = wait.retry_after;
                SendState::TryLater(wait.reason)
            }
            EventFailure::Refused(reason) | EventFailure::NotSent(reason) => {
                SendState::NotSent(reason)
            }
        };
        if !matches!(pending.state, SendState::TryLater(_)) {
            pending.waiting = None;
        }
        self.restore_refused(feed);
        self.clear_arrived(feed);
    }

    /// Returns the original operation and params only for the person's retry
    /// of a write that may not have arrived, or of a post that waits.
    pub fn retry(&mut self, room: &str, id: &str) -> Option<(Op, Value)> {
        let pending = self.find_mut(room, id)?;
        if !pending.may_retry() {
            return None;
        }
        pending.state = SendState::Sending;
        pending.retry_at = None;
        Some((pending.op, pending.params.clone()))
    }

    /// Lets post `id`, whose press was let through, wait behind an earlier
    /// post of `room` that waits, and lets that one try at once. Returns
    /// whether there is one; if not, the post may go.
    pub fn stand_behind(&mut self, room: &str, id: &str) -> bool {
        let Some(posts) = self.pending.get_mut(room) else {
            return false;
        };
        let Some(at) = posts.iter().position(|post| post.id == id) else {
            return false;
        };
        let (earlier, rest) = posts.split_at_mut(at);
        let post = &mut rest[0];
        let Some(first) = earlier.iter_mut().find(|post| post.goes_first()) else {
            return false;
        };
        if post.op != Op::CoreRoomPost {
            return false;
        }
        let reason = match &first.state {
            SendState::TryLater(reason) => {
                first.retry_at = Some(f64::NEG_INFINITY);
                reason.clone()
            }
            _ => String::new(),
        };
        post.state = SendState::TryLater(reason);
        post.retry_at = None;
        post.waiting = first.waiting.clone().map(|first| Waiting {
            since: None,
            behind: true,
            ..first
        });
        true
    }

    /// Takes every waiting post whose wait is over at `now` to go again by
    /// itself under its first request, starts the wait of each that has
    /// none, and marks each that has waited [`MARK_AFTER`]. `now` is in
    /// seconds on a clock that only moves forward, the same at every call.
    /// The posts of one room arrive in the order they were written: while one
    /// waits, those after it wait behind it, and each goes as soon as the
    /// one before it was taken, refused or deleted.
    /// Returns the posts to send, as id, operation and params, when the next
    /// wait or mark is due, and whether a mark changed.
    pub fn due_retries(&mut self, now: f64) -> Retries {
        let mut retries = Retries::default();
        let mut soonest = |at: f64| {
            retries.next = Some(retries.next.map_or(at, |next: f64| next.min(at)));
        };
        let mut due = Vec::new();
        let mut marked = false;
        let in_order = self.pending.values_mut().flat_map(|posts| {
            let mut first = None;
            posts.iter_mut().map(move |post| {
                let before = first.clone();
                if first.is_none() && post.goes_first() {
                    first.clone_from(&post.waiting);
                }
                (before, post)
            })
        });
        for (before, pending) in in_order {
            let Some(waiting) = pending.waiting.as_mut() else {
                continue;
            };
            let released = before.is_none() && waiting.behind;
            waiting.behind = before.is_some();
            if let Some(first) = before {
                marked |= waiting.unreachable != first.unreachable;
                waiting.unreachable = first.unreachable;
            }
            let since = *waiting.since.get_or_insert(now);
            if !waiting.marked {
                let at = since + MARK_AFTER.as_secs_f64();
                if at <= now {
                    waiting.marked = true;
                    marked = true;
                } else {
                    soonest(at);
                }
            }
            if !matches!(pending.state, SendState::TryLater(_)) {
                continue;
            }
            if waiting.behind {
                pending.retry_at = None;
                continue;
            }
            if released {
                pending.retry_at = Some(f64::NEG_INFINITY);
            }
            let wait = resend_wait(waiting.retry_after).as_secs_f64();
            let at = *pending.retry_at.get_or_insert(now + wait);
            if at <= now {
                pending.state = SendState::Sending;
                pending.retry_at = None;
                due.push((pending.id.clone(), pending.op, pending.params.clone()));
            } else {
                soonest(at);
            }
        }
        retries.due = due;
        retries.marked = marked;
        retries
    }

    /// Makes every waiting post's wait over, so the next
    /// [`Self::due_retries`] sends it: the link to the module came back, or
    /// the person came back to a window.
    pub fn retry_waiting_now(&mut self) {
        for pending in self.pending.values_mut().flatten() {
            if matches!(pending.state, SendState::TryLater(_)) {
                pending.retry_at = Some(f64::NEG_INFINITY);
            }
        }
    }

    /// Every room's posts that the module hasn't taken yet, as the drafts
    /// file keeps them; none for a room with none.
    pub fn saved_posts(&self) -> std::collections::BTreeMap<String, Vec<SavedPost>> {
        self.pending
            .iter()
            .filter_map(|(room, sends)| {
                let posts: Vec<_> = sends.iter().filter_map(SavedPost::of).collect();
                (!posts.is_empty()).then(|| (room.clone(), posts))
            })
            .collect()
    }

    /// Takes back `room`'s posts from the drafts file at the app's start.
    /// One that was on its way when the app closed, for the reason
    /// `closed`, or whose answer was lost, waits and goes again by itself
    /// under its sendId, which Prefrontal never posts twice. One already
    /// held is left as it is.
    pub fn restore(&mut self, room: &str, posts: &[SavedPost], closed: &str) {
        let held = self.pending.entry(room.to_string()).or_default();
        for post in posts {
            let Some(id) = post.params["sendId"].as_str() else {
                continue;
            };
            if held.iter().any(|pending| pending.id == id) {
                continue;
            }
            let reason = post.reason.clone().unwrap_or_default();
            let state = match post.state {
                SavedState::Sending => SendState::TryLater(closed.to_string()),
                SavedState::Unknown | SavedState::Waiting => SendState::TryLater(reason),
                SavedState::Refused => SendState::NotSent(reason),
            };
            let waiting = matches!(state, SendState::TryLater(_)).then_some(Waiting {
                unreachable: post.unreachable,
                retry_after: None,
                since: None,
                marked: false,
                behind: false,
            });
            held.push(PendingSend {
                id: id.to_string(),
                room: room.to_string(),
                op: Op::CoreRoomPost,
                params: post.params.clone(),
                uncertain: false,
                state,
                event_id: None,
                receipt: None,
                after: post.after,
                waiting,
                retry_at: None,
            });
        }
        if held.is_empty() {
            self.pending.remove(room);
        }
    }

    pub fn discard(&mut self, room: &str, id: &str) {
        self.retain(room, |pending| pending.id != id);
    }

    fn find_mut(&mut self, room: &str, id: &str) -> Option<&mut PendingSend> {
        self.pending
            .get_mut(room)?
            .iter_mut()
            .find(|pending| pending.id == id)
    }

    /// Moves an agreement that wasn't sent to the line over the message box
    /// of the room shown. A post that wasn't sent stays where it is.
    fn restore_refused(&mut self, feed: &mut RoomFeed) {
        let Some(room) = feed.room.as_deref() else {
            return;
        };
        self.retain(room, |pending| {
            if pending.op == Op::CoreRoomPost {
                return true;
            }
            let (SendState::NotSent(reason) | SendState::TryLater(reason)) = &pending.state else {
                return true;
            };
            feed.unsignalled = Some(reason.clone());
            false
        });
    }

    fn clear_arrived(&mut self, feed: &RoomFeed) {
        let (Some(room), Some(Ok(read))) = (feed.room.as_deref(), &feed.read) else {
            return;
        };
        self.retain(room, |pending| {
            !feed.shared.arrived(pending)
                && !read.events.iter().any(|event| {
                    // Another reader may show the post's send ID without
                    // knowing the event ID in the original receipt.
                    (pending.event_id.is_none() || event.send_id.is_some())
                        && pending.arrived(event)
                })
        });
    }
}

impl RoomWrites {
    /// Lets go of the writes that arrived and whose events stand further up
    /// than `feed`, just read afresh, reaches. A fresh read holds only the
    /// room's newest events. A write made before the oldest of them, whose own
    /// event isn't among them, would otherwise stand as the newest for good.
    fn clear_passed(&mut self, feed: &RoomFeed) {
        let (Some(room), Some(Ok(read))) = (feed.room.as_deref(), &feed.read) else {
            return;
        };
        let Some(oldest) = read.events.first().and_then(|event| event.at) else {
            return;
        };
        self.retain(room, |pending| {
            let made = pending.params["now"].as_i64();
            pending.state != SendState::Taken || made.is_none_or(|made| made >= oldest)
        });
    }
}

/// How many events one read of older history takes.
const OLDER: u64 = 50;

/// Reads `room`'s events with `params` from [`RoomFeed::older_request`] or
/// [`RoomFeed::follow_request`].
pub async fn read_room(consumer: &SubcConsumer, params: Value) -> Result<DetailRead, String> {
    let (target, identity, body) = request(Op::CoreRoomRead, &params);
    match super::call(consumer, target, identity, body, call_options()).await {
        Ok(bytes) => decode_detail(&bytes),
        Err(error) => Err(describe_core(&error, "this room", false)),
    }
}

/// Decodes the reply that serves the room's events and current members.
pub fn decode_read(bytes: &[u8]) -> Result<(RoomRead, Vec<String>), String> {
    decode::<Value>(bytes)
        .map_err(|error| format!("a room this app cannot read: {error}"))
        .and_then(|reply| room_read(&reply))
}

fn log_unreadable(lines: &[String]) {
    for line in lines {
        log_line!("rooms: skipped {line}");
    }
}

/// The params of `rooms.post` sending `text` to `room` as the person, with
/// `send_id` naming this one attempt. An urgent post sets the top-level
/// `urgent` flag, which asks Prefrontal to wake whom it addresses at once
/// rather than at their next turn; Prefrontal reads the flag as false when it
/// is absent, so a post that is not urgent leaves it out.
pub fn post_params(room: &str, text: &str, send_id: &str, now: i64, urgent: bool) -> Value {
    let mut params =
        serde_json::json!({ "roomId": room, "text": text, "sendId": send_id, "now": now });
    if urgent {
        params["urgent"] = Value::Bool(true);
    }
    params
}

/// Why an agreement was refused: the number it named is not a post in the
/// room, such as a reaction's own number (Prefrontal's
/// `signal_target_not_post`).
pub const NOT_A_POST: &str = "You can only agree with a post.";

/// The params of `rooms.signal` giving `kind`, such as `ACK_AGREE`, in `room`
/// as the person, on post `seq` when it names one. Without `seq` the signal
/// answers the room as a whole, as every signal did before Prefrontal let
/// one name its post.
pub fn signal_params(room: &str, kind: &str, seq: Option<u64>, send_id: &str) -> Value {
    let mut params = serde_json::json!({ "roomId": room, "kind": kind, "sendId": send_id });
    if let Some(seq) = seq {
        params["seq"] = seq.into();
    }
    params
}

/// A refusal settles the original request; failure before a retry leaves
/// the uncertainty of an earlier attempt intact.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EventFailure {
    /// The module refused it, and asking again unchanged won't change that.
    Refused(String),
    /// It never left this computer, for a reason waiting won't change.
    NotSent(String),
    /// Nothing was written, and the same request can go again after a wait.
    TryLater(Wait),
    Unknown(String),
}

/// What [`RoomWrites::due_retries`] found.
#[derive(Debug, Default)]
pub struct Retries {
    /// Each post to send again, as its id, operation and params.
    pub due: Vec<(String, Op, Value)>,
    /// When the next wait ends or the next mark shows.
    pub next: Option<f64>,
    /// A post's mark began to show.
    pub marked: bool,
}

/// How far a post the drafts file keeps had got.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SavedState {
    /// On its way, with no answer yet.
    Sending,
    /// The module couldn't take it for now; the app sends it again by itself.
    Waiting,
    /// Refused, or never left for a reason waiting won't change.
    Refused,
    /// Its answer was lost. Files from before posts went again after a lost
    /// answer hold it; such a post comes back waiting.
    Unknown,
}

/// What the drafts file keeps of a post the module hasn't taken yet, so a
/// restart neither loses it nor sends it as a new post: its first request,
/// whose `sendId` lets the module tell a second try from a new post.
#[derive(Clone, Debug, PartialEq, serde::Serialize, Deserialize)]
pub struct SavedPost {
    /// The request's params as they first went out.
    pub params: Value,
    pub state: SavedState,
    /// Why it wasn't sent, or why it may not have arrived.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// A waiting post's module or computer couldn't be reached.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unreachable: bool,
    /// The newest event held before the first send, which its arrival
    /// comes after.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<u64>,
}

impl SavedPost {
    /// What the file keeps of `pending`: none for an agreement, or for a
    /// post the module took.
    fn of(pending: &PendingSend) -> Option<Self> {
        if pending.op != Op::CoreRoomPost {
            return None;
        }
        let (state, reason) = match &pending.state {
            SendState::Sending => (SavedState::Sending, None),
            SendState::TryLater(reason) => (SavedState::Waiting, Some(reason)),
            SendState::NotSent(reason) => (SavedState::Refused, Some(reason)),
            SendState::Unknown(reason) => (SavedState::Unknown, Some(reason)),
            _ => return None,
        };
        Some(Self {
            params: pending.params.clone(),
            state,
            reason: reason.cloned(),
            unreachable: pending
                .waiting
                .as_ref()
                .is_some_and(|waiting| waiting.unreachable),
            after: pending.after,
        })
    }
}

/// How far each room's read position was last asked to move, so it is asked
/// once per newer event, and again after a growing pause when that failed: a
/// room the person has read would else show as unread until its next event.
#[derive(Default)]
pub struct MarkedRead {
    rooms: std::collections::HashMap<String, Marked>,
}

#[derive(Default)]
struct Marked {
    through: u64,
    /// The last request hasn't been answered yet.
    out: bool,
    /// Set while the last request failed.
    retry: Option<Retry>,
    /// The window was asked to look again once the pause is over.
    wake_asked: bool,
}

impl MarkedRead {
    /// Whether `room`'s read position should be asked to move through
    /// `through` at `now`. Changes nothing.
    pub fn wants(&self, room: &str, through: u64, now: Instant) -> bool {
        self.rooms.get(room).is_none_or(|last| {
            let again = last.retry.is_some() && !Retry::waits(last.retry, now);
            through > last.through || (!last.out && again)
        })
    }

    /// Records that `room`'s read position was asked to move through
    /// `through`.
    pub fn record(&mut self, room: &str, through: u64) {
        let last = self.rooms.entry(room.to_string()).or_default();
        last.through = through;
        last.out = true;
    }

    /// Takes whether the request to move `room`'s read position through
    /// `through` `failed`, unless a newer one is on its way.
    pub fn answered(&mut self, room: &str, through: u64, failed: bool, now: Instant) {
        if let Some(last) = self.rooms.get_mut(room)
            && last.through == through
        {
            last.out = false;
            last.retry = failed.then(|| Retry::after(last.retry, now));
            last.wake_asked = false;
        }
    }

    /// How long the pause of `room` still lasts at `now`, for the caller to
    /// wake the window then. Returned only the first time, so that each pause
    /// gets one wake.
    pub fn wake(&mut self, room: &str, now: Instant) -> Option<Duration> {
        let last = self.rooms.get_mut(room).filter(|last| !last.out)?;
        let left = last.retry?.left(now);
        (!std::mem::replace(&mut last.wake_asked, true)).then_some(left)
    }
}

/// The params of `rooms.mark_read` moving the person's read position in
/// `room` through event sequence `through`.
pub fn mark_read_params(room: &str, through: u64) -> Value {
    serde_json::json!({ "roomId": room, "throughSeq": through })
}

/// A `rooms.mark_read` reply: the room's unread and mention counts after it.
/// Prefrontal only ever moves the position forward, so an older one is
/// no change.
fn read_counts(reply: &Value) -> Result<(u64, u64), String> {
    let count = |key: &str| {
        reply
            .get(key)
            .and_then(Value::as_u64)
            .ok_or_else(|| format!("a read reply without its {key}"))
    };
    Ok((count("unreadCount")?, count("mentionCount")?))
}

/// The params of `rooms.invite` adding the registry agent `agent`, by name,
/// to `room`.
pub fn invite_params(room: &str, agent: &str) -> Value {
    serde_json::json!({ "invitee": { "agent": agent }, "roomId": room })
}

/// The params of `rooms.create` making a channel titled `title` with the
/// person as its human creator. `open` lets anyone join it, and otherwise
/// only those invited; `invitees` are registry agents by id, seated at once.
/// Prefrontal trims the title and gives the room its default member cap.
/// `send_id` names this one creation: a repeat with it returns the first
/// reply and makes no second room.
pub fn create_params(title: &str, open: bool, invitees: &[String], send_id: &str) -> Value {
    let mut params = serde_json::json!({
        "title": title,
        "join_policy": if open { "open" } else { "invite_only" },
        "sendId": send_id,
    });
    if !invitees.is_empty() {
        params["invitees"] = invitees
            .iter()
            .map(|id| serde_json::json!({ "agent_id": id }))
            .collect();
    }
    params
}

/// The params of `rooms.join`, `rooms.leave` or `rooms.adjourn` for `room`,
/// with `send_id` naming this one action.
pub fn room_action_params(room: &str, send_id: &str) -> Value {
    serde_json::json!({ "roomId": room, "sendId": send_id })
}

/// How a creation, join, leave or adjournment ended, when it didn't go
/// through.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotDone {
    /// Prefrontal turned it down, with why, in words for the person. A new
    /// attempt is a new action, with a new send id: Prefrontal keeps the
    /// refusal as the first reply to the old one.
    Refused(String),
    /// Prefrontal gave no answer, so it may or may not have happened. Trying
    /// again keeps the send id, so Prefrontal does it at most once.
    Unknown(String),
}

/// How a room creation ended, when it didn't go through.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotCreated {
    /// Refused, or left without an answer, as any room action can be.
    Action(NotDone),
    /// Prefrontal's room hub was not ready and turned the creation away
    /// before it reserved the send id or checked anything in the request,
    /// asking for `retry_after` before another try. Nothing of the request
    /// was kept, so the next try sends the same send id; only the person's
    /// own press after the wait sends it.
    NotReady { retry_after: Duration },
}

impl From<NotDone> for NotCreated {
    fn from(failure: NotDone) -> Self {
        Self::Action(failure)
    }
}

/// How long the room hub asked a `rooms.create` to wait when it turned the
/// creation away before reserving or checking anything: a module refusal
/// coded `invalid_state` whose detail gives `retry_after_ms` as a whole
/// number above zero. The refusal's message is never read. Any other
/// `invalid_state`, or a hint of another shape, is an ordinary refusal.
fn creation_not_ready(error: &CallError) -> Option<Duration> {
    let CallError::Module(refusal) = error else {
        return None;
    };
    if refusal.code != "invalid_state" {
        return None;
    }
    let millis = refusal
        .detail
        .as_ref()?
        .get("retry_after_ms")?
        .as_u64()
        .filter(|millis| *millis > 0)?;
    super::log_write_refusal("prefrontal", Op::CoreRoomCreate.name(), refusal);
    Some(Duration::from_millis(millis))
}

fn probe_room_mix_words(op: Op, refusal: &subc_protocol::ErrorBody) -> Option<String> {
    if !matches!(
        op,
        Op::CoreRoomCreate | Op::CoreRoomInvite | Op::CoreRoomJoin | Op::CoreRoomPost
    ) || refusal.code != "forbidden"
    {
        return None;
    }
    let detail = refusal.detail.as_ref()?;
    if detail.get("reason")?.as_str()? != "probe_room_mix" {
        return None;
    }
    // An invite can be blocked by someone already in the room, not just by
    // the invitee, so only use the name from the refusal.
    let name = detail
        .get("probe")
        .and_then(Value::as_str)
        .filter(|name| !name.contains(crate::code_text::is_invisible))
        .map(str::trim)
        .filter(|name| !name.is_empty());
    let words = "can only share rooms with members of its test workspace.";
    Some(match name {
        Some(name) => format!("{name} is a test Fonso. It {words}"),
        None => format!("A test Fonso {words}"),
    })
}

/// A refused room action, in words chosen by the app.
fn lifecycle_refusal(op: Op, error: &subc_client_rs::CallError) -> NotDone {
    use subc_client_rs::CallError;
    match error {
        CallError::Module(refusal) => {
            super::log_write_refusal("prefrontal", op.name(), refusal);
            if let Some(words) = probe_room_mix_words(op, refusal) {
                return NotDone::Refused(words);
            }
            NotDone::Refused(match refusal.code.as_str() {
                "title_empty" => "A room needs a title.".into(),
                "title_too_long" => "A room title can be at most 120 characters.".into(),
                "member_limit" => "The room is full.".into(),
                "join_policy_denied" => "Only those invited can join this room.".into(),
                "terminal" => "The room has already ended.".into(),
                "not_found" => {
                    concat!(crate::module_name!(PREFRONTAL), " no longer has that room.").into()
                }
                _ => super::refusal_words(refusal.detail.as_ref(), "This computer refused it.")
                    .into(),
            })
        }
        error if super::maybe_sent(error) => {
            NotDone::Unknown(super::out_of_reach("prefrontal", error))
        }
        other => NotDone::Refused(super::out_of_reach("prefrontal", other)),
    }
}

/// The params of `rooms.remove` taking the registry agent `agent`, by name,
/// out of `room`, with `send_id` naming this one attempt.
pub fn remove_params(room: &str, agent: &str, send_id: &str) -> Value {
    serde_json::json!({ "member": { "agent": agent }, "roomId": room, "sendId": send_id })
}

/// What the person is told when they may not add or remove anyone here and
/// the write does not name whom it was for.
const MAY_NOT_CHANGE_MEMBERS: &str = "You can’t change who is in this room.";

/// A failed invite or removal, explained in words for the person. `name` is
/// the Alfonso the write was for, when its request names one.
fn membership_refusal(op: Op, name: Option<&str>, error: &subc_client_rs::CallError) -> String {
    match error {
        subc_client_rs::CallError::Module(refusal) => {
            super::log_write_refusal("prefrontal", op.name(), refusal);
            if let Some(words) = probe_room_mix_words(op, refusal) {
                return words;
            }
            match refusal.code.as_str() {
                "name_unknown" if op == Op::CoreRoomInvite => concat!(
                    crate::module_name!(PREFRONTAL),
                    " knows no Fonso by that name."
                )
                .into(),
                "member_limit" => "The room is full.".into(),
                "remote_invite_requires_shared_room" if op == Op::CoreRoomInvite => {
                    "You can only invite Fonsos from other computers to a shared room.".into()
                }
                // This covers both a missing session and invitations being
                // unavailable. Neither means the other computer is offline.
                "remote_invite_unavailable" if op == Op::CoreRoomInvite => {
                    format!(
                        "{} can’t be invited right now.",
                        name.unwrap_or("This Fonso")
                    )
                }
                // Before Prefrontal gave the person's lack of reach its own
                // code (`forbidden`), it answered an invite into a meeting
                // the person is not in with this one. A Prefrontal of that
                // age may still be running, so the case keeps its sentence.
                "unknown_member" if op == Op::CoreRoomInvite => {
                    "You can add members only to a meeting you\u{2019}re in.".into()
                }
                "forbidden" => {
                    // A refusal that says the module is only busy keeps its
                    // own words, whoever the write was for.
                    let words =
                        super::refusal_words(refusal.detail.as_ref(), MAY_NOT_CHANGE_MEMBERS);
                    match (op, name) {
                        _ if words != MAY_NOT_CHANGE_MEMBERS => words.into(),
                        (Op::CoreRoomInvite, Some(name)) => {
                            format!("{name} can\u{2019}t be added to this room.")
                        }
                        (Op::CoreRoomRemove, Some(name)) => {
                            format!("{name} can\u{2019}t be removed from this room.")
                        }
                        _ => words.into(),
                    }
                }
                _ => super::refusal_words(refusal.detail.as_ref(), "This computer refused it.")
                    .into(),
            }
        }
        _ => super::out_of_reach("prefrontal", error),
    }
}

#[cfg(any(test, feature = "test-support"))]
pub mod tests {
    use super::*;

    #[test]
    fn verified_words_samples_decode_on_all_three_room_reads() {
        let expected = [
            VerifiedWords::Ask {
                ask_id: "ask-room-fixture".into(),
                question: "Ship the reviewed patch?".into(),
                options: vec![
                    VerifiedOption {
                        label: "Ship reviewed patch".into(),
                        description: Some("Keep the scope narrow".into()),
                        recommended: Some(true),
                    },
                    VerifiedOption {
                        label: "Wait".into(),
                        description: None,
                        recommended: None,
                    },
                ],
                answer: "Ship only the reviewed patch.".into(),
                answered_at: 1_700_000_001_000,
                channel: Some(AnswerChannel::Phone),
            },
            VerifiedWords::UserMessage {
                message_id: "app-message-fixture".into(),
                part_index: 1,
                text: "Please keep the rollout small.\nLeave <scope> unchanged.".into(),
            },
        ];
        for sample in [
            fixture!("room-verified-words-v1/rooms-read.json"),
            fixture!("room-verified-words-v1/rooms-read-for-user.json"),
            fixture!("room-verified-words-v1/rooms-posts-watch.json"),
        ] {
            let sample: Value = serde_json::from_str(sample).unwrap();
            let body = if sample.get("notices").is_some() {
                sample["notices"][0].clone()
            } else {
                // Live read replies wrap the result; watch notices are bare.
                decode::<Value>(&serde_json::to_vec(&sample["reply"]).unwrap()).unwrap()
            };
            let events: Vec<_> = body["events"]
                .as_array()
                .unwrap()
                .iter()
                .map(|raw| event(raw).unwrap())
                .collect();
            assert_eq!(events.len(), 3);
            for (index, event) in events.iter().enumerate() {
                let Happening::Post { verified_words, .. } = &event.what else {
                    panic!("expected a post");
                };
                let expected = expected.get(index).map(std::slice::from_ref).unwrap_or(&[]);
                assert_eq!(verified_words, expected, "post {}", index + 1);
            }
            if body.get("canPost").is_some() {
                assert_eq!(room_read(&body).unwrap().0.events, events);
            }
        }
    }

    #[test]
    fn verified_words_clarification_sample_keeps_each_clarification_in_order() {
        let sample: Value = serde_json::from_str(fixture!(
            "room-verified-words-v1/rooms-read-clarification.json"
        ))
        .unwrap();
        let body = decode::<Value>(&serde_json::to_vec(&sample["reply"]).unwrap()).unwrap();
        let events: Vec<_> = body["events"]
            .as_array()
            .unwrap()
            .iter()
            .map(|raw| event(raw).unwrap())
            .collect();
        assert_eq!(events.len(), 1);
        let Happening::Post {
            text,
            verified_words,
            ..
        } = &events[0].what
        else {
            panic!("expected a post");
        };
        assert_eq!(text, "The user asked for clarification, not approval.");
        assert_eq!(
            verified_words,
            &[
                VerifiedWords::AskClarification {
                    ask_id: "ask-room-clarification".into(),
                    question: "Which checks should run?".into(),
                    text: "Which environment?\nKeep <scope> unchanged.".into(),
                    clarified_at: 1_700_000_003_000,
                    channel: None,
                },
                VerifiedWords::AskClarification {
                    ask_id: "ask-room-clarification".into(),
                    question: "Which checks should run?".into(),
                    text: "Which version?".into(),
                    clarified_at: 1_700_000_005_000,
                    channel: None,
                },
            ]
        );
        for (channel, expected) in [
            ("phone", AnswerChannel::Phone),
            ("desktop_app", AnswerChannel::DesktopApp),
            ("apps", AnswerChannel::Apps),
        ] {
            let mut raw = body["events"][0].clone();
            raw["body"]["verifiedWords"][0]["channel"] = channel.into();
            assert!(matches!(
                event(&raw).unwrap().what,
                Happening::Post { verified_words, .. }
                    if matches!(verified_words[0], VerifiedWords::AskClarification { channel: Some(actual), .. } if actual == expected)
            ));
        }
    }

    #[test]
    fn verified_words_skips_unknown_and_incomplete_entries_without_losing_the_post() {
        let sample: Value =
            serde_json::from_str(fixture!("room-verified-words-v1/rooms-read-for-user.json"))
                .unwrap();
        let mut raw = sample["reply"]["result"]["events"][0].clone();
        let good_ask = raw["body"]["verifiedWords"][0].clone();
        let good_message =
            sample["reply"]["result"]["events"][1]["body"]["verifiedWords"][0].clone();
        let clarification_sample: Value = serde_json::from_str(fixture!(
            "room-verified-words-v1/rooms-read-clarification.json"
        ))
        .unwrap();
        let good_clarification =
            clarification_sample["reply"]["result"]["events"][0]["body"]["verifiedWords"][0]
                .clone();
        let mut invalid = vec![serde_json::json!({"kind": "future", "text": "unverified"})];
        for (good, keys) in [
            (
                &good_ask,
                &["ask_id", "question", "options", "answer", "answered_at"][..],
            ),
            (&good_message, &["message_id", "part_index", "text"][..]),
            (
                &good_clarification,
                &["ask_id", "question", "text", "clarified_at"][..],
            ),
        ] {
            for key in keys {
                let mut missing = good.clone();
                missing.as_object_mut().unwrap().remove(*key);
                invalid.push(missing);
            }
        }
        for bad in invalid {
            raw["body"]["verifiedWords"] =
                serde_json::json!([bad, good_ask, good_message, good_clarification]);
            let read = event(&raw).unwrap();
            let Happening::Post {
                text,
                verified_words,
                ..
            } = read.what
            else {
                panic!("expected a post");
            };
            assert_eq!(text, "The user approved the reviewed patch.");
            assert_eq!(verified_words.len(), 3, "{bad}");
            assert!(matches!(verified_words[0], VerifiedWords::Ask { .. }));
            assert!(matches!(
                verified_words[1],
                VerifiedWords::UserMessage { .. }
            ));
            assert!(matches!(
                verified_words[2],
                VerifiedWords::AskClarification { .. }
            ));
        }
        raw["body"]["verifiedWords"] = serde_json::json!([good_ask]);
        raw["body"]["verifiedWords"][0]
            .as_object_mut()
            .unwrap()
            .remove("channel");
        assert!(matches!(
            event(&raw).unwrap().what,
            Happening::Post { verified_words, .. }
                if matches!(verified_words.as_slice(), [VerifiedWords::Ask { channel: None, .. }])
        ));
    }

    #[cfg(test)]
    fn empty_feed(room: &str, served: u64) -> RoomFeed {
        RoomFeed {
            room: Some(room.into()),
            read: Some(Ok(RoomRead {
                events: Vec::new(),
                members: Vec::new(),
                can_post: true,
                served,
            })),
            ..Default::default()
        }
    }

    /// Recorded bodies are bare; live Prefrontal replies always arrive
    /// in `result`.
    #[cfg(test)]
    fn wrapped(reply: &Value) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({ "result": reply })).unwrap()
    }

    #[test]
    fn room_posts_keep_their_request_for_explicit_retry() {
        use subc_client_rs::CallError;
        let mut post = post_params("rm_one", "hello @all", "post-1", 100, true);
        post["mentions"] = serde_json::json!([{"harness": "opencode", "sessionId": "friend"}]);
        post["replyToSeq"] = 3.into();
        for (op, params) in [
            (Op::CoreRoomPost, post),
            (
                Op::CoreRoomSignal,
                signal_params("rm_one", "ACK_AGREE", Some(2), "signal-1"),
            ),
        ] {
            let mut writes = RoomWrites::default();
            let mut feed = empty_feed("rm_one", 3);
            let original = request(op, &params).2;
            let id = writes.begin_send(&mut feed, op, params.clone());
            assert!(
                writes.retry("rm_one", &id).is_none(),
                "an in-flight request cannot be retried"
            );
            writes.apply_post_reply(
                &mut feed,
                "rm_one",
                &id,
                post_outcome(op, Err(super::super::route_dead_for_test())),
            );
            assert_eq!(writes.pending("rm_one")[0].params, params);
            assert_eq!(
                writes.pending("rm_one")[0].id,
                params["sendId"].as_str().unwrap()
            );
            assert!(feed.unsignalled.is_none());
            let (again, params) = writes.retry("rm_one", &id).unwrap();
            assert_eq!(
                request(again, &params).2,
                original,
                "retry must not mint an id or rebuild any params"
            );
            // A later attempt that never left cannot settle the original
            // agreement. A post, keyed by its sendId, waits to go again.
            let never_sent = CallError::from(subc_protocol::FrameBuildError::BodyExceedsMax {
                body_len: 2,
                max: 1,
            });
            writes.apply_post_reply(&mut feed, "rm_one", &id, post_outcome(op, Err(never_sent)));
            let state = &writes.pending("rm_one")[0].state;
            if op == Op::CoreRoomPost {
                assert!(matches!(state, SendState::TryLater(_)), "{state:?}");
            } else {
                assert!(matches!(state, SendState::Unknown(_)), "{state:?}");
            }
            assert_eq!(
                request(op, &writes.retry("rm_one", &id).unwrap().1).2,
                original
            );
            writes.discard("rm_one", &id);
            assert!(writes.pending("rm_one").is_empty());
        }
    }

    #[test]
    fn room_post_failures_distinguish_refusal_unsent_and_uncertain_answers() {
        use subc_client_rs::CallError;
        use subc_protocol::ErrorBody;
        for error in [
            CallError::OutcomeUnknown("lost reply".into()),
            CallError::NotSent("no forwarding evidence".into()),
            CallError::SubscriptionBackpressure("full".into()),
        ] {
            assert!(matches!(
                post_outcome(Op::CoreRoomPost, Err(error)),
                Err(EventFailure::Unknown(_))
            ));
        }
        let refused = post_outcome(
            Op::CoreRoomPost,
            Err(CallError::Module(ErrorBody::new("denied", "Not allowed"))),
        );
        assert!(matches!(refused, Err(EventFailure::Refused(_))));
        let mut writes = RoomWrites::default();
        let mut feed = empty_feed("rm_one", 0);
        let id = writes.begin_send(
            &mut feed,
            Op::CoreRoomPost,
            post_params("rm_one", "draft", "p", 1, false),
        );
        writes.apply_post_reply(&mut feed, "rm_one", &id, refused);
        // A refused post stays among the posts, under its first request,
        // and goes again only as a new post the person writes.
        assert_eq!(
            writes.pending("rm_one")[0].state,
            SendState::NotSent("this computer refused the post".into())
        );
        assert!(writes.retry("rm_one", &id).is_none());
        let id = writes.begin_send(
            &mut feed,
            Op::CoreRoomPost,
            post_params("rm_one", "unsent", "p2", 2, false),
        );
        let never_sent = CallError::from(subc_protocol::FrameBuildError::BodyExceedsMax {
            body_len: 2,
            max: 1,
        });
        let result = post_outcome(Op::CoreRoomPost, Err(never_sent));
        assert!(matches!(
            &result,
            Err(EventFailure::TryLater(Wait {
                unreachable: true,
                ..
            }))
        ));
        writes.apply_post_reply(&mut feed, "rm_one", &id, result);
        // A post that never left waits, to go again under its request.
        assert!(matches!(
            writes.pending("rm_one")[1].state,
            SendState::TryLater(_)
        ));
        for bytes in [
            b"not json".to_vec(),
            wrapped(&serde_json::json!({"roomId": "rm_one", "state": "committed"})),
            wrapped(&serde_json::json!({"roomId": "rm_one", "eventId": "e1", "state": "rejected"})),
        ] {
            assert!(matches!(
                post_outcome(Op::CoreRoomPost, Ok(bytes)),
                Err(EventFailure::Unknown(_))
            ));
        }
    }

    /// The recorded post of a Fonso says which computer it was written on, and
    /// the person's own beside it says nothing. A name may be missing, and a
    /// computer without an id is none.
    #[test]
    fn a_post_says_which_computer_it_was_written_on() {
        let read = |edit: &dyn Fn(&mut Value)| {
            let mut exchange: Value = serde_json::from_str(fixture!(
                "desktop-operator-vectors-v1.17/rooms-read-shared-committed-a.json"
            ))
            .unwrap();
            let reply = &mut exchange["reply"];
            edit(&mut reply["result"]["events"][0]["author"]["computer"]);
            let bytes = serde_json::to_vec(reply).unwrap();
            let events = decode_detail(&bytes).unwrap().read.events;
            let written: Vec<_> = events.into_iter().map(|event| event.written_on).collect();
            assert_eq!(written.len(), 2);
            assert_eq!(written[1], None, "the person's own post");
            written[0].clone()
        };
        let on = |name: Option<&str>| Machine {
            id: "b".repeat(32),
            name: name.map(str::to_owned),
        };
        assert_eq!(read(&|_| ()), Some(on(None)));
        let named = read(&|computer| computer["name"] = "Birch".into());
        assert_eq!(named, Some(on(Some("Birch"))));
        for id in [Value::Null, "".into(), 7.into()] {
            assert_eq!(read(&|computer| computer["id"] = id.clone()), None);
        }
        assert_eq!(read(&|computer| *computer = "Birch".into()), None);
    }

    #[test]
    fn room_posts_match_arrival_by_id_then_author_and_text_after_the_first_send() {
        let exchange: Value = serde_json::from_str(fixture!(
            "shared-rooms-replies-v1/desktop-operator-v1/rooms-post-shared-sending.json"
        ))
        .unwrap();
        let params = exchange["request"]["params"].clone();
        let text = params["text"].as_str().unwrap().to_string();
        let room = params["roomId"].as_str().unwrap().to_string();
        let mut writes = RoomWrites::default();
        let mut feed = empty_feed(&room, 3);
        let id = writes.begin_send(&mut feed, Op::CoreRoomPost, params);
        let exchange: Value = serde_json::from_str(fixture!(
            "shared-rooms-replies-v1/desktop-operator-v1/rooms-read-shared-committed-a.json"
        ))
        .unwrap();
        let bytes = serde_json::to_vec(&exchange["reply"]).unwrap();
        let mut arrived = decode_detail(&bytes).unwrap().read.events.pop().unwrap();
        assert_eq!(
            arrived.send_id.as_deref(),
            Some(id.as_str()),
            "Prefrontal's body.sendId must be retained"
        );
        // An event already held must not be mistaken for the next identical,
        // untagged post, even when it is newer than the read cursor.
        let mut earlier = arrived.clone();
        earlier.send_id = None;
        let mut held_writes = RoomWrites::default();
        let mut held = empty_feed(&room, 3);
        held.read
            .as_mut()
            .unwrap()
            .as_mut()
            .unwrap()
            .events
            .push(earlier.clone());
        held_writes.begin_send(
            &mut held,
            Op::CoreRoomPost,
            post_params(&room, &text, "next", 1, false),
        );
        assert!(!held_writes.pending(&room)[0].arrived(&earlier));
        let pending = &writes.pending(&room)[0];
        assert!(pending.arrived(&arrived));
        arrived.send_id = Some("another-id".into());
        assert!(
            !pending.arrived(&arrived),
            "tagged text is only that request's"
        );
        arrived.send_id = Some(id.clone());
        arrived.author.as_mut().unwrap().identity.session = "another-operator".into();
        assert!(
            !pending.arrived(&arrived),
            "an id belonging to another author is not ours"
        );
        arrived.author.as_mut().unwrap().identity.session = "operator".into();
        arrived.send_id = None;
        assert!(
            pending.arrived(&arrived),
            "older untagged events can match by author and text"
        );
        arrived.seq = 3;
        assert!(
            !pending.arrived(&arrived),
            "an older identical post did not settle this send"
        );
        arrived.seq = 4;
        arrived.what = Happening::Post {
            text: "different".into(),
            reply_to: None,
            urgent: false,
            verified_words: Vec::new(),
        };
        assert!(!pending.arrived(&arrived));
        arrived.send_id = Some(id.clone());
        assert!(
            pending.arrived(&arrived),
            "the id wins even when the text's presentation differs"
        );
        writes.apply_post_reply(
            &mut feed,
            &room,
            &id,
            Err(EventFailure::Unknown("lost reply".into())),
        );
        let mut another = sample_room();
        another.id = "another-room".into();
        feed.begin_follow(&mut writes, &another);
        let mut read = empty_feed("another-room", 4).read.unwrap().unwrap();
        read.events = vec![arrived.clone()];
        feed.apply_follow(&mut writes, "another-room", Ok((read, vec![])), None);
        assert_eq!(
            writes.pending(&room).len(),
            1,
            "arrival must be scoped to the original room"
        );
        another.id = room.clone();
        feed.begin_follow(&mut writes, &another);
        let mut read = empty_feed(&room, 4).read.unwrap().unwrap();
        read.events = vec![arrived];
        feed.apply_follow(&mut writes, &room, Ok((read, vec![])), None);
        assert!(writes.pending(&room).is_empty());
    }

    #[test]
    fn a_room_send_answer_is_kept_after_switching_rooms_and_never_resurrects_after_discard() {
        let mut writes = RoomWrites::default();
        let mut feed = empty_feed("rm_one", 0);
        let id = writes.begin_send(
            &mut feed,
            Op::CoreRoomSignal,
            signal_params("rm_one", "ACK_AGREE", Some(1), "s1"),
        );
        let mut another = sample_room();
        another.id = "rm_two".into();
        feed.begin_follow(&mut writes, &another);
        writes.apply_post_reply(
            &mut feed,
            "rm_one",
            &id,
            Err(EventFailure::Unknown("lost".into())),
        );
        assert_eq!(writes.pending("rm_one")[0].room, "rm_one");
        assert!(matches!(
            writes.pending("rm_one")[0].state,
            SendState::Unknown(_)
        ));
        writes.discard("rm_one", &id);
        writes.apply_post_reply(
            &mut feed,
            "rm_one",
            &id,
            Err(EventFailure::Unknown("late answer".into())),
        );
        assert!(writes.pending("rm_one").is_empty());
    }
    #[cfg(test)]
    use crate::wire::snapshot::{Notice, notice};

    /// A read of the room shown that failed waits before going out again, a
    /// second at first and doubling to a minute, and one that goes through
    /// ends the wait. While the module that serves rooms isn't running, each
    /// read is refused at once, and the app asked again after every answer,
    /// thousands of times a second.
    #[test]
    fn a_failed_room_read_waits_before_it_goes_out_again() {
        let room = sample_room();
        let mut writes = RoomWrites::default();
        let mut feed = RoomFeed::default();
        let now = Instant::now();
        assert!(feed.follow_request_at(&room, now).is_some());
        feed.begin_follow(&mut writes, &room);
        feed.apply_follow(
            &mut writes,
            &room.id,
            Err("Agent Coordination isn't running.".into()),
            None,
        );
        let first = feed.retry_at().expect("a failed read waits");
        assert!(
            feed.follow_request_at(&room, now).is_none(),
            "it asked again at once"
        );
        assert!(
            feed.follow_request_at(&room, first).is_some(),
            "it never asked again"
        );
        feed.begin_follow(&mut writes, &room);
        feed.apply_follow(&mut writes, &room.id, Err("Again.".into()), None);
        assert_eq!(
            feed.retry.unwrap().wait,
            Duration::from_secs(2),
            "the wait didn't grow"
        );
        for _ in 0..10 {
            feed.begin_follow(&mut writes, &room);
            feed.apply_follow(&mut writes, &room.id, Err("Again.".into()), None);
        }
        assert_eq!(feed.retry.unwrap().wait, Retry::MOST);
    }

    /// The room of Prefrontal's `rooms-operator-read-v1` unread sample.
    pub fn sample_room() -> Room {
        row(
            serde_json::from_str(fixture!("rooms-operator-read-v1/rooms-list-unread.json"))
                .unwrap(),
        )
        .unwrap()
    }

    #[test]
    fn applying_room_counts_distinguishes_missing_counts_and_equal_answers() {
        let mut room = sample_room();
        room.unread = None;
        room.mentions = None;
        let id = room.id.clone();
        let mut rooms = Rooms::default();
        assert!(!rooms.set_counts(&id, 0, 0), "no listed room to update");
        assert!(rooms.apply(Update::All {
            rows: vec![room.clone()],
            at: None
        }));
        assert!(!rooms.apply(Update::All {
            rows: vec![room],
            at: None
        }));
        assert!(rooms.set_counts(&id, 0, 0), "first counts");
        assert!(!rooms.set_counts(&id, 0, 0));
        assert!(rooms.set_counts(&id, 2, 0));
        assert!(rooms.set_counts(&id, 2, 1));
        assert!(!rooms.set_counts(&id, 2, 1));
        assert!(rooms.apply(Update::Failed("Rooms didn't answer.".into())));
        assert!(!rooms.apply(Update::Failed("Rooms didn't answer.".into())));
        assert!(
            rooms.apply(Update::All {
                rows: vec![rooms.rows[&id].clone()],
                at: None
            }),
            "recovery with equal rows"
        );
        assert!(rooms.apply(Update::All {
            rows: vec![],
            at: None
        }));
        assert!(!rooms.apply(Update::All {
            rows: vec![],
            at: None
        }));
    }

    #[test]
    fn the_list_reads_each_room() {
        let exchange: Value =
            serde_json::from_str(fixture!("desktop-operator-v1/rooms-list-for-user.json")).unwrap();
        let body = serde_json::to_vec(&exchange["reply"]).unwrap();
        let Update::All { rows, .. } = full(&body).unwrap() else {
            unreachable!()
        };
        assert_eq!(rows.len(), 1);
        let room = &rows[0];
        assert_eq!(
            (room.id.as_str(), room.title.as_str()),
            ("rm_desktop_channel", "Desktop channel")
        );
        assert_eq!(
            (room.mode.as_str(), room.state.as_str()),
            ("channel", "active")
        );
        assert_eq!(
            (room.member_count, room.can_post, room.head_seq),
            (Some(1), true, 1)
        );
    }

    #[test]
    fn the_room_list_envelope_reads_rows_with_or_without_pending_creations() {
        let rooms = |body: &Value| match full(&wrapped(body)).unwrap() {
            Update::All { rows, .. } => rows,
            other => panic!("{other:?}"),
        };
        // This sample holds the reply as it is served, inside `result`.
        let served: Value = serde_json::from_str(fixture!(
            "shared-rooms-replies-v1/desktop-operator-v1/rooms-list-for-user.json"
        ))
        .unwrap();
        let Update::All { rows, .. } =
            full(&serde_json::to_vec(&served["reply"]).unwrap()).unwrap()
        else {
            unreachable!()
        };
        let ids: Vec<&str> = rows.iter().map(|room| room.id.as_str()).collect();
        assert_eq!(ids, ["rm_desktop_channel"]);
        for (sample, count) in [
            (
                fixture!("shared-rooms-replies-v1/rooms-operator-v1/lifecycle/list.json"),
                3,
            ),
            // The person's own creation is beside the rows, still on its way.
            (
                fixture!(
                    "shared-rooms-replies-v1/rooms-operator-v1/lifecycle/list-create-sending.json"
                ),
                1,
            ),
            // And here turned down.
            (
                fixture!(
                    "shared-rooms-replies-v1/rooms-operator-v1/lifecycle/list-create-rejected.json"
                ),
                4,
            ),
            // Rooms whose copy is damaged stay in the list.
            (
                fixture!("shared-rooms-replies-v1/room-repair-v1/gapped-list.json"),
                3,
            ),
        ] {
            let exchange: Value = serde_json::from_str(sample).unwrap();
            assert_eq!(exchange["request"]["method"], Op::CoreRoomsList.name());
            assert_eq!(rooms(&exchange["reply"]).len(), count);
        }
        // An empty list is a list. Rows that are missing are not one.
        assert!(rooms(&serde_json::json!({ "rooms": [] })).is_empty());
        for unreadable in [
            serde_json::json!({ "pending": [] }),
            serde_json::json!({ "rooms": null }),
            serde_json::json!("rooms"),
        ] {
            assert!(full(&wrapped(&unreadable)).is_err(), "{unreadable}");
        }
    }

    #[test]
    fn the_room_list_rejects_bare_rows() {
        // Prefrontal used to send only rows. Require the envelope so an older
        // server cannot look like one that knows about pending creations.
        let bare = wrapped(&serde_json::json!([{
            "canPost": true, "headSeq": 1, "memberCount": 1,
            "room": {"roomId": "rm_desktop_channel", "mode": "channel", "state": "active"}
        }]));
        let result = decode_list(&bare);
        assert!(
            matches!(&result, Err(reason) if reason == "a room list without its rooms"),
            "bare room rows must be unreadable, not a room list"
        );
    }

    /// The set pinned under `fixtures/shared-rooms-replies-v1` is
    /// Prefrontal's bytes at the commit its README names: each folder's
    /// `SHA256SUMS` is the tag's own, and every file it lists matches it.
    #[test]
    fn the_shared_room_samples_are_the_tagged_bytes() {
        use sha2::{Digest as _, Sha256};
        let root = format!(
            "{}/../../fixtures/shared-rooms-replies-v1",
            env!("CARGO_MANIFEST_DIR")
        );
        for (folder, sums, files) in [
            (
                "desktop-operator-v1",
                "20ac981510dc8c03db92da3fb66fc0ed82f0fb334742f63417dfbeeeea8b76f4",
                36,
            ),
            (
                "room-repair-v1",
                "b35b099b549744ed3bc619c94c4a24323824e0e674463c82188e4b5e272588ad",
                8,
            ),
            (
                "rooms-operator-v1",
                "0036ec195ce67cfa0350fd4e55737c378aacd16287269b564124e4afe15e9b7f",
                5,
            ),
            (
                "rooms-operator-v1/invite",
                "55771fc01141bde97c0ec86823b7621c28b88ff175911547523b56d9802d2e52",
                11,
            ),
            (
                "rooms-operator-v1/lifecycle",
                "9a20bfef20e3a8a3b519c2988bd64684ea048d59acc73a0cda21143c1bea4f38",
                48,
            ),
            (
                "rooms-operator-v1/remove",
                "55b169b29fde809f5390455f602f39eff4e6597b34a10635ab862dd27b7ec3d8",
                7,
            ),
        ] {
            let manifest = std::fs::read(format!("{root}/{folder}/SHA256SUMS")).unwrap();
            assert_eq!(format!("{:x}", Sha256::digest(&manifest)), sums, "{folder}");
            let lines: Vec<&str> = std::str::from_utf8(&manifest).unwrap().lines().collect();
            assert_eq!(lines.len(), files, "{folder}");
            for line in lines {
                let (hash, name) = line.split_once("  ").unwrap();
                let bytes = std::fs::read(format!("{root}/{folder}/{name}")).unwrap();
                assert_eq!(
                    format!("{:x}", Sha256::digest(bytes)),
                    hash,
                    "{folder}/{name}"
                );
            }
        }
    }

    #[test]
    fn a_row_carries_the_persons_unread_and_mention_counts() {
        let sample = |text: &str| row(serde_json::from_str(text).unwrap()).unwrap();
        let unread = sample(fixture!("rooms-operator-read-v1/rooms-list-unread.json"));
        assert_eq!((unread.unread, unread.mentions), (Some(3), Some(1)));
        let after = sample(fixture!(
            "rooms-operator-read-v1/rooms-list-after-mark-read.json"
        ));
        assert_eq!(
            (after.unread, after.mentions),
            (Some(1), Some(0)),
            "only the @all post is left unread"
        );
        // Zero counts are counts; a Prefrontal that keeps none sends no count
        // members, which is not zero. Prefrontal's samples all carry counts
        // now, so the older row is the same row with its counts taken out.
        let exchange: Value =
            serde_json::from_str(fixture!("desktop-operator-v1/rooms-list-for-user.json")).unwrap();
        let mut served = exchange["reply"]["result"]["rooms"][0].clone();
        let current = row(served.clone()).unwrap();
        assert_eq!((current.unread, current.mentions), (Some(0), Some(0)));
        let counts = served.as_object_mut().unwrap();
        counts.remove("unreadCount");
        counts.remove("mentionCount");
        let older = row(served).unwrap();
        assert_eq!((older.unread, older.mentions), (None, None));
    }

    #[test]
    fn a_read_position_that_got_no_answer_is_sent_again_after_a_growing_pause() {
        let start = Instant::now();
        let mut marks = MarkedRead::default();
        let mut sent = Vec::new();
        for second in 0..20 {
            let now = start + Duration::from_secs(second);
            if marks.wants("rm", 7, now) {
                sent.push(second);
                marks.record("rm", 7);
                assert!(!marks.wants("rm", 7, now), "one at a time");
                marks.answered("rm", 7, true, now);
                assert!(marks.wake("rm", now).is_some());
                assert_eq!(marks.wake("rm", now), None, "named once");
            }
        }
        assert_eq!(sent, [0, 1, 3, 7, 15]);
        let now = start + Duration::from_secs(20);
        assert!(marks.wants("rm", 8, now), "a newer event goes at once");
        marks.record("rm", 8);
        marks.answered("rm", 7, true, now);
        marks.answered("rm", 8, false, now);
        let much_later = now + Duration::from_secs(4000);
        assert!(!marks.wants("rm", 8, much_later), "answered");
        assert_eq!(marks.wake("rm", much_later), None);
    }

    #[test]
    fn marking_read_sends_what_core_records_and_reads_its_counts() {
        for (file, moved) in [
            (fixture!("rooms-operator-read-v1/mark-read.json"), true),
            (
                fixture!("rooms-operator-read-v1/mark-read-older-through-seq.json"),
                false,
            ),
        ] {
            let exchange: Value = serde_json::from_str(file).unwrap();
            assert_eq!(exchange["request"]["method"], Op::CoreRoomMarkRead.name());
            let sent = &exchange["request"]["params"];
            let params = mark_read_params(
                sent["roomId"].as_str().unwrap(),
                sent["throughSeq"].as_u64().unwrap(),
            );
            assert_eq!(&params, sent, "the app sends what Prefrontal recorded");
            assert_eq!(exchange["reply"]["moved"], moved);
            assert_eq!(read_counts(&exchange["reply"]).unwrap(), (1, 0));
        }
    }

    #[test]
    fn a_room_read_names_its_members_and_who_is_in() {
        let reply: Value =
            serde_json::from_str(fixture!("rooms-operator-v1/channel-read.json")).unwrap();
        let (read, unreadable) = room_read(&reply).unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        assert!(read.can_post);
        let host = &read.members[0];
        assert_eq!(
            (host.name.as_str(), host.role.as_str(), host.entered),
            ("Host", "chair", true)
        );
        assert_eq!(
            read.events.first().map(|e| &e.what),
            Some(&Happening::Entered)
        );
        // An adjourned channel can be read but not posted in.
        let reply: Value =
            serde_json::from_str(fixture!("rooms-operator-v1/adjourned-channel-read.json"))
                .unwrap();
        assert!(!room_read(&reply).unwrap().0.can_post);
    }

    #[test]
    fn a_member_without_a_display_name_is_listed_by_its_id() {
        let member = |extra: Value| {
            let mut member = serde_json::json!({
                "identity": { "harness": "outside", "sessionId": "ses_guest" },
                "displayName": null,
                "role": "member",
            });
            member
                .as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            member
        };
        let snapshot = serde_json::json!({
            "enteredMembers": [{ "harness": "outside", "sessionId": "ses_guest" }],
            "members": [
                member(serde_json::json!({})),
                member(serde_json::json!({ "agentId": "agent_guest" })),
                member(serde_json::json!({ "displayName": "Guest", "agentId": "agent_guest" })),
                { "displayName": "No identity" },
            ],
        });
        let mut unreadable = Vec::new();
        let members = members_of(Some(&snapshot), &mut unreadable);
        let names: Vec<&str> = members.iter().map(|member| member.name.as_str()).collect();
        assert_eq!(names, ["ses_guest", "agent_guest", "Guest"]);
        assert!(members[0].entered, "it is still marked as in the room");
        assert_eq!(unreadable.len(), 1, "only a member without an identity");
    }

    #[test]
    fn a_post_mentioning_the_person_says_where_core_sent_it() {
        let mention: Value = serde_json::from_str(fixture!(
            "rooms-operator-read-v1/rooms-read-mention-event.json"
        ))
        .unwrap();
        let read = event(&mention).unwrap();
        assert_eq!(read.seq, 6);
        assert_eq!(read.deliver, Some(super::super::delivery::Deliver::Phone));
        // Any other event carries no decision.
        let mut plain = mention.clone();
        plain.as_object_mut().unwrap().remove("deliver");
        assert_eq!(event(&plain).unwrap().deliver, None);
    }

    #[test]
    fn a_post_is_sent_as_core_records_it() {
        let exchange: Value =
            serde_json::from_str(fixture!("desktop-operator-v1/rooms-post-as-person.json"))
                .unwrap();
        let sent = &exchange["request"]["params"];
        let params = post_params(
            sent["roomId"].as_str().unwrap(),
            sent["text"].as_str().unwrap(),
            sent["sendId"].as_str().unwrap(),
            sent["now"].as_i64().unwrap(),
            false,
        );
        assert_eq!(&params, sent, "the app sends what Prefrontal recorded");
        // An urgent post is Prefrontal's recorded one, which leaves out `now`.
        let recorded: Value =
            serde_json::from_str(fixture!("rooms-operator-v1/post-urgent.json")).unwrap();
        let sent = &recorded["request"]["params"];
        let mut urgent = post_params(
            sent["roomId"].as_str().unwrap(),
            sent["text"].as_str().unwrap(),
            sent["sendId"].as_str().unwrap(),
            1,
            true,
        );
        urgent.as_object_mut().unwrap().remove("now");
        assert_eq!(
            &urgent, sent,
            "an urgent post says so as Prefrontal records it"
        );
    }

    /// A file of Prefrontal's `lifecycle/` samples: the request the app sends
    /// and Prefrontal's reply, or its refusal.
    #[cfg(test)]
    fn lifecycle(name: &str) -> Value {
        let path = format!(
            "{}/../../fixtures/shared-rooms-replies-v1/rooms-operator-v1/lifecycle/{name}.json",
            env!("CARGO_MANIFEST_DIR")
        );
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap()
    }

    /// Prefrontal's refusal in a lifecycle sample, as a call would end with it.
    #[cfg(test)]
    fn refusal(name: &str) -> subc_client_rs::CallError {
        subc_client_rs::CallError::Module(
            serde_json::from_value(lifecycle(name)["error"].clone()).unwrap(),
        )
    }

    #[test]
    fn a_room_is_made_left_and_adjourned_as_core_records_it() {
        // The app asks as Prefrontal recorded it, apart from the member cap,
        // which it leaves to Prefrontal's default.
        let sent = &lifecycle("create")["request"]["params"];
        let params = create_params("  Fleet  ", false, &[], "create-phone-1");
        for (key, value) in params.as_object().unwrap() {
            assert_eq!(&sent[key], value, "{key}");
        }
        let left_out: Vec<&String> = sent
            .as_object()
            .unwrap()
            .keys()
            .filter(|key| params.get(key.as_str()).is_none())
            .collect();
        assert_eq!(left_out, ["member_cap"]);
        let open = create_params("Fleet", true, &["agent_1".into()], "s");
        assert_eq!(open["join_policy"], "open");
        assert_eq!(
            open["invitees"],
            serde_json::json!([{ "agent_id": "agent_1" }])
        );
        for (name, op) in [("leave", "rooms.leave"), ("adjourn", "rooms.adjourn")] {
            let exchange = lifecycle(name);
            let sent = &exchange["request"]["params"];
            assert_eq!(exchange["request"]["method"], op);
            assert_eq!(
                &room_action_params(
                    sent["roomId"].as_str().unwrap(),
                    sent["sendId"].as_str().unwrap()
                ),
                sent,
                "the app sends what Prefrontal recorded"
            );
        }
    }

    #[test]
    fn a_refused_room_action_says_why_and_an_unanswered_one_keeps_its_send_id() {
        let said = |name: &str| lifecycle_refusal(Op::CoreRoomCreate, &refusal(name));
        assert_eq!(
            said("title-empty"),
            NotDone::Refused("A room needs a title.".into())
        );
        assert_eq!(
            said("title-too-long"),
            NotDone::Refused("A room title can be at most 120 characters.".into())
        );
        assert_eq!(
            said("adjourned-refusal"),
            NotDone::Refused("The room has already ended.".into())
        );
        // An unrecognized refusal gives no reason for the app to name.
        assert_eq!(
            said("unknown-worker"),
            NotDone::Refused("This computer refused it.".into())
        );
        let lost = subc_client_rs::CallError::OutcomeUnknown("read timed out".into());
        assert!(matches!(
            lifecycle_refusal(Op::CoreRoomJoin, &lost),
            NotDone::Unknown(_)
        ));
    }

    // Only `invalid_state` with a whole `retry_after_ms` above zero in its
    // detail turns a creation away for a wait; the message is never read.
    // Every other code or shape of detail is an ordinary refusal, a
    // transient refusal keeps its busy words, and a lost answer stays
    // unknown.
    #[test]
    fn only_invalid_state_with_a_positive_whole_retry_after_ms_asks_a_creation_to_wait() {
        use serde_json::json;
        let created = |code: &str, detail: Option<Value>| {
            creation_outcome(Err(room_module_refusal(code, detail))).unwrap_err()
        };
        for millis in [1, 1_500, u64::MAX] {
            assert_eq!(
                created("invalid_state", Some(json!({"retry_after_ms": millis}))),
                NotCreated::NotReady {
                    retry_after: Duration::from_millis(millis)
                },
                "{millis}"
            );
        }
        assert_eq!(
            created(
                "invalid_state",
                Some(json!({"retry_after_ms": 250, "class": "permanent", "reason": "other"}))
            ),
            NotCreated::NotReady {
                retry_after: Duration::from_millis(250)
            },
            "other detail beside the hint"
        );
        let refused = NotCreated::Action(NotDone::Refused("This computer refused it.".into()));
        let past_u64: Value =
            serde_json::from_str(r#"{"retry_after_ms": 18446744073709551616}"#).unwrap();
        for detail in [
            None,
            Some(Value::Null),
            Some(json!({})),
            Some(json!(1_500)),
            Some(json!("1500")),
            Some(json!([1_500])),
            Some(json!({"retry_after_ms": 0})),
            Some(json!({"retry_after_ms": -1_500})),
            Some(json!({"retry_after_ms": 1_500.5})),
            Some(json!({"retry_after_ms": 1.5e3})),
            Some(json!({"retry_after_ms": "1500"})),
            Some(json!({"retry_after_ms": null})),
            Some(json!({"retry_after_ms": true})),
            Some(json!({"retry_after_ms": [1_500]})),
            Some(json!({"retry_after_ms": {"ms": 1_500}})),
            Some(json!({"retryAfterMs": 1_500})),
            Some(json!({"detail": {"retry_after_ms": 1_500}})),
            Some(past_u64),
        ] {
            assert_eq!(
                created("invalid_state", detail.clone()),
                refused,
                "{detail:?}"
            );
        }
        for code in [
            "busy",
            "conflict",
            "rate_limited",
            "INVALID_STATE",
            "invalid_state ",
        ] {
            assert_eq!(
                created(code, Some(json!({"retry_after_ms": 1_500}))),
                refused,
                "{code}"
            );
        }
        assert_eq!(
            created("invalid_state", Some(json!({"class": "transient"}))),
            NotCreated::Action(NotDone::Refused(crate::wire::BUSY_WRITE.into())),
            "a transient refusal with no hint"
        );
        let lost = CallError::OutcomeUnknown("read timed out".into());
        assert!(matches!(
            creation_outcome(Err(lost)),
            Err(NotCreated::Action(NotDone::Unknown(_)))
        ));
    }

    // The same hint on any other room write changes nothing: each reads it
    // exactly as it reads `invalid_state` with no detail.
    #[test]
    fn a_wait_hint_on_any_other_room_write_reads_as_the_bare_refusal() {
        use serde_json::json;
        let hinted =
            || room_module_refusal("invalid_state", Some(json!({"retry_after_ms": 1_500})));
        let bare = || room_module_refusal("invalid_state", None);
        let params = json!({"invitee": {"agent": "Invitee"}, "member": {"agent": "Member"}});
        for op in [
            Op::CoreRoomJoin,
            Op::CoreRoomLeave,
            Op::CoreRoomAdjourn,
            Op::CoreRoomInvite,
            Op::CoreRoomRemove,
        ] {
            assert_eq!(
                mutation_outcome(op, &params, Err(hinted())),
                mutation_outcome(op, &params, Err(bare())),
                "{}",
                op.name()
            );
        }
        assert_eq!(
            mutation_outcome(Op::CoreRoomJoin, &params, Err(hinted())),
            Err(NotDone::Refused("This computer refused it.".into()))
        );
        for op in [Op::CoreRoomPost, Op::CoreRoomSignal] {
            assert_eq!(
                post_outcome(op, Err(hinted())),
                post_outcome(op, Err(bare())),
                "{}",
                op.name()
            );
            assert!(matches!(
                post_outcome(op, Err(hinted())),
                Err(EventFailure::Refused(_))
            ));
        }
        assert_eq!(mark_outcome(Err(hinted())), mark_outcome(Err(bare())));
        assert_eq!(repair_outcome(Err(hinted())), repair_outcome(Err(bare())));
        assert_eq!(
            dismissal_outcome(Err(hinted())),
            dismissal_outcome(Err(bare()))
        );
    }

    #[cfg(test)]
    fn room_module_refusal(code: &str, detail: Option<Value>) -> CallError {
        let mut error = subc_protocol::ErrorBody::new(
            code,
            "WRONG-NAME is a test probe, so it can share a room only with members of its own test workspace.",
        );
        error.detail = detail;
        CallError::Module(error)
    }

    #[cfg(test)]
    fn room_refusal_reason(op: Op, error: CallError) -> String {
        if matches!(op, Op::CoreRoomPost | Op::CoreRoomSignal) {
            let Err(EventFailure::Refused(words)) = post_outcome(op, Err(error)) else {
                panic!("expected a definite refusal of {}", op.name());
            };
            return words;
        }
        let failure = if op == Op::CoreRoomCreate {
            match creation_outcome(Err(error)).unwrap_err() {
                NotCreated::Action(failure) => failure,
                other => panic!("expected a refused creation, got {other:?}"),
            }
        } else {
            mutation_outcome(
                op,
                &serde_json::json!({"invitee": {"agent": "Invitee"}, "member": {"agent": "Member"}}),
                Err(error),
            )
            .unwrap_err()
        };
        let NotDone::Refused(words) = failure else {
            panic!("expected a definite refusal of {}", op.name());
        };
        words
    }

    #[test]
    fn probe_room_mix_names_only_the_test_alfonso_in_the_refusal_detail() {
        use serde_json::json;
        let generic = "A test Fonso can only share rooms with members of its test workspace.";
        for op in [
            Op::CoreRoomCreate,
            Op::CoreRoomInvite,
            Op::CoreRoomJoin,
            Op::CoreRoomPost,
        ] {
            let mut detail = json!({"reason": "probe_room_mix", "probe_agent_id": "agent_123"});
            let reason =
                |detail| room_refusal_reason(op, room_module_refusal("forbidden", Some(detail)));
            assert_eq!(reason(detail.clone()), generic, "{}: missing", op.name());
            for bad in [
                json!("  "),
                json!({"name": "Trial B"}),
                json!("Trial\nB"),
                Value::Null,
            ] {
                detail["probe"] = bad;
                assert_eq!(
                    reason(detail.clone()),
                    generic,
                    "{}: {}",
                    op.name(),
                    detail["probe"]
                );
            }
            detail["probe"] = json!("  BAKERYTEST-B  ");
            assert_eq!(
                reason(detail),
                "BAKERYTEST-B is a test Fonso. It can only share rooms with members of its test workspace.",
                "{}: named",
                op.name()
            );
        }
    }

    #[test]
    fn probe_room_mix_requires_forbidden_and_the_structured_reason_on_supported_writes() {
        use serde_json::json;
        for (op, fallback) in [
            (Op::CoreRoomCreate, "This computer refused it."),
            (Op::CoreRoomInvite, "Invitee can’t be added to this room."),
            (Op::CoreRoomJoin, "This computer refused it."),
            (Op::CoreRoomPost, "this computer refused the post"),
        ] {
            for detail in [None, Some(json!({"reason": "other", "probe": "Trial B"}))] {
                assert_eq!(
                    room_refusal_reason(op, room_module_refusal("forbidden", detail)),
                    fallback,
                    "{}",
                    op.name()
                );
            }
        }
        let detail = json!({"reason": "probe_room_mix", "probe": "Trial B"});
        assert_eq!(
            room_refusal_reason(
                Op::CoreRoomJoin,
                room_module_refusal("join_policy_denied", Some(detail.clone()))
            ),
            "Only those invited can join this room."
        );
        for (op, fallback) in [
            (Op::CoreRoomLeave, "This computer refused it."),
            (
                Op::CoreRoomRemove,
                "Member can’t be removed from this room.",
            ),
            (Op::CoreRoomSignal, "This computer refused it."),
        ] {
            assert_eq!(
                room_refusal_reason(op, room_module_refusal("forbidden", Some(detail.clone()))),
                fallback,
                "{}",
                op.name()
            );
        }
    }

    #[test]
    fn an_invite_is_sent_as_core_records_it() {
        let exchange: Value =
            serde_json::from_str(fixture!("rooms-operator-v1/invite/success.json")).unwrap();
        let sent = &exchange["request"]["params"];
        let params = invite_params(
            sent["roomId"].as_str().unwrap(),
            sent["invitee"]["agent"].as_str().unwrap(),
        );
        assert_eq!(&params, sent, "the app sends what Prefrontal recorded");
    }

    #[test]
    fn a_removal_is_sent_as_core_records_it() {
        let exchange: Value =
            serde_json::from_str(fixture!("rooms-operator-v1/remove/success.json")).unwrap();
        let sent = &exchange["request"]["params"];
        let params = remove_params(
            sent["roomId"].as_str().unwrap(),
            sent["member"]["agent"].as_str().unwrap(),
            sent["sendId"].as_str().unwrap(),
        );
        assert_eq!(&params, sent, "the app sends what Prefrontal recorded");
    }

    #[test]
    fn an_earlier_window_goes_before_the_events_held() {
        let event = |seq: u64| RoomEvent {
            seq,
            send_id: None,
            at: None,
            author: None,
            written_on: None,
            what: Happening::Entered,
            deliver: None,
        };
        let read = |seqs: &[u64]| RoomRead {
            events: seqs.iter().copied().map(event).collect(),
            members: Vec::new(),
            can_post: true,
            served: seqs.last().copied().unwrap_or(0),
        };
        let mut held = read(&[5, 6, 7]);
        assert!(!held.has_start());
        // A window that overlaps what is held adds only what is older.
        held.prepend(read(&[2, 3, 4, 5]));
        assert_eq!(
            held.events.iter().map(|e| e.seq).collect::<Vec<_>>(),
            [2, 3, 4, 5, 6, 7]
        );
        held.prepend(read(&[1]));
        assert!(held.has_start());
    }

    #[test]
    fn a_signal_names_its_kind_and_the_post_it_answers() {
        // Prefrontal's read after an Agree on post 2: the signal event, and
        // the board's reaction cell for the person, each carry the post as
        // `targetSeq` beside their own `seq`. The app reads the post from
        // the event; the board only says what each member's latest reaction
        // was, which the app doesn't show, so here it is the check that the
        // two say the same.
        let reply = &lifecycle("local-signal-agree-timeline")["reply"];
        let (read, unreadable) = room_read(reply).unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        let signal = &read.events[0];
        assert_eq!(signal.send_id.as_deref(), Some("local-agree-on-post"));
        assert_eq!(
            signal.what,
            Happening::Signal {
                kind: "ACK_AGREE".into(),
                target: Some(2),
                note: None
            }
        );
        let cell = &reply["snapshot"]["board"][0]["cell"]["reaction"];
        assert_eq!(
            (cell["seq"].as_u64(), cell["targetSeq"].as_u64()),
            (Some(signal.seq), Some(2)),
            "the board's reaction is this signal, on the same post"
        );
        // Its beat is the newest post when the signal was given, not the
        // one it answers.
        assert_eq!(reply["events"][0]["body"]["beatSeq"], 8);
        // A signal naming no post, from an older computer or from before
        // signals named posts, answers none, whatever its beat.
        let mut older = reply["events"][0].clone();
        older.as_object_mut().unwrap().remove("targetSeq");
        older["body"].as_object_mut().unwrap().remove("targetSeq");
        assert!(matches!(
            event(&older).unwrap().what,
            Happening::Signal { target: None, .. }
        ));
    }

    #[test]
    fn an_agreement_is_sent_on_its_post_as_core_records_it() {
        for (name, seq) in [
            ("local-signal-agree-on-post", Some(2)),
            // A signal for the whole room, as before Prefrontal let a
            // signal name its post.
            ("local-signal-agree", None),
        ] {
            let exchange = lifecycle(name);
            let sent = &exchange["request"]["params"];
            assert_eq!(exchange["request"]["method"], Op::CoreRoomSignal.name());
            assert_eq!(
                signal_params(
                    sent["roomId"].as_str().unwrap(),
                    sent["kind"].as_str().unwrap(),
                    seq,
                    sent["sendId"].as_str().unwrap(),
                ),
                *sent,
                "{name}: the app sends what Prefrontal recorded"
            );
        }
    }

    #[test]
    fn a_catch_up_adds_each_event_once() {
        let reply: Value =
            serde_json::from_str(fixture!("rooms-operator-v1/channel-read.json")).unwrap();
        let (mut held, _) = room_read(&reply).unwrap();
        let (again, _) = room_read(&reply).unwrap();
        held.extend(again);
        assert_eq!(held.events.len(), 1);
    }

    #[test]
    fn the_watch_adds_rooms_and_takes_them_out() {
        let read = |bytes: &[u8]| match notice(bytes, "roomId", row).unwrap() {
            (Notice::Changes(update), unreadable) if unreadable.is_empty() => update,
            other => panic!("{other:?}"),
        };
        let mut rooms = Rooms::default();
        rooms.apply(read(fixture_bytes!("phone-watch-v1.3/rooms-changes.json")));
        assert!(rooms.rows.contains_key("rm_watch_one"));
        // The second notice adds a room and removes the first.
        rooms.apply(read(fixture_bytes!("phone-watch-v1.3/rooms-removed.json")));
        let ids: Vec<&String> = rooms.rows.keys().collect();
        assert_eq!(ids, ["rm_watch_two"]);
    }

    /// The room list's watch while a room the person made is on its way,
    /// turned down, and then made, from Prefrontal's
    /// `rooms-operator-vectors-v1.10`. The first two notices change no row:
    /// they carry `pending` alone, which this app does not show yet. Each
    /// still names every room the person has, and that is what keeps the
    /// rooms held, since a room a notice's list leaves out has left. The
    /// third brings the new room's row.
    #[test]
    fn a_watch_notice_about_a_room_being_made_keeps_the_rooms_held() {
        let read = |text: &str| {
            let sample: Value = serde_json::from_str(text).unwrap();
            assert_eq!(sample["request"]["method"], Op::CoreRoomsWatch.name());
            let body = serde_json::to_vec(&sample["notice"]).unwrap();
            match notice(&body, "roomId", row).unwrap() {
                (Notice::Changes(update), unreadable) if unreadable.is_empty() => update,
                other => panic!("{other:?}"),
            }
        };
        // The one room the samples' person has, as a full read left it.
        let mut held = sample_room();
        held.id = "rm_shared_release".into();
        let mut rooms = Rooms::default();
        rooms.apply(Update::All {
            rows: vec![held],
            at: None,
        });
        for unfinished in [
            fixture!(
                "shared-rooms-replies-v1/rooms-operator-v1/lifecycle/watch-create-sending.json"
            ),
            fixture!(
                "shared-rooms-replies-v1/rooms-operator-v1/lifecycle/watch-create-rejected.json"
            ),
        ] {
            let sample: Value = serde_json::from_str(unfinished).unwrap();
            assert_eq!(sample["notice"]["changed"], serde_json::json!([]));
            assert_eq!(sample["notice"]["pending"].as_array().unwrap().len(), 1);
            rooms.apply(read(unfinished));
            let ids: Vec<&String> = rooms.rows.keys().collect();
            assert_eq!(ids, ["rm_shared_release"]);
        }
        rooms.apply(read(fixture!(
            "shared-rooms-replies-v1/rooms-operator-v1/lifecycle/watch-create-committed.json"
        )));
        let mut ids: Vec<&str> = rooms.rows.keys().map(String::as_str).collect();
        ids.sort_unstable();
        assert_eq!(ids, ["<watch-committed-room-id>", "rm_shared_release"]);
    }
}
