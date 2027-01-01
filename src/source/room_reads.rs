//! Follow the room list and share the picked room's feed between Room and Members.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use alfonso_core::panes::rooms as rules;
use alfonso_core::wire::{self, Op, rooms, snapshot};
use serde_json::Value;
use subc_client_rs::{SubcConsumer, SubscribeOptions};
use tokio::sync::mpsc;

use super::{Data, Live, Out};
use crate::shown::{Shown, ShownBy};

static UNREAD: LazyLock<rooms::RoomFeed> = LazyLock::new(rooms::RoomFeed::default);

#[derive(Default)]
pub(super) struct RoomFeeds {
    entries: HashMap<String, Entry>,
    serial: u64,
}

#[derive(Default)]
struct Entry {
    feed: rooms::RoomFeed,
    watch: RoomWatch,
    read_serial: u64,
    older_serial: u64,
}

/// Work that belongs to one room's subscription, not to either host.
#[derive(Default)]
struct RoomWatch {
    shown: bool,
    generation: u64,
    task: Option<tokio::task::JoinHandle<()>>,
    retry: Option<Instant>,
    wait: Duration,
    last_error: Option<String>,
    refresh: bool,
    snapshot: Option<(String, RoomFacts)>,
    requested_head: Option<u64>,
}

#[derive(Clone, PartialEq, Eq)]
struct RoomFacts {
    state: String,
    members: Option<u64>,
    can_post: bool,
    fault: Option<rooms::shared::HubFault>,
}

impl From<&rooms::Room> for RoomFacts {
    fn from(room: &rooms::Room) -> Self {
        Self {
            state: room.state.clone(),
            members: room.member_count,
            can_post: room.can_post,
            fault: room.hub_fault.clone(),
        }
    }
}

impl Drop for RoomWatch {
    fn drop(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

impl RoomWatch {
    fn show(&mut self, shown: bool, generation: u64) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
        self.shown = shown;
        self.generation = generation;
        self.retry = None;
        self.wait = Duration::ZERO;
        self.last_error = None;
    }
}

struct Request {
    room: String,
    catch_up: Option<u64>,
    params: Value,
    serial: u64,
}

struct Earlier {
    room: String,
    params: Value,
    serial: u64,
}

impl Data {
    /// A change to any room feed prompts another look at the member or
    /// invitation a press reviewed. The change alone does not end a check.
    pub(crate) fn room_feeds_version(&self) -> u64 {
        ShownBy::version(&self.room_feeds)
    }

    pub(crate) fn room_feed(&self, room: &str) -> &rooms::RoomFeed {
        ShownBy::of(&self.room_feeds, room)
            .entries
            .get(room)
            .map_or(&UNREAD, |entry| &entry.feed)
    }

    /// Tracks whether this computer can reach the hub that orders shared-room
    /// writes. The Room pane shows that state; Members needs it only when it
    /// shows invitations without the Room pane.
    pub(crate) fn room_with_hub(&self, room: &str) -> &rooms::RoomFeed {
        ShownBy::of(&self.room_hub_changes, room);
        self.room_feed(room)
    }

    /// Keeps feed entries as long as a host holds them, and keeps watches
    /// only for the rooms at least one host actually shows. Every room a host
    /// names has its feed: a window names two at most, the one its Rooms page
    /// shows or last picked and its room dialog's, so that is all the feeds
    /// there can be, however many windows are open.
    pub(crate) fn sync_room_hosts(&mut self, hosts: &[(&str, bool)]) {
        let slots = ShownBy::quiet(&mut self.room_feeds);
        let gone = slots
            .entries
            .keys()
            .filter(|id| !hosts.iter().any(|(held, _)| held == id))
            .cloned()
            .collect::<Vec<_>>();
        for room in gone {
            let slots = ShownBy::quiet(&mut self.room_feeds);
            slots.entries.remove(&room);
            ShownBy::forget(&mut self.room_feeds, room.as_str());
            ShownBy::forget(&mut self.room_hub_changes, room.as_str());
        }
        for &(room, shown) in hosts {
            let slots = ShownBy::quiet(&mut self.room_feeds);
            let shown = shown || hosts.iter().any(|&(id, shows)| id == room && shows);
            if let Some(entry) = slots.entries.get_mut(room) {
                if entry.watch.shown != shown {
                    slots.serial += 1;
                    entry.watch.show(shown, slots.serial);
                    if !shown {
                        entry.feed.watch_stopped();
                    }
                }
            } else {
                ShownBy::apply_key(&mut self.room_feeds, room, |slots| {
                    slots.serial += 1;
                    let entry = slots.entries.entry(room.into()).or_default();
                    entry.watch.show(shown, slots.serial);
                    true
                });
            }
        }
    }

    /// Gives replies a feed to update if it is still held, but always lets
    /// them reach the write ledger, even after the last host left.
    pub(crate) fn update_room_feed<T>(
        &mut self,
        room: &str,
        update: impl FnOnce(&mut rooms::RoomFeed, &mut rooms::RoomWrites) -> T,
    ) -> T {
        let mut update = Some(update);
        let mut result = None;
        ShownBy::apply_key(&mut self.room_feeds, room, |slots| {
            if let Some(entry) = slots.entries.get_mut(room) {
                result = Some(update.take().unwrap()(
                    &mut entry.feed,
                    &mut self.room_writes,
                ));
                true
            } else {
                false
            }
        });
        result.unwrap_or_else(|| {
            update.unwrap()(&mut rooms::RoomFeed::default(), &mut self.room_writes)
        })
    }

    /// Fills a design sample from a recorded reply, without making a call.
    pub(crate) fn sample_room_feed(
        &mut self,
        room: &str,
    ) -> (&mut rooms::RoomFeed, &mut rooms::RoomWrites) {
        ShownBy::apply_key(&mut self.room_feeds, room, |slots| {
            slots.entries.entry(room.into()).or_default();
            true
        });
        (
            &mut ShownBy::quiet(&mut self.room_feeds)
                .entries
                .get_mut(room)
                .unwrap()
                .feed,
            &mut self.room_writes,
        )
    }

    pub(crate) fn apply_rooms(&mut self, update: snapshot::Update<rooms::Room>) {
        Shown::apply(&mut self.rooms, |held| held.apply(update));
        for (id, entry) in &mut ShownBy::quiet(&mut self.room_feeds).entries {
            if entry.feed.write_refresh_in_flight()
                && let Some(room) = self.rooms.rows.get(id)
            {
                entry.watch.snapshot = Some((room.id.clone(), RoomFacts::from(room)));
            }
        }
        if self.rooms.read {
            crate::shown::Shown::apply(&mut self.seen_rooms, |seen| seen.meet(&self.rooms));
        }
    }

    pub(crate) fn apply_room_counts(&mut self, room: &str, unread: u64, mentions: u64) {
        Shown::apply(&mut self.rooms, |held| {
            held.set_counts(room, unread, mentions)
        });
    }

    pub(crate) fn apply_room_list(&mut self, update: rooms::ListUpdate) {
        if let Some(hub) = update.hub_update()
            && *self.room_list_hub != *hub
        {
            *self.room_list_hub = hub.clone();
        }
        self.apply_rooms(update.rooms);
        if let Some(pending) = update.pending {
            let held = &ShownBy::peek(&self.room_feeds).entries;
            Shown::apply(&mut self.room_dismissals, |dismissals| {
                dismissals.observed(
                    |key| {
                        !held
                            .get(&key.room)
                            .is_some_and(|entry| entry.feed.room.is_some())
                            && !self.rooms.rows.contains_key(&key.room)
                    },
                    |key| {
                        pending.iter().any(|entry| {
                            entry.room_id == key.room
                                && entry.send_id.as_ref() == Some(&key.send_id)
                        })
                    },
                )
            });
            Shown::apply(&mut self.room_pending_creates, |held| {
                held.observe(&self.rooms, pending)
            });
        }
    }

    pub(crate) fn selected_room(&self, held: Option<&str>) -> Option<&rooms::Room> {
        if let Some(held) = held {
            if self.room_pending_creates.entry(&self.rooms, held).is_some() {
                return None;
            }
            if let Some(room) = self
                .repairing_room
                .as_ref()
                .filter(|room| room.id == held && !self.rooms.rows.contains_key(held))
            {
                return Some(room);
            }
        }
        rules::picked(&self.rooms, held)
    }

    pub(super) fn refresh_room(&mut self, room: &str) {
        if let Some(entry) = ShownBy::quiet(&mut self.room_feeds).entries.get_mut(room) {
            entry.watch.refresh = true;
        }
    }

    fn begin_room(&mut self, id: &str) -> Option<Request> {
        let room = self
            .selected_room(Some(id))
            .filter(|room| room.id == id)?
            .clone();
        let slots = ShownBy::peek(&self.room_feeds);
        let Entry { feed, watch, .. } = slots.entries.get(id)?;
        if !watch.shown {
            return None;
        }
        let authoritatively_watched = watch.task.is_some();
        let rebuilding = self
            .room_writes
            .repair_status(&room.id)
            .is_some_and(rooms::RepairStatus::rebuilding);
        let facts = RoomFacts::from(&room);
        let snapshot_changed = watch
            .snapshot
            .as_ref()
            .is_some_and(|(id, previous)| *id == room.id && *previous != facts);
        let refresh = watch.refresh
            || snapshot_changed
            || feed.write_refresh_queued(&room.id)
            || rebuilding && feed.retry_at().is_some();
        if feed.is_creating() && !refresh && watch.requested_head == Some(room.head_seq) {
            return None;
        }
        if authoritatively_watched && !refresh {
            return None;
        }
        let (catch_up, params) = feed.refresh_request(&self.room_writes, &room, refresh)?;
        let mut serial = 0;
        ShownBy::apply_key(&mut self.room_feeds, id, |slots| {
            let entry = slots.entries.get_mut(id).unwrap();
            entry.feed.begin_follow(&mut self.room_writes, &room);
            entry.watch.refresh = false;
            entry.watch.snapshot = Some((room.id.clone(), facts));
            entry.watch.requested_head = Some(room.head_seq);
            slots.serial += 1;
            serial = slots.serial;
            entry.read_serial = serial;
            true
        });
        Some(Request {
            room: room.id.clone(),
            catch_up,
            params,
            serial,
        })
    }

    fn finish_room_read(
        &mut self,
        room: &str,
        serial: u64,
        catch_up: Option<u64>,
        result: Result<rooms::DetailRead, rooms::DetailError>,
    ) {
        // The same room may have been released and then opened again while
        // the old request was still out. Only the new request may answer it.
        if !ShownBy::peek(&self.room_feeds)
            .entries
            .get(room)
            .is_some_and(|entry| entry.read_serial == serial)
        {
            return;
        }
        *self.room_rows_version += u64::from(result.is_ok());
        let listed_pending = self.room_pending_creates.entry(&self.rooms, room).is_some();
        self.update_room_feed(room, |feed, writes| {
            feed.apply_detail(
                writes,
                room,
                result.map_err(|error| error.for_pending_creation(listed_pending)),
                catch_up,
            );
        });
        self.observe_room_dismissals(room);
        if self
            .repairing_room
            .as_ref()
            .is_some_and(|held| held.id == room)
            && !self
                .room_writes
                .repair_status(room)
                .is_some_and(rooms::RepairStatus::rebuilding)
        {
            *self.repairing_room = None;
        }
    }

    fn observe_room_dismissals(&mut self, room: &str) {
        let Some(Entry { feed, .. }) = ShownBy::peek(&self.room_feeds).entries.get(room) else {
            return;
        };
        let local = self.room_writes.pending(room);
        Shown::apply(&mut self.room_dismissals, |dismissals| {
            dismissals.observed(
                |key| key.room == room,
                |key| {
                    feed.shared_pending()
                        .iter()
                        .any(|entry| entry.send_id.as_ref() == Some(&key.send_id))
                        || local.iter().any(|send| send.id == key.send_id)
                },
            )
        });
    }

    /// The person asked for the earlier posts of room `id`: a pause after a
    /// failed read of them ends.
    pub(crate) fn earlier_at_once(&mut self, id: &str) {
        // Bookkeeping of the reads, which no pane draws.
        if let Some(entry) = ShownBy::quiet(&mut self.room_feeds).entries.get_mut(id) {
            entry.feed.older_at_once();
        }
    }

    fn begin_earlier(&mut self, id: &str) -> Option<Earlier> {
        let entry = ShownBy::peek(&self.room_feeds).entries.get(id)?;
        if !entry.watch.shown {
            return None;
        }
        let (room, params) = entry.feed.older_request()?;
        let mut serial = 0;
        ShownBy::apply_key(&mut self.room_feeds, id, |slots| {
            let entry = slots.entries.get_mut(id).unwrap();
            entry.feed.reading_older = true;
            slots.serial += 1;
            serial = slots.serial;
            entry.older_serial = serial;
            true
        });
        Some(Earlier {
            room,
            params,
            serial,
        })
    }

    fn finish_room_earlier(
        &mut self,
        room: &str,
        serial: u64,
        result: Result<rooms::DetailRead, String>,
    ) {
        if ShownBy::peek(&self.room_feeds)
            .entries
            .get(room)
            .is_some_and(|entry| entry.older_serial == serial)
        {
            // A failure changes a row's height, too: it says why.
            *self.room_rows_version += 1;
            self.update_room_feed(room, |feed, writes| feed.apply_older(writes, room, result));
        }
    }

    #[cfg(test)]
    pub(crate) fn replay_earlier_room_page(
        &mut self,
        room: &str,
        call: impl FnOnce(&Value) -> Result<rooms::DetailRead, String>,
    ) -> bool {
        let Some(request) = self.begin_earlier(room) else {
            return false;
        };
        let result = call(&request.params);
        self.finish_room_earlier(room, request.serial, result);
        true
    }

    #[cfg(test)]
    pub(crate) fn watches_room(&self, room: &str) -> bool {
        ShownBy::peek(&self.room_feeds)
            .entries
            .get(room)
            .is_some_and(|entry| entry.watch.shown)
    }
}

impl Live {
    /// The rail uses the list even when neither room pane is visible. A
    /// restarted watch supplies its own initial read before its change notices.
    pub(crate) fn watch_room_list(&mut self, data: &mut Data) {
        let Some(consumer) = self.consumer.get().cloned() else {
            return;
        };
        let generation = match Shown::quiet(&mut data.room_list_refresh).restart() {
            Some(generation) => {
                if let Some(watch) = self.room_list_watch.take() {
                    watch.abort();
                }
                generation
            }
            None if self.room_list_watch.is_some() => return,
            None => 0,
        };
        let out = self.out.clone();
        self.room_list_watch = Some(self.runtime.spawn(async move {
            let (tx, mut rx) = mpsc::unbounded_channel();
            let watch = rooms::follow_list(consumer, tx);
            let forward = async move {
                while let Some(update) = rx.recv().await {
                    if !out.change(move |data| {
                        if Shown::quiet(&mut data.room_list_refresh).accepts(generation, &update) {
                            data.apply_room_list(update);
                        }
                    }) {
                        break;
                    }
                }
            };
            tokio::select! { () = watch => {}, () = forward => {} }
        }));
    }

    /// The hosts of the same room share its one subscription.
    pub(crate) fn watch_room(&self, data: &mut Data, room: &str) -> Option<Duration> {
        let Entry { feed, watch, .. } =
            ShownBy::quiet(&mut data.room_feeds).entries.get_mut(room)?;
        if !watch.shown || watch.task.is_some() {
            return None;
        }
        if let Some(wait) = watch
            .retry
            .and_then(|at| at.checked_duration_since(Instant::now()))
        {
            return Some(wait);
        }
        let consumer = self.consumer.get()?.clone();
        let cursor = feed.watch_cursor()?;
        let generation = watch.generation;
        let out = self.out.clone();
        watch.task = Some(self.runtime.spawn(follow_posts(
            consumer,
            out,
            room.to_owned(),
            cursor,
            generation,
        )));
        None
    }

    /// Asks for the room's current snapshot once when due. The store decides
    /// when a failed attempt or a newer event calls for another read.
    pub(crate) fn read_room(&self, data: &mut Data, room: &str) -> Option<Duration> {
        let consumer = self.consumer.get()?;
        if let Some(request) = data.begin_room(room) {
            let consumer = consumer.clone();
            let out = self.out.clone();
            self.runtime.spawn(async move {
                let result = rooms::read_detail(&consumer, request.params).await;
                out.change(move |data| {
                    data.finish_room_read(&request.room, request.serial, request.catch_up, result)
                });
            });
            return None;
        }
        let entry = ShownBy::peek(&data.room_feeds).entries.get(room)?;
        entry.watch.shown.then_some(())?;
        entry
            .feed
            .retry_at()?
            .checked_duration_since(Instant::now())
    }

    /// Asks for one older page in the currently visible Room pane.
    pub(crate) fn read_room_earlier(&self, data: &mut Data, room: &str) -> bool {
        let Some(consumer) = self.consumer.get().cloned() else {
            return false;
        };
        let Some(request) = data.begin_earlier(room) else {
            return false;
        };
        let out = self.out.clone();
        self.runtime.spawn(async move {
            let result = rooms::read_room(&consumer, request.params).await;
            out.change(move |data| data.finish_room_earlier(&request.room, request.serial, result));
        });
        true
    }
}

async fn follow_posts(
    consumer: Arc<SubcConsumer>,
    out: Out,
    room: String,
    cursor: u64,
    generation: u64,
) {
    let (target, identity, body) = wire::request(
        Op::CoreRoomPostsWatch,
        &rooms::posts_watch_params(&room, cursor),
    );
    let options = SubscribeOptions {
        event_buffer: 64,
        ..Default::default()
    };
    let end = match consumer.subscribe(target, identity, body, options).await {
        Ok(mut watch) => {
            while let Some(bytes) = watch.events().recv().await {
                let value = match serde_json::from_slice::<Value>(&bytes) {
                    Ok(value) => value,
                    Err(error) => {
                        alfonso_core::log_line!("rooms.posts_watch: unreadable notice: {error}");
                        continue;
                    }
                };
                if value["kind"] == "resync" {
                    let room = room.clone();
                    out.change(move |data| {
                        if let Some(entry) = data.watched_entry(&room, generation) {
                            entry.watch.refresh = true;
                        }
                    });
                    continue;
                }
                let change = match rooms::shared::posts_watch_changes(&value) {
                    Ok(change) => change,
                    Err(error) => {
                        alfonso_core::log_line!("rooms.posts_watch: {error}");
                        continue;
                    }
                };
                let room = room.clone();
                out.change(move |data| data.apply_room_notice(&room, generation, change));
            }
            wire::ended(&mut watch).await
        }
        Err(error) => Err(error),
    };
    out.change(move |data| {
        let Some(Entry { feed, watch, .. }) = data.watched_entry(&room, generation) else {
            return;
        };
        watch.task = None;
        feed.watch_stopped();
        if let Err(error) = end {
            if !wire::watch_route_dead("prefrontal", &error) {
                let line = error.to_string();
                if watch.last_error.as_ref() != Some(&line) {
                    alfonso_core::log_line!("rooms.posts_watch for {room}: {line}");
                    watch.last_error = Some(line);
                }
            }
            watch.wait = (watch.wait * 2).clamp(wire::REOPEN_AFTER, Duration::from_secs(60));
        } else {
            watch.wait = wire::REOPEN_AFTER;
        }
        watch.retry = Some(Instant::now() + watch.wait);
    });
}

impl Data {
    fn watched_entry(&mut self, room: &str, generation: u64) -> Option<&mut Entry> {
        ShownBy::quiet(&mut self.room_feeds)
            .entries
            .get_mut(room)
            .filter(|entry| entry.watch.generation == generation)
    }

    fn apply_room_notice(
        &mut self,
        room: &str,
        generation: u64,
        change: rooms::shared::PostsWatchChanges,
    ) {
        let Some(entry) = self.watched_entry(room, generation) else {
            return;
        };
        entry.watch.wait = Duration::ZERO;
        let snapshot_changed = change.events.iter().any(|event| {
            !matches!(
                event.event.what,
                rooms::Happening::Post { .. } | rooms::Happening::Signal { .. }
            )
        });
        let mut hub_only = false;
        let mut content_changed = false;
        ShownBy::apply_key(&mut self.room_feeds, room, |slots| {
            let entry = slots.entries.get_mut(room).unwrap();
            let revision = entry.feed.watch_revision();
            let mut changed = false;
            Shown::apply(&mut self.room_writes, |writes| {
                let before = writes.pending(room).len();
                changed = entry.feed.apply_posts_watch(writes, room, change);
                writes.pending(room).len() != before
            });
            content_changed = entry.feed.watch_revision() != revision;
            hub_only = changed && !content_changed;
            if content_changed
                && !entry.feed.write_refresh_queued(room)
                && !entry.feed.write_refresh_in_flight()
            {
                entry.watch.refresh |= snapshot_changed;
            }
            content_changed
        });
        if hub_only {
            ShownBy::apply_key(&mut self.room_hub_changes, room, |()| true);
        }
        if content_changed {
            self.observe_room_dismissals(room);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screen_tests::{settle, window_of};
    use crate::views::Component;

    #[test]
    fn two_room_hosts_share_one_watch_and_either_can_keep_it_shown() {
        let mut rt = window_of((900., 700.));
        let data = &mut rt.state.data;
        let room = "shared-room";
        data.sync_room_hosts(&[(room, true)]);
        let generation = ShownBy::peek(&data.room_feeds).entries[room]
            .watch
            .generation;

        data.sync_room_hosts(&[(room, true), (room, false)]);
        let feeds = ShownBy::peek(&data.room_feeds);
        assert_eq!(
            feeds.entries.len(),
            1,
            "each room must have just one watch slot"
        );
        assert!(
            feeds.entries[room].watch.shown,
            "a hidden host stopped the shared watch"
        );
        assert_eq!(feeds.entries[room].watch.generation, generation);

        data.sync_room_hosts(&[(room, false), (room, true)]);
        assert_eq!(
            ShownBy::peek(&data.room_feeds).entries[room]
                .watch
                .generation,
            generation
        );
        data.sync_room_hosts(&[(room, false)]);
        let watch = &ShownBy::peek(&data.room_feeds).entries[room].watch;
        assert!(
            !watch.shown,
            "closing the only visible host left the watch running"
        );
        assert_ne!(watch.generation, generation);
    }

    #[test]
    fn every_room_a_window_holds_is_followed_and_only_unheld_rooms_are_released() {
        let mut rt = window_of((900., 700.));
        let data = &mut rt.state.data;
        // Two rooms of one window, and two more that others show.
        data.sync_room_hosts(&[
            ("place", false),
            ("dialog", true),
            ("third", true),
            ("fourth", true),
        ]);
        assert_eq!(ShownBy::peek(&data.room_feeds).entries.len(), 4);
        for (room, watched) in [("place", false), ("dialog", true), ("fourth", true)] {
            assert_eq!(data.watches_room(room), watched, "{room}");
        }

        // The place switches to a different room but the dialog holds its old pick.
        data.sync_room_hosts(&[("place", true), ("place", false)]);
        assert!(
            !ShownBy::peek(&data.room_feeds)
                .entries
                .contains_key("dialog")
        );
        let first = ShownBy::peek(&data.room_feeds).entries["place"]
            .watch
            .generation;
        data.sync_room_hosts(&[("third", true), ("place", true)]);
        assert_eq!(
            ShownBy::peek(&data.room_feeds).entries["place"]
                .watch
                .generation,
            first
        );
        data.sync_room_hosts(&[("third", true)]);
        assert!(
            !ShownBy::peek(&data.room_feeds)
                .entries
                .contains_key("place")
        );
    }

    #[test]
    fn returning_to_rooms_with_the_same_pick_needs_no_new_read_and_keeps_backoff() {
        let mut rt = window_of((900., 700.));
        rt.update(|s, _| {
            crate::live_room_posts_readings(s);
            s.show_view_keyed("Rooms");
        });
        let room = "rm_verified_words";
        let watch_shown = |rt: &rune::Runtime<crate::state::App>| {
            ShownBy::peek(&rt.state.data.room_feeds)
                .entries
                .get(room)
                .is_some_and(|entry| entry.watch.shown)
        };
        let place = |rt: &mut rune::Runtime<crate::state::App>, name: &'static str, shown| {
            rt.update(move |s, _| s.show_view_keyed(name));
            for _ in 0..12 {
                rt.frame(0.);
                if watch_shown(rt) == shown && rt.state.view_of(crate::state::FIRST).title() == name
                {
                    break;
                }
            }
            assert_eq!(rt.state.view_of(crate::state::FIRST).title(), name);
            assert_eq!(watch_shown(rt), shown);
            assert_eq!(rt.state.windows.first().panes.room_list.held(), Some(room));
        };
        place(&mut rt, "Rooms", true);
        place(&mut rt, "Focus", false);
        place(&mut rt, "Rooms", true);
        assert!(
            rt.state.data.begin_room(room).is_none(),
            "returning to the held room issued a new detail read"
        );

        let data = &mut rt.state.data;
        data.rooms.rows.get_mut(room).unwrap().head_seq += 1;
        let read = data
            .begin_room(room)
            .expect("a newer event needs a catch-up read");
        data.finish_room_read(
            room,
            read.serial,
            read.catch_up,
            Err(rooms::DetailError::Failed("not connected".into())),
        );
        let retry = data
            .room_feed(room)
            .retry_at()
            .expect("the read is backing off");
        place(&mut rt, "Focus", false);
        place(&mut rt, "Rooms", true);
        assert_eq!(
            rt.state.data.room_feed(room).retry_at(),
            Some(retry),
            "returning reset the held backoff"
        );
    }

    #[test]
    fn a_reply_from_an_earlier_room_visit_is_not_applied_after_reopening() {
        let mut rt = window_of((900., 700.));
        rt.update(|s, _| crate::live_room_posts_readings(s));
        let data = &mut rt.state.data;
        let room = "rm_verified_words";
        data.sync_room_hosts(&[(room, true)]);
        *data.sample_room_feed(room).0 = rooms::RoomFeed::default();
        let earlier = data.begin_room(room).expect("first visit requests detail");
        data.sync_room_hosts(&[]);
        data.sync_room_hosts(&[(room, true)]);
        let current = data
            .begin_room(room)
            .expect("the reopened room requests fresh detail");

        data.finish_room_read(
            room,
            earlier.serial,
            earlier.catch_up,
            Err(rooms::DetailError::Failed("earlier read failed".into())),
        );
        assert!(
            data.room_feed(room).read.is_none(),
            "an earlier visit's reply answered the new room entry"
        );
        data.finish_room_read(
            room,
            current.serial,
            current.catch_up,
            Err(rooms::DetailError::Failed("current read failed".into())),
        );
        assert_eq!(
            data.room_feed(room)
                .read
                .as_ref()
                .unwrap()
                .as_ref()
                .unwrap_err(),
            "current read failed"
        );
    }

    #[test]
    fn a_join_or_leave_that_was_already_so_says_what_is_true_and_resyncs_once() {
        for (op, saved, sentence, can_post) in [
            (
                Op::CoreRoomJoin,
                include_str!(
                    "../../fixtures/rooms-operator-v1.18/lifecycle/committed-join-already-present.json"
                ),
                "You joined the room.",
                true,
            ),
            (
                Op::CoreRoomLeave,
                include_str!(
                    "../../fixtures/rooms-operator-v1.18/lifecycle/committed-leave-after-leaving.json"
                ),
                "You’re no longer in this room.",
                false,
            ),
        ] {
            let mut saved: Value = serde_json::from_str(saved).unwrap();
            assert_eq!(saved["request"]["method"], op.name());
            let room = "<invited-room-id>";
            saved["reply"]["roomId"] = serde_json::json!(room);
            let send_id = saved["request"]["params"]["sendId"].as_str().unwrap();
            // A direct refusal and the hub's rejection need the same refresh.
            // Only the hub's rejected Leave produces a dismissible notice.
            for direct in [false, true] {
                let mut rt = window_of((900., 700.));
                rt.update(|s, _| crate::room_readings(s));
                let data = &mut rt.state.data;
                data.sync_room_hosts(&[(room, true)]);
                let answer = |data: &mut Data, send_id: &str, body: &Value| {
                    let params = rooms::room_action_params(room, send_id);
                    let id = data.begin_room_send(op, params.clone());
                    let reply = if direct {
                        let error = serde_json::json!({"code": body["reason"], "message": "Membership unchanged"});
                        Err(subc_client_rs::CallError::Module(
                            serde_json::from_value(error).unwrap(),
                        ))
                    } else {
                        Ok(serde_json::to_vec(&serde_json::json!({"result": body})).unwrap())
                    };
                    let done = alfonso_core::panes::room::posting::act(op, room).done;
                    data.finish_room_mutation(
                        op,
                        &id,
                        room,
                        done.into(),
                        rooms::mutation_outcome(op, &params, reply),
                    );
                };
                answer(data, send_id, &saved["reply"]);
                let feed = data.room_feed(room);
                if direct || op == Op::CoreRoomJoin {
                    assert_eq!(feed.acted.as_deref(), Some(sentence));
                    assert!(data.room_writes.pending(room).is_empty());
                } else {
                    assert_eq!(feed.acted, None);
                    let notices = alfonso_core::panes::room::shared::membership_deliveries(
                        feed,
                        data.room_writes.pending(room),
                        room,
                        false,
                        &data.room_dismissals,
                    );
                    let [notice] = notices.as_slice() else {
                        panic!("expected one rejected leave notice");
                    };
                    assert_eq!(notice.line, sentence);
                    assert_eq!(notice.dismiss, rooms::Dismissal::new(room, Some(send_id)));
                }
                let generation = data.room_list_refresh.restart().expect("one list restart");
                assert!(
                    data.rooms.rows.contains_key(room),
                    "held rows don't blank during resync"
                );
                // A second attempt gets the same rejection reason under a new event ID.
                let mut another = saved["reply"].clone();
                another["eventId"] = serde_json::json!("another-rejected-write");
                answer(data, "another-attempt", &another);
                assert!(
                    data.room_list_refresh.restart().is_none(),
                    "no second restart while resyncing"
                );
                let request = data.begin_room(room).expect("one detail read");
                assert!(data.begin_room(room).is_none());
                let mut read = data
                    .room_feed(room)
                    .read
                    .as_ref()
                    .unwrap()
                    .as_ref()
                    .unwrap()
                    .clone();
                read.can_post = can_post;
                data.update_room_feed(room, |feed, writes| {
                    feed.apply_follow(writes, room, Ok((read, Vec::new())), request.catch_up);
                });
                assert!(data.begin_room(room).is_none(), "no extra detail read");
                assert_eq!(
                    data.room_feed(room)
                        .read
                        .as_ref()
                        .unwrap()
                        .as_ref()
                        .unwrap()
                        .can_post,
                    can_post
                );
                let fresh = rooms::ListUpdate {
                    rooms: snapshot::Update::All {
                        rows: data.rooms.rows.values().cloned().collect(),
                        at: None,
                    },
                    pending: Some(Vec::new()),
                    hub: None,
                };
                assert!(
                    !data.room_list_refresh.accepts(0, &fresh),
                    "ignore the stopped generation"
                );
                assert!(
                    data.room_list_refresh.accepts(generation, &fresh),
                    "the new snapshot ends resync"
                );
                data.apply_room_list(fresh);
                assert!(data.room_list_refresh.restart().is_none());
            }
        }
    }

    #[test]
    fn a_rooms_background_reread_keeps_its_posts_at_full_opacity() {
        const ROOM: &str = "rm_verified_words";
        let mut rt = window_of((1440., 860.));
        rt.update(|s, _| {
            crate::live_room_posts_readings(s);
            s.show_view_keyed("Rooms");
        });
        settle(&mut rt, 4);
        let post = |rt: &rune::Runtime<_>| {
            rt.elements()
                .into_iter()
                .find(|e| !e.exiting && e.text.as_deref() == Some("Ordinary progress update."))
        };
        let before = post(&rt).expect("the room has already answered");
        assert_eq!(before.opacity, 1.);
        let answer = rt.state.data.room_feed(ROOM).read.clone().unwrap().unwrap();
        let mut request = None;
        rt.update(|s, _| {
            s.data.refresh_room(ROOM);
            request = s.data.begin_room(ROOM);
        });
        let request = request.expect("the refresh has a pending read");
        for _ in 0..66 {
            rt.frame(1. / 60.);
            let held = post(&rt).expect("the old post is still visible");
            assert_eq!(held.path, before.path);
            assert_eq!(held.rect, before.rect);
            assert_eq!(held.opacity, 1.);
        }
        rt.update(move |s, _| {
            s.data.update_room_feed(ROOM, |feed, writes| {
                feed.apply_follow(writes, ROOM, Ok((answer, Vec::new())), request.catch_up)
            });
        });
        settle(&mut rt, 4);
        assert!(post(&rt).is_some());
    }

    #[test]
    fn opening_a_rooms_unread_history_does_not_show_the_previous_rooms_posts() {
        use crate::screen_tests::{click, rect_of, top_of};
        use crate::views::Component;

        const FIRST_ROOM: &str = "rm_verified_words";
        const NEXT_ROOM: &str = "rm_new_history";
        const TITLE: &str = "Another room’s history";
        const OLD: &str = "Ordinary progress update.";
        const NEW: &str = "A post from the selected room.";
        let mut rt = window_of((1440., 860.));
        rt.update(|s, _| {
            crate::live_room_posts_readings(s);
            s.show_view_keyed("Rooms");
            let mut other = s.data.rooms.rows[FIRST_ROOM].clone();
            other.id = NEXT_ROOM.into();
            other.title = TITLE.into();
            other.updated_at = Some(s.model.now + 1);
            s.data.rooms.rows.insert(other.id.clone(), other);
            *s.data.room_rows_version += 1;
        });
        settle(&mut rt, 4);
        assert!(top_of(&rt, OLD).is_some());
        let mut answer = rt
            .state
            .data
            .room_feed(FIRST_ROOM)
            .read
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .clone();
        let post = answer
            .events
            .iter_mut()
            .find(|event| matches!(&event.what, rooms::Happening::Post { text, .. } if text == OLD))
            .unwrap();
        let rooms::Happening::Post { text, .. } = &mut post.what else {
            unreachable!();
        };
        *text = NEW.into();
        answer.events = vec![post.clone()];
        let root = &rt.state.view_of(crate::state::FIRST).root;
        let pane = |kind| {
            root.panes()
                .into_iter()
                .find(|(_, part)| *part == kind)
                .unwrap()
                .0
        };
        let list = pane(Component::RoomList);
        let room = crate::holder::pane_key(pane(Component::Room));
        let next = format!("room-card-{list}-{NEXT_ROOM}");
        let bounds = |rt: &rune::Runtime<_>| [rect_of(rt, &next), rect_of(rt, &room)];
        let before = bounds(&rt);
        click(&mut rt, before[0].expect("next room is listed"));
        settle(&mut rt, 4);
        assert_eq!(
            rt.state.picked_room_id(crate::state::FIRST),
            Some(NEXT_ROOM)
        );
        let request = rt
            .state
            .data
            .begin_room(NEXT_ROOM)
            .expect("first read for that room");
        assert_eq!(request.params["roomId"], NEXT_ROOM);
        for _ in 0..66 {
            rt.frame(1. / 60.);
            assert!(top_of(&rt, OLD).is_none());
            assert!(top_of(&rt, NEW).is_none());
        }
        assert_eq!(bounds(&rt), before);

        rt.update(move |s, _| {
            s.data.update_room_feed(NEXT_ROOM, |feed, writes| {
                feed.apply_follow(
                    writes,
                    NEXT_ROOM,
                    Ok((answer, Vec::new())),
                    request.catch_up,
                )
            });
        });
        settle(&mut rt, 4);
        assert!(top_of(&rt, NEW).is_some());
        assert!(top_of(&rt, OLD).is_none());
    }

    #[test]
    fn room_and_members_share_one_read_only_in_sight_and_until_due() {
        let mut rt = window_of((900., 700.));
        rt.update(|s, _| {
            crate::live_rooms_readings(s);
            crate::pane_alone(s, Component::RoomList);
            *s.sample_picked_room_feed() = rooms::RoomFeed::default();
        });
        settle(&mut rt, 3);
        let poll = |s: &mut crate::state::App| {
            let room = s.picked_room_id(crate::state::FIRST)?.to_owned();
            s.data.begin_room(&room)
        };
        assert!(
            poll(&mut rt.state).is_none(),
            "the room list must not cause a members read"
        );
        rt.update(|s, _| crate::pane_alone(s, Component::RoomMembers));
        settle(&mut rt, 3);
        let request = poll(&mut rt.state).expect("the first visible members read");
        assert_eq!(request.params["roomId"], "<invited-room-id>");
        rt.update(|s, _| crate::pane_alone(s, Component::Room));
        settle(&mut rt, 3);
        assert!(
            poll(&mut rt.state).is_none(),
            "nothing while a read is in flight"
        );
        let result = rooms::RoomRead {
            served: 3,
            members: Vec::new(),
            events: Vec::new(),
            can_post: true,
        };
        rt.state
            .data
            .update_room_feed(&request.room, |feed, writes| {
                feed.apply_follow(
                    writes,
                    &request.room,
                    Ok((result, Vec::new())),
                    request.catch_up,
                );
            });
        assert!(
            poll(&mut rt.state).is_none(),
            "nothing while the snapshot is current"
        );
        rt.state
            .data
            .rooms
            .rows
            .get_mut(&request.room)
            .unwrap()
            .head_seq += 1;
        let request = poll(&mut rt.state).expect("one catch-up read for new activity");
        assert_eq!(request.params["sinceSeq"], 3);
        rt.state
            .data
            .update_room_feed(&request.room, |feed, writes| {
                feed.apply_follow(
                    writes,
                    &request.room,
                    Err("Agent Coordination isn’t running right now.".into()),
                    request.catch_up,
                );
            });
        assert!(
            poll(&mut rt.state).is_none(),
            "core backs off after a refusal"
        );
    }

    #[test]
    fn a_room_watch_ends_when_the_room_leaves_the_screen() {
        let mut rt = window_of((900., 700.));
        rt.update(|s, _| {
            crate::live_room_posts_readings(s);
            crate::pane_alone(s, Component::Room);
        });
        settle(&mut rt, 3);
        let room = rt
            .state
            .picked_room_id(crate::state::FIRST)
            .unwrap()
            .to_owned();
        assert_eq!(room, "rm_verified_words");
        assert!(
            ShownBy::peek(&rt.state.data.room_feeds).entries[&room]
                .watch
                .shown
        );
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        let (wire, closed) = tokio::sync::oneshot::channel::<()>();
        ShownBy::quiet(&mut rt.state.data.room_feeds)
            .entries
            .get_mut(&room)
            .unwrap()
            .watch
            .task = Some(runtime.spawn(async move {
            let _watch = wire;
            std::future::pending::<()>().await;
        }));
        rt.update(|s, _| crate::pane_alone(s, Component::RoomList));
        settle(&mut rt, 3);
        let watch = &ShownBy::peek(&rt.state.data.room_feeds).entries[&room].watch;
        assert!(!watch.shown);
        assert!(watch.task.is_none());
        runtime.block_on(async {
            assert!(
                tokio::time::timeout(Duration::from_secs(1), closed)
                    .await
                    .unwrap()
                    .is_err()
            );
        });
    }

    #[test]
    fn one_computer_events_from_a_read_and_its_watch_are_kept_once() {
        let mut rt = window_of((900., 700.));
        rt.update(|s, _| {
            crate::live_room_posts_readings(s);
            crate::pane_alone(s, Component::Room);
        });
        settle(&mut rt, 3);
        let saved: Value = serde_json::from_str(include_str!(
            "../../fixtures/room-verified-words-v1/rooms-read-for-user.json"
        ))
        .unwrap();
        let body = &saved["reply"]["result"];
        let change = rooms::shared::posts_watch_changes(&serde_json::json!({
            "kind": "changes", "events": body["events"], "servedSeq": body["servedSeq"],
            "canPost": body["canPost"], "canAck": true,
        }))
        .unwrap();
        let revision = *rt.state.data.room_rows_version;
        rt.update(|s, _| {
            let entry = &ShownBy::peek(&s.data.room_feeds).entries["rm_verified_words"];
            assert!(entry.watch.shown);
            let generation = entry.watch.generation;
            s.data
                .apply_room_notice("rm_verified_words", generation, change);
        });
        settle(&mut rt, 3);
        assert_eq!(
            *rt.state.data.room_rows_version, revision,
            "a watch echo must not rebuild the room's history"
        );
    }

    #[test]
    fn hub_only_notice_rebuilds_only_its_room_once_and_recovery_clears_the_line() {
        use crate::screen_tests::{pane_cells::builds_of, top_of};
        use crate::shared_room_scenes as scenes;
        const ROOM: &str = "rm_shared_release";
        const LINE: &str =
            "This computer can’t reach your main computer. Shared rooms wait until it can.";
        let mut rt = window_of((1400., 1000.));
        rt.update(|s, _| {
            scenes::read(s, scenes::HUB_HEALTHY);
            s.show_view_keyed("Rooms");
        });
        settle(&mut rt, 4);
        assert!(top_of(&rt, LINE).is_none());
        let panes = rt.state.view_of(crate::state::FIRST).root.panes();
        let counts = || {
            panes
                .iter()
                .map(|&(pane, _)| builds_of(pane))
                .collect::<Vec<_>>()
        };
        let healthy: Value = serde_json::from_str(scenes::HUB_HEALTHY).unwrap();
        let mut body = serde_json::json!({
            "kind": "changes", "events": [], "servedSeq": healthy["reply"]["result"]["servedSeq"],
            "pending": healthy["reply"]["result"]["pending"], "canPost": true, "canAck": true,
            "hub": { "state": "unreachable" }
        });
        let notice = |rt: &mut rune::Runtime<crate::state::App>, body: &Value| {
            rt.update(|s, _| {
                let change = rooms::shared::posts_watch_changes(body).unwrap();
                let generation = ShownBy::peek(&s.data.room_feeds).entries[ROOM]
                    .watch
                    .generation;
                s.data.apply_room_notice(ROOM, generation, change);
            });
            settle(rt, 3);
        };
        let before = counts();
        notice(&mut rt, &body);
        assert!(top_of(&rt, LINE).is_some());
        let with_hub = counts();
        for ((&(_, pane), before), after) in panes.iter().zip(before).zip(&with_hub) {
            assert_eq!(
                *after,
                before + usize::from(pane == Component::Room),
                "kept pane {pane:?}"
            );
        }
        notice(&mut rt, &body);
        assert_eq!(
            counts(),
            with_hub,
            "an equal hub notice does not rebuild panes"
        );
        body.as_object_mut().unwrap().remove("hub");
        notice(&mut rt, &body);
        assert!(
            top_of(&rt, LINE).is_none(),
            "the room's sentence must go after the notice omits hub"
        );
    }

    #[test]
    fn a_hidden_room_never_starts_older_history_and_only_one_page_is_in_flight() {
        let mut rt = window_of((900., 700.));
        rt.update(|s, _| {
            crate::live_room_posts_readings(s);
            crate::pane_alone(s, Component::RoomMembers);
        });
        settle(&mut rt, 3);
        let poll = |s: &mut crate::state::App| {
            if s.room_posts_shown(crate::state::FIRST).is_empty() {
                return None;
            }
            let room = s.picked_room_id(crate::state::FIRST)?.to_owned();
            s.data.begin_earlier(&room)
        };
        assert!(poll(&mut rt.state).is_none());
        rt.update(|s, _| crate::pane_alone(s, Component::Room));
        settle(&mut rt, 3);
        assert!(
            !rt.state.picked_room_feed(crate::state::FIRST).reading_older,
            "just drawing the first row does not ask for history"
        );
        let request = poll(&mut rt.state).expect("a requested page in the visible room");
        assert_eq!(request.params["sinceSeq"], 0);
        assert_eq!(request.params["limit"], 3);
        assert!(poll(&mut rt.state).is_none());
        rt.state
            .data
            .update_room_feed(&request.room, |feed, writes| {
                feed.apply_older(
                    writes,
                    &request.room,
                    Err("Agent Coordination didn’t answer in time.".into()),
                );
            });
        assert!(
            poll(&mut rt.state).is_none(),
            "a failure waits out core's retry gap"
        );
        assert!(matches!(
            rt.state.picked_room_feed(crate::state::FIRST).read,
            Some(Ok(_))
        ));
    }
}
