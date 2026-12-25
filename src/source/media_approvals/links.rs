//! A link belongs to the chat, filing computer and watch that supplied it.
//! The job list names no message, so a link is not a permanent tool result.

use std::hash::{DefaultHasher, Hash, Hasher};

use alfonso_core::wire::{awaited::Request, transcript::Key};

use super::{Computer, Data, Opening, Shown};

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Link {
    opening: Opening,
    generation: u64,
    computer: Computer,
    chat: Key,
    pub(crate) request: Request,
}

impl Link {
    /// A release must not hit a replacement button, even if a reconnection
    /// brought back an identical first list.
    pub(crate) fn button(&self, pane: u64, agent: &str) -> String {
        let mut stamp = DefaultHasher::new();
        (
            agent,
            &self.computer,
            &self.chat,
            &self.request,
            self.generation,
        )
            .hash(&mut stamp);
        format!("media-approval-{pane}-{:x}", stamp.finish())
    }
}

impl Data {
    pub(crate) fn media_links(&self, agent: &str, now: i64) -> Vec<Link> {
        let snapshots = &self.media_approvals.snapshots;
        if snapshots.is_empty() {
            return Vec::new();
        }
        let Some(chat) = self.chat_of(agent) else {
            return Vec::new();
        };
        let generation = Shown::version(&self.media_approvals);
        let mut links = Vec::new();
        for (computer, snapshot) in snapshots {
            if !snapshot.opening.is_live() {
                continue;
            }
            for request in
                snapshot
                    .jobs
                    .media(computer.as_deref(), agent, &chat, &self.approvals, now)
            {
                if self.asks.computer_of(&request.card).is_none() {
                    links.push(Link {
                        opening: snapshot.opening.clone(),
                        generation,
                        computer: computer.clone(),
                        chat: chat.clone(),
                        request,
                    });
                }
            }
        }
        links
    }
}
