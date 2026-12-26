//! The identity of the chat a pane reads, separate from the session it follows.

use alfonso_core::model::Agent;
use alfonso_core::panes::runs::Lead;
use alfonso_core::wire::graph::Node;
use alfonso_core::wire::quick_chat::QuickChatKey;
use alfonso_core::wire::runs::v2::{ExecutionKey, RunnerKind};
use alfonso_core::wire::transcript::Key;

use crate::state::App;

use super::items::Party;
use super::tools::AskTo;

/// An Alfonso's chat, a quick session's chat, or the read-only transcript
/// of a run of an execution in Analytics' Runs, a chart step or a delegated
/// worker.
#[derive(Clone, PartialEq, Eq)]
pub enum Subject {
    Alfonso(String),
    /// A quick session's chat: one a person started from the Sessions list,
    /// with no Alfonso behind it, known by its whole key ([`Self::quick`]).
    Quick(QuickSubject),
    /// A run's transcript, opened from an execution's detail.
    Run {
        key: String,
        speaker: Speaker,
    },
    Step {
        key: String,
        agent: String,
        label: String,
    },
    Work {
        id: String,
        agent: String,
        kind: String,
    },
}

/// Whom the rows of a chat name, and which of its texts have a row of their own.
pub(crate) struct Names {
    /// Who the chat's messages are written to.
    pub addressee: Party,
    /// The system's instructions and each module's prompt have rows.
    pub prompts: bool,
    /// Whom the chat's asks go to.
    pub ask_to: AskTo,
}

/// Who answers in a run's transcript opened from an execution's detail:
/// the execution's Alfonso when it names one, else the program or runner
/// the run is named after. `workload` is the kind of work the execution
/// recorded ("interactive" for an Alfonso's own chat, "mason" for a
/// delegated worker), when it names one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Speaker {
    pub agent: Option<String>,
    pub runner: String,
    pub workload: Option<String>,
}

/// Who answers in a read-only transcript and how the reply is pictured.
pub(crate) struct Reader<'a> {
    pub name: String,
    pub lead: Lead<'a>,
}

/// Who answers in a quick session's chat, where a row or a line names its
/// speaker.
pub const QUICK_SPEAKER: &str = "Quick session";

/// A quick session's chat as a subject: its whole key, and the key the
/// window keeps its place in the chat by, which names that whole key, so
/// two computers' sessions with one harness and session id never share it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuickSubject {
    pub(crate) chat: QuickChatKey,
    id: String,
}

impl Subject {
    /// A quick session's chat, by the key its row named.
    pub fn quick(chat: &QuickChatKey) -> Self {
        Self::Quick(QuickSubject {
            id: format!(
                "quick-chat:{:?}:{:?}:{:?}:{:?}",
                chat.computer(),
                chat.runner(),
                chat.harness(),
                chat.session()
            ),
            chat: chat.clone(),
        })
    }

    /// One run of an execution in Analytics' Runs, read from `chat`, opened
    /// at `message`, the run's first message as the reader last worked it
    /// out. Its identity is the execution's whole key (which names the
    /// computer that recorded it), the run's runner and run id, the session
    /// and that message: two runs of one session, one session reached from
    /// two executions, or one run that two windows opened at different
    /// messages, never share a reader's place or folds.
    pub fn execution_run(
        execution: &ExecutionKey,
        runner: RunnerKind,
        identity: &alfonso_core::history::RunIdentity,
        chat: &Key,
        message: &str,
        speaker: Speaker,
    ) -> Self {
        Self::Run {
            key: format!(
                "runs-transcript:{execution:?}:{runner:?}:{identity:?}:{chat:?}:{message:?}"
            ),
            speaker,
        }
    }

    /// The selected chart step, only when it has a recorded session.
    pub fn step(run: &str, agent: &str, node: &Node) -> Option<(Self, Key)> {
        let session = node.session.as_ref()?;
        let session = session.chat_key();
        let key = format!("chart-step:{run:?}:{:?}:{session:?}", node.id);
        Some((
            Self::Step {
                key,
                agent: agent.into(),
                label: node.label.clone(),
            },
            session,
        ))
    }

    /// The selected session of a Delegated work dialog, with its own reader state.
    pub fn work(agent: &str, item: &str, session: &Key, kind: &str) -> Self {
        Self::Work {
            id: format!("work-transcript:{agent:?}:{item:?}:{session:?}"),
            agent: agent.into(),
            kind: kind.into(),
        }
    }

    /// The key of the subject's chat in the window.
    pub fn key(&self) -> &str {
        match self {
            Self::Alfonso(id)
            | Self::Quick(QuickSubject { id, .. })
            | Self::Run { key: id, .. }
            | Self::Step { key: id, .. }
            | Self::Work { id, .. } => id,
        }
    }

    /// The Alfonso who can use the chat's writing controls. A run stays
    /// read-only even when it belongs to a known Alfonso, and a quick
    /// session has no Alfonso.
    pub fn alfonso<'a>(&self, s: &'a App) -> Option<&'a Agent> {
        match self {
            Self::Alfonso(id) => s.agent(id),
            Self::Quick(_) | Self::Run { .. } | Self::Step { .. } | Self::Work { .. } => None,
        }
    }

    /// The quick session's chat, when it is one.
    pub(crate) fn quick_chat(&self) -> Option<&QuickChatKey> {
        match self {
            Self::Quick(quick) => Some(&quick.chat),
            _ => None,
        }
    }

    /// Whether the subject is a read-only run transcript.
    #[cfg(test)]
    pub fn is_run(&self) -> bool {
        matches!(
            self,
            Self::Run { .. } | Self::Step { .. } | Self::Work { .. }
        )
    }

    /// The person or role named beside a reply in the read-only transcript.
    pub(crate) fn reader<'a>(&self, s: &'a App) -> Option<Reader<'a>> {
        match self {
            // A delegated worker's rows carry its Alfonso's name instead
            // (`work_name`).
            Self::Alfonso(_) | Self::Quick(_) | Self::Work { .. } => None,
            Self::Run { speaker, .. } => {
                let agent = speaker.agent.as_deref().and_then(|id| s.agent(id));
                Some(Reader {
                    name: agent.map_or_else(|| speaker.runner.clone(), |agent| agent.name.clone()),
                    lead: agent.map_or_else(
                        || Lead::Initial(speaker.runner.chars().next().unwrap_or('?')),
                        Lead::Avatar,
                    ),
                })
            }
            Self::Step { agent, label, .. } => Some(Reader {
                name: label.clone(),
                lead: s.agent(agent).map_or_else(
                    || Lead::Initial(label.chars().next().unwrap_or('?')),
                    Lead::Avatar,
                ),
            }),
        }
    }

    /// Readers draw the whole transcript without writing controls. An
    /// Alfonso's chat and a quick session's chat have them.
    pub fn read_only(&self) -> bool {
        !matches!(self, Self::Alfonso(_) | Self::Quick(_))
    }

    /// The name carried by a Delegated work reader's transcript rows.
    pub fn work_name<'a>(&self, s: &'a App) -> Option<&'a str> {
        match self {
            Self::Work { agent, .. } => s.agent(agent).map(|agent| agent.name.as_str()),
            _ => None,
        }
    }

    /// The name a quick session's chat's rows carry for whoever answers in
    /// it, which no Alfonso is.
    pub fn quick_name(&self) -> Option<&'static str> {
        matches!(self, Self::Quick(_)).then_some(QUICK_SPEAKER)
    }

    /// Whom this chat's rows name, where `speaker` replies in it. Only a run's
    /// transcript opened from Analytics shows the system's instructions and each
    /// module's prompt as entries of their own: a chart step's or a delegated
    /// worker's transcript shows them as a Fonso's chat does. `name_of` gives a
    /// Fonso's name by its id, for whom the chat's asks go to ([`Self::ask_to`]).
    pub(crate) fn names(&self, speaker: &str, name_of: &dyn Fn(&str) -> Option<String>) -> Names {
        Names {
            addressee: match self {
                Self::Work { kind, .. } => Party::Worker { kind: kind.clone() },
                _ => Party::Alfonso {
                    name: speaker.to_owned(),
                    id: None,
                },
            },
            prompts: matches!(self, Self::Run { .. }),
            ask_to: self.ask_to(name_of),
        }
    }

    /// Whom the `ask` calls in the subject's chat go to. An Alfonso asks
    /// the person in its own chat. A delegated worker or a chart step's
    /// worker asks the Alfonso that launched it. A run opened from
    /// Analytics is a worker's when its execution names a kind of work
    /// other than "interactive" (an Alfonso's own chat); its execution's
    /// Alfonso is the one asked. A run that names no kind of work is taken
    /// as an Alfonso's own. `name_of` gives an Alfonso's name by its id;
    /// one it doesn't know, or none at all, is "its Fonso".
    pub(crate) fn ask_to(&self, name_of: &dyn Fn(&str) -> Option<String>) -> AskTo {
        let fonso = |agent: Option<&str>| {
            agent
                .and_then(name_of)
                .map_or(AskTo::UnknownFonso, AskTo::Fonso)
        };
        match self {
            // A quick session's chat asks no one but the person in it.
            Self::Alfonso(_) | Self::Quick(_) => AskTo::Person,
            Self::Work { agent, .. } | Self::Step { agent, .. } => fonso(Some(agent)),
            Self::Run { speaker, .. } => match speaker.workload.as_deref() {
                None | Some("" | "interactive") => AskTo::Person,
                Some(_) => fonso(speaker.agent.as_deref().filter(|id| !id.is_empty())),
            },
        }
    }

    /// The scroll viewport's key: switching runs mounts a different reader,
    /// and switching quick chats a different chat.
    pub fn viewport(&self, pane: u64) -> String {
        match self {
            Self::Alfonso(_) => format!("chat-{pane}"),
            Self::Quick(QuickSubject { id, .. })
            | Self::Run { key: id, .. }
            | Self::Step { key: id, .. }
            | Self::Work { id, .. } => {
                format!("chat-{pane}-{id}")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Alfonsos this computer knows by name: one, Clio.
    fn name_of(id: &str) -> Option<String> {
        (id == "agent_clio").then(|| "Clio".to_owned())
    }

    /// A run opened from Analytics' Runs whose execution names `agent` as
    /// its Alfonso and `workload` as its kind of work.
    fn run(agent: Option<&str>, workload: Option<&str>) -> Subject {
        Subject::Run {
            key: "runs-transcript:sample".into(),
            speaker: Speaker {
                agent: agent.map(str::to_owned),
                runner: "Model Runner".into(),
                workload: workload.map(str::to_owned),
            },
        }
    }

    #[test]
    fn a_runs_asks_go_to_its_fonso_only_when_it_is_a_workers() {
        let fonso = AskTo::Fonso("Clio".into());
        for (workload, ask_to) in [
            (Some("interactive"), AskTo::Person),
            (Some("mason"), fonso.clone()),
            (Some("sidekick"), fonso.clone()),
            (None, AskTo::Person),
        ] {
            assert_eq!(
                run(Some("agent_clio"), workload).ask_to(&name_of),
                ask_to,
                "{workload:?}"
            );
        }
        // A worker's run whose Fonso this computer doesn't know, or that
        // names none, still never asks "you".
        assert_eq!(
            run(Some("agent_elsewhere"), Some("mason")).ask_to(&name_of),
            AskTo::UnknownFonso
        );
        assert_eq!(
            run(None, Some("mason")).ask_to(&name_of),
            AskTo::UnknownFonso
        );
    }

    #[test]
    fn a_workers_asks_go_to_the_fonso_that_launched_it() {
        let key = ("broca".to_owned(), "sample-session".to_owned());
        let work = |agent: &str| Subject::work(agent, "item_sample", &key, "worker");
        let step = |agent: &str| Subject::Step {
            key: "chart-step:sample".into(),
            agent: agent.into(),
            label: "Summary".into(),
        };
        let fonso = AskTo::Fonso("Clio".into());
        assert_eq!(work("agent_clio").ask_to(&name_of), fonso);
        assert_eq!(step("agent_clio").ask_to(&name_of), fonso);
        // The Fonso's name isn't loaded yet.
        assert_eq!(
            work("agent_elsewhere").ask_to(&name_of),
            AskTo::UnknownFonso
        );
        assert_eq!(
            step("agent_elsewhere").ask_to(&name_of),
            AskTo::UnknownFonso
        );
        // An Alfonso's own chat asks the person.
        assert_eq!(
            Subject::Alfonso("agent_clio".into()).ask_to(&name_of),
            AskTo::Person
        );
    }
}
