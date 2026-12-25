//! Reads `ck hub join --stream` (`ck.hub.join.event/v1`): this computer
//! joining another one's hub, the one computer through which a person's
//! computers share rooms, moves and memories. The envelope, the questions,
//! the system prompts, the errors and the end are setup's own
//! ([`super::Event`]), and so are the lines the app answers with
//! ([`super::inputs`]). What only a join says is here. No process lives here.
//!
//! The contract lets newer versions add words, members and events, and one
//! the app doesn't know is passed over.

use serde::Deserialize;

use crate::doctor::{Fields, Line as AnyLine, envelope, nullable, objects, words};

mod state;
pub use state::{JoinState, Outcome, Step};

#[cfg(any(test, feature = "test-support"))]
pub mod samples;
#[cfg(test)]
mod tests;

pub const SCHEMA: &str = "ck.hub.join.event/v1";

/// One decoded line of the join's stream.
pub type Line = AnyLine<Event>;

words!(Phase {
    // The other computer hasn't said yet which hub it uses.
    WaitingForComputer = "waiting_for_computer",
    // Neither computer has anything, and this one waits for the other to
    // join it.
    WaitingToBeJoined = "waiting_to_be_joined",
    // From here on something may have changed.
    ChoosingHub = "choosing_hub",
    // Both chose each other, and this one goes back to itself.
    SteppingBack = "stepping_back",
    Connecting = "connecting",
    ReadingReport = "reading_report",
    Joining = "joining",
    Finishing = "finishing",
});

words!(ItemKind {
    Fonsos = "fonsos",
    Projects = "projects",
    Workspaces = "workspaces",
    // Memories of workspaces, which stay with the old workspace.
    WorkspaceMemories = "workspace_memories",
    // Lasting permissions, which are asked again after the join.
    Permissions = "permissions",
});

words!(JoinResult {
    Joined = "joined",
    // This computer had nothing to bring along.
    Arrived = "arrived",
});

/// The arguments that start a join with the computer `fingerprint`, which
/// names it where two computers share a name. `by_itself` leaves the first
/// question out when neither computer needs the person to choose.
pub fn start_args(fingerprint: &str, by_itself: bool) -> Vec<String> {
    let mut argv = vec![
        "hub".to_owned(),
        "join".into(),
        fingerprint.into(),
        "--stream".into(),
    ];
    if by_itself {
        argv.push("--yes-if-empty".into());
    }
    argv
}

/// The arguments that go on with the join this computer has begun.
pub fn resume_args() -> Vec<String> {
    ["hub", "join", "--stream", "--resume"]
        .map(Into::into)
        .into()
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Start {
    #[serde(default, deserialize_with = "nullable")]
    pub version: Option<String>,
    /// The other computer's name; null when there is no join to go on with.
    #[serde(default, deserialize_with = "nullable")]
    pub computer: Option<String>,
}

/// What this computer has of its own, before anything changes.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Before {
    /// It has no Fonso, project or workspace at all.
    pub empty: bool,
    #[serde(deserialize_with = "objects")]
    pub items: Vec<Item>,
}

impl Before {
    pub fn item(&self, kind: &ItemKind) -> Option<&Item> {
        self.items.iter().find(|item| item.kind == *kind)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Item {
    pub kind: ItemKind,
    /// Null when it couldn't be counted, which is not zero.
    #[serde(deserialize_with = "nullable")]
    pub count: Option<u64>,
    /// At most 20 of them, so fewer than `count` can be here.
    #[serde(default)]
    pub names: Vec<String>,
}

/// What the join does, known once the other computer is chosen.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Report {
    pub main_computer: String,
    /// The Fonsos that come along.
    #[serde(deserialize_with = "objects")]
    pub fonsos: Vec<Fonso>,
    /// The Fonsos that stay behind.
    #[serde(deserialize_with = "objects")]
    pub staying: Vec<Staying>,
    pub report: Written,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Fonso {
    pub name: String,
    /// It becomes one with a Fonso that is there already.
    #[serde(default)]
    pub merged: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Staying {
    pub name: String,
}

/// The report as the service that keeps the shared records wrote it. The
/// app reads its digest, which tells one report from the next.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Written {
    pub report_digest: String,
}

/// Something that has another id or name after the join.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Change {
    pub kind: String,
    #[serde(default, deserialize_with = "nullable")]
    pub old_name: Option<String>,
    #[serde(default, deserialize_with = "nullable")]
    pub new_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Done {
    pub text: String,
    pub result: JoinResult,
    #[serde(default, deserialize_with = "objects")]
    pub id_changes: Vec<Change>,
}

impl Done {
    /// The Fonsos that are called something else now, each by its old name
    /// and its new one.
    pub fn renamed(&self) -> impl Iterator<Item = (&str, &str)> {
        self.id_changes
            .iter()
            .filter(|change| change.kind == "agent_name")
            .filter_map(|change| Some((change.old_name.as_deref()?, change.new_name.as_deref()?)))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Failed {
    pub code: String,
    /// What happened.
    pub sentence: String,
    /// What the person can do about it.
    pub next: String,
    /// The same join can succeed later.
    pub retry: bool,
    /// False only when this computer certainly uses the hub it used before.
    pub changed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Start(Start),
    Before(Before),
    Phase {
        phase: Phase,
        /// What the step does, as a sentence the person reads.
        text: String,
    },
    Report(Report),
    Stopping {
        changed: bool,
    },
    Done(Done),
    /// The other computer has joined this one.
    Stays {
        text: String,
    },
    /// Both share one hub already.
    AlreadyJoined {
        text: String,
    },
    /// The time limit was reached, and the join goes on by itself.
    Continues {
        text: String,
    },
    NotNow {
        text: String,
        changed: bool,
    },
    NothingToJoin {
        text: String,
    },
    Failed(Failed),
    /// What setup's stream says in the same words: a question, a system
    /// prompt, a refused line, the end, and what neither knows.
    Shared(super::Event),
}

/// Decodes one stdout line of `ck hub join --stream`.
pub fn decode_line(bytes: &[u8]) -> Line {
    envelope(SCHEMA, bytes, |kind, fields, _| event(kind, fields))
}

fn event(kind: String, mut fields: Fields) -> serde_json::Result<Event> {
    Ok(match kind.as_str() {
        "start" => Event::Start(fields.decode()?),
        "before" => Event::Before(fields.decode()?),
        "phase" => Event::Phase {
            phase: fields.take("phase")?,
            text: fields.take("text")?,
        },
        "report" => Event::Report(fields.decode()?),
        "stopping" => Event::Stopping {
            changed: fields.take("changed")?,
        },
        "done" => Event::Done(fields.decode()?),
        "stays" => Event::Stays {
            text: fields.take("text")?,
        },
        "already_joined" => Event::AlreadyJoined {
            text: fields.take("text")?,
        },
        "continues" => Event::Continues {
            text: fields.take("text")?,
        },
        "not_now" => Event::NotNow {
            text: fields.take("text")?,
            changed: fields.take("changed")?,
        },
        "nothing_to_join" => Event::NothingToJoin {
            text: fields.take("text")?,
        },
        "failed" => Event::Failed(fields.decode()?),
        "question" | "prompt" | "prompt_end" | "error" | "end" => {
            Event::Shared(super::event(kind, fields)?)
        }
        // Another of setup's words here would mean something else.
        _ => Event::Shared(super::Event::Unknown {
            kind,
            fields: fields.0,
        }),
    })
}

/// What the app's own log keeps of an `event`: which step a join came to
/// and how it ended, without the names in its sentences.
pub fn log_note(event: &Event, line: &[u8]) -> Option<String> {
    match event {
        Event::Phase { phase, .. } => Some(format!("came to {phase:?}")),
        Event::Failed(failed) => Some(format!(
            "failed with {}, changed {}",
            failed.code, failed.changed
        )),
        Event::Done(done) => Some(format!("done, {:?}", done.result)),
        Event::Stays { .. } => Some("the other computer joined this one".into()),
        Event::AlreadyJoined { .. } => Some("both share one hub already".into()),
        Event::Continues { .. } => Some("goes on by itself".into()),
        Event::NotNow { changed, .. } => Some(format!("not now, changed {changed}")),
        Event::NothingToJoin { .. } => Some("nothing to go on with".into()),
        Event::Shared(event) => super::log_note(event, line),
        Event::Start(_) | Event::Before(_) | Event::Report(_) | Event::Stopping { .. } => None,
    }
}
