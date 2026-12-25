//! A service's review of what removing a project would delete on one computer.
//! Agent Coordination reviews the project's chats; Magic Context reviews its
//! memories, answers, chat summaries, notes and records. A review that is
//! malformed or incomplete is refused, never read as an empty list, because
//! an empty list would look safe to remove.

use std::fmt;

use super::status::{Object, Scope};

mod check;
mod raw;

/// The service whose review is being read. Each service sends its own groups
/// and its own facts about the project.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Owner {
    AgentCoordination,
    MagicContext,
    ChatViews,
}

/// One service's review, read only after every check passed. Its fields are
/// private so a review can only come from [`decode`].
#[derive(Clone, PartialEq, Eq)]
pub struct Review {
    computer: String,
    review_id: String,
    review_digest: String,
    created_at_ms: u64,
    expires_at_ms: u64,
    facts: Facts,
    groups: Vec<Group>,
}

impl Review {
    pub fn owner(&self) -> Owner {
        match self.facts {
            Facts::AgentCoordination(_) => Owner::AgentCoordination,
            Facts::MagicContext { .. } => Owner::MagicContext,
        }
    }

    /// The computer the review describes, exactly as the service named it.
    pub fn computer(&self) -> &str {
        &self.computer
    }

    pub fn review_id(&self) -> &str {
        &self.review_id
    }

    /// The service's own digest of the review. It is passed back unchanged;
    /// the app never computes it.
    pub fn review_digest(&self) -> &str {
        &self.review_digest
    }

    pub fn created_at_ms(&self) -> u64 {
        self.created_at_ms
    }

    pub fn expires_at_ms(&self) -> u64 {
        self.expires_at_ms
    }

    pub fn facts(&self) -> &Facts {
        &self.facts
    }

    /// The groups in the order the service sent them. A group is identified
    /// by its id, never by its place in this list.
    pub fn groups(&self) -> &[Group] {
        &self.groups
    }
}

// The computer, review id and digest identify a person's machine and an
// authorisation, so they never appear in debug output or logs.
impl fmt::Debug for Review {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Review")
            .field("computer", &Redacted)
            .field("review_id", &Redacted)
            .field("review_digest", &Redacted)
            .field("created_at_ms", &self.created_at_ms)
            .field("expires_at_ms", &self.expires_at_ms)
            .field("facts", &self.facts)
            .field("groups", &self.groups)
            .finish()
    }
}

/// What only one service reports about the project as a whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Facts {
    /// Chats Agent Coordination keeps whatever is selected, such as a quick
    /// session that is still running or a worker awaiting review.
    AgentCoordination(Held),
    /// Whether Magic Context shares this project's memories and answers with
    /// the person's other computers.
    MagicContext { sharing: Sharing },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Held {
    pub quick_sessions: u64,
    pub worker_chats: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sharing {
    On,
    Off,
}

/// The registry records groups by service. The last two are reviewed only
/// after the person chooses chats from Agent Coordination's review.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Ord, PartialOrd, Hash)]
pub enum GroupId {
    QuickSessions,
    WorkerChats,
    MemoriesShared,
    MemoriesLocal,
    AnswersShared,
    AnswersLocal,
    Chats,
    Notes,
    Records,
    Display,
    SendRecords,
}

impl GroupId {
    /// The id as the service spells it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::QuickSessions => "quick_sessions",
            Self::WorkerChats => "worker_chats",
            Self::MemoriesShared => "memories_shared",
            Self::MemoriesLocal => "memories_local",
            Self::AnswersShared => "answers_shared",
            Self::AnswersLocal => "answers_local",
            Self::Chats => "chats",
            Self::Notes => "notes",
            Self::Records => "records",
            Self::Display => "display",
            Self::SendRecords => "send_records",
        }
    }

    pub fn owner(self) -> Owner {
        match self {
            Self::QuickSessions | Self::WorkerChats => Owner::AgentCoordination,
            Self::Display | Self::SendRecords => Owner::ChatViews,
            _ => Owner::MagicContext,
        }
    }

    /// Only shared memories and answers are deleted on every computer.
    pub fn scope(self) -> Scope {
        match self {
            Self::MemoriesShared | Self::AnswersShared => Scope::Shared,
            _ => Scope::Local,
        }
    }

    /// Only the two services answering `project.removal_review`.
    fn parse(id: &str) -> Option<Self> {
        [
            Self::QuickSessions,
            Self::WorkerChats,
            Self::MemoriesShared,
            Self::MemoriesLocal,
            Self::AnswersShared,
            Self::AnswersLocal,
            Self::Chats,
            Self::Notes,
            Self::Records,
        ]
        .into_iter()
        .find(|group| group.as_str() == id)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub id: GroupId,
    /// The service's own words for the group.
    pub label: String,
    pub scope: Scope,
    pub counts: Counts,
    /// Present exactly on shared groups.
    pub shared_view: Option<SharedView>,
    /// Filled on the groups that list chats; empty on every other group.
    /// Agent Coordination's rows are the chats it would delete. Magic
    /// Context's rows name the chats whose summaries and search index it
    /// would delete; the chats themselves are not Magic Context's to delete.
    pub chats: Vec<Chat>,
}

/// The counts each group reports, exactly as the service gave them. Nothing
/// here is a total the app worked out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Counts {
    /// Agent Coordination's quick-session and worker chat groups.
    Chats {
        chats: u64,
    },
    /// `not_synced` counts memories not yet sent to the other computers; they
    /// are not among `memories`. Shared memories always report it; local
    /// memories report it only while sharing is off, and only when above zero.
    Memories {
        memories: u64,
        observations: u64,
        not_synced: Option<u64>,
    },
    /// `not_synced` follows the same rule as for memories.
    Answers {
        answers: u64,
        not_synced: Option<u64>,
    },
    /// Magic Context's summaries and search index of the project's chats.
    ChatSummaries {
        chats: u64,
        notes_in_chats: u64,
        summaries: u64,
    },
    Notes {
        notes: u64,
    },
    Records {
        answer_candidates: u64,
        docs_proposals: u64,
        indexed_commits: u64,
        keeper_rows: u64,
        task_runs: u64,
    },
}

/// What this computer has seen of a shared group, so the other computers can
/// tell whether they delete the same items.
#[derive(Clone, PartialEq, Eq)]
pub struct SharedView {
    pub count: u64,
    /// The service's SHA-256 of the item ids, passed back unchanged.
    pub ids_digest: String,
    pub synced_through: u64,
}

impl fmt::Debug for SharedView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SharedView")
            .field("count", &self.count)
            .field("ids_digest", &Redacted)
            .field("synced_through", &self.synced_through)
            .finish()
    }
}

/// One chat a group names. In an Agent Coordination group the chat itself
/// would be deleted; in Magic Context's chats group only Magic Context's data
/// about the chat would be. Agent Coordination always names the runner; Magic
/// Context leaves it out for chats recorded before runners were tracked.
#[derive(Clone, PartialEq, Eq)]
pub struct Chat {
    pub runner: Option<String>,
    pub harness: String,
    pub session_id: String,
}

// Runner and session ids name a person's machines and chats; only the harness,
// which is the name of a chat program, is shown.
impl fmt::Debug for Chat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Chat")
            .field("runner", &self.runner.as_ref().map(|_| Redacted))
            .field("harness", &self.harness)
            .field("session_id", &Redacted)
            .finish()
    }
}

struct Redacted;

impl fmt::Debug for Redacted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<redacted>")
    }
}

/// Why a review was refused. It carries no part of the reply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Not a wrapped review object of the expected shape: a refusal, a bare
    /// reply, a missing, null, repeated or unknown member, or a wrong type.
    Unreadable,
    /// The facts belong to the other service.
    WrongOwner,
    /// The review is for a computer other than the one asked.
    WrongComputer,
    /// Well formed, but its values break the review's rules.
    Invalid,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Unreadable => "Unreadable removal review",
            Self::WrongOwner => "Removal review is from another service",
            Self::WrongComputer => "Removal review is for another computer",
            Self::Invalid => "Invalid removal review",
        })
    }
}

impl std::error::Error for Error {}

/// Read one service's review of `expected_computer`. Only a reply wrapped in
/// `{"result": …}` is read, and nothing of the body is kept beyond the values
/// returned.
pub fn decode(owner: Owner, body: &[u8], expected_computer: &str) -> Result<Review, Error> {
    let Object(raw::Envelope {
        result: Object(reply),
    }) = serde_json::from_slice(body).map_err(|_| Error::Unreadable)?;
    check::review(owner, reply, expected_computer)
}

#[cfg(test)]
mod tests;
