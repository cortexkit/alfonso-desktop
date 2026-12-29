//! The room writes: posts and agreements kept until their outcome is
//! known, membership changes, new rooms, Repair, putting a refused write
//! away, and the person's read position. Every write here has already
//! passed the input gate; the read position is no press and asks none.

use alfonso_core::wire::{Op, rooms};

use super::{App, SCENE, Which};

impl App {
    /// Keeps a room post or agreement, `op` with `params`, until its outcome
    /// is known, and sends it. The caller has taken the press through the
    /// input gate.
    pub(crate) fn room_send(&mut self, op: Op, params: serde_json::Value) {
        let id = self.data.begin_room_send(op, params.clone());
        // On disk before it leaves: neither a lost answer nor a restart
        // loses a post the module hasn't taken. The press passed the input
        // gate, so its window isn't one a script drives.
        crate::panes::room_posts::waiting::keep(self);
        crate::shown::Shown::quiet(&mut self.drafts).flush_pending(false);
        self.room_goes(id, op, params);
    }

    /// Sends kept room post or agreement `id`, or lets it wait behind an
    /// earlier post of its room that hasn't gone yet.
    fn room_goes(&mut self, id: String, op: Op, params: serde_json::Value) {
        let room = params["roomId"].as_str().expect("room request has a room");
        if self.data.room_writes.stand_behind(room, &id) {
            *self.data.room_rows_version += 1;
            return;
        }
        self.room_dispatch(id, op, params);
    }

    /// The room the window `which` shows in its Room and Members panes:
    /// the one it picked in its room list, or the one core falls back to.
    pub(crate) fn picked_room_id(&self, which: impl Which) -> Option<&str> {
        self.data
            .selected_room(self.windows.get(which).panes.room_list.held())
            .map(|room| room.id.as_str())
    }

    pub(crate) fn picked_room_feed(&self, which: impl Which) -> &rooms::RoomFeed {
        self.data
            .room_feed(self.picked_room_id(which).unwrap_or_default())
    }

    /// The feed of the room a scene or a test shows, in the one window it
    /// opens.
    pub(crate) fn sample_picked_room_feed(&mut self) -> &mut rooms::RoomFeed {
        let id = self
            .picked_room_id(SCENE)
            .expect("a room was picked in the sample")
            .to_owned();
        self.data.sample_room_feed(&id).0
    }

    /// Sends kept room post or agreement `id` again under its first
    /// request, on the person's Try again, which passed the input gate.
    pub(crate) fn room_retry(&mut self, room: &str, id: &str) {
        if let Some((op, params)) = self.data.room_writes.retry(room, id) {
            self.room_goes(id.to_string(), op, params);
        }
    }

    /// Hands kept room request `id` to the connection. With none, it went
    /// nowhere, and core says so in its own words. Its outcome lands on the
    /// kept request whichever room shows by then.
    pub(crate) fn room_dispatch(&mut self, id: String, op: Op, params: serde_json::Value) {
        use alfonso_core::wire::rooms::EventFailure;
        let room = params["roomId"].as_str().expect("room request has a room");
        // The room's rows show the request and how far it got.
        *self.data.room_rows_version += 1;
        #[cfg(test)]
        if let Some(calls) = &mut self.room_calls {
            let result = alfonso_core::wire::rooms::post_outcome(op, calls.call(op, &params));
            self.data.finish_room_send(room, &id, result);
            return;
        }
        match &*self.live {
            Some(live) => live.room_send(&mut self.data, id, op, params, self.drafts.queued()),
            None => {
                let none = alfonso_core::panes::room::posting::NOT_CONNECTED;
                self.data
                    .finish_room_send(room, &id, Err(EventFailure::NotSent(none.into())));
            }
        }
    }

    /// Joins, leaves or adjourns `room` as the person, `op`; `done` is what
    /// the room says once it happened. The caller has taken the press
    /// through the input gate.
    pub(crate) fn room_act(&mut self, op: Op, room: &str, done: &'static str) {
        let (_, send_id) = alfonso_core::wire::attempt();
        let params = alfonso_core::wire::rooms::room_action_params(room, &send_id);
        self.room_member(op, room, params, done.into());
    }

    /// Adds or removes an Alfonso after the caller has taken the press through the gate.
    pub(crate) fn room_member(
        &mut self,
        op: Op,
        room: &str,
        params: serde_json::Value,
        done: String,
    ) {
        use alfonso_core::{panes::room::posting::NOT_CONNECTED, wire::rooms};
        let id = self.data.begin_room_send(op, params.clone());
        #[cfg(test)]
        if let Some(calls) = &mut self.room_calls {
            let result = rooms::mutation_outcome(op, &params, calls.call(op, &params));
            self.data.finish_room_mutation(op, &id, room, done, result);
            return;
        }
        if !self.live.as_ref().is_some_and(|live| {
            live.room_mutation(op, id.clone(), room.to_owned(), params, done.clone())
        }) {
            self.data.update_room_feed(room, |feed, writes| {
                writes.apply_mutation_reply(
                    feed,
                    op,
                    &id,
                    room,
                    done,
                    Err(rooms::NotDone::Refused(NOT_CONNECTED.into())),
                )
            });
        }
    }

    /// Creates a room after the caller has taken the press through the gate.
    pub(crate) fn room_create(&mut self, id: &str, params: serde_json::Value) {
        use alfonso_core::{panes::room::posting::NOT_CONNECTED, wire::rooms};
        #[cfg(test)]
        if let Some(calls) = &mut self.room_calls {
            let result = rooms::creation_outcome(calls.call(Op::CoreRoomCreate, &params));
            let title = params["title"].as_str().unwrap_or_default().trim();
            crate::dialog::new_room::finished(self, id, title, result);
            return;
        }
        if !self
            .live
            .as_ref()
            .is_some_and(|live| live.room_create(id, params))
        {
            crate::dialog::new_room::finished(
                self,
                id,
                "",
                Err(rooms::NotDone::Refused(NOT_CONNECTED.into()).into()),
            );
        }
    }

    /// Puts away one refused write after the caller consumed the press.
    pub(crate) fn dismiss_room_write(
        &mut self,
        key: &alfonso_core::wire::rooms::Dismissal,
    ) -> bool {
        use alfonso_core::panes::room::posting::NOT_CONNECTED;
        if !self.data.room_dismissals.begin(key) {
            return false;
        }
        *self.data.room_rows_version += 1;
        #[cfg(test)]
        if let Some(calls) = &mut self.room_calls {
            let result = alfonso_core::wire::rooms::dismissal_outcome(
                calls.call(Op::CoreRoomDismissRejected, &key.params()),
            );
            self.data.finish_room_dismissal(key, result);
            return true;
        }
        if !self
            .live
            .as_ref()
            .is_some_and(|live| live.dismiss_room_write(key.clone()))
        {
            self.data
                .finish_room_dismissal(key, Err(NOT_CONNECTED.into()));
        }
        true
    }

    /// Sends one confirmed Repair after the caller consumed the press.
    pub(crate) fn repair_room(&mut self, room: &str) {
        use alfonso_core::panes::room::posting::NOT_CONNECTED;
        if !self
            .data
            .update_room_feed(room, |feed, writes| writes.begin_repair(feed, room))
        {
            return;
        }
        #[cfg(test)]
        if let Some(calls) = &mut self.room_calls {
            use alfonso_core::wire::rooms;
            let result =
                rooms::repair_outcome(calls.call(Op::CoreRoomRepair, &rooms::repair_params(room)));
            self.data.finish_room_repair(room, result);
            return;
        }
        if !self
            .live
            .as_ref()
            .is_some_and(|live| live.repair_room(room.into()))
        {
            self.data
                .finish_room_repair(room, Err(NOT_CONNECTED.into()));
        }
    }

    /// Moves the person's read position in `room` through event `through`,
    /// once for each newer event, and again after a pause where that failed.
    /// The caller has checked the read-position rule; this is not a press, so
    /// the input gate isn't asked.
    pub(crate) fn room_mark_read(&mut self, room: &str, through: u64) {
        let now = std::time::Instant::now();
        if !self.data.room_marks.wants(room, through, now) {
            if let Some(live) = self.live.as_ref()
                && let Some(wait) = self.data.room_marks.wake(room, now)
            {
                live.wake_in(wait);
            }
            return;
        }
        #[cfg(test)]
        if let Some(calls) = &mut self.room_calls {
            let params = alfonso_core::wire::rooms::mark_read_params(room, through);
            let failed = calls.call(Op::CoreRoomMarkRead, &params).is_err();
            self.data.room_marks.record(room, through);
            self.data.room_marks.answered(room, through, failed, now);
            return;
        }
        if self
            .live
            .as_ref()
            .is_some_and(|live| live.mark_read(room, through))
        {
            self.data.room_marks.record(room, through);
        }
    }
}
