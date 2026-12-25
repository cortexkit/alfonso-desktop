//! What a quick session's chat lets this app do, from its details: the
//! runner's grant to this app as a sender (whether Stop is offered, which
//! ways a message may go) and how many files a message may carry. The
//! details are read once over each route the chat is followed over, with the
//! request every runner's quick session answers: the chat's harness and
//! session, the attachment limits and the command subject. A quick session
//! names no command subject, so its box lists no commands.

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
    /// None until the answer comes, and when it couldn't be read.
    answer: Option<Details>,
}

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
/// read before.
pub(super) fn read(
    live: &Live,
    chats: &mut Chats,
    chat: &QuickChatKey,
    route: &QuickReached,
    claim: u64,
) {
    chats.details.insert(
        chat.clone(),
        Read {
            route: route.clone(),
            claim,
            answer: None,
        },
    );
    let (out, chat, route) = (live.out.clone(), chat.clone(), route.clone());
    live.runtime.spawn(async move {
        let reply = route
            .conn
            .call(Op::OccipitalSessionDetails, &params(&chat), call_options())
            .await;
        let answer = reply.ok().and_then(|bytes| decode(&bytes));
        out.change(move |data| {
            // An answer over a link since replaced, or to a claim since let
            // go of or no longer proved, is dropped: it would grant what a
            // later read may refuse.
            if !route.current(data) || !data.quick_sessions.chats.claims(&chat, claim) {
                return;
            }
            if let Some(read) = data.quick_sessions.chats.details.get_mut(&chat)
                && read.claim == claim
                && read.answer != answer
            {
                read.answer = answer;
            }
        });
    });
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
                },
            );
        }
    }
}
