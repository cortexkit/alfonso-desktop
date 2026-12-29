//! A restored quick session may have a working directory on another machine.
//! The system picker names a directory here, so only a proved local row can use it.

use super::{Data, area, chats::ShownChat, local_link, proof};
use crate::{
    shown::Shown,
    state::{App, WindowId},
};
use alfonso_core::wire::{
    self,
    conn::Conn,
    quick_chat::QuickChatKey,
    restore_folder::{self, Outcome},
};
use cortexkit_role_llm_runner::{SessionIdentity, session_ref};
use std::collections::BTreeMap;

#[derive(Default)]
pub(crate) struct Choices {
    epoch: Option<u64>,
    attempts: BTreeMap<QuickChatKey, Attempt>,
    serial: u64,
}

struct Attempt {
    serial: u64,
    claim: u64,
    result: Option<Outcome>,
    revision: u64,
}

pub(super) fn observe(data: &mut Data, epoch: Option<u64>) {
    let held = &mut data.quick_sessions.restore;
    if Shown::peek(held).epoch != epoch {
        held.epoch = epoch;
    }
}

/// A claim is retired even if a replacement row arrived in the same frame.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Choice {
    pub(crate) shown: ShownChat,
    at: area::visit::At,
    claim: u64,
    epoch: u64,
}

impl Choice {
    pub(crate) fn hash_control(&self, h: &mut impl std::hash::Hasher) {
        use std::hash::Hash;
        (self.at, self.claim, self.epoch, &self.shown.row.id).hash(h);
    }
}

pub(crate) fn offered(s: &App, window: WindowId) -> Option<Choice> {
    let visit = area::visit(s, window)?;
    let shown = &visit.shown;
    let host = &s.data.quick_sessions;
    let row = host.engine.row(&shown.row)?;
    if row.project_id.is_some()
        || row.own_folder
        || row.runner != "thalamus-harness"
        || !host.is_here(&row.computer.id)
    {
        return None;
    }
    let route = proof::route(s, shown)?;
    let Conn::Here(consumer) = route.conn else {
        return None;
    };
    let epoch = host.restore.epoch?;
    if consumer.current_epoch() != epoch || s.data.sign_ins_transport_epoch != Some(epoch) {
        return None;
    }
    let claim = host.chats.claim(&shown.chat);
    if !host.chats.claims(&shown.chat, claim) {
        return None;
    }
    Some(Choice {
        shown: shown.clone(),
        at: visit.at(),
        claim,
        epoch,
    })
}

fn reference(chat: &QuickChatKey) -> String {
    session_ref(&SessionIdentity {
        runner: chat.runner(),
        harness: chat.harness(),
        session: chat.session(),
    })
}

/// A successful or uncertain answer is followed by the normal chat read,
/// never another write. Offer another choice only when the chat reports
/// that it still needs a folder.
pub(crate) fn status(data: &Data, choice: &Choice) -> Option<(&'static str, bool)> {
    let chat = &choice.shown.chat;
    let attempt = data.quick_sessions.restore.attempts.get(chat)?;
    if attempt.claim != choice.claim {
        return None;
    }
    Some(match attempt.result {
        None => ("Saving the folder…", false),
        Some(Outcome::Missing) => ("This folder can’t be used. Choose another folder.", true),
        Some(Outcome::Refused) => ("This computer refused the folder change.", true),
        Some(Outcome::NotSent) => ("The folder choice wasn’t sent.", true),
        Some(_) if attempt.revision != data.chat_list_revision(&chat.listed()) => return None,
        Some(Outcome::Unknown) => ("Checking whether the folder was saved…", false),
        Some(Outcome::NotWaiting | Outcome::Restoring) => ("Checking the chat…", false),
    })
}

pub(crate) fn unusable(data: &mut Data, choice: &Choice) {
    let held = &mut data.quick_sessions.restore;
    held.serial += 1;
    let serial = held.serial;
    held.attempts.insert(
        choice.shown.chat.clone(),
        Attempt {
            serial,
            claim: choice.claim,
            result: Some(Outcome::Missing),
            revision: 0,
        },
    );
}

pub(super) fn retire(data: &mut Data) {
    let host = &mut data.quick_sessions;
    if Shown::peek(&host.restore).attempts.is_empty() {
        return;
    }
    let choices = Shown::quiet(&mut host.restore);
    choices
        .attempts
        .retain(|chat, attempt| attempt.result.is_none() || host.chats.claims(chat, attempt.claim));
}

pub(crate) fn send(s: &mut App, choice: Choice, folder: &str) {
    let chat = choice.shown.chat;
    let Some((target, identity, body)) = restore_folder::choose(&reference(&chat), folder) else {
        return;
    };
    let Some(live) = Shown::peek(&s.live).as_ref() else {
        return;
    };
    let Some(link) = local_link(live, &s.data).filter(|link| link.epoch == choice.epoch) else {
        return;
    };
    let held = &mut s.data.quick_sessions.restore;
    held.serial += 1;
    let serial = held.serial;
    held.attempts.insert(
        chat.clone(),
        Attempt {
            serial,
            claim: choice.claim,
            result: None,
            revision: 0,
        },
    );
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let result = if link.consumer.current_epoch() == link.epoch {
            restore_folder::outcome(
                wire::call(&link.consumer, target, identity, body, wire::call_options()).await,
            )
        } else {
            Outcome::NotSent
        };
        out.change(move |data| {
            let key = chat.listed();
            let revision = data.chat_list_revision(&key);
            if let Some(attempt) = data
                .quick_sessions
                .restore
                .attempts
                .get_mut(&chat)
                .filter(|a| a.serial == serial)
            {
                attempt.result = Some(result);
                attempt.revision = revision;
                if matches!(
                    result,
                    Outcome::Unknown | Outcome::NotWaiting | Outcome::Restoring
                ) {
                    data.ask_refused_chat_again(&key);
                }
            }
        });
    });
}
