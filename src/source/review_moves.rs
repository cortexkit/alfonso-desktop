//! Which computer a review is read from and sent to, once its Fonso may have
//! moved. The lists name the computer that listed a review, and can go on
//! naming the one its Fonso left. That computer then says it knows no such
//! review. Before anything is said to be gone, the app asks where the Fonso
//! lives now and reads the review there. What each answer means is core's
//! (`alfonso_core::wire::review_moves`).
//!
//! A read follows its review once. A round never goes anywhere by itself: it
//! is kept, and the person's next press sends it to where the Fonso lives
//! (`crate::panes::document::notes`).

use std::collections::HashMap;

use alfonso_core::wire::conn::Conn;
use alfonso_core::wire::places::LookedUp;
use alfonso_core::wire::review_moves::{ELSEWHERE, Home, Unlisted, unlisted};
use alfonso_core::wire::reviews::{self, Changes, Detail, Subject, Unread};

use super::reach::WritePlace;
use super::{Data, Live};
use crate::shown::Shown;

#[derive(Default)]
pub(crate) struct ReviewMoves {
    /// The Fonso of each review the app looked for or sent notes to.
    agents: HashMap<String, String>,
    /// The computer that had a review the lists don't name it for.
    found: HashMap<String, Found>,
    /// The reads that wait to hear where their review's Fonso lives.
    waiting: Vec<Waiting>,
}

/// Where a review was found.
struct Found {
    /// The paired computer that had it; none for this one.
    computer: Option<String>,
    /// The paired computer the lists named for it then; none for this one,
    /// and for a review in no list. Once the lists name another, they know
    /// better.
    listed: Option<String>,
}

/// One read of a review.
#[derive(Clone)]
struct Read {
    review: String,
    part: Part,
    /// It was asked where the Fonso lives already, after another computer
    /// didn't know the review.
    followed: bool,
}

#[derive(Clone)]
enum Part {
    /// The review with its notes and their threads.
    Threads,
    /// A page of a code change's files as of a round.
    Files { round: u64, cursor: Option<String> },
}

/// What a read brought.
enum Brought {
    Threads(Box<(Detail, Vec<String>)>),
    Files(Changes),
}

/// A read that the computer `asked` answered with no such review, and what
/// the person reads if that is the last word.
struct Waiting {
    read: Read,
    agent: String,
    asked: Option<String>,
    gone: String,
}

impl Data {
    /// The paired computer review `id` is on, as far as the app knows; none
    /// for this one.
    pub(crate) fn review_computer(&self, id: &str) -> Option<&str> {
        let listed = self.artifact_computer(id);
        let Some(found) = self.review_moves.found.get(id) else {
            return listed;
        };
        // One the app has no link to can't say whether the review moved on.
        let reached = found
            .computer
            .as_deref()
            .is_none_or(|computer| self.computer_bindings.get(computer).is_some());
        if reached && found.listed.as_deref() == listed {
            found.computer.as_deref()
        } else {
            listed
        }
    }

    /// Review `id` of the Fonso `agent` is on `computer`, which had it.
    pub(crate) fn review_found(&mut self, id: &str, computer: Option<&str>, agent: Option<&str>) {
        let listed = self.artifact_computer(id).map(str::to_owned);
        if let Some(agent) = agent
            && self.review_moves.agents.get(id).map(String::as_str) != Some(agent)
        {
            Shown::quiet(&mut self.review_moves)
                .agents
                .insert(id.to_owned(), agent.to_owned());
        }
        if self.review_computer(id) == computer {
            return;
        }
        if listed.as_deref() == computer {
            self.review_moves.found.remove(id);
        } else {
            let computer = computer.map(str::to_owned);
            self.review_moves
                .found
                .insert(id.to_owned(), Found { computer, listed });
        }
    }

    /// The Fonso review `id` goes to, when the app knows it.
    fn review_agent(&self, id: &str) -> Option<String> {
        if let Some(agent) = self.review_moves.agents.get(id) {
            return Some(agent.clone());
        }
        let subject = self
            .reviews
            .by_id
            .get(id)
            .and_then(|held| held.detail.as_ref()?.subject.as_ref());
        if let Some(agent) = subject.and_then(|subject| self.notes_agent(subject)) {
            return Some(agent.to_owned());
        }
        std::iter::once(&*self.artifacts)
            .chain(self.remote_artifacts.values())
            .flat_map(|held| &held.by_agent)
            .find_map(|(key, listing)| {
                let row = listing.rows.iter().find(|row| row.id == id)?;
                // A list of several Fonsos says whose each row is; one
                // Fonso's own list is kept under its id.
                match row
                    .owner
                    .as_ref()
                    .or(row.review.as_ref().and_then(|review| review.owner.as_ref()))
                {
                    Some(owner) => Some(owner.agent.clone()),
                    None => self.fleet.agents.contains_key(key).then(|| key.clone()),
                }
            })
    }

    /// The computer that keeps the reviews of `subject`: the paired one its
    /// Fonso lives on, or the one that lists its question.
    pub(crate) fn reviews_computer(&self, subject: &Subject) -> Option<String> {
        let home = self
            .notes_agent(subject)
            .and_then(|agent| self.home(agent))
            .and_then(|home| home.computer().map(str::to_owned));
        home.or_else(|| match subject {
            Subject::Artifact { ask, .. } => {
                self.asks.computer_of(ask).flatten().map(str::to_owned)
            }
            _ => None,
        })
    }

    /// Asks where `agent` lives now. False when nothing can be asked.
    pub(crate) fn look_up_home(&mut self, agent: &str) -> bool {
        self.refresh_holder(agent);
        self.places_looked_up(agent) == LookedUp::Asking
    }

    fn places_looked_up(&self, agent: &str) -> LookedUp {
        crate::shown::ShownBy::peek(&self.places).looked_up(agent)
    }

    /// Where `agent` lives as [`Data::look_up_home`] was answered; none
    /// while it isn't yet.
    pub(crate) fn home_looked_up(&self, agent: &str) -> Option<Home> {
        let place = self.place_of(agent);
        Home::of(
            place,
            self.links.holder(place),
            self.places_looked_up(agent),
        )
    }

    /// Whether `agent` is known already not to live at `place`, or to be on
    /// its way.
    pub(crate) fn lives_elsewhere(&self, agent: &str, place: &WritePlace) -> bool {
        let moving = self
            .place_of(agent)
            .is_some_and(|place| place.stale || place.moving.is_some());
        moving
            || self
                .home(agent)
                .is_some_and(|home| home.computer() != place.computer())
    }

    fn review_read(&mut self, read: Read, asked: Option<String>, result: Result<Brought, Unread>) {
        match result {
            Ok(brought) => {
                self.review_found(&read.review, asked.as_deref(), None);
                match brought {
                    Brought::Threads(held) => self.apply_review(read.review, Ok(*held)),
                    Brought::Files(files) => {
                        let later = matches!(
                            read.part,
                            Part::Files {
                                cursor: Some(_),
                                ..
                            }
                        );
                        self.apply_review_changes(read.review, Ok(files), later);
                    }
                }
            }
            Err(Unread::Failed(reason)) => self.review_unread(read, reason),
            Err(Unread::NoReview(gone)) => {
                let Some(agent) = self.review_agent(&read.review) else {
                    return self.review_unread(read, ELSEWHERE.into());
                };
                self.look_up_home(&agent);
                Shown::quiet(&mut self.review_moves).waiting.push(Waiting {
                    read,
                    agent,
                    asked,
                    gone,
                });
            }
        }
    }

    /// Ends `read` with why it brought nothing.
    fn review_unread(&mut self, read: Read, reason: String) {
        match read.part {
            Part::Threads => self.apply_review(read.review, Err(reason)),
            Part::Files { cursor, .. } => {
                self.apply_review_changes(read.review, Err(reason), cursor.is_some());
            }
        }
    }
}

impl Live {
    /// Reads review `id` from `computer` over `conn`.
    pub(super) fn read_review(&self, conn: Conn, computer: Option<String>, id: String) {
        let read = Read {
            review: id,
            part: Part::Threads,
            followed: false,
        };
        self.start_review_read(conn, computer, read);
    }

    /// Reads a page of code change `review`'s files from `computer` over
    /// `conn`.
    pub(super) fn read_review_files(
        &self,
        conn: Conn,
        computer: Option<String>,
        (review, round, cursor): (String, u64, Option<String>),
    ) {
        let read = Read {
            review,
            part: Part::Files { round, cursor },
            followed: false,
        };
        self.start_review_read(conn, computer, read);
    }

    fn start_review_read(&self, conn: Conn, computer: Option<String>, read: Read) {
        let out = self.out.clone();
        self.runtime.spawn(async move {
            let asked = read.clone();
            let task = tokio::spawn(async move {
                match &asked.part {
                    Part::Threads => reviews::fetch(&conn, &asked.review)
                        .await
                        .map(|held| Brought::Threads(Box::new(held))),
                    Part::Files { round, cursor } => {
                        reviews::fetch_changes(&conn, &asked.review, *round, cursor.as_deref())
                            .await
                            .map(Brought::Files)
                    }
                }
            });
            let result = task
                .await
                .unwrap_or_else(|error| Err(Unread::Failed(format!("The read stopped: {error}"))));
            out.change(move |data| data.review_read(read, computer, result));
        });
    }

    /// Goes on with the reads whose Fonso's home was asked for and is known
    /// now: each is made there once, or ends with what to say instead.
    pub(crate) fn follow_moved_reviews(&self, data: &mut Data) {
        if data.review_moves.waiting.is_empty() {
            return;
        }
        for waiting in std::mem::take(&mut Shown::quiet(&mut data.review_moves).waiting) {
            let Some(home) = data.home_looked_up(&waiting.agent) else {
                Shown::quiet(&mut data.review_moves).waiting.push(waiting);
                continue;
            };
            let Waiting {
                mut read,
                asked,
                gone,
                ..
            } = waiting;
            let there = match unlisted(asked.as_deref(), &home) {
                Unlisted::Gone => {
                    data.review_unread(read, gone);
                    continue;
                }
                Unlisted::Moved(computer) if !read.followed => self
                    .files_conn(data, computer.as_deref())
                    .map(|conn| (conn, computer)),
                Unlisted::Moved(_) | Unlisted::MaybeMoved => None,
            };
            match there {
                Some((conn, computer)) => {
                    read.followed = true;
                    self.start_review_read(conn, computer, read);
                }
                None => data.review_unread(read, ELSEWHERE.into()),
            }
        }
    }
}
