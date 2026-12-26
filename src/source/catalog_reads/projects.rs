//! The Catalog place's reads of each project's context (`context.project`),
//! which names the project's memory pack and its kind, so the project
//! picker can mark the projects that already use a memory pack and the side
//! can count them. Each project is read by its first folder, once a visit,
//! no more than a few at a time. A project the Projects place has already
//! read is taken from what it holds instead, and a project without a folder
//! isn't read.

use std::collections::BTreeMap;
use std::time::Instant;

use alfonso_core::panes::catalog::in_use::{ProjectPack, Round};
use alfonso_core::panes::projects::{self as project_rules, Facts};
use alfonso_core::wire::projects::{self as wire_projects, PackState};
use subc_client_rs::CallError;

use super::{Event, can_write, spawn};
use crate::{shown::Shown, state::App};

/// One visit's contexts of the projects.
#[derive(Default)]
pub(crate) struct Contexts {
    /// Counts the visits, so an answer to an earlier visit's read is
    /// dropped.
    visit: u64,
    /// The visit's reads; none before the list of projects has been read.
    round: Option<Round>,
    /// What each project's context said, by project id: `None` for a read
    /// that failed, or a reply about another project.
    answers: BTreeMap<String, Option<ProjectPack>>,
    /// What an earlier visit's reads said, from the last one that finished.
    /// It stands until this visit's reads have all answered, and for a
    /// project whose read failed since.
    before: Option<BTreeMap<String, Option<ProjectPack>>>,
}

impl Contexts {
    /// What project `id`'s context said, once it has answered.
    pub(crate) fn of(&self, id: &str) -> Option<&ProjectPack> {
        let now = self.answers.get(id).and_then(Option::as_ref);
        now.or_else(|| self.before.as_ref()?.get(id)?.as_ref())
    }

    fn done(&self) -> bool {
        self.round.as_ref().is_some_and(Round::done)
    }

    /// Whether every project with a folder has answered, on this visit or on
    /// an earlier one.
    pub(crate) fn settled(&self) -> bool {
        self.done() || self.before.is_some()
    }

    /// Every context held, once every project with a folder has answered;
    /// none before, so a count never stands on a part of them.
    pub(crate) fn all(&self) -> Option<impl Iterator<Item = &ProjectPack>> {
        let ids = if self.done() {
            &self.answers
        } else {
            self.before.as_ref()?
        };
        Some(ids.keys().filter_map(|id| {
            if self.done() {
                self.of(id)
            } else {
                self.before.as_ref()?.get(id)?.as_ref()
            }
        }))
    }

    /// Starts the next visit, whose reads go out anew.
    fn revisit(&mut self) {
        let done = self.done();
        let held = std::mem::take(&mut self.answers);
        if done {
            let before = self.before.take().unwrap_or_default();
            self.before = Some(
                held.into_iter()
                    .map(|(id, now)| {
                        let now = now.or_else(|| before.get(&id).cloned().flatten());
                        (id, now)
                    })
                    .collect(),
            );
        }
        self.visit += 1;
        self.round = None;
    }

    /// The contexts of a picture, as though every read had answered.
    pub(crate) fn scene(answers: impl IntoIterator<Item = (String, ProjectPack)>) -> Self {
        Self {
            visit: 0,
            round: Some(Round::default()),
            answers: answers
                .into_iter()
                .map(|(id, read)| (id, Some(read)))
                .collect(),
            before: None,
        }
    }

    /// The read of project `id` sent in visit `visit` answered `now`; true
    /// when what a pane draws changed: the project's answer, or the round
    /// finishing, which lets the side count.
    pub(super) fn answered(
        &mut self,
        visit: u64,
        id: String,
        answer: Option<ProjectPack>,
        now: Instant,
    ) -> bool {
        if visit != self.visit {
            return false;
        }
        let Some(round) = self.round.as_mut() else {
            return false;
        };
        let was_done = round.done();
        round.answered(&id, now);
        let finished = !was_done && round.done();
        let differs = self.answers.get(&id) != Some(&answer);
        if differs {
            self.answers.insert(id, answer);
        }
        differs || finished
    }
}

/// Starts the visit's reads: a new visit when the place or a pack picker
/// comes into sight (`arriving`), its round once the list of projects has
/// been read, and on every poll as many reads as the round has room for.
pub(super) fn poll(s: &mut App, arriving: bool, now: Instant) {
    if arriving {
        // What the last finished reads said goes on being drawn, so only a
        // visit left before it finished takes anything away.
        Shown::apply(&mut s.data.cloud_catalog, |held| {
            let partial = !held.contexts.done() && !held.contexts.answers.is_empty();
            held.contexts.revisit();
            partial
        });
    }
    // The reads go out on the daemon link a write takes, or to a test's
    // stand-in for Entorhinal.
    if s.data.cloud_catalog.contexts.round.is_none() && can_write(s) {
        begin(s);
    }
    let visit = s.data.cloud_catalog.contexts.visit;
    let started = match Shown::quiet(&mut s.data.cloud_catalog)
        .contexts
        .round
        .as_mut()
    {
        Some(round) => round.start(now),
        None => return,
    };
    for (id, folder) in started {
        read(s, visit, id, folder);
    }
}

/// Begins the visit's round once the list of projects has been read: each
/// project the Projects place has read already is taken from there, and
/// the others with a folder wait for their read.
fn begin(s: &mut App) {
    let Some(list) = s.data.projects.registry.as_ref() else {
        return;
    };
    let facts = &s.data.projects.facts;
    let mut known = BTreeMap::new();
    let mut waiting = Vec::new();
    for project in list.projects.iter().flatten() {
        let Some(id) = project.id() else {
            continue;
        };
        if let Some(read) = from_facts(facts, id) {
            known.insert(id.to_owned(), Some(read));
        } else if let Some(folder) = project_rules::folders(project).first() {
            waiting.push((id.to_owned(), folder.path.to_owned()));
        }
    }
    let contexts = &mut s.data.cloud_catalog.contexts;
    contexts.round = Some(Round::new(waiting));
    contexts.answers = known;
}

/// What the Projects place has already read of project `id`: its pack, and
/// for a project with no pack of its own, its kind as well.
fn from_facts(facts: &Facts, id: &str) -> Option<ProjectPack> {
    let pack = facts.packs.get(id)?;
    let domain = facts.domains.get(id);
    if pack.state == PackState::Unset && domain.is_none() {
        return None;
    }
    Some(ProjectPack {
        domain: domain.cloned().flatten(),
        pack: pack.clone(),
    })
}

/// Reads project `id`'s context by its `folder`, for visit `visit`.
fn read(s: &mut App, visit: u64, id: String, folder: String) {
    let request = wire_projects::context(&folder);
    #[cfg(test)]
    if let Some(call) = Shown::peek(&s.data.cloud_catalog).calls.clone() {
        let answer = answer(&id, call(request));
        Shown::quiet(&mut s.data.cloud_catalog)
            .events
            .push(Event::Context(visit, id, answer));
        s.wake_for_poll();
        return;
    }
    let Some(consumer) = s
        .live
        .as_ref()
        .and_then(|live| live.consumer.get().cloned())
    else {
        // The link went down since the round began: the read answers as
        // failed at once, so the round still ends.
        Shown::quiet(&mut s.data.cloud_catalog)
            .events
            .push(Event::Context(visit, id, None));
        s.wake_for_poll();
        return;
    };
    spawn(s, async move {
        let answer = answer(&id, request.call(&consumer).await);
        Event::Context(visit, id, answer)
    });
}

/// What the read of project `id`'s context answered: its pack and kind, or
/// none for a failure, a reply without a pack the app can read, or a reply
/// about another project (the folder has moved to it since the list).
pub(crate) fn answer(id: &str, result: Result<Vec<u8>, CallError>) -> Option<ProjectPack> {
    let reply = match result {
        Ok(bytes) => wire_projects::domain(&bytes)
            .inspect_err(|error| alfonso_core::log_line!("catalog: project context reply: {error}"))
            .ok()?,
        Err(error) => {
            alfonso_core::log_line!("catalog: project context of {id}: {error}");
            return None;
        }
    };
    if reply.project_id != id {
        return None;
    }
    Some(ProjectPack {
        domain: reply.domain.flatten(),
        pack: reply.project_pack?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pack(name: &str) -> Option<ProjectPack> {
        Some(ProjectPack {
            domain: Some(name.into()),
            pack: alfonso_core::wire::projects::PackRead {
                project_id: "pj".into(),
                state: PackState::Unset,
                pack: None,
                local: None,
                status: None,
            },
        })
    }

    /// The marks and counts of an earlier visit stand until every project has
    /// answered again, and for a project whose read failed since.
    #[test]
    fn a_visit_draws_the_last_ones_answers_until_its_own_are_in() {
        let now = Instant::now();
        let visit = |held: &mut Contexts| {
            held.revisit();
            held.round = Some(Round::new(
                ["one", "two"].map(|id| (id.to_owned(), format!("/{id}"))),
            ));
            held.round.as_mut().unwrap().start(now);
            held.visit
        };
        let mut held = Contexts::default();
        let first = visit(&mut held);
        assert!(!held.settled() && held.all().is_none());
        held.answered(first, "one".into(), pack("a"), now);
        assert!(held.of("one").is_some() && held.all().is_none());
        held.answered(first, "two".into(), pack("b"), now);
        assert_eq!(held.all().unwrap().count(), 2);

        let second = visit(&mut held);
        assert!(held.settled(), "the last visit's stand");
        assert_eq!(held.all().unwrap().count(), 2);
        assert!(!held.answered(first, "one".into(), None, now), "too late");
        held.answered(second, "one".into(), None, now);
        assert_eq!(held.of("one"), pack("a").as_ref(), "its read failed");
        assert_eq!(held.all().unwrap().count(), 2);
        held.answered(second, "two".into(), pack("c"), now);
        assert_eq!(held.of("two"), pack("c").as_ref());
        assert_eq!(held.all().unwrap().count(), 2);
    }
}
