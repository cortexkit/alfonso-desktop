//! One module call per press already admitted by the input gate.

use alfonso_core::panes::room::posting::NOT_CONNECTED;
use alfonso_core::wire::{Op, rooms};
use serde_json::Value;

use super::{Data, Live};
use crate::snapshot_writer::{Queued, before_a_send};

pub struct CreationReply {
    pub id: String,
    pub title: String,
    pub result: Result<rooms::shared::Receipt, rooms::NotCreated>,
}

impl Live {
    /// Sends a post or an agreement once what is `kept` of it is on disk.
    pub(crate) fn room_send(
        &self,
        data: &mut Data,
        id: String,
        op: Op,
        params: Value,
        kept: Option<Queued>,
    ) {
        let room = params["roomId"]
            .as_str()
            .expect("room request has a room")
            .to_owned();
        let slot = self.consumer.get().filter(|_| !self.consumer.asking());
        let Some(consumer) = slot.cloned() else {
            // Not connected yet: the post waits for the link, to go again
            // under the same request.
            data.finish_room_send(
                &room,
                &id,
                Err(rooms::EventFailure::TryLater(rooms::Wait {
                    reason: NOT_CONNECTED.into(),
                    unreachable: true,
                    retry_after: None,
                })),
            );
            return;
        };
        let out = self.out.clone();
        self.runtime.spawn(async move {
            // A stopped task is an unanswered call, not proof it went nowhere.
            let call = tokio::spawn(async move {
                before_a_send(kept).await;
                rooms::send_post(&consumer, op, params).await
            });
            let result = call.await.unwrap_or_else(|error| {
                Err(rooms::EventFailure::Unknown(format!(
                    "The call stopped: {error}"
                )))
            });
            out.change(move |data| {
                data.finish_room_send(&room, &id, result);
                *data.room_rows_version += 1;
            });
        });
    }

    pub fn room_mutation(
        &self,
        op: Op,
        id: String,
        room: String,
        params: Value,
        done: String,
    ) -> bool {
        let Some(consumer) = self.consumer.get().cloned() else {
            return false;
        };
        let out = self.out.clone();
        self.runtime.spawn(async move {
            let call =
                tokio::spawn(async move { rooms::send_mutation(&consumer, op, params).await });
            let result = call.await.unwrap_or_else(|error| {
                Err(rooms::NotDone::Unknown(format!(
                    "The call stopped: {error}"
                )))
            });
            out.change(move |data| {
                data.finish_room_mutation(op, &id, &room, done, result);
            });
        });
        true
    }

    pub fn room_create(&self, id: &str, params: Value) -> bool {
        let Some(consumer) = self.consumer.get().cloned() else {
            return false;
        };
        let (out, id) = (self.out.clone(), id.to_string());
        let title = params["title"]
            .as_str()
            .unwrap_or_default()
            .trim()
            .to_owned();
        self.runtime.spawn(async move {
            let call = tokio::spawn(async move { rooms::send_creation(&consumer, params).await });
            let result = call.await.unwrap_or_else(|error| {
                Err(rooms::NotDone::Unknown(format!("The call stopped: {error}")).into())
            });
            out.change(move |data| {
                data.room_creations
                    .push(CreationReply { id, title, result })
            });
        });
        true
    }

    pub fn dismiss_room_write(&self, key: rooms::Dismissal) -> bool {
        let Some(consumer) = self.consumer.get().cloned() else {
            return false;
        };
        let out = self.out.clone();
        self.runtime.spawn(async move {
            let result = rooms::send_dismissal(&consumer, &key).await;
            out.change(move |data| data.finish_room_dismissal(&key, result));
        });
        true
    }

    pub fn repair_room(&self, room: String) -> bool {
        let Some(consumer) = self.consumer.get().cloned() else {
            return false;
        };
        let out = self.out.clone();
        self.runtime.spawn(async move {
            let result = rooms::send_repair(&consumer, &room).await;
            out.change(move |data| data.finish_room_repair(&room, result));
        });
        true
    }
}

impl Data {
    pub(crate) fn begin_room_send(&mut self, op: Op, params: Value) -> String {
        let room = params["roomId"]
            .as_str()
            .expect("room request has a room")
            .to_owned();
        self.update_room_feed(&room, |feed, writes| writes.begin_send(feed, op, params))
    }

    pub(crate) fn finish_room_send(
        &mut self,
        room: &str,
        id: &str,
        result: Result<rooms::shared::Receipt, rooms::EventFailure>,
    ) {
        self.update_room_feed(room, |feed, writes| {
            writes.apply_post_reply(feed, room, id, result)
        });
    }

    pub(crate) fn finish_room_mutation(
        &mut self,
        op: Op,
        id: &str,
        room: &str,
        done: String,
        result: Result<rooms::MutationReply, rooms::NotDone>,
    ) {
        if self.update_room_feed(room, |feed, writes| {
            writes.apply_mutation_reply(feed, op, id, room, done, result)
        }) {
            crate::shown::Shown::quiet(&mut self.room_list_refresh).request();
        }
        *self.room_rows_version += 1;
    }

    pub(crate) fn finish_room_dismissal(
        &mut self,
        key: &rooms::Dismissal,
        result: Result<(), String>,
    ) {
        self.room_dismissals.finished(key, result);
        *self.room_rows_version += 1;
    }

    pub(crate) fn finish_room_repair(
        &mut self,
        room: &str,
        result: Result<rooms::shared::RepairOutcome, String>,
    ) {
        self.update_room_feed(room, |feed, writes| writes.repaired(feed, room, result));
        if self
            .room_writes
            .repair_status(room)
            .is_some_and(rooms::RepairStatus::confirms_healthy)
            && let Some(row) = self.rooms.rows.get_mut(room)
        {
            row.hub_fault = None;
        }
        if self
            .room_writes
            .repair_status(room)
            .is_some_and(rooms::RepairStatus::rebuilding)
        {
            *self.repairing_room = self.rooms.rows.get(room).cloned();
        }
        self.refresh_room(room);
    }
}
