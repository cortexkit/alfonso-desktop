//! Applying room write receipts and read snapshots without treating a receipt
//! as a new copy of the room.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use serde_json::{Value, json};
use subc_client_rs::{CallError, SubcConsumer};
use tokio::sync::mpsc;

use super::shared::{
    self, HubFault, HubState, PendingCreation, PendingWrite, PostsWatchChanges, Receipt,
    RepairOutcome, RoomReadExtras, WriteState,
};
use super::*;

fn write_reply(op: Op, bytes: &[u8]) -> Result<Receipt, String> {
    decode::<Value>(bytes)
        .map_err(|error| error.to_string())
        .and_then(|value| shared::receipt(&value))
        .map_err(|error| format!("a reply this app cannot read: {error}"))
        .inspect_err(|reason| log_line!("rooms: {}: {reason}", op.name()))
}

/// Sends exactly one request under the person's authorization.
async fn write_once(consumer: &SubcConsumer, op: Op, params: Value) -> Result<Vec<u8>, CallError> {
    let (target, identity, body) = request(op, &params);
    super::super::copy_refused::access_reply(
        consumer,
        consumer.call(target, identity, body, call_options()),
    )
    .await
}

pub fn post_outcome(op: Op, result: Result<Vec<u8>, CallError>) -> Result<Receipt, EventFailure> {
    match result {
        Ok(bytes) => write_reply(op, &bytes).map_err(EventFailure::Unknown),
        Err(error)
            if op == Op::CoreRoomPost && super::super::copy_refused::carrier_wait(&error) =>
        {
            Err(EventFailure::TryLater(Wait {
                reason: super::super::out_of_reach("prefrontal", &error),
                unreachable: true,
                retry_after: None,
            }))
        }
        Err(error) if super::super::maybe_sent(&error) => Err(EventFailure::Unknown(
            super::super::out_of_reach("prefrontal", &error),
        )),
        Err(CallError::Module(refusal))
            if op == Op::CoreRoomSignal && refusal.code == "signal_target_not_post" =>
        {
            super::super::log_write_refusal("prefrontal", op.name(), &refusal);
            Err(EventFailure::Refused(super::NOT_A_POST.into()))
        }
        Err(ref error @ CallError::Module(ref refusal)) => {
            if let Some(words) = probe_room_mix_words(op, refusal) {
                super::super::log_write_refusal("prefrontal", op.name(), refusal);
                return Err(EventFailure::Refused(words));
            }
            let fallback = if op == Op::CoreRoomPost {
                "this computer refused the post"
            } else {
                "This computer refused it."
            };
            let reason = super::super::describe_prefrontal_write(error, op.name(), fallback);
            Err(match super::super::unsent::wait_for(error, &reason) {
                Some(wait) => EventFailure::TryLater(wait),
                None => EventFailure::Refused(reason),
            })
        }
        Err(error) => {
            let reason = super::super::out_of_reach("prefrontal", &error);
            Err(match super::super::unsent::wait_for(&error, &reason) {
                Some(wait) => EventFailure::TryLater(wait),
                None => EventFailure::NotSent(reason),
            })
        }
    }
}

pub async fn send_post(
    consumer: &SubcConsumer,
    op: Op,
    params: Value,
) -> Result<Receipt, EventFailure> {
    post_outcome(op, write_once(consumer, op, params).await)
}

#[test]
#[cfg(not(target_os = "macos"))]
fn rooms_only_retry_posts_after_a_carrier_refusal() {
    let refused = || {
        Err(CallError::Module(subc_protocol::ErrorBody::new(
            subc_protocol::error_codes::OPERATOR_CARRIER_REQUIRED,
            "the caller isn’t admitted",
        )))
    };
    assert!(matches!(
        post_outcome(Op::CoreRoomPost, refused()),
        Err(EventFailure::TryLater(Wait {
            unreachable: true,
            retry_after: None,
            ..
        }))
    ));
    assert!(matches!(
        post_outcome(Op::CoreRoomSignal, refused()),
        Err(EventFailure::Refused(_))
    ));
}

pub fn creation_outcome(result: Result<Vec<u8>, CallError>) -> Result<Receipt, NotCreated> {
    match result {
        Ok(bytes) => write_reply(Op::CoreRoomCreate, &bytes)
            .map_err(|reason| NotCreated::Action(NotDone::Unknown(reason))),
        Err(error) => Err(match creation_not_ready(&error) {
            Some(retry_after) => NotCreated::NotReady { retry_after },
            None => lifecycle_refusal(Op::CoreRoomCreate, &error).into(),
        }),
    }
}

pub async fn send_creation(consumer: &SubcConsumer, params: Value) -> Result<Receipt, NotCreated> {
    creation_outcome(write_once(consumer, Op::CoreRoomCreate, params).await)
}

/// An accepted membership or lifecycle action. Joining, leaving, inviting or
/// removing can also find the room already as asked, with no new event: the
/// app's view was stale, or this is a second try of a write whose first
/// answer was lost.
#[derive(Debug, PartialEq, Eq)]
pub enum MutationReply {
    Receipt(Receipt),
    AlreadyInRequestedState,
}

/// What a room write's call came to. `params` are the write's own; a refused
/// invite or removal names its Alfonso from them.
pub fn mutation_outcome(
    op: Op,
    params: &Value,
    result: Result<Vec<u8>, CallError>,
) -> Result<MutationReply, NotDone> {
    match result {
        Ok(bytes) => write_reply(op, &bytes)
            .map(MutationReply::Receipt)
            .map_err(NotDone::Unknown),
        Err(CallError::Module(refusal)) if already_as_asked(op, &refusal.code) => {
            super::super::log_write_refusal("prefrontal", op.name(), &refusal);
            Ok(MutationReply::AlreadyInRequestedState)
        }
        Err(error) if matches!(op, Op::CoreRoomInvite | Op::CoreRoomRemove) => {
            let reason = membership_refusal(op, named(op, params), &error);
            if super::super::maybe_sent(&error) {
                Err(NotDone::Unknown(reason))
            } else {
                Err(NotDone::Refused(reason))
            }
        }
        Err(error) => Err(lifecycle_refusal(op, &error)),
    }
}

/// Whether a refusal says the room already is what this write asked for. Such
/// a write never reads as refused: the person asked for a state and the room
/// is in it. `unknown_member` on a leave says the person has no seat to give
/// up, because they left before or never had one; on a removal it says the
/// Alfonso named is not a member. A person who may not change the room is
/// refused `forbidden`, which is never read as done.
fn already_as_asked(op: Op, code: &str) -> bool {
    match op {
        Op::CoreRoomJoin | Op::CoreRoomInvite => code == "already_exists",
        Op::CoreRoomLeave => matches!(code, "already_exists" | "unknown_member"),
        Op::CoreRoomRemove => code == "unknown_member",
        _ => false,
    }
}

/// The Alfonso an invite or a removal is for, as its request names it.
fn named(op: Op, params: &Value) -> Option<&str> {
    let at = match op {
        Op::CoreRoomInvite => "/invitee/agent",
        Op::CoreRoomRemove => "/member/agent",
        _ => return None,
    };
    params.pointer(at).and_then(Value::as_str)
}

/// The line a room shows when a write found the room already as it asked.
/// It says what is true without claiming this write did it: the app can't
/// tell whether an earlier try, another device or someone else made it so.
/// A join keeps `done`, since the person is in the room either way.
/// `params` are the write's own, which name the Alfonso an invite or a
/// removal is for.
fn already_line(op: Op, params: Option<&Value>, done: String) -> String {
    let name = params.and_then(|params| named(op, params));
    match (op, name) {
        (Op::CoreRoomLeave, _) => NO_LONGER_HERE.into(),
        (Op::CoreRoomInvite, Some(name)) => format!("{name} is already a member."),
        (Op::CoreRoomRemove, Some(name)) => format!("{name} isn\u{2019}t in this room anymore."),
        _ => done,
    }
}

/// What a room says to someone who tried to leave it and has no seat there.
/// The same words as the reason line of a shared room's rejected write.
const NO_LONGER_HERE: &str = "You’re no longer in this room.";

pub async fn send_mutation(
    consumer: &SubcConsumer,
    op: Op,
    params: Value,
) -> Result<MutationReply, NotDone> {
    let result = write_once(consumer, op, params.clone()).await;
    mutation_outcome(op, &params, result)
}

pub fn keyed_invite_params(room: &str, agent: &str, send_id: &str) -> Value {
    let mut params = invite_params(room, agent);
    params["sendId"] = json!(send_id);
    params
}

/// A failure leaves the last successful list snapshot intact.
pub struct ListUpdate {
    pub rooms: Update<Room>,
    pub pending: Option<Vec<PendingCreation>>,
    pub hub: Option<HubState>,
}

impl ListUpdate {
    /// A successful snapshot with no hub state clears the old state. A
    /// failed snapshot says nothing about the hub.
    pub fn hub_update(&self) -> Option<&Option<HubState>> {
        (!matches!(self.rooms, Update::Failed(_))).then_some(&self.hub)
    }
}

fn list_update(rooms: Update<Room>, bytes: Option<&[u8]>) -> Result<ListUpdate, String> {
    let body = match (&rooms, bytes) {
        (Update::All { .. }, Some(bytes)) => {
            Some(decode::<Value>(bytes).map_err(|e| e.to_string())?)
        }
        (Update::Changes { .. }, Some(bytes)) => {
            Some(serde_json::from_slice::<Value>(bytes).map_err(|e| e.to_string())?)
        }
        _ => None,
    };
    let pending = body.as_ref().map(shared::pending_creations).transpose()?;
    let hub = body.as_ref().map(shared::hub_state).transpose()?.flatten();
    Ok(ListUpdate {
        rooms,
        pending,
        hub,
    })
}

/// Decodes a whole list with the same fields as the first snapshot of its watch.
pub fn decode_list(bytes: &[u8]) -> Result<ListUpdate, String> {
    list_update(full(bytes)?, Some(bytes))
}

pub async fn follow_list(consumer: Arc<SubcConsumer>, tx: mpsc::UnboundedSender<ListUpdate>) {
    super::super::snapshot::follow_with(
        super::super::conn::Conn::Here(consumer),
        source(),
        tx,
        list_update,
    )
    .await;
}

/// Orders a resync of the room list ahead of the notices of the watch that
/// replaces the old one. The rows the app already shows stay as they are
/// until the new watch's first whole list arrives; a change notice that
/// comes before it is dropped, since it would be applied to the old rows.
#[derive(Default)]
pub struct ListRefresh {
    generation: u64,
    state: ListRefreshState,
}

#[derive(Default, PartialEq, Eq)]
enum ListRefreshState {
    #[default]
    Following,
    Requested,
    Resyncing,
}

impl ListRefresh {
    pub fn request(&mut self) {
        if self.state == ListRefreshState::Following {
            self.state = ListRefreshState::Requested;
        }
    }

    pub fn restart(&mut self) -> Option<u64> {
        if self.state != ListRefreshState::Requested {
            return None;
        }
        self.generation += 1;
        self.state = ListRefreshState::Resyncing;
        Some(self.generation)
    }

    pub fn accepts(&mut self, generation: u64, update: &ListUpdate) -> bool {
        if generation != self.generation {
            return false;
        }
        if self.state == ListRefreshState::Resyncing {
            match update.rooms {
                Update::All { .. } => self.state = ListRefreshState::Following,
                Update::Changes { .. } => return false,
                Update::Failed(_) => {}
            }
        }
        true
    }
}

/// Creates held between a receipt and the first list snapshot that knows them.
/// The server's list is the only source once a create is observed there.
#[derive(Default)]
pub struct Creations {
    local: Vec<PendingCreation>,
    pending: Vec<PendingCreation>,
}

impl Creations {
    pub fn entry<'a>(&'a self, rooms: &'a Rooms, room: &str) -> Option<&'a PendingCreation> {
        self.entries(rooms).find(|entry| entry.room_id == room)
    }

    pub fn accepted(&mut self, rooms: &Rooms, receipt: Receipt, title: String, send_id: String) {
        let creation = PendingCreation {
            room_id: receipt.room_id,
            event_id: receipt.event_id,
            title,
            kind: "channel".into(),
            state: receipt.state,
            send_id: Some(send_id),
            waiting: None,
        };
        if !rooms.rows.contains_key(&creation.room_id)
            && !self
                .pending
                .iter()
                .any(|entry| same_create(entry, &creation))
        {
            self.local.retain(|entry| !same_create(entry, &creation));
            self.local.insert(0, creation);
        }
    }

    /// Reports changes to pending creations or to whether one is still known
    /// only from this app's receipt.
    pub fn observe(&mut self, rooms: &Rooms, pending: Vec<PendingCreation>) -> bool {
        let before = self.local.len();
        self.local.retain(|local| {
            !rooms.rows.contains_key(&local.room_id)
                && !pending.iter().any(|entry| same_create(entry, local))
        });
        let pending_changed = self.pending != pending;
        if pending_changed {
            self.pending = pending;
        }
        self.local.len() != before || pending_changed
    }

    pub fn entries<'a>(&'a self, rooms: &'a Rooms) -> impl Iterator<Item = &'a PendingCreation> {
        self.local
            .iter()
            .chain(&self.pending)
            .filter(|entry| !rooms.rows.contains_key(&entry.room_id))
    }

    /// Only an unlisted creation can infer a wait from the list's hub state.
    pub fn unlisted(&self, entry: &PendingCreation) -> bool {
        self.local.iter().any(|local| same_create(local, entry))
    }
}

fn same_create(a: &PendingCreation, b: &PendingCreation) -> bool {
    a.event_id == b.event_id || (a.send_id.is_some() && a.send_id == b.send_id)
}

/// How a detail read ended. An unfinished create and a temporarily absent
/// copy are distinct from a broken connection or an unreadable reply.
#[derive(Debug, PartialEq, Eq)]
pub enum DetailError {
    Creating,
    NotFound(String),
    Failed(String),
}

impl DetailError {
    pub fn from_call(error: &CallError) -> Self {
        if shared::is_room_create_pending(error) {
            Self::Creating
        } else if matches!(error, CallError::Module(refusal) if refusal.code == "not_found") {
            Self::NotFound(describe_core(error, "this room", false))
        } else {
            Self::Failed(describe_core(error, "this room", false))
        }
    }

    pub fn for_pending_creation(self, listed_pending: bool) -> Self {
        if listed_pending && matches!(self, Self::NotFound(_)) {
            Self::Creating
        } else {
            self
        }
    }
}

pub struct DetailRead {
    pub read: RoomRead,
    pub unreadable: Vec<String>,
    pub extras: RoomReadExtras,
}

pub fn decode_detail(bytes: &[u8]) -> Result<DetailRead, String> {
    let value: Value =
        decode(bytes).map_err(|error| format!("a room this app cannot read: {error}"))?;
    let (read, unreadable) = room_read(&value)?;
    let extras = shared::room_read_extras(&value)?;
    Ok(DetailRead {
        read,
        unreadable,
        extras,
    })
}

pub async fn read_detail(
    consumer: &SubcConsumer,
    params: Value,
) -> Result<DetailRead, DetailError> {
    let (target, identity, body) = request(Op::CoreRoomRead, &params);
    match super::super::call(consumer, target, identity, body, call_options()).await {
        Ok(bytes) => decode_detail(&bytes).map_err(DetailError::Failed),
        Err(error) => Err(DetailError::from_call(&error)),
    }
}

pub fn posts_watch_params(room: &str, served: u64) -> Value {
    json!({ "roomId": room, "sinceSeq": served })
}

/// New unread and mention counts, or no counts when Prefrontal cannot move
/// the read position because the room's creation is still pending.
pub type MarkOutcome = Result<Option<(u64, u64)>, String>;

pub fn mark_outcome(result: Result<Vec<u8>, CallError>) -> MarkOutcome {
    match result {
        Ok(bytes) => decode::<Value>(&bytes)
            .map_err(|error| format!("a reply this app cannot read: {error}"))
            .and_then(|reply| read_counts(&reply))
            .map(Some),
        Err(error) if shared::is_room_create_pending(&error) => Ok(None),
        Err(error) => Err(super::super::describe_prefrontal_write(
            &error,
            Op::CoreRoomMarkRead.name(),
            "This computer refused it.",
        )),
    }
}

pub async fn mark_room_read(consumer: &SubcConsumer, room: &str, through: u64) -> MarkOutcome {
    mark_outcome(
        write_once(
            consumer,
            Op::CoreRoomMarkRead,
            mark_read_params(room, through),
        )
        .await,
    )
}

#[derive(Default)]
pub(super) struct DetailState {
    event_ids: BTreeMap<u64, String>,
    watched_events: HashSet<String>,
    pub(super) write_refresh_queued: bool,
    pub(super) write_refresh_in_flight: bool,
    pending: Vec<PendingWrite>,
    hub: Option<HubState>,
    watch_revision: u64,
    pub(super) hub_fault: Option<HubFault>,
    creating: bool,
    // A watch can be ahead of the list and detail read. Keep its cursor
    // separate: the detail still needs to catch up for the full snapshot.
    watched: Option<u64>,
}

impl DetailState {
    pub(super) fn arrived(&self, send: &PendingSend) -> bool {
        self.event_ids
            .values()
            .any(|id| Some(id) == send.event_id.as_ref())
            || self.pending.iter().any(|entry| {
                Some(&entry.event_id) == send.event_id.as_ref()
                    || entry.send_id.as_ref() == Some(&send.id)
            })
    }
}

impl RoomFeed {
    pub fn shared_pending(&self) -> &[PendingWrite] {
        &self.shared.pending
    }

    pub fn hub_fault(&self) -> Option<&HubFault> {
        self.shared.hub_fault.as_ref()
    }

    pub fn hub_state(&self) -> Option<&HubState> {
        self.shared.hub.as_ref()
    }

    /// A notice can change a row's words without changing its key or event
    /// sequence, so the room's virtual rows need their own revision.
    pub fn watch_revision(&self) -> u64 {
        self.shared.watch_revision
    }

    pub(super) fn set_hub_state(&mut self, hub: Option<HubState>) {
        if self.shared.hub != hub {
            self.shared.hub = hub;
        }
    }

    pub fn is_creating(&self) -> bool {
        self.shared.creating
    }

    pub fn watch_cursor(&self) -> Option<u64> {
        match self.read.as_ref()? {
            Ok(read) => Some(self.shared.watched.unwrap_or(read.served)),
            Err(_) => None,
        }
    }

    pub fn watch_stopped(&mut self) {
        self.shared.watched = None;
    }

    /// Applies a whole pending list, even when no event or sequence changed.
    /// Returns false for a watch notice that changed nothing a pane draws.
    pub fn apply_posts_watch(
        &mut self,
        writes: &mut RoomWrites,
        room: &str,
        change: PostsWatchChanges,
    ) -> bool {
        if self.room.as_deref() != Some(room)
            || self
                .shared
                .watched
                .is_some_and(|held| held > change.served_seq)
        {
            return false;
        }
        let Some(Ok(read)) = self.read.as_mut() else {
            return false;
        };
        self.shared.watched = Some(change.served_seq);
        let before = read.events.len();
        let can_post = change.can_post && self.shared.hub_fault.is_none();
        let hub_changed = self.shared.hub != change.hub;
        if hub_changed {
            self.shared.hub = change.hub;
        }
        let changed = read.can_post != can_post || self.shared.pending != change.pending;
        read.can_post = can_post;
        let events = change
            .events
            .into_iter()
            .map(|event| {
                if let Some(id) = event.event_id {
                    self.shared.watched_events.insert(id.clone());
                    self.shared.event_ids.insert(event.event.seq, id);
                }
                event.event
            })
            .collect();
        read.merge(events);
        let changed = changed || before != read.events.len();
        self.shared.pending = change.pending;
        self.drop_echoed_pending();
        let kept = writes.pending(room).len();
        writes.clear_arrived(self);
        let changed = changed || kept != writes.pending(room).len();
        if changed {
            self.shared.watch_revision += 1;
        }
        changed || hub_changed
    }

    pub fn apply_detail(
        &mut self,
        writes: &mut RoomWrites,
        room: &str,
        result: Result<DetailRead, DetailError>,
        catch_up: Option<u64>,
    ) {
        if self.room.as_deref() != Some(room) {
            return;
        }
        self.shared.write_refresh_in_flight = false;
        match result {
            Ok(mut detail) => {
                self.shared.creating = false;
                self.set_hub_state(detail.extras.hub);
                self.shared.hub_fault = detail.extras.hub_fault;
                if self.shared.hub_fault.is_some() {
                    detail.read.can_post = false;
                }
                // The detail call may have started before a pending-only
                // notice at the same sequence. Only the watch owns the
                // pending snapshot while it is delivering notices.
                if self.shared.watched.is_none() {
                    self.shared.pending = detail.extras.pending;
                }
                if catch_up.is_none() && self.shared.watched.is_none() {
                    self.shared.event_ids.clear();
                }
                self.shared.event_ids.extend(detail.extras.event_ids);
                self.drop_echoed_pending();
                if writes
                    .repair_status(room)
                    .is_some_and(RepairStatus::rebuilding)
                    && self.shared.hub_fault.is_none()
                {
                    writes.repair.remove(room);
                }
                self.apply_follow(writes, room, Ok((detail.read, detail.unreadable)), catch_up);
            }
            Err(DetailError::Creating) => {
                self.reading = false;
                self.retry = None;
                self.shared.creating = true;
            }
            Err(DetailError::NotFound(_))
                if writes
                    .repair_status(room)
                    .is_some_and(RepairStatus::rebuilding) =>
            {
                self.reading = false;
                self.retry = Some(Retry::after(self.retry, Instant::now()));
            }
            Err(DetailError::NotFound(reason) | DetailError::Failed(reason)) => {
                self.apply_follow(writes, room, Err(reason), catch_up);
            }
        }
    }

    /// Notes which writes the events of an earlier page are.
    pub(super) fn add_event_ids(&mut self, ids: BTreeMap<u64, String>) {
        self.shared.event_ids.extend(ids);
        self.drop_echoed_pending();
    }

    fn drop_echoed_pending(&mut self) {
        self.shared.pending.retain(|entry| {
            !self
                .shared
                .event_ids
                .values()
                .any(|id| id == &entry.event_id)
        });
    }

    fn queue_write_refresh(&mut self, room: &str, event: Option<&str>) {
        if self.room.as_deref() == Some(room)
            && !event.is_some_and(|id| self.shared.watched_events.contains(id))
        {
            self.shared.write_refresh_queued = true;
        }
    }

    /// A write needs a detail read that starts after its reply. An older
    /// in-flight read does not consume this request.
    pub fn write_refresh_queued(&self, room: &str) -> bool {
        self.room.as_deref() == Some(room) && self.shared.write_refresh_queued
    }

    /// Keep other catch-up triggers from duplicating a write's detail read.
    pub fn write_refresh_in_flight(&self) -> bool {
        self.shared.write_refresh_in_flight
    }
}

impl RoomWrites {
    pub fn apply_post_reply(
        &mut self,
        feed: &mut RoomFeed,
        room: &str,
        id: &str,
        result: Result<Receipt, EventFailure>,
    ) {
        match result {
            Ok(receipt) => self.accept_receipt(feed, room, id, receipt),
            Err(error) => self.post_failed(feed, room, id, error),
        }
    }

    fn accept_receipt(&mut self, feed: &mut RoomFeed, room: &str, id: &str, receipt: Receipt) {
        if room != receipt.room_id && self.pending(room).iter().any(|send| send.id == id) {
            return;
        }
        if receipt.state == WriteState::Committed {
            feed.queue_write_refresh(&receipt.room_id, Some(&receipt.event_id));
        }
        let Some(send) = self.find_mut(room, id) else {
            return;
        };
        send.event_id = Some(receipt.event_id);
        // Taken, or held by the module to be ordered: it waits no more.
        send.waiting = None;
        send.retry_at = None;
        send.state = if receipt.state == WriteState::Committed {
            SendState::Taken
        } else {
            SendState::Held
        };
        send.receipt = Some(receipt.state);
        self.clear_arrived(feed);
    }

    /// Returns whether the list watch must resync. A join, leave or invite
    /// that found the room already as asked appends no event, so the watch
    /// won't otherwise correct the stale list.
    pub fn apply_mutation_reply(
        &mut self,
        feed: &mut RoomFeed,
        op: Op,
        id: &str,
        room: &str,
        done: String,
        result: Result<MutationReply, NotDone>,
    ) -> bool {
        match result {
            Ok(MutationReply::AlreadyInRequestedState) => {
                let params = self
                    .pending(room)
                    .iter()
                    .find(|send| send.id == id)
                    .map(|send| send.params.clone());
                let done = already_line(op, params.as_ref(), done);
                self.discard(room, id);
                feed.queue_write_refresh(room, None);
                if feed.room.as_deref() == Some(room) {
                    // Shown where the write's own line would have been.
                    if matches!(op, Op::CoreRoomInvite | Op::CoreRoomRemove) {
                        feed.membership = Some(done);
                    } else {
                        feed.acted = Some(done);
                    }
                }
                true
            }
            Ok(MutationReply::Receipt(receipt)) => {
                // Like a direct refusal, a repeated Join or Leave can have no
                // event to wake either watch. Only Leave is also listed in
                // the hub's pending writes: keep its dismissible notice until
                // the matching entry arrives, not a second line in `acted`.
                use shared::RejectionReason::{AlreadyExists, UnknownMember};
                if receipt.room_id == room
                    && matches!(
                        (op, &receipt.state),
                        (Op::CoreRoomJoin, WriteState::Rejected(AlreadyExists))
                            | (Op::CoreRoomLeave, WriteState::Rejected(UnknownMember))
                    )
                {
                    let join = op == Op::CoreRoomJoin;
                    if join {
                        self.discard(room, id);
                    } else {
                        self.accept_receipt(feed, room, id, receipt);
                    }
                    feed.queue_write_refresh(room, None);
                    if feed.room.as_deref() == Some(room) {
                        feed.acted = join.then_some(done);
                    }
                    return true;
                }
                let rejected = matches!(receipt.state, WriteState::Rejected(_));
                let on_its_way = receipt.is_on_its_way();
                self.accept_receipt(feed, room, id, receipt);
                if feed.room.as_deref() == Some(room) && !rejected {
                    if op == Op::CoreRoomRemove || (op == Op::CoreRoomInvite && !on_its_way) {
                        feed.membership = Some(done);
                    } else if op != Op::CoreRoomInvite {
                        feed.acted = Some(done);
                    }
                }
                if !matches!(op, Op::CoreRoomInvite | Op::CoreRoomLeave) {
                    self.discard(room, id);
                }
                false
            }
            Err(error) => {
                if matches!(error, NotDone::Refused(_)) {
                    self.discard(room, id);
                }
                if feed.room.as_deref() == Some(room) {
                    if matches!(op, Op::CoreRoomInvite | Op::CoreRoomRemove) {
                        feed.membership = Some(match error {
                            NotDone::Unknown(line) | NotDone::Refused(line) => line,
                        });
                    } else {
                        feed.acted = Some(match error {
                            NotDone::Refused(line) => line,
                            NotDone::Unknown(line) => {
                                format!("{line} It may still have gone through.")
                            }
                        });
                    }
                }
                false
            }
        }
    }
}

impl PendingSend {
    pub fn receipt_state(&self) -> Option<&WriteState> {
        self.receipt.as_ref()
    }
}

/// The outcome the room keeps while it asks for a fresh copy, or the line
/// it shows after the request answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RepairStatus {
    Sending,
    Answered(RepairOutcome),
    Failed(String),
}

impl RepairStatus {
    pub fn rebuilding(&self) -> bool {
        matches!(
            self,
            Self::Answered(RepairOutcome::RebuildingCopy { .. } | RepairOutcome::InProgress)
        )
    }

    pub fn confirms_healthy(&self) -> bool {
        matches!(
            self,
            Self::Answered(RepairOutcome::KeptLocal { .. } | RepairOutcome::HealthyRefusal)
        )
    }
}

impl RoomWrites {
    pub fn repair_status(&self, room: &str) -> Option<&RepairStatus> {
        self.repair.get(room)
    }

    pub fn begin_repair(&mut self, feed: &RoomFeed, room: &str) -> bool {
        if feed.room.as_deref() != Some(room)
            || feed.hub_fault().is_none()
            || self
                .repair_status(room)
                .is_some_and(|status| *status == RepairStatus::Sending || status.rebuilding())
        {
            return false;
        }
        self.repair.insert(room.into(), RepairStatus::Sending);
        true
    }

    pub fn repaired(
        &mut self,
        feed: &mut RoomFeed,
        room: &str,
        result: Result<RepairOutcome, String>,
    ) {
        if self.repair_status(room) == Some(&RepairStatus::Sending) {
            let status = match result {
                Ok(answer) => RepairStatus::Answered(answer),
                Err(reason) => RepairStatus::Failed(reason),
            };
            if feed.room.as_deref() == Some(room) && status.confirms_healthy() {
                feed.shared.hub_fault = None;
            }
            self.repair.insert(room.into(), status);
        }
    }
}

impl RoomFeed {
    /// A write or repair can need a fresh detail read even if the list's head
    /// has not caught up.
    pub fn refresh_request(
        &self,
        writes: &RoomWrites,
        room: &Room,
        force: bool,
    ) -> Option<(Option<u64>, Value)> {
        if !(force || self.write_refresh_queued(&room.id))
            || self.room.as_deref() != Some(room.id.as_str())
        {
            return self.follow_request(room);
        }
        if self.reading || Retry::waits(self.retry, Instant::now()) {
            return None;
        }
        let held = self
            .read
            .as_ref()
            .and_then(|read| read.as_ref().ok())
            .map(|read| read.served);
        let replacing = writes
            .repair_status(&room.id)
            .is_some_and(RepairStatus::rebuilding);
        let catch_up = if replacing { None } else { held };
        let since = catch_up.unwrap_or_else(|| room.head_seq.saturating_sub(NEWEST));
        Some((catch_up, json!({ "roomId": room.id, "sinceSeq": since })))
    }
}

pub fn repair_params(room: &str) -> Value {
    json!({ "roomId": room })
}

pub async fn send_repair(consumer: &SubcConsumer, room: &str) -> Result<RepairOutcome, String> {
    repair_outcome(write_once(consumer, Op::CoreRoomRepair, repair_params(room)).await)
}

pub fn repair_outcome(result: Result<Vec<u8>, CallError>) -> Result<RepairOutcome, String> {
    match result {
        Ok(bytes) => shared::repair_reply(Ok(&decode::<Value>(&bytes)
            .map_err(|error| format!("a reply this app cannot read: {error}"))?)),
        Err(error) => {
            let reply = shared::repair_reply(Err(&error));
            if let (Ok(_), CallError::Module(refusal)) = (&reply, &error) {
                super::super::log_write_refusal("prefrontal", Op::CoreRoomRepair.name(), refusal);
            }
            reply.map_err(|_| {
                super::super::describe_prefrontal_write(
                    &error,
                    Op::CoreRoomRepair.name(),
                    "This computer refused it.",
                )
            })
        }
    }
}

/// The exact rejected request the person wants removed from all their devices.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Dismissal {
    pub room: String,
    pub send_id: String,
}

impl Dismissal {
    pub fn new(room: &str, send_id: Option<&str>) -> Option<Self> {
        Some(Self {
            room: room.into(),
            send_id: send_id?.into(),
        })
    }

    pub fn params(&self) -> Value {
        json!({ "roomId": self.room, "sendId": self.send_id })
    }
}

#[derive(PartialEq, Eq)]
enum Dismissed {
    Sending,
    WaitingForRead,
    Failed(String),
}

/// Optimistic dismissal only lives in memory. An answered dismissal stays
/// hidden until the server has caught up, including reads already in flight.
#[derive(Default)]
pub struct Dismissals(HashMap<Dismissal, Dismissed>);

impl Dismissals {
    pub fn begin(&mut self, key: &Dismissal) -> bool {
        if self.hidden(key) {
            return false;
        }
        self.0.insert(key.clone(), Dismissed::Sending);
        true
    }

    pub fn finished(&mut self, key: &Dismissal, result: Result<(), String>) {
        if self.0.get(key) == Some(&Dismissed::Sending) {
            self.0.insert(
                key.clone(),
                match result {
                    Ok(()) => Dismissed::WaitingForRead,
                    Err(line) => Dismissed::Failed(line),
                },
            );
        }
    }

    pub fn hidden(&self, key: &Dismissal) -> bool {
        matches!(
            self.0.get(key),
            Some(Dismissed::Sending | Dismissed::WaitingForRead)
        )
    }

    pub fn failure(&self, key: &Dismissal) -> Option<&str> {
        match self.0.get(key) {
            Some(Dismissed::Failed(line)) => Some(line),
            _ => None,
        }
    }

    /// Forget completed or failed dismissals after a full pending snapshot
    /// for the same scope no longer lists them.
    pub fn observed(
        &mut self,
        in_scope: impl Fn(&Dismissal) -> bool,
        present: impl Fn(&Dismissal) -> bool,
    ) -> bool {
        let before = self.0.len();
        self.0
            .retain(|key, state| *state == Dismissed::Sending || !in_scope(key) || present(key));
        before != self.0.len()
    }
}

pub async fn send_dismissal(consumer: &SubcConsumer, key: &Dismissal) -> Result<(), String> {
    dismissal_outcome(write_once(consumer, Op::CoreRoomDismissRejected, key.params()).await)
}

pub fn dismissal_outcome(result: Result<Vec<u8>, CallError>) -> Result<(), String> {
    let bytes = result.map_err(|error| {
        super::super::describe_prefrontal_write(
            &error,
            Op::CoreRoomDismissRejected.name(),
            "This computer refused it.",
        )
    })?;
    let body: Value =
        decode(&bytes).map_err(|error| format!("a reply this app cannot read: {error}"))?;
    // Whether the entry was removed now or was already gone, it is no
    // longer a rejected write that the room needs to show.
    body["dismissed"]
        .as_bool()
        .map(|_| ())
        .ok_or_else(|| "This computer didn’t accept it.".into())
}

#[cfg(test)]
mod local_tests;
#[cfg(test)]
mod tests;
