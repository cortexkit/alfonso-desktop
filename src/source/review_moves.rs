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

use alfonso_core::panes::change_move::cannot_read;
use alfonso_core::wire::conn::Conn;
use alfonso_core::wire::places::LookedUp;
use alfonso_core::wire::review_moves::{Home, Unlisted, unlisted};
use alfonso_core::wire::reviews::{self, Changes, Detail, Subject, Unread};

use super::reach::WritePlace;
use super::{Data, Live};
use crate::shown::Shown;

mod questions;

#[derive(Default)]
pub(crate) struct ReviewMoves {
    questions: questions::Questions,
    /// The Fonso of each review the app looked for or sent notes to.
    agents: HashMap<String, String>,
    /// The computer that had a review the lists don't name it for.
    found: HashMap<String, Found>,
    /// The reads that wait to hear where their review's Fonso lives.
    waiting: Vec<Waiting>,
    /// The finished reads requested by a refused round, not an ordinary
    /// refresh that might still answer from the old computer.
    round_reads: HashMap<String, Result<(), Unread>>,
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
    after_round: bool,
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

impl Waiting {
    fn destination(&self, data: &Data) -> Option<Unlisted> {
        let home = data.home_looked_up(&self.agent)?;
        Some(unlisted(self.asked.as_deref(), &home))
    }
}

impl Data {
    pub(crate) fn change_move_words(
        &self,
        agent: &str,
        refusal: &alfonso_core::wire::change_move::Refusal,
        from: Option<&str>,
    ) -> String {
        use alfonso_core::wire::change_move::Refusal;
        let computer = match refusal {
            Refusal::Moving => None,
            Refusal::Moved { holder } => holder
                .as_deref()
                .and_then(|holder| self.machines().label(holder, None))
                .or_else(|| self.move_computer_after(agent, from)),
        };
        let name = self.fleet.name(agent).unwrap_or("This Fonso");
        alfonso_core::panes::change_move::words(name, refusal, computer.as_deref())
    }

    /// A reply from the old computer can arrive before placement catches
    /// up. Its own name must not be shown as the destination.
    pub(crate) fn move_computer_after(&self, agent: &str, from: Option<&str>) -> Option<String> {
        let home = self.home(agent)?;
        let computer = home.computer();
        (computer != from)
            .then(|| self.serving_name(agent, computer))
            .flatten()
            .map(std::borrow::Cow::into_owned)
    }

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

    /// A refused round and a failed read both look for the review the same
    /// way. The round stays in its draft while the review is read.
    pub(crate) fn find_missing_review(
        &mut self,
        review: String,
        agent: String,
        asked: &WritePlace,
        gone: String,
    ) {
        self.reviews.begin_read(&review);
        Shown::quiet(&mut self.review_moves)
            .agents
            .insert(review.clone(), agent.clone());
        self.follow_review(
            Read {
                review,
                part: Part::Threads,
                followed: false,
                after_round: true,
            },
            agent,
            asked.computer().map(str::to_owned),
            gone,
        );
    }

    pub(crate) fn take_round_review(&mut self, review: &str) -> Option<Result<(), Unread>> {
        Shown::quiet(&mut self.review_moves)
            .round_reads
            .remove(review)
    }

    fn follow_review(&mut self, read: Read, agent: String, asked: Option<String>, gone: String) {
        self.look_up_home(&agent);
        Shown::quiet(&mut self.review_moves).waiting.push(Waiting {
            read,
            agent,
            asked,
            gone,
        });
    }

    fn review_read(&mut self, read: Read, asked: Option<String>, result: Result<Brought, Unread>) {
        match result {
            Ok(brought) => {
                if read.after_round {
                    Shown::quiet(&mut self.review_moves)
                        .round_reads
                        .insert(read.review.clone(), Ok(()));
                }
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
            Err(Unread::NoReview(gone)) => {
                let Some(agent) = self.review_agent(&read.review) else {
                    return self.review_unread(read, Unread::Failed(cannot_read("review")));
                };
                self.follow_review(read, agent, asked, gone);
            }
            Err(why) => self.review_unread(read, why),
        }
    }

    /// Ends `read` with why it brought nothing.
    fn review_unread(&mut self, read: Read, why: Unread) {
        if read.after_round {
            Shown::quiet(&mut self.review_moves)
                .round_reads
                .insert(read.review.clone(), Err(why.clone()));
        }
        match read.part {
            Part::Threads => self.apply_review(read.review, Err(why.words())),
            Part::Files { cursor, .. } => {
                self.apply_review_changes(read.review, Err(why), cursor.is_some());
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
            after_round: false,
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
            after_round: false,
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
            let Some(destination) = waiting.destination(data) else {
                Shown::quiet(&mut data.review_moves).waiting.push(waiting);
                continue;
            };
            let Waiting { mut read, gone, .. } = waiting;
            let there = match destination {
                Unlisted::Gone => {
                    data.review_unread(read, Unread::NoReview(gone));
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
                None => data.review_unread(read, Unread::Failed(cannot_read("review"))),
            }
        }
    }
}
