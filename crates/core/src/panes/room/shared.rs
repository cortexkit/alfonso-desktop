//! Words and controls for a shared room whose writes don't return new contents.

use crate::gate::Operation;
use crate::wire::rooms::shared::{
    HubState, PendingCreation, PendingWrite, PendingWriteKind, RejectionReason, RepairOutcome,
    WriteState,
};
use crate::wire::rooms::{
    Creations, Dismissal, Dismissals, PendingSend, RepairStatus, RoomFeed, Rooms,
};
use crate::wire::{Op, outbox::SendState};

use super::Row;

pub const NOT_SYNCING: &str = "Not syncing with your other computers";
pub const STOPPED_SYNCING: &str = "This room stopped syncing with your other computers.";
pub const REPAIR_QUESTION: &str = "Repair this room? This computer chooses how. It can keep the room on this computer only, for good, or copy the room again.";
pub const CREATING: &str = "Creating the room…";
pub const COULD_NOT_REMOVE: &str = "Couldn't be removed.";
pub const REPAIR: &str = "Repair";
pub const CANCEL: &str = "Cancel";
pub const EDIT: &str = "Edit";
pub const DELETE: &str = "Delete";
pub const DISMISS: &str = "Dismiss";
pub const WAITING_FOR_HUB: &str = "Waiting for your main computer";

pub fn hub_line(state: &HubState) -> &str {
    match state {
        HubState::NotSetUp => "No main computer is set up yet. Shared rooms wait for one.",
        HubState::Unreachable => {
            "This computer can’t reach your main computer. Shared rooms wait until it can."
        }
        HubState::Moving => {
            "Another computer is becoming your main computer. Shared rooms wait until that’s done."
        }
        HubState::Other(_) => "Shared rooms are waiting for your main computer.",
    }
}

#[derive(Clone, Copy)]
pub enum Write {
    Post { reply: bool },
    Create,
    Invite,
    Leave { meeting: bool },
    Join,
    Other,
}

/// Reasons come from codes, never from the module's error sentence.
pub fn reason_line(reason: &RejectionReason, write: Write) -> &'static str {
    use RejectionReason::*;
    match (reason, write) {
        (Terminal, _) => "The room has closed.",
        (UnknownMember, _) => "You're no longer in this room.",
        (Forbidden, _) => "You don't have permission to do that here.",
        (InvalidState, _) => "The room can't take that right now.",
        (InvalidRequest, Write::Post { reply: true }) => "The post it replies to is gone.",
        (RateLimited, _) => "You posted too fast. Wait a moment, then send it again.",
        (StaleLease, _) => "The floor moved to someone else first.",
        (MemberLimit, Write::Invite | Write::Join) => "The room is full.",
        (MemberLimit, Write::Create) => "The member limit isn't valid for this room.",
        (Validation, Write::Leave { meeting: true }) => {
            "That would leave the meeting unable to continue."
        }
        (DriverCapExceeded, _) => "Try again shortly.",
        (WrongKind, _) => "That doesn't match this kind of room.",
        (PayloadTooLarge, _) => "The message is too long.",
        (NotFound, _) => "The room no longer exists.",
        (RoomRepaired, _) => {
            "Dropped when the room was repaired. Send it again if you still want it."
        }
        (AlreadyExists, _) => "It already exists with different settings.",
        _ => "This computer didn't accept it.",
    }
}

pub fn dismiss(key: &Dismissal) -> Operation {
    Operation {
        kind: Op::CoreRoomDismissRejected.name(),
        target: key.room.clone(),
        choice: key.send_id.clone(),
    }
}

/// Repair can be confirmed only while its confirmation is open for this room.
#[derive(Default)]
pub struct RepairQuestion {
    room: Option<String>,
    /// How many times the question has been asked. A confirmation waiting
    /// on one asking must not stand for a later one, even for the same
    /// room after Cancel.
    asked: u64,
}

impl RepairQuestion {
    pub fn ask(&mut self, room: &str) {
        self.room = Some(room.into());
        self.asked += 1;
    }
    pub fn cancel(&mut self) {
        self.room = None;
    }
    /// Which asking of the question is open for `room`, if one is.
    pub fn asking(&self, room: &str) -> Option<u64> {
        (self.room.as_deref() == Some(room)).then_some(self.asked)
    }
    pub fn operation(&self, room: &str) -> Option<Operation> {
        (self.room.as_deref() == Some(room)).then(|| Operation {
            kind: Op::CoreRoomRepair.name(),
            target: room.into(),
            choice: REPAIR.into(),
        })
    }
}

pub fn repair_line(status: &RepairStatus) -> Option<&str> {
    use RepairOutcome::*;
    Some(match status {
        RepairStatus::Sending => return None,
        RepairStatus::Failed(line) => line,
        RepairStatus::Answered(KeptLocal { .. }) => {
            "Repaired. This room now lives only on this computer."
        }
        RepairStatus::Answered(RebuildingCopy { .. }) => {
            "Repairing. This computer is copying the room again."
        }
        RepairStatus::Answered(HealthyRefusal) => "This room doesn't need a repair.",
        RepairStatus::Answered(InProgress) => "A repair is already running.",
        RepairStatus::Answered(OperatorRequired) => "This computer didn't accept it.",
    })
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Delivery {
    pub line: String,
    pub reason: Option<&'static str>,
    pub dismiss: Option<Dismissal>,
    pub remove_failure: Option<String>,
}

fn delivery(line: impl Into<String>) -> Delivery {
    Delivery {
        line: line.into(),
        reason: None,
        dismiss: None,
        remove_failure: None,
    }
}

fn refused(
    line: &str,
    reason: &RejectionReason,
    write: Write,
    room: &str,
    send_id: Option<&str>,
    dismissals: &Dismissals,
) -> Option<Delivery> {
    let dismiss = Dismissal::new(room, send_id);
    if dismiss.as_ref().is_some_and(|key| dismissals.hidden(key)) {
        return None;
    }
    let remove_failure = dismiss
        .as_ref()
        .and_then(|key| dismissals.failure(key))
        .map(str::to_owned);
    let words = reason_line(reason, write);
    let already_left = matches!(
        (write, reason),
        (Write::Leave { .. }, RejectionReason::UnknownMember)
    );
    Some(Delivery {
        line: if already_left { words } else { line }.into(),
        reason: (!already_left).then_some(words),
        dismiss,
        remove_failure,
    })
}

pub(crate) fn creating(waiting: bool) -> &'static str {
    if waiting {
        WAITING_FOR_HUB
    } else {
        "Creating…"
    }
}

/// The creation still listed under the room and send id of `offered`'s
/// Dismiss whose status is still `offered`, as the room list and the Room
/// pane draw it. `hub_away` says whether the room list reports the hub
/// away. Only that one creation's status is worked out.
pub fn offered_creation<'a>(
    creations: &'a Creations,
    rooms: &'a Rooms,
    hub_away: bool,
    dismissals: &Dismissals,
    offered: &Delivery,
) -> Option<&'a PendingCreation> {
    let key = offered.dismiss.as_ref()?;
    creations.entries(rooms).find(|entry| {
        entry.room_id == key.room
            && entry.send_id.as_deref() == Some(key.send_id.as_str())
            && creation_delivery(entry, creations.unlisted(entry) && hub_away, dismissals).as_ref()
                == Some(offered)
    })
}

pub fn creation_delivery(
    creation: &PendingCreation,
    unlisted_hub_wait: bool,
    dismissals: &Dismissals,
) -> Option<Delivery> {
    match &creation.state {
        WriteState::Rejected(reason) => refused(
            "Couldn't be created",
            reason,
            Write::Create,
            &creation.room_id,
            creation.send_id.as_deref(),
            dismissals,
        ),
        state => Some(delivery(creating(
            state.is_on_its_way() && (creation.waiting.is_some() || unlisted_hub_wait),
        ))),
    }
}

fn post_delivery(
    state: &WriteState,
    waiting: bool,
    is_reply: bool,
    room: &str,
    send_id: Option<&str>,
    dismissals: &Dismissals,
) -> Option<Delivery> {
    match state {
        WriteState::Rejected(reason) => refused(
            "Couldn't be sent",
            reason,
            Write::Post { reply: is_reply },
            room,
            send_id,
            dismissals,
        ),
        WriteState::Committed => Some(delivery("Sent")),
        _ if waiting => Some(delivery(WAITING_FOR_HUB)),
        _ => Some(delivery("Sending…")),
    }
}

fn post_key(event_id: &str) -> String {
    format!("shared-{event_id}")
}

/// Adds the posts still on their way: a shared room's from what the read
/// lists as pending, and this app's own that no read has listed yet.
pub fn with_room_sending(
    rows: &mut Vec<(String, Row)>,
    feed: &RoomFeed,
    local: &[crate::wire::rooms::PendingSend],
    room: &str,
    dismissals: &Dismissals,
    now: i64,
    zone: crate::clock::Zone,
) {
    for pending in own_posts(local, room, dismissals) {
        super::posting::append_post(
            rows,
            &pending.id,
            pending.params["text"].as_str().unwrap_or_default(),
            pending.params["now"].as_i64(),
            pending.params["urgent"].as_bool().unwrap_or(false),
            now,
            zone,
        );
    }
    for (pending, text) in read_posts(feed, room, dismissals) {
        super::posting::append_post(
            rows,
            &post_key(&pending.event_id),
            text,
            Some(pending.created_at),
            false,
            now,
            zone,
        );
    }
}

/// The ids [`with_room_sending`] adds posts under, in its order.
pub fn posts_on_their_way(
    feed: &RoomFeed,
    local: &[PendingSend],
    room: &str,
    dismissals: &Dismissals,
) -> Vec<String> {
    own_posts(local, room, dismissals)
        .map(|pending| pending.id.clone())
        .chain(read_posts(feed, room, dismissals).map(|(pending, _)| post_key(&pending.event_id)))
        .collect()
}

/// This app's own posts to `room` that no read has listed yet, without the
/// refused ones the person put away.
fn own_posts<'a>(
    local: &'a [PendingSend],
    room: &'a str,
    dismissals: &'a Dismissals,
) -> impl Iterator<Item = &'a PendingSend> {
    local
        .iter()
        .filter(move |pending| pending.room == room && pending.op == Op::CoreRoomPost)
        .filter(move |pending| {
            pending.receipt_state().is_none_or(|state| {
                post_delivery(
                    state,
                    false,
                    pending.params["replyToSeq"].is_number(),
                    room,
                    Some(&pending.id),
                    dismissals,
                )
                .is_some()
            })
        })
}

/// The posts the read of `room` lists as pending, each with its words,
/// without the refused ones the person put away.
fn read_posts<'a>(
    feed: &'a RoomFeed,
    room: &'a str,
    dismissals: &'a Dismissals,
) -> impl Iterator<Item = (&'a PendingWrite, &'a str)> {
    let read = if feed.room.as_deref() == Some(room) {
        feed.shared_pending()
    } else {
        &[]
    };
    read.iter().filter_map(move |pending| {
        let PendingWriteKind::Post(text) = &pending.kind else {
            return None;
        };
        post_delivery(
            &pending.state,
            false,
            false,
            room,
            pending.send_id.as_deref(),
            dismissals,
        )?;
        Some((pending, text.as_str()))
    })
}

fn unlisted_hub_wait(feed: &RoomFeed, send: &crate::wire::rooms::PendingSend) -> bool {
    feed.room.as_deref() == Some(&send.room)
        && feed.hub_state().is_some()
        && matches!(send.state, SendState::Sending | SendState::Held)
}

/// A status for a post held by a shared-room receipt or read, or one we
/// have just sent to a room whose hub is away.
pub fn shared_post(
    feed: &RoomFeed,
    local: &[crate::wire::rooms::PendingSend],
    id: &str,
    dismissals: &Dismissals,
) -> Option<(Delivery, String)> {
    if let Some(local) = local.iter().find(|send| send.id == id) {
        let waiting = unlisted_hub_wait(feed, local);
        let state = local
            .receipt_state()
            .or(waiting.then_some(&WriteState::Sending))?;
        return post_delivery(
            state,
            waiting,
            local.params["replyToSeq"].is_number(),
            &local.room,
            Some(id),
            dismissals,
        )
        .map(|status| {
            (
                status,
                local.params["text"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            )
        });
    }
    let event = id.strip_prefix("shared-")?;
    let pending = feed
        .shared_pending()
        .iter()
        .find(|pending| pending.event_id == event)?;
    let PendingWriteKind::Post(text) = &pending.kind else {
        return None;
    };
    post_delivery(
        &pending.state,
        pending.waiting.is_some(),
        false,
        feed.room.as_deref()?,
        pending.send_id.as_deref(),
        dismissals,
    )
    .map(|status| (status, text.clone()))
}

/// Whether the person's post sent under `key`'s send id still shows
/// `status` above its `words`, as [`shared_post`] gives it for the post's
/// row: this app's own send by that id, or the read's pending post with
/// that send id. Only that post is looked at, never the room's history.
pub fn post_offered(
    feed: &RoomFeed,
    local: &[PendingSend],
    key: &Dismissal,
    dismissals: &Dismissals,
    (status, words): (&Delivery, &str),
) -> bool {
    let own = local
        .iter()
        .any(|send| send.id == key.send_id)
        .then(|| key.send_id.clone());
    let read = feed
        .shared_pending()
        .iter()
        .filter(|pending| pending.send_id.as_deref() == Some(key.send_id.as_str()))
        .map(|pending| post_key(&pending.event_id));
    own.into_iter().chain(read).any(|id| {
        shared_post(feed, local, &id, dismissals)
            .is_some_and(|(shown, text)| shown == *status && text == words)
    })
}

/// Putting an unsent post back must not overwrite words already in the box.
pub fn edit_text(draft: &str, post: &str) -> String {
    if draft.is_empty() {
        post.to_owned()
    } else {
        format!("{draft}\n{post}")
    }
}

fn invite_line(name: Option<&str>, rejected: bool, waiting: bool) -> String {
    match (name, rejected, waiting) {
        (Some(name), true, _) => format!("{name} couldn't be added."),
        (None, true, _) => "The Fonso couldn't be added.".into(),
        (Some(name), false, true) => format!("Inviting {name} · {WAITING_FOR_HUB}"),
        (None, false, true) => WAITING_FOR_HUB.into(),
        (Some(name), false, false) => format!("Inviting {name}…"),
        (None, false, false) => "Inviting…".into(),
    }
}

const LEAVE_REFUSED: &str = "Couldn't leave the room.";

fn membership_delivery(
    kind: &PendingWriteKind,
    (state, waiting): (&WriteState, bool),
    room: &str,
    meeting: bool,
    members: &[crate::wire::rooms::Member],
    send_id: Option<&str>,
    dismissals: &Dismissals,
) -> Option<Delivery> {
    use PendingWriteKind::*;
    match (kind, state) {
        (Invite(invitee), WriteState::Rejected(reason)) => {
            let name = invitee.as_ref().and_then(|who| who.display_name.as_deref());
            refused(
                &invite_line(name, true, false),
                reason,
                Write::Invite,
                room,
                send_id,
                dismissals,
            )
        }
        (Invite(invitee), state) => {
            let name = invitee.as_ref().and_then(|who| who.display_name.as_deref());
            let agent = invitee.as_ref().and_then(|who| who.agent_id.as_deref());
            (!members.iter().any(|member| {
                (agent.is_some() && member.agent.as_deref() == agent)
                    || name == Some(member.name.as_str())
            }))
            .then(|| delivery(invite_line(name, false, waiting && state.is_on_its_way())))
        }
        (Leave, WriteState::Rejected(reason)) => refused(
            LEAVE_REFUSED,
            reason,
            Write::Leave { meeting },
            room,
            send_id,
            dismissals,
        ),
        (Leave, state) if waiting && state.is_on_its_way() => Some(delivery(WAITING_FOR_HUB)),
        _ => None,
    }
}

pub fn membership_deliveries(
    feed: &RoomFeed,
    local: &[crate::wire::rooms::PendingSend],
    room: &str,
    meeting: bool,
    dismissals: &Dismissals,
) -> Vec<Delivery> {
    memberships(feed, local, (room, meeting), dismissals, |_| true).collect()
}

/// Whether the room still lists `offered` among its invitations and
/// leaves, as [`membership_deliveries`] gives them. Only the writes under
/// `offered`'s send id are worked out, never the whole list.
pub fn membership_offered(
    feed: &RoomFeed,
    local: &[crate::wire::rooms::PendingSend],
    (room, meeting): (&str, bool),
    dismissals: &Dismissals,
    offered: &Delivery,
) -> bool {
    let Some(key) = &offered.dismiss else {
        return false;
    };
    let send_id = Some(key.send_id.as_str());
    memberships(feed, local, (room, meeting), dismissals, |id| id == send_id)
        .any(|status| status == *offered)
}

/// The statuses of the room's invitations and leaves whose send id
/// `wanted` takes, read ones first and then this app's own.
fn memberships<'a>(
    feed: &'a RoomFeed,
    local: &'a [crate::wire::rooms::PendingSend],
    (room, meeting): (&'a str, bool),
    dismissals: &'a Dismissals,
    wanted: impl Fn(Option<&str>) -> bool + Copy + 'a,
) -> impl Iterator<Item = Delivery> + 'a {
    let followed = feed.room.as_deref() == Some(room);
    let members = feed
        .read
        .as_ref()
        .and_then(|read| read.as_ref().ok())
        .map_or(&[][..], |read| &read.members);
    let remote = feed
        .shared_pending()
        .iter()
        .filter(move |pending| followed && wanted(pending.send_id.as_deref()))
        .filter_map(move |pending| {
            membership_delivery(
                &pending.kind,
                (&pending.state, pending.waiting.is_some()),
                room,
                meeting,
                members,
                pending.send_id.as_deref(),
                dismissals,
            )
        });
    let local = local
        .iter()
        .filter(move |send| followed && send.room == room && wanted(Some(&send.id)))
        .filter_map(move |send| {
            let kind = match send.op {
                Op::CoreRoomInvite => {
                    PendingWriteKind::Invite(Some(crate::wire::rooms::shared::Invitee {
                        display_name: send.params["invitee"]["agent"].as_str().map(str::to_owned),
                        agent_id: None,
                    }))
                }
                Op::CoreRoomLeave => PendingWriteKind::Leave,
                _ => return None,
            };
            let waiting = unlisted_hub_wait(feed, send);
            let state = send
                .receipt_state()
                .or(waiting.then_some(&WriteState::Sending))?;
            membership_delivery(
                &kind,
                (state, waiting),
                room,
                meeting,
                members,
                Some(&send.id),
                dismissals,
            )
        });
    remote.chain(local)
}

#[cfg(test)]
mod tests;
