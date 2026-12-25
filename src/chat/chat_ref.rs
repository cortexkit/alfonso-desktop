//! Which chat a message box writes to.
//!
//! An Alfonso's chat is named by the Alfonso's id, as it always was, and
//! every path behind its box (its shared words, files, commands, sends and
//! stops) takes that id unchanged. A quick session's chat is named by its
//! whole key, the computer that owns it and the runner, harness and session
//! its row named, and reaches only the quick sessions' own paths
//! (`source::quick_sessions::chats`): no path of an Alfonso's chat is ever
//! handed a quick session's chat.

use alfonso_core::wire::quick_chat::QuickChatKey;

use super::subject::Subject;
use crate::source::quick_sessions::chats::QuickAt;
use crate::source::reach::ChatAt;

/// The chat a message box writes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ChatRef<'a> {
    /// An Alfonso's chat, by the Alfonso's id.
    Agent(&'a str),
    /// A quick session's chat, by its whole key.
    Quick(&'a QuickChatKey),
}

impl<'a> From<&'a str> for ChatRef<'a> {
    fn from(agent: &'a str) -> Self {
        Self::Agent(agent)
    }
}

impl<'a> From<&'a String> for ChatRef<'a> {
    fn from(agent: &'a String) -> Self {
        Self::Agent(agent)
    }
}

impl ChatRef<'_> {
    /// The chat as a pane's reader knows it.
    pub(crate) fn subject(self) -> Subject {
        match self {
            Self::Agent(agent) => Subject::Alfonso(agent.to_owned()),
            Self::Quick(chat) => Subject::quick(chat),
        }
    }

    /// The same chat, for a handler that keeps it.
    pub(crate) fn owned(self) -> OwnedChatRef {
        match self {
            Self::Agent(agent) => OwnedChatRef::Agent(agent.to_owned()),
            Self::Quick(chat) => OwnedChatRef::Quick(chat.clone()),
        }
    }
}

/// A [`ChatRef`] a handler keeps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum OwnedChatRef {
    Agent(String),
    Quick(QuickChatKey),
}

impl OwnedChatRef {
    pub(crate) fn as_ref(&self) -> ChatRef<'_> {
        match self {
            Self::Agent(agent) => ChatRef::Agent(agent),
            Self::Quick(chat) => ChatRef::Quick(chat),
        }
    }
}

/// Where a message box was drawn to send, which a press must still find:
/// an Alfonso's chat with whether its box offered to wake the Alfonso and
/// its destination then, or a quick session's chat and its route then.
#[derive(Clone)]
pub(crate) enum Drawn {
    Agent(bool, ChatAt),
    Quick(QuickAt),
}
