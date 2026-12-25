//! Receipts for room writes, and the fields room reads carry when a hub
//! orders events across computers.
//!
//! A write to a room on one computer can commit immediately. For a shared
//! room the hub can order the write or turn it down later, so the person's
//! reads list the write as pending until then. A computer whose copy of the
//! room no longer matches the hub's order says so with a fault.

use std::collections::BTreeMap;

use serde_json::Value;
use subc_client_rs::CallError;

use super::{RoomEvent, event};

/// What Prefrontal knows about a write it has taken for a shared room.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WriteState {
    /// The hub ordered the write.
    Committed,
    /// The hub turned the write down, with its reason code.
    Rejected(RejectionReason),
    /// Prefrontal holds the write but the hub has not ordered it yet.
    Sending,
    /// An unrecognized state, kept as text and treated as unfinished.
    Other(String),
}

impl WriteState {
    fn read(value: &Value) -> Result<Self, String> {
        Ok(match required_text(value, "state")? {
            "committed" => Self::Committed,
            "rejected" => Self::Rejected(RejectionReason::of(required_text(value, "reason")?)),
            "sending" => Self::Sending,
            other => {
                log_line!("rooms: unrecognized shared write state {other:?}");
                Self::Other(other.into())
            }
        })
    }

    /// Whether the write is still on its way. A new state word is not proof
    /// of failure: Prefrontal has already taken the write.
    pub fn is_on_its_way(&self) -> bool {
        matches!(self, Self::Sending | Self::Other(_))
    }
}

macro_rules! rejection_reasons {
    ($($(#[$doc:meta])* $variant:ident => $code:literal),+ $(,)?) => {
        /// The code for a rejected shared write, without the server's wording.
        #[derive(Clone, Debug, PartialEq, Eq)]
        pub enum RejectionReason {
            $($(#[$doc])* $variant,)+
            /// A newer code, preserved so readers can distinguish it.
            Other(String),
        }

        impl RejectionReason {
            fn of(code: &str) -> Self {
                match code {
                    $($code => Self::$variant,)+
                    other => Self::Other(other.into()),
                }
            }

            /// The exact code Prefrontal sent, including unrecognized codes.
            pub fn code(&self) -> &str {
                match self {
                    $(Self::$variant => $code,)+
                    Self::Other(code) => code,
                }
            }
        }
    };
}

rejection_reasons! {
    /// The room or member already exists with different settings.
    AlreadyExists => "already_exists",
    /// The room was closed before the write applied.
    Terminal => "terminal",
    /// The sender was not a member when the write applied.
    UnknownMember => "unknown_member",
    /// The sender was not allowed to make the write.
    Forbidden => "forbidden",
    /// The room's state did not allow the write.
    InvalidState => "invalid_state",
    /// The write referred to something that was no longer there.
    InvalidRequest => "invalid_request",
    /// The sender exceeded the posting rate for the room.
    RateLimited => "rate_limited",
    /// The right to speak in the meeting had changed before the write applied.
    StaleLease => "stale_lease",
    /// The room's member limit was reached or invalid.
    MemberLimit => "member_limit",
    /// The change would leave the meeting with an invalid quorum.
    Validation => "validation",
    /// The write would schedule too many deadlines.
    DriverCapExceeded => "driver_cap_exceeded",
    /// The write did not match the kind of room.
    WrongKind => "wrong_kind",
    /// The post was too large to accept.
    PayloadTooLarge => "payload_too_large",
    /// The room no longer existed when the write applied.
    NotFound => "not_found",
    /// A repair dropped the write before it could apply.
    RoomRepaired => "room_repaired",
}

/// Acknowledgment that Prefrontal took a room write, not necessarily
/// that the hub applied it. Sending the request again with the `sendId` it
/// first went out with returns the same receipt, with its state as it is now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    /// The room the write is for, even if still being created.
    pub room_id: String,
    /// The write's identifier, shared with its pending entry and event.
    pub event_id: String,
    /// The last state Prefrontal reported for this write.
    pub state: WriteState,
}

impl Receipt {
    /// Whether Prefrontal holds the write without a final outcome yet.
    pub fn is_on_its_way(&self) -> bool {
        self.state.is_on_its_way()
    }
}

/// A write reply must name the room, the event and the write's state.
pub fn receipt(value: &Value) -> Result<Receipt, String> {
    Ok(Receipt {
        room_id: required_text(value, "roomId")?.into(),
        event_id: required_text(value, "eventId")?.into(),
        state: WriteState::read(value)?,
    })
}

/// A room the person is making, from the room list or its watch. In these
/// entries, `kind` is the kind of room, not a kind of write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingCreation {
    /// The room ID reserved for the creation, not necessarily a listed room.
    pub room_id: String,
    /// The creation's ID, also sent in its receipt.
    pub event_id: String,
    /// The proposed room's title, before the room has a list row.
    pub title: String,
    /// The kind of room to be made, kept as Prefrontal sent it.
    pub kind: String,
    /// Whether the creation has applied, is unfinished, or was turned down.
    pub state: WriteState,
    /// The `sendId` the app chose for the request, when it sent one. With it
    /// an app that was restarted can tell which of its own requests this is.
    pub send_id: Option<String>,
    /// Why the hub can't order the creation now. Prefrontal sends it only on
    /// an unfinished entry while this computer's hub is not working.
    pub waiting: Option<HubState>,
}

/// The person's own write in a room read or event watch. In these entries,
/// `kind` is the kind of write, not the kind of room.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingWrite {
    /// The write's ID, also sent in its receipt.
    pub event_id: String,
    /// When the person made the write, in Prefrontal's milliseconds.
    pub created_at: i64,
    /// The operation and any content Prefrontal gives for it.
    pub kind: PendingWriteKind,
    /// Whether the write has applied, is unfinished, or was turned down.
    pub state: WriteState,
    /// The `sendId` the app chose for the request, when it sent one.
    pub send_id: Option<String>,
    /// Why the hub can't order the write now. Prefrontal sends it only on an
    /// unfinished entry while this computer's hub is not working.
    pub waiting: Option<HubState>,
}

/// Whom a pending invitation names. Prefrontal leaves out what it does not
/// have, so either member can be missing, and both can.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Invitee {
    /// The invited agent's ID in the fleet's registry of agents.
    pub agent_id: Option<String>,
    /// The name the invitation showed: the one the inviter gave, or else the
    /// agent's registry name at the time it was invited.
    pub display_name: Option<String>,
}

/// The write kind in a room's own pending entries. The entry belongs to the
/// reader: Prefrontal lists only the person's own writes and names no author.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PendingWriteKind {
    /// A post, with its words for the reader's own post in the room.
    Post(String),
    /// An invitation. `None` when the entry does not say whom it names, as
    /// entries recorded before Prefrontal added the invitee do not.
    Invite(Option<Invitee>),
    /// The person's request to leave the room.
    Leave,
    /// A newer kind of write, kept so the entry is not lost.
    Other(String),
}

/// Reads the person's pending room creations beside `rooms` in a list reply
/// or at the top level of a list watch change notice. Both contain the whole
/// pending list, and Prefrontal omits it when empty. Unreadable entries are
/// logged and skipped.
pub fn pending_creations(value: &Value) -> Result<Vec<PendingCreation>, String> {
    pending_entries(value, |entry| {
        Ok(PendingCreation {
            room_id: required_text(entry, "roomId")?.into(),
            event_id: required_text(entry, "eventId")?.into(),
            title: required_text(entry, "title")?.into(),
            kind: required_text(entry, "kind")?.into(),
            state: WriteState::read(entry)?,
            send_id: optional_text(entry, "sendId"),
            waiting: waiting(entry),
        })
    })
}

fn pending_writes(value: &Value) -> Result<Vec<PendingWrite>, String> {
    pending_entries(value, |entry| {
        let kind = match required_text(entry, "kind")? {
            "post" => PendingWriteKind::Post(required_text(entry, "text")?.into()),
            "invite" => PendingWriteKind::Invite(invitee(entry)),
            "leave" => PendingWriteKind::Leave,
            other => PendingWriteKind::Other(other.into()),
        };
        Ok(PendingWrite {
            event_id: required_text(entry, "eventId")?.into(),
            created_at: entry
                .get("createdAt")
                .and_then(Value::as_i64)
                .ok_or("missing integer field createdAt")?,
            kind,
            state: WriteState::read(entry)?,
            send_id: optional_text(entry, "sendId"),
            waiting: waiting(entry),
        })
    })
}

fn invitee(entry: &Value) -> Option<Invitee> {
    let invitee = entry.get("invitee")?;
    if !invitee.is_object() {
        log_line!("rooms: a pending invitation's invitee is not an object");
        return None;
    }
    Some(Invitee {
        agent_id: optional_text(invitee, "agentId"),
        display_name: optional_text(invitee, "displayName"),
    })
}

fn pending_entries<T>(
    value: &Value,
    read: impl Fn(&Value) -> Result<T, String>,
) -> Result<Vec<T>, String> {
    let Some(entries) = value.get("pending") else {
        return Ok(Vec::new());
    };
    let entries = entries.as_array().ok_or("pending is not a list")?;
    let mut pending = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        match read(entry) {
            Ok(entry) => pending.push(entry),
            Err(error) => log_line!("rooms: skipped pending entry {index}: {error}"),
        }
    }
    Ok(pending)
}

/// Why this computer's hub, which puts shared rooms' events in order, is not
/// doing so now. Writes the person makes meanwhile are held, not lost.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HubState {
    /// This computer has no hub yet.
    NotSetUp,
    /// The hub is set up but can't be reached.
    Unreachable,
    /// The hub is being moved to another computer.
    Moving,
    /// A newer state word. The hub is still not working, so writes wait.
    Other(String),
}

impl HubState {
    fn of(word: &str) -> Self {
        match word {
            "not_set_up" => Self::NotSetUp,
            "unreachable" => Self::Unreachable,
            "moving" => Self::Moving,
            other => Self::Other(other.into()),
        }
    }
}

/// Reads `hub.state` from a room list reply, a room read, or a change notice
/// of either one's watch. `None` is a working hub: Prefrontal leaves `hub`
/// out then, and a room kept on this computer alone never has it. Each
/// notice states the hub as it is now, so a notice without `hub` ends an
/// earlier one's state.
pub fn hub_state(value: &Value) -> Result<Option<HubState>, String> {
    let Some(hub) = value.get("hub") else {
        return Ok(None);
    };
    Ok(Some(HubState::of(required_text(hub, "state")?)))
}

/// The `waiting` word of a pending entry. A value that isn't text is logged
/// and read as absent, so the entry itself is kept.
fn waiting(entry: &Value) -> Option<HubState> {
    let word = entry.get("waiting")?;
    let Some(word) = word.as_str() else {
        log_line!("rooms: a pending entry's waiting is not text");
        return None;
    };
    Some(HubState::of(word))
}

/// Damage Prefrontal reports in this computer's copy of a shared room.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HubFault {
    /// More than one event claimed the same place in the room's history.
    Collided,
    /// The copy is missing history needed to follow the hub.
    Gapped,
    /// A newer fault word; the room is still damaged.
    Other(String),
}

/// Reads `hubFault` from the list row itself, not its nested `room` object.
/// Prefrontal leaves it out when the copy is healthy.
pub fn list_row_fault(row: &Value) -> Result<Option<HubFault>, String> {
    hub_fault(Some(row))
}

fn hub_fault(value: Option<&Value>) -> Result<Option<HubFault>, String> {
    let Some(fault) = value.and_then(|value| value.get("hubFault")) else {
        return Ok(None);
    };
    Ok(Some(
        match fault.as_str().ok_or("hubFault is not text")? {
            "collided" => HubFault::Collided,
            "gapped" => HubFault::Gapped,
            other => HubFault::Other(other.into()),
        },
    ))
}

/// Shared-room fields in a detail read, beside the existing event and member
/// reader. Keeping them separate lets callers read either form of room.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoomReadExtras {
    /// The person's own pending writes. Omitted on the wire when empty.
    pub pending: Vec<PendingWrite>,
    /// Why this computer can't order shared-room writes, when the hub is away.
    pub hub: Option<HubState>,
    /// Damage in `snapshot.room`, absent on a healthy copy.
    pub hub_fault: Option<HubFault>,
    /// Event IDs by sequence, when supplied, to match committed events to
    /// their earlier receipts or pending entries.
    pub event_ids: BTreeMap<u64, String>,
}

/// Reads the shared fields from the value inside a `rooms.read_for_user`
/// success reply. Prefrontal omits an empty `pending` list; unreadable
/// entries are logged and skipped without losing the ones that can be read.
pub fn room_read_extras(value: &Value) -> Result<RoomReadExtras, String> {
    let event_ids = value
        .get("events")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|event| Some((event.get("seq")?.as_u64()?, event_id(event)?)))
        .collect();
    Ok(RoomReadExtras {
        event_ids,
        pending: pending_writes(value)?,
        hub: hub_state(value)?,
        hub_fault: hub_fault(value.get("snapshot").and_then(|v| v.get("room")))?,
    })
}

/// An event served by the posts watch. Its ID connects the event to the
/// shared write that caused it, when Prefrontal includes the ID.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WatchedEvent {
    /// The event's ID, the one its receipt and its pending entry carried. It
    /// is neither the event's place in the room (`seq`) nor the `sendId` the
    /// app chose for the request.
    pub event_id: Option<String>,
    /// The event, decoded as on a room read.
    pub event: RoomEvent,
}

/// A change notice from `rooms.posts_watch`, which serves all kinds of room
/// events and the reader's whole pending list, even if no new event arrived.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostsWatchChanges {
    /// The sequence Prefrontal served through, not a count of events.
    pub served_seq: u64,
    /// Whether the person may post now.
    pub can_post: bool,
    /// Whether the person may acknowledge now.
    pub can_ack: bool,
    /// Events the notice serves, in sequence order.
    pub events: Vec<WatchedEvent>,
    /// The entire pending list, not just writes changed since the last notice.
    pub pending: Vec<PendingWrite>,
    /// The current hub state, even when no events changed.
    pub hub: Option<HubState>,
}

/// Reads the body of a `rooms.posts_watch` change notice. Prefrontal omits
/// `pending` when empty; a bad event or pending entry does not hide the rest.
pub fn posts_watch_changes(notice: &Value) -> Result<PostsWatchChanges, String> {
    if required_text(notice, "kind")? != "changes" {
        return Err("not a room posts watch change notice".into());
    }
    let values = notice
        .get("events")
        .and_then(Value::as_array)
        .ok_or("missing events list")?;
    let mut events = Vec::new();
    for value in values {
        match event(value) {
            Ok(event) => events.push(WatchedEvent {
                event_id: event_id(value),
                event,
            }),
            Err(error) => log_line!("rooms: skipped posts watch event: {error}"),
        }
    }
    events.sort_by_key(|change| change.event.seq);
    let boolean = |field: &str| {
        notice
            .get(field)
            .and_then(Value::as_bool)
            .ok_or_else(|| format!("missing boolean field {field}"))
    };
    Ok(PostsWatchChanges {
        served_seq: notice
            .get("servedSeq")
            .and_then(Value::as_u64)
            .ok_or("missing served sequence")?,
        can_post: boolean("canPost")?,
        can_ack: boolean("canAck")?,
        events,
        pending: pending_writes(notice)?,
        hub: hub_state(notice)?,
    })
}

/// What Prefrontal reported for an attempt to repair a copy of a shared room.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RepairOutcome {
    /// The room was healthy, so Prefrontal refused to start a repair.
    HealthyRefusal,
    /// A repair for the room was already running.
    InProgress,
    /// Repair was refused because the call did not come from the person.
    OperatorRequired,
    /// Prefrontal kept the room and its history on this computer only.
    KeptLocal {
        /// The room that is now local to this computer.
        room_id: String,
    },
    /// Prefrontal started rebuilding the copy; replay is not yet complete.
    RebuildingCopy {
        /// The room whose copy is being rebuilt.
        room_id: String,
    },
}

/// Reads an answer to `rooms.repair` from the success value or the call's
/// error. Refusals are identified by their codes, never by their messages.
pub fn repair_reply(reply: Result<&Value, &CallError>) -> Result<RepairOutcome, String> {
    match reply {
        Ok(value) => {
            let room_id = required_text(value, "roomId")?.into();
            match required_text(value, "outcome")? {
                "kept_local" => Ok(RepairOutcome::KeptLocal { room_id }),
                "rebuilding_copy" => Ok(RepairOutcome::RebuildingCopy { room_id }),
                other => Err(format!("unknown repair outcome {other:?}")),
            }
        }
        Err(CallError::Module(refusal)) => match refusal.code.as_str() {
            "room_not_damaged" => Ok(RepairOutcome::HealthyRefusal),
            "room_repair_in_progress" => Ok(RepairOutcome::InProgress),
            "operator_route_required" => Ok(RepairOutcome::OperatorRequired),
            other => Err(format!("unknown repair refusal code {other:?}")),
        },
        Err(_) => Err(concat!("not a repair reply from ", crate::module_name!(PREFRONTAL)).into()),
    }
}

/// Whether a call was refused because its room's create has not applied yet.
/// Only Prefrontal's error code establishes this, not its message text.
pub fn is_room_create_pending(error: &CallError) -> bool {
    matches!(error, CallError::Module(refusal) if refusal.code == "room_create_pending")
}

fn required_text<'a>(value: &'a Value, field: &str) -> Result<&'a str, String> {
    value
        .get(field)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("missing text field {field}"))
}

/// A member Prefrontal leaves out when it has nothing to say. One that is
/// present but not text is logged and read as left out: these members only
/// add to an entry, and the person's own write must not vanish from the room
/// because a name or a key beside it could not be read.
fn optional_text(value: &Value, field: &str) -> Option<String> {
    match value.get(field)? {
        Value::String(text) => Some(text.clone()),
        _ => {
            log_line!("rooms: a pending entry's {field} is not text");
            None
        }
    }
}

fn event_id(value: &Value) -> Option<String> {
    value
        .get("eventId")
        .and_then(Value::as_str)
        .map(str::to_string)
}

#[cfg(test)]
mod tests;
