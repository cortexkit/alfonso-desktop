//! What a quick session's chat lets this app do, from its details: the
//! runner's grant to this app as a sender (whether Stop is offered, which
//! ways a message may go) and how many files a message may carry. The
//! details are read over each route the chat is followed over, with the
//! request every runner's quick session answers: the chat's harness and
//! session, the attachment limits and the command subject. A quick session
//! names no command subject, so its box lists no commands.

use std::time::Duration;

use alfonso_core::log_line;
use alfonso_core::wire::quick_chat::QuickChatKey;
use alfonso_core::wire::transcript::{AttachmentLimits, Sender};
use alfonso_core::wire::{Op, call_options};
use serde::Deserialize;
use serde_json::{Value, json};

use super::Chats;
use crate::source::Live;
use crate::source::reach::QuickReached;

/// One read of a chat's details, the route it went over and the claim it
/// was read under. Its answer counts only while the chat is still followed
/// over that route, under that claim.
pub(crate) struct Read {
    route: QuickReached,
    claim: u64,
    /// None until an answer came that could be read.
    answer: Option<Details>,
    /// Asks until then. It ends with this read, which is let go of when the
    /// chat is no longer followed over the route.
    _asking: Option<Asking>,
}

/// The task that asks for a chat's details.
struct Asking(tokio::task::JoinHandle<()>);

impl Drop for Asking {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// The pause before the details are asked for again, after the first try
/// failed. Each further one is twice as long, up to [`MOST`].
const FIRST: Duration = Duration::from_secs(2);
const MOST: Duration = Duration::from_secs(60);

/// What a chat's details say, as far as a quick session's box needs.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub(crate) struct Details {
    /// The runner's grant to this app as a sender; absent grants nothing.
    #[serde(default)]
    pub(crate) sender: Option<Sender>,
    /// How many files, and how large, a message may carry.
    #[serde(default)]
    pub(crate) attachments: Option<AttachmentLimits>,
}

impl Details {
    /// Whether the details give this app the right to stop the chat's
    /// running turn: the boolean `sender.interrupt`, and nothing else.
    pub(crate) fn stops(&self) -> bool {
        self.sender.as_ref().is_some_and(|sender| sender.interrupt)
    }

    /// Whether a message may carry a file in its prompt.
    pub(crate) fn takes_files(&self) -> bool {
        self.attachments.is_some_and(|limits| limits.max_files > 0)
    }

    /// Whether a message may go as a new turn, or after the running one:
    /// the way a message with no mode goes.
    pub(crate) fn starts_turns(&self) -> bool {
        self.sender
            .as_ref()
            .is_some_and(|sender| sender.modes.iter().any(|mode| mode == "idle_start"))
    }
}

/// The details request for `chat`.
pub(crate) fn params(chat: &QuickChatKey) -> Value {
    json!({
        "attachmentLimits": true,
        "commandSubject": true,
        "harness": chat.harness(),
        "session": chat.session(),
    })
}

/// The details an answer gives, whether it comes bare or wrapped in
/// `{"result": …}`. None when it can't be read.
pub(crate) fn decode(bytes: &[u8]) -> Option<Details> {
    let mut reply: Value = serde_json::from_slice(bytes).ok()?;
    if let Some(result) = reply.get_mut("result") {
        reply = result.take();
    }
    serde_json::from_value(reply).ok()
}

/// Reads `chat`'s details over `route` under claim `claim`, in place of any
/// read before. Without them the box takes no file and no Stop, so a read that
/// failed goes again after a pause, for as long as the chat is followed over
/// that route.
pub(super) fn read(
    live: &Live,
    chats: &mut Chats,
    chat: &QuickChatKey,
    route: &QuickReached,
    claim: u64,
) {
    let (out, of, over) = (live.out.clone(), chat.clone(), route.clone());
    let asking = live.runtime.spawn(async move {
        let mut pause = FIRST;
        let details = loop {
            let reply = over
                .conn
                .call(Op::OccipitalSessionDetails, &params(&of), call_options())
                .await;
            let failed = match reply {
                Ok(bytes) => match decode(&bytes) {
                    Some(details) => break details,
                    None => "the answer couldn’t be read".to_owned(),
                },
                Err(error) => error.to_string(),
            };
            log_line!("session {}: its details: {failed}", of.session());
            tokio::time::sleep(pause).await;
            pause = (pause * 2).min(MOST);
        };
        out.change(move |data| {
            // An answer over a link since replaced, or to a claim since let
            // go of or no longer proved, is dropped: it would grant what a
            // later read may refuse.
            if !over.current(data) || !data.quick_sessions.chats.claims(&of, claim) {
                return;
            }
            if let Some(read) = data.quick_sessions.chats.details.get_mut(&of)
                && read.claim == claim
            {
                read.answer = Some(details);
            }
        });
    });
    chats.details.insert(
        chat.clone(),
        Read {
            route: route.clone(),
            claim,
            answer: None,
            _asking: Some(Asking(asking)),
        },
    );
}

impl Chats {
    /// What `chat`'s details say, read over the route it is followed over
    /// now. None while it is away, or before they are read.
    pub(crate) fn details(&self, chat: &QuickChatKey) -> Option<&Details> {
        let route = self.held_route(chat)?;
        let read = self.details.get(chat)?;
        (read.route.same_route(&route) && self.claims(chat, read.claim))
            .then_some(read.answer.as_ref())
            .flatten()
    }

    /// Puts what `chat`'s details say in place for a test, over the route
    /// the chat is followed over now.
    #[cfg(test)]
    pub(crate) fn set_details(&mut self, chat: &QuickChatKey, details: Details) {
        if let Some(route) = self.held_route(chat) {
            let claim = self.claim(chat);
            self.details.insert(
                chat.clone(),
                Read {
                    route,
                    claim,
                    answer: Some(details),
                    _asking: None,
                },
            );
        }
    }
}
