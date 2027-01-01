//! How a pane keeps its rows: it takes each change of the chat in small
//! steps ([`alfonso_chat::rows::steps`]), and with them what stands on the
//! rows, the keyboard's ring among it.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use super::super::items::{Does, Item};
use super::super::levels::View;
use super::super::ring::{Offers, Picked, Ring, Stops};
use super::super::rows::{Change, ChangeSet, List, Parts, Row, Steps, ViewChange, What};
use super::PaneChat;
use super::shared::Shared;

/// A number no pane had before, for what is drawn from a pane's state. Two
/// panes can be drawn at the same place one after the other, with the same
/// rows, and one must never be shown what was drawn for the other.
pub(super) fn next_look() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    LAST.fetch_add(1, Ordering::Relaxed) + 1
}

impl PaneChat {
    /// What the person last did to each stretch, true for open.
    pub(super) fn chosen(&self) -> &HashMap<Arc<str>, bool> {
        self.anew.as_ref().unwrap_or_else(|| self.view.chosen())
    }

    /// Keeps only the choices `keep` says of, by their stretch's key, from
    /// the next time the rows are made.
    pub(super) fn keep_chosen(&mut self, keep: impl Fn(&str) -> bool) {
        if let Some(anew) = &mut self.anew {
            anew.retain(|key, _| keep(key));
            return;
        }
        let gone = self.view.chosen().keys().filter(|key| !keep(key));
        self.forgotten.extend(gone.cloned());
    }

    /// Has the chat drawn at these settings from the next time its rows are
    /// made.
    pub(super) fn set_settings(&mut self, settings: View) {
        self.hold_ring();
        self.settings = settings;
        self.settled = false;
    }

    /// Keeps the stops as they are, before something changes that they are
    /// made from beside the rows. Where the ring's stop goes by it, they tell
    /// which one is near ([`Self::follow_ring`]).
    pub(super) fn hold_ring(&mut self) {
        if self.ring.picked().is_some() && self.stops_before.is_none() {
            self.stops_before = Some(self.take_stops());
        }
    }

    /// Takes everything the chat changed since it was last taken, and the
    /// pane's own settings and choices.
    pub(super) fn take(&mut self, chat: &Shared) {
        let other = !self.parts.same(&chat.parts);
        if other {
            self.parts = chat.parts.clone();
            self.anew.get_or_insert_with(|| self.view.chosen().clone());
        }
        self.any = chat.any;
        if self.anew.is_none() {
            let (touched, all) = chat.since(self.taken);
            if !touched.is_empty() || !all {
                // Said first, so that a turn's first step stands below the
                // line of the steps before it and doesn't join them.
                self.view.works_from_now(self.live);
                let changes = {
                    let parts = self.parts.get();
                    self.view.update(&parts, &touched)
                };
                if !changes.is_empty() && !self.list.rows().is_empty() {
                    self.arrivals += 1;
                }
                self.apply(changes);
            }
            if !all {
                // The calls whose records changed in between aren't known.
                self.look = next_look();
            }
        }
        self.taken = chat.number();
        let parts = self.parts.clone();
        self.make_rows(&parts.get());
    }

    /// Lets its rows go. What the person opened and the place they read at stay,
    /// so that the rows are the same when the pane is shown again and makes them
    /// anew.
    pub(crate) fn rest(&mut self) {
        let mut chosen = self.chosen().clone();
        chosen.retain(|key, _| !self.forgotten.contains(key));
        self.anew = Some(chosen);
        // A pane that rests already has an empty view, which knows nothing.
        self.memory.get_or_insert_with(|| self.view.memory());
        self.forgotten.clear();
        if let Some(place) = &mut self.stands.place
            && let Some(at) = self.list.named(&place.row)
            && let Some(held) = self.list.get(at)
        {
            // A row can have the name of one it once went on for. The next list
            // knows nothing of that one.
            place.row = held.row.key.to_string();
        }
        self.view = Steps::new(self.settings.clone(), sentences::Language::English);
        self.list = List::default();
        self.standing.clear();
        self.sendable.clear();
        self.stops_before = None;
        self.ring = Ring::default();
        self.taken = 0;
        self.look = next_look();
    }

    /// Brings the rows to the pane's settings, its choices and whether the
    /// Alfonso works, the chat itself being what it was.
    pub(super) fn make_rows(&mut self, parts: &Parts) {
        if !self.settled {
            self.look = next_look();
        }
        let forgotten = std::mem::take(&mut self.forgotten);
        if let Some(chosen) = self.anew.take() {
            self.hold_ring();
            let memory = self.memory.take();
            let memory = memory.unwrap_or_else(|| self.view.memory());
            let mut view = Steps::new(self.settings.clone(), sentences::Language::English);
            for (key, open) in chosen {
                view.set(parts, ViewChange::Opened { key, open });
            }
            view.set(parts, ViewChange::Remembers(memory));
            view.set(parts, ViewChange::Working(self.live));
            self.view = view;
            self.works = self.live;
            self.list.show(&self.view);
            self.standing.clear();
            self.sendable = self
                .list
                .rows()
                .iter()
                .filter(|held| offers_send_now(&held.row))
                .map(|held| held.row.key.clone())
                .collect();
        } else {
            if !forgotten.is_empty() {
                self.change(ViewChange::Forgotten(forgotten), parts);
            }
            if !self.settled {
                self.change(ViewChange::Level(self.settings.clone()), parts);
            }
            if self.works != self.live {
                self.works = self.live;
                // The line that says what the Fonso does comes or goes at
                // the chat's end, and the rows make room for it as for any
                // other row that arrives there.
                self.arrivals += 1;
                self.change(ViewChange::Working(self.live), parts);
            }
        }
        if !self.works {
            self.standing.turn_ended();
        }
        self.settled = true;
        // The ring's stop is looked for only now, with all changes made.
        let before = self.stops_before.take();
        self.follow_ring(before);
    }

    /// Changes what the pane shows of the chat. The ring follows with
    /// [`Self::make_rows`]: of several changes, one can take its stop away
    /// that the next one brings back.
    pub(super) fn change(&mut self, change: ViewChange, parts: &Parts) {
        let changes = self.view.set(parts, change);
        self.apply(changes);
    }

    pub(super) fn apply(&mut self, changes: ChangeSet) {
        if changes.is_empty() {
            return;
        }
        if self.ring_loses(&changes) {
            self.hold_ring();
        }
        for change in &changes.changes {
            match change {
                Change::Put { row, was, .. } => {
                    if let Some(was) = was {
                        self.sendable.remove(was);
                    }
                    self.note_sendable(row);
                }
                Change::Replace { row } => self.note_sendable(row),
                Change::Remove { key } => {
                    self.sendable.remove(key);
                }
            }
        }
        let at_end = self.stands.at_end && !self.goes_on_below();
        self.standing
            .apply(&mut self.list, changes, &self.seen, at_end);
        self.ring.take_stops();
    }

    pub(super) fn close_unseen_standing(&mut self) -> bool {
        (!self.stands.at_end || self.goes_on_below())
            && self.standing.out_of_sight(&self.list, &self.seen)
    }

    fn note_sendable(&mut self, row: &Row) {
        if offers_send_now(row) {
            self.sendable.insert(row.key.clone());
        } else {
            self.sendable.remove(&row.key);
        }
    }

    /// The newest message that waits and can be sent now.
    pub(in crate::chat) fn sendable_now(&self) -> Option<&str> {
        let places = self.sendable.iter().filter_map(|key| self.list.place(key));
        match &self.list.get(places.max()?)?.row.what {
            What::Item(item) => Some(item.id()),
            _ => None,
        }
    }

    /// Whether the picked stop may be gone after `changes`: its row goes, or
    /// is another one that doesn't offer it.
    fn ring_loses(&self, changes: &ChangeSet) -> bool {
        let Some(picked) = self.ring.picked_stop() else {
            return false;
        };
        changes.changes.iter().any(|change| match change {
            Change::Put { row, was, .. } => {
                [Some(&row.key), was.as_ref()].contains(&Some(&picked.row))
            }
            Change::Replace { row } => {
                row.key == picked.row && self.stop_in(row, &picked.id).is_none()
            }
            Change::Remove { key } => *key == picked.row,
        })
    }

    /// The pane's keyboard stops, made when somebody asks for them and kept
    /// until something changes that they are made from.
    pub(super) fn stops(&self) -> &Stops {
        self.ring.stops(|| self.list_stops())
    }

    /// The stops as they are before a change.
    fn take_stops(&mut self) -> Stops {
        let held = self.ring.take_stops();
        held.unwrap_or_else(|| self.list_stops())
    }

    fn list_stops(&self) -> Stops {
        Stops::list(self.list.rows(), self.offers())
    }

    /// The stop `id` as `row` offers it, if it does.
    fn stop_in(&self, row: &Row, id: &str) -> Option<Picked> {
        self.offers().stop(row, id)
    }

    pub(super) fn offers(&self) -> Offers<'_> {
        Offers {
            view: &self.settings,
            unfolded: &self.unfolded,
            reports: &self.said_toggles,
            controls: &self.controls,
        }
    }

    /// Notes that something changed that the stops are made from, and keeps
    /// the ring on its stop. Where that is gone, a stop near it takes the
    /// ring, by `before`, the stops from before the change. Without `before`
    /// the stop is known to be there still.
    pub(super) fn follow_ring(&mut self, before: Option<Stops>) {
        self.ring.take_stops();
        let Some(picked) = self.ring.picked_stop() else {
            return;
        };
        let row = self.list.row(&picked.row);
        let now = row.and_then(|held| self.stop_in(&held.row, &picked.id));
        if let Some(now) = now {
            self.ring.stays(now);
            return;
        }
        let id = picked.id.clone();
        let stops = self.list_stops();
        let next = before
            .and_then(|before| stops.replacement(&before, &id))
            .and_then(|id| stops.picked(&self.list, id));
        self.ring.goes_to(next);
        self.ring.keep_stops(stops);
    }
}

fn offers_send_now(row: &Row) -> bool {
    let What::Item(item) = &row.what else {
        return false;
    };
    let Item::User(user) = &**item else {
        return false;
    };
    let sending = user.sending.as_ref();
    sending.is_some_and(|sending| {
        let mut actions = sending.actions.iter();
        actions.any(|action| action.does == Some(Does::SendNow))
    })
}

/// The keys of the rows that offer to send a waiting message now.
pub(super) type Sendable = HashSet<Arc<str>>;
