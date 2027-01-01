//! Keep the retry choices next to the reasons. A refusal to change repository
//! ownership can never turn into the second press for an unrecognized folder.

use crate::visible_text::folder;
use crate::wire::projects::locate::{Activity, Block, ChatBlock, Reason};

pub const HINT: &str = "If the folder moved or its name changed, choose its new location. If its disk is disconnected, reconnect it and check again.";

#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    Review,
    GitFolder,
    Confirm(Reason),
    Waiting,
    Unconfirmed,
    Blocked(Block),
    Updated,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Next {
    Approve,
    Confirm,
    Retry,
    Check,
    Updates,
}

impl Next {
    pub fn label(self) -> &'static str {
        match self {
            Self::Approve => "Approve folder",
            Self::Confirm => "Use this folder",
            Self::Retry => "Try again",
            Self::Check => "Check again",
            Self::Updates => "Go to Updates",
        }
    }
}

impl Step {
    fn version_block(&self) -> Option<(Option<&str>, Option<&'static str>)> {
        use crate::module_names::{PREFRONTAL, plain};
        match self {
            Self::Blocked(Block::Chats(ChatBlock::UpdateCoordination)) => {
                Some((Some("prefrontal"), Some(PREFRONTAL)))
            }
            Self::Blocked(Block::Chats(ChatBlock::UpdateProgram(id))) => {
                Some((id.as_deref(), id.as_deref().and_then(plain)))
            }
            _ => None,
        }
    }

    pub fn update_module(&self) -> Option<&str> {
        self.version_block().and_then(|(id, _)| id)
    }

    pub fn next(&self, has_update: bool) -> Option<Next> {
        if self.version_block().is_some() {
            return Some(if has_update {
                Next::Updates
            } else {
                Next::Check
            });
        }
        match self {
            Self::Review => Some(Next::Approve),
            Self::Confirm(_) => Some(Next::Confirm),
            Self::Blocked(Block::Busy(_) | Block::Declined | Block::Chats(_)) => Some(Next::Retry),
            Self::Unconfirmed => Some(Next::Check),
            _ => None,
        }
    }

    pub fn choose(&self) -> bool {
        !matches!(
            self,
            Self::Waiting
                | Self::Unconfirmed
                | Self::Updated
                | Self::Blocked(Block::Stale | Block::NotSent)
        )
    }

    pub fn close(&self) -> &'static str {
        if *self == Self::Updated {
            "Done"
        } else if self.choose() {
            "Cancel"
        } else {
            "Close"
        }
    }

    pub fn explanation(
        &self,
        project: &str,
        from: &str,
        has_update: bool,
    ) -> Option<(String, String)> {
        let project = folder(project);
        if let Some((_, name)) = self.version_block() {
            return Some(if has_update {
                let part = name.unwrap_or("the chat program");
                (
                    format!("Update {part} first"),
                    format!("{project} still points to the previous folder."),
                )
            } else {
                let subject = name.unwrap_or("The chat program");
                (
                    format!("{subject} can’t take its chats to another folder yet."),
                    format!(
                        "Move the folder back to {} and press Check again.",
                        folder(from)
                    ),
                )
            });
        }
        let (heading, words) = match self {
            Self::Review | Self::Updated => return None,
            Self::GitFolder => (
                "This is Git’s own folder.",
                "Choose the folder that it is in.",
            ),
            Self::Waiting => (
                "Waiting for confirmation",
                "Check the folder details before you confirm on this computer.",
            ),
            Self::Unconfirmed => (
                "The change hasn’t been confirmed",
                "Choose “Check again” to refresh the folder list without repeating the change.",
            ),
            Self::Confirm(reason) => (
                "Is this the same project?",
                match reason {
                    Reason::GitToPlain => {
                        "The previous folder was a Git checkout. This one isn’t. Check its contents before continuing."
                    }
                    Reason::PlainToGit => {
                        "This folder is a Git checkout. The previous one wasn’t. Check its contents before continuing."
                    }
                    Reason::DifferentCheckout => {
                        "This is a different Git checkout. Check its contents before continuing."
                    }
                    Reason::SourceUnverified | Reason::DifferentFolder => {
                        "CortexKit couldn’t confirm that this is the original folder. Check its contents before continuing."
                    }
                },
            ),
            Self::Blocked(block) => {
                match block {
                    Block::Chats(why) => {
                        let heading = match why {
                            ChatBlock::UpdateCoordination | ChatBlock::UpdateProgram(_) => {
                                unreachable!("version blocks have their own explanation")
                            }
                            ChatBlock::WaitingForCoordination => {
                                "Wait for Agent Coordination to start".into()
                            }
                            ChatBlock::Work => "Wait for the project’s work to finish".into(),
                            ChatBlock::Turn => "Wait for the current reply to finish".into(),
                            ChatBlock::Other => "The chats can’t use the new folder yet".into(),
                        };
                        return Some((
                            heading,
                            format!("{project} still points to the previous folder."),
                        ));
                    }
                    Block::DifferentRepository {
                        old: Some(old),
                        new: Some(new),
                    } => {
                        return Some((
                            "This is a different repository".into(),
                            format!(
                                "This folder uses {}. Choose a folder for {} instead.",
                                folder(new),
                                folder(old)
                            ),
                        ));
                    }
                    Block::DifferentRepository { .. } => (
                        "This is a different repository",
                        "Choose a folder for the original repository.",
                    ),
                    Block::Owned(name) => {
                        return Some((
                            name.as_deref().map_or_else(
                                || "This folder belongs to another project".into(),
                                |other| format!("This folder belongs to {}", folder(other)),
                            ),
                            "Choose a folder that isn’t registered to another project.".into(),
                        ));
                    }
                    Block::Busy(agents) => {
                        if let [agent] = agents.as_slice()
                            && !agent.name.trim().is_empty()
                            && agent.state == Activity::Active
                        {
                            let name = folder(&agent.name);
                            return Some((
                                format!("{name} is still working"),
                                format!(
                                    "Wait for {name} to finish, then try again. {project} still points to the previous location."
                                ),
                            ));
                        }
                        let states = agents
                            .iter()
                            .map(|agent| {
                                let state = match agent.state {
                                    Activity::Active => "Working",
                                    Activity::Moving => "Moving",
                                    Activity::Archiving => "Being archived",
                                    Activity::Unknown => "Status unknown",
                                };
                                format!("{}: {state}", folder(&agent.name))
                            })
                            .collect::<Vec<_>>()
                            .join("\n");
                        return Some(("The folder can’t change yet".into(),format!("{states}\nWait until the project’s Fonsos are idle, then try again.").trim().into()));
                    }
                    Block::Declined => (
                        "The change wasn’t approved",
                        "The previous folder is still registered.",
                    ),
                    Block::CannotVerify => (
                        "Verification isn’t available",
                        "Check that this computer can ask you to verify it’s you.",
                    ),
                    Block::Permission => (
                        "CortexKit can’t open this folder",
                        "Check the folder’s permissions or choose another folder.",
                    ),
                    Block::Missing => (
                        "This folder is missing",
                        "Reconnect its disk or choose another folder.",
                    ),
                    Block::NotDirectory => (
                        "This isn’t a folder",
                        "Choose the project folder instead of a file.",
                    ),
                    Block::NotCanonical => (
                        "Choose the folder itself",
                        "Choose the original folder instead of a link to it.",
                    ),
                    Block::Nested => (
                        "This folder overlaps a project folder",
                        "Choose a folder outside the other project folder that does not contain it.",
                    ),
                    Block::WorkerFolder => (
                        "This folder overlaps a worker’s folder",
                        "Choose a separate folder for the project.",
                    ),
                    Block::CannotReadRepository => (
                        "CortexKit can’t check the repository",
                        "Check that the Git configuration can be read.",
                    ),
                    Block::Stale => (
                        "The folder changed",
                        "Check the project’s folders and start again.",
                    ),
                    Block::NotSent => (
                        "The change wasn’t sent",
                        "Check the connection and start again.",
                    ),
                    Block::Refused => (
                        "CortexKit didn’t accept this folder",
                        "Check the project and choose the folder again.",
                    ),
                }
            }
        };
        Some((heading.into(), words.into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_refusal_has_a_way_forward_without_repeating_the_write() {
        let step = Step::Blocked(Block::Chats(ChatBlock::UpdateCoordination));
        assert_eq!(step.update_module(), Some("prefrontal"));
        assert_eq!(step.next(false), Some(Next::Check));
        assert_eq!(step.next(true), Some(Next::Updates));
        assert_eq!(
            step.explanation("Orchard", "/old/orchard", false),
            Some((
                "Agent Coordination can’t take its chats to another folder yet.".into(),
                "Move the folder back to /old/orchard and press Check again.".into()
            )),
        );
    }
}
