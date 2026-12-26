//! Checks the observed list without relying on what a connection did with it.

use std::collections::{HashMap, HashSet};

use alfonso_chat::list::shared::{Answer, Entry, Held, Kind, State, Stretch, View};
use serde::Serialize;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub resume: Option<(String, u64)>,
    pub runs: Vec<(Stretch, bool, Vec<Entry>)>,
    pub chat: Option<Entry>,
}

impl Snapshot {
    pub fn from(held: &Held) -> Self {
        Self {
            resume: held.resume(View::Full).map(|(log, n)| (log.to_owned(), n)),
            runs: held
                .runs(View::Full)
                .into_iter()
                .map(|run| {
                    (
                        run.stretch,
                        run.old,
                        run.entries.into_iter().cloned().collect(),
                    )
                })
                .collect(),
            chat: held.chat().cloned(),
        }
    }

    pub fn end(&self) -> Option<(&Stretch, &[Entry])> {
        let (stretch, old, entries) = self.runs.last()?;
        (!old && stretch.before.is_none()).then_some((stretch, entries))
    }

    fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.runs
            .iter()
            .flat_map(|(_, _, entries)| entries)
            .chain(self.chat.iter())
    }

    fn covers(&self, entry: &Entry) -> bool {
        if entry.place.is_empty() || entry.kind == Kind::Chat || awaits_delivery(entry) {
            return self
                .runs
                .last()
                .is_some_and(|(stretch, _, _)| stretch.before.is_none());
        }
        self.runs
            .iter()
            .any(|(stretch, _, _)| stretch.covers(&entry.place))
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Problem {
    Place,
    Order,
    Disappeared,
    State,
    Revision,
    Alias,
    ReturnChanged,
    ReturnOpenedWatch,
}

#[derive(Debug, Hash, PartialEq, Eq, Serialize)]
pub struct Fault {
    pub problem: Problem,
    pub kind: Option<Kind>,
    pub entry: Option<String>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Rewrite {
    entry: String,
    pub kind: Kind,
    pub before_bytes: usize,
    pub after_bytes: usize,
}

#[derive(Default, Serialize)]
pub struct Checks {
    pub faults: Vec<Fault>,
    pub rewrites: Vec<Rewrite>,
    pub withdrawn: usize,
    #[serde(skip)]
    seen: HashSet<(Problem, Option<Kind>, Option<String>)>,
}

fn key(entry: &Entry) -> (&str, Kind) {
    (&entry.id, entry.kind)
}

fn awaits_delivery(entry: &Entry) -> bool {
    matches!(entry.kind, Kind::Person | Kind::HandOff)
        && matches!(
            entry.state,
            State::Waiting | State::Unknown | State::Refused
        )
}

impl Checks {
    pub fn fault(&mut self, problem: Problem, entry: Option<&Entry>) {
        let kind = entry.map(|entry| entry.kind);
        let entry = entry.map(|entry| entry.id.clone());
        if self.seen.insert((problem, kind, entry.clone())) {
            self.faults.push(Fault {
                problem,
                kind,
                entry,
            });
        }
    }

    pub fn changed(
        &mut self,
        before: &Snapshot,
        after: &Snapshot,
        withdrawn: impl Fn(&str) -> bool,
    ) {
        self.aliases(after);
        if matches!((&before.resume, &after.resume), (Some((a, _)), Some((b, _))) if a != b) {
            // Places and versions only have meaning within their own log.
            return;
        }
        let now: HashMap<_, _> = after
            .entries()
            .enumerate()
            .map(|(i, entry)| (key(entry), (i, entry)))
            .collect();
        let names: HashSet<_> = after.entries().map(|entry| entry.id.as_str()).collect();
        let mut last_position = None;
        for old in before.entries() {
            match now.get(&key(old)) {
                Some(&(position, new)) => {
                    // A queued message can take its permanent place once.
                    if old.place == new.place || (!old.place.is_empty() && !awaits_delivery(old)) {
                        if last_position.is_some_and(|last| last > position) {
                            self.fault(Problem::Order, Some(old));
                        }
                        last_position = Some(position);
                    }
                    self.entry_changed(old, new);
                }
                None if withdrawn(&old.id) => self.withdrawn += 1,
                // A different kind under the same name is a new row on a retry.
                None if names.contains(old.id.as_str()) => {}
                // A cut in held coverage, not an omission from a covered stretch.
                None if !after.covers(old) => {}
                None => self.fault(Problem::Disappeared, Some(old)),
            }
        }
    }

    fn entry_changed(&mut self, old: &Entry, new: &Entry) {
        if !old.place.is_empty() && !awaits_delivery(old) && old.place != new.place {
            self.fault(Problem::Place, Some(new));
        }
        if new.rev < old.rev || (new.rev == old.rev && new != old) {
            self.fault(Problem::Revision, Some(new));
        }
        let ended = matches!(
            old.state,
            State::Settled | State::Failed | State::Unanswered
        );
        let finished_text = old.state == State::Settled
            && matches!(old.kind, Kind::Passage | Kind::Thinking | Kind::Say);
        let (from, to) = (
            old.text().unwrap_or_default(),
            new.text().unwrap_or_default(),
        );
        if (old.kind == Kind::Call && ended && matches!(new.state, State::Running | State::Writing))
            || (finished_text && (new.state == State::Writing || from != to))
            || (matches!(old.kind, Kind::Person | Kind::HandOff)
                && matches!(old.state, State::Settled | State::Refused)
                && new.state == State::Waiting)
        {
            self.fault(Problem::State, Some(new));
        }
        if old.state == State::Writing && !to.starts_with(from) {
            self.rewrites.push(Rewrite {
                entry: old.id.clone(),
                kind: old.kind,
                before_bytes: from.len(),
                after_bytes: to.len(),
            });
        }
    }

    fn aliases(&mut self, snapshot: &Snapshot) {
        let mut parts = HashMap::new();
        let mut places = HashMap::new();
        for entry in snapshot.entries() {
            if let Some(message) = entry.message.as_deref() {
                let part = entry.part.as_deref().filter(|part| !part.is_empty());
                let alias = part.is_some_and(|part| {
                    parts
                        .insert((entry.kind, message, part), entry.id.as_str())
                        .is_some_and(|id| id != entry.id)
                });
                let same_place = !entry.place.is_empty()
                    && places
                        .insert(
                            (entry.kind, message, entry.place.as_str()),
                            (entry.id.as_str(), part),
                        )
                        .is_some_and(|(id, other)| {
                            id != entry.id && (part.is_none() || other.is_none())
                        });
                if alias || same_place {
                    self.fault(Problem::Alias, Some(entry));
                }
            }
        }
    }

    /// The follower keeps the highest version, so a bad version on the live
    /// line can leave no trace in the held list. Don't apply this to read
    /// replies: a read may legitimately describe an earlier moment.
    pub fn live_versions(&mut self, before: &Snapshot, answer: &Answer, opening: bool) {
        let Some((log, last)) = &before.resume else {
            return;
        };
        if *log != answer.log || (!opening && answer.after != Some(*last)) {
            return;
        }
        let old: HashMap<_, _> = before.entries().map(|entry| (key(entry), entry)).collect();
        for entry in &answer.entries {
            if let Some(prior) = old.get(&key(entry))
                && (entry.rev < prior.rev || (entry.rev == prior.rev && entry != *prior))
            {
                self.fault(Problem::Revision, Some(entry));
            }
        }
        for growth in &answer.growth {
            if let Some(entry) = before.entries().find(|entry| entry.id == growth.id)
                && (growth.rev <= growth.onto || growth.rev <= entry.rev)
            {
                self.fault(Problem::Revision, Some(entry));
            }
        }
    }
}

#[cfg(test)]
#[path = "check_tests.rs"]
mod tests;
