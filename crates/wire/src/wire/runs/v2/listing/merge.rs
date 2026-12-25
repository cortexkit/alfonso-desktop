//! Merging one reply into the held rows at once: retirements and the
//! replacements that confirm them, updated and new rows, and rows that
//! left. The selection, the scroll anchor and the open detail then follow a
//! confirmed replacement, or move off a row that went.

use std::collections::{HashMap, HashSet};

use super::{
    Answer, Applied, Execution, ExecutionKey, Held, Listing, Pointer, Subject, next_number,
};

impl Listing {
    pub(super) fn merge(&mut self, answer: Answer, note: &mut dyn FnMut(&Execution)) -> Applied {
        let Answer {
            generation,
            epoch,
            rows,
            retired,
            left,
            page,
            terminal_fleet_page,
            asked,
            totals,
            coverage,
        } = answer;
        let before: Vec<ExecutionKey> = self.rows.iter().map(|held| held.row.key.clone()).collect();
        let held: HashSet<ExecutionKey> = before.iter().cloned().collect();
        let mentioned: HashSet<ExecutionKey> = rows
            .iter()
            .map(|row| row.key.clone())
            .chain(left.iter().cloned())
            .chain(retired.iter().map(|retirement| retirement.key.clone()))
            .collect();
        let mut changed = false;
        let mut open_changed = false;
        // Keys that leave, and for those a replacement took over, which one.
        let mut removed: HashSet<ExecutionKey> = HashSet::new();
        let mut replaced: HashMap<ExecutionKey, ExecutionKey> = HashMap::new();
        if let Some(coverage) = &coverage {
            let included = |key: &ExecutionKey| coverage.includes(&key.computer);
            // Losing either computer ends the wait, but only rows outside the
            // new totals' membership leave. Selection cannot keep those rows.
            self.pointers
                .retain(|pointer| included(&pointer.from) && included(&pointer.to));
            removed.extend(before.iter().filter(|key| !included(key)).cloned());
        }

        // The replacements this reply may bring: of held keys it retires,
        // of replacements still awaited, and of those awaited ones it
        // retires in turn.
        let awaited: HashSet<ExecutionKey> = self
            .pointers
            .iter()
            .map(|pointer| pointer.to.clone())
            .collect();
        let targets: HashSet<ExecutionKey> = retired
            .iter()
            .filter(|retirement| {
                held.contains(&retirement.key) || awaited.contains(&retirement.key)
            })
            .filter_map(|retirement| retirement.replaced_by.clone())
            .chain(awaited.iter().cloned())
            .collect();
        // This reply's rows that are held once it is merged. A page adds
        // its new rows; a rows read adds only a replacement.
        let arriving: HashSet<ExecutionKey> = rows
            .iter()
            .filter(|row| {
                held.contains(&row.key)
                    || (self.newer(&row.key, generation)
                        && (page
                            || targets.contains(&row.key)
                            || row.replaces.iter().any(|key| held.contains(key))))
            })
            .map(|row| row.key.clone())
            .collect();

        for retirement in retired {
            let key = retirement.key;
            if !held.contains(&key) {
                // A key never held is ignored, unless a held row's pointer
                // waits for it: the pointer then moves on to its successor.
                self.repoint(&key, retirement.replaced_by, generation, &mut removed);
                continue;
            }
            if !self.newer(&key, generation) {
                continue;
            }
            match retirement.replaced_by {
                // A replacement this app can't read can never be confirmed.
                None => {
                    if self.removable(&key, generation) {
                        removed.insert(key);
                    }
                }
                Some(to) if arriving.contains(&to) || held.contains(&to) => {
                    removed.insert(key.clone());
                    replaced.insert(key, to);
                }
                Some(to) => self.point(key, to, generation),
            }
        }

        // A rows reply lists rows in the order they were asked for, so a
        // new row's place always comes from the service's order.
        for row in rows {
            if !arriving.contains(&row.key) {
                continue;
            }
            let key = row.key.clone();
            let replaces = row.replaces.clone();
            match self.index(&key) {
                Some(index) => {
                    let entry = &mut self.rows[index];
                    if entry.set_by < generation {
                        if entry.row != row {
                            note(&row);
                            changed = true;
                            open_changed |= self.open.as_ref() == Some(&key);
                        }
                        entry.row = row;
                        entry.set_by = generation;
                        entry.read_in = epoch;
                    }
                }
                None => {
                    note(&row);
                    let index = self.position(&row);
                    self.rows.insert(
                        index,
                        Held {
                            row,
                            set_by: generation,
                            read_in: epoch,
                            asked_in: 0,
                        },
                    );
                    self.gone.remove(&key);
                    changed = true;
                }
            }
            // The keys it took over leave.
            for from in replaces {
                if from != key && held.contains(&from) && self.newer(&from, generation) {
                    removed.insert(from.clone());
                    replaced.insert(from, key.clone());
                }
            }
        }

        for key in left {
            if self.removable(&key, generation) {
                removed.insert(key.clone());
            }
            // A rows reply can say the replacement left. Absence inferred
            // from a fleet page says nothing about pending replacements.
            if !page {
                for pointer in &self.pointers {
                    if pointer.to == key
                        && pointer.set_by <= generation
                        && self.removable(&pointer.from, generation)
                    {
                        removed.insert(pointer.from.clone());
                    }
                }
            }
        }
        // A replacement the rows read named and its reply doesn't mention
        // isn't coming.
        for pointer in &self.pointers {
            let unanswered = asked.contains(&pointer.to) && !mentioned.contains(&pointer.to);
            if unanswered
                && pointer.set_by < generation
                && self.removable(&pointer.from, generation)
            {
                removed.insert(pointer.from.clone());
            }
        }

        let mut kept: HashSet<ExecutionKey> = self
            .rows
            .iter()
            .map(|held| held.row.key.clone())
            .filter(|key| !removed.contains(key))
            .collect();
        // A pointer is confirmed once its replacement is held, whichever
        // reply brought it. The retired row then goes, and its removal
        // counts from the retirement, so an older reply can't bring it back.
        let mut retired_by: HashMap<ExecutionKey, u64> = HashMap::new();
        for pointer in self.pointers.iter().filter(|p| kept.contains(&p.from)) {
            if kept.contains(&pointer.to) {
                removed.insert(pointer.from.clone());
                replaced.insert(pointer.from.clone(), pointer.to.clone());
                retired_by.insert(pointer.from.clone(), pointer.set_by);
            } else if terminal_fleet_page {
                removed.insert(pointer.from.clone());
            }
        }
        kept.retain(|key| !removed.contains(key));
        // A replacement that isn't held after all takes nobody's place.
        replaced.retain(|_, to| kept.contains(to));
        if !removed.is_empty() {
            changed = true;
            self.rows.retain(|held| !removed.contains(&held.row.key));
            for key in &removed {
                let at = retired_by
                    .get(key)
                    .map_or(generation, |at| generation.max(*at));
                self.gone.insert(key.clone(), at);
            }
        }
        self.pointers.retain(|pointer| kept.contains(&pointer.from));
        // A retirement this reply recorded is its row's latest state: no
        // reply to an earlier request may change or remove the row, even
        // before its replacement arrives.
        let pending: Vec<ExecutionKey> = self
            .pointers
            .iter()
            .filter(|pointer| pointer.set_by == generation)
            .map(|pointer| pointer.from.clone())
            .collect();
        for key in pending {
            if let Some(index) = self.index(&key) {
                let entry = &mut self.rows[index];
                entry.set_by = entry.set_by.max(generation);
            }
        }

        let follow = |key: Option<ExecutionKey>| {
            key.and_then(|key| moved(key, &before, &replaced, &removed))
        };
        let selected = follow(self.selected.clone());
        changed |= selected != self.selected;
        self.selected = selected;
        self.anchor = follow(self.anchor.take());
        let mut open = None;
        if let Some(key) = self.open.clone() {
            if let Some(to) = replaced.get(&key) {
                self.open = Some(to.clone());
                open = Some(Subject::Replaced(to.clone()));
            } else if removed.contains(&key) {
                self.open = None;
                open = Some(Subject::Lost);
            } else if open_changed {
                open = Some(Subject::Changed);
            }
        }

        // The latest-issued request's totals and their coverage travel together.
        if generation > self.totals_set_by {
            changed |= self.totals.as_ref() != Some(&totals) || self.coverage != coverage;
            self.totals = Some(totals);
            self.coverage = coverage;
            self.totals_set_by = generation;
        }
        // A read issued after the last failure answered, so it is over.
        if !self.stopped && generation > self.failed_at && self.failure.take().is_some() {
            changed = true;
        }
        Applied { changed, open }
    }

    /// Whether a reply to request `generation` may take a held row away:
    /// not when a later reply set it, nor when the person selected it after
    /// the request went, so an earlier read can't undo that choice.
    fn removable(&self, key: &ExecutionKey, generation: u64) -> bool {
        let chosen_since = self.selected.as_ref() == Some(key) && generation < self.selected_at;
        self.index(key).is_some() && self.newer(key, generation) && !chosen_since
    }

    /// Notes that a held row was retired into a replacement not held yet.
    fn point(&mut self, from: ExecutionKey, to: ExecutionKey, generation: u64) {
        self.pointers.retain(|pointer| pointer.from != from);
        self.pointers.push(Pointer {
            from,
            to,
            set_by: generation,
            asked: false,
        });
    }

    /// A replacement that a pointer waits for was itself retired: the
    /// pointer moves on to its successor, confirmed once that is held, or
    /// its row goes when there is none this app can read. A reply to a
    /// request older than the pointer leaves it alone.
    fn repoint(
        &mut self,
        key: &ExecutionKey,
        successor: Option<ExecutionKey>,
        generation: u64,
        removed: &mut HashSet<ExecutionKey>,
    ) {
        let chosen_since = self
            .selected
            .clone()
            .filter(|_| generation < self.selected_at);
        for pointer in &mut self.pointers {
            if pointer.to != *key || pointer.set_by >= generation {
                continue;
            }
            match &successor {
                None => {
                    if chosen_since.as_ref() != Some(&pointer.from) {
                        removed.insert(pointer.from.clone());
                    }
                }
                Some(to) => {
                    pointer.to = to.clone();
                    pointer.set_by = generation;
                    pointer.asked = false;
                }
            }
        }
    }

    /// Notes a failure so that only a read issued after it clears it.
    pub(super) fn failed_now(&mut self) {
        self.failed_at = next_number();
    }
}

/// Where a mark on `key` goes: to its confirmed replacement; if its row
/// went, to the next row that stayed, else the one before, else nowhere.
fn moved(
    key: ExecutionKey,
    before: &[ExecutionKey],
    replaced: &HashMap<ExecutionKey, ExecutionKey>,
    removed: &HashSet<ExecutionKey>,
) -> Option<ExecutionKey> {
    if let Some(to) = replaced.get(&key) {
        return Some(to.clone());
    }
    if !removed.contains(&key) {
        return Some(key);
    }
    let at = before.iter().position(|held| *held == key)?;
    let stayed = |key: &&ExecutionKey| !removed.contains(*key);
    before[at + 1..]
        .iter()
        .find(stayed)
        .or_else(|| before[..at].iter().rev().find(stayed))
        .cloned()
}
