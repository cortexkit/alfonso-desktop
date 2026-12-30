use std::{future::Future, sync::Arc};

use alfonso_core::panes::details_dialog::{IdentityWrite, renamed_as};
use alfonso_core::wire::{agent_details as wire, no_link};
use subc_client_rs::CallError;

use super::{Answer, App};

pub(crate) struct SavedIdentity {
    pub write: IdentityWrite,
    pub name: Option<Result<wire::Renamed, wire::Failure>>,
    pub avatar: Option<Result<wire::AvatarChanged, wire::Failure>>,
}

impl SavedIdentity {
    pub fn cannot_ask(&self) -> bool {
        self.name
            .as_ref()
            .and_then(|result| result.as_ref().err())
            .is_some_and(wire::Failure::cannot_ask)
            || self
                .avatar
                .as_ref()
                .and_then(|result| result.as_ref().err())
                .is_some_and(wire::Failure::cannot_ask)
    }

    pub fn saved(&self) -> bool {
        (self.write.name.is_none() || self.name.as_ref().is_some_and(Result::is_ok))
            && (self.write.avatar.is_none() || self.avatar.as_ref().is_some_and(Result::is_ok))
    }
}

async fn apply<Fut>(
    write: IdentityWrite,
    mut call: impl FnMut(wire::Request) -> Fut,
) -> SavedIdentity
where
    Fut: Future<Output = Result<Vec<u8>, CallError>>,
{
    let name = if let Some(request) = &write.name {
        Some(
            wire::rename_reply(call(request.clone()).await).and_then(|reply| {
                renamed_as(request, &reply)
                    .then_some(reply)
                    .ok_or(wire::Failure::Unanswered)
            }),
        )
    } else {
        None
    };
    // The avatar is part of the one approved change, but must never go after
    // a refused or unconfirmed rename. A later fleet update may settle a
    // lost answer; it doesn't authorize a write.
    let avatar = if let Some(request) = &write.avatar
        && name.as_ref().is_none_or(Result::is_ok)
    {
        Some(wire::set_avatar_reply(call(request.clone()).await))
    } else {
        None
    };
    SavedIdentity {
        write,
        name,
        avatar,
    }
}

pub(super) fn send(
    s: &mut App,
    write: IdentityWrite,
    reply: impl FnOnce(Answer) -> super::super::Reply + Send + 'static,
) {
    let reply = move |saved| reply(Answer::Identity(Box::new(saved)));
    #[cfg(test)]
    if let Some(calls) = &mut s.data.agent_dialogs.calls {
        let answer = super::super::ready(apply(write, |req| {
            std::future::ready(calls(req.op(), req.params().clone()))
        }));
        let state = &mut *s.data.agent_dialogs;
        state
            .held_details_replies
            .as_mut()
            .unwrap_or(&mut state.replies)
            .push(reply(answer));
        return;
    }
    // Names and avatars for every computer belong to the same hub. The job
    // owns both requests so leaving Details doesn't undo the press.
    if let Some(live) = &*s.live
        && let Some(consumer) = live.consumer.get().map(Arc::clone)
    {
        let out = live.out.clone();
        live.runtime.spawn(async move {
            let saved = apply(write, |req| {
                let consumer = &*consumer;
                async move { req.call(consumer).await }
            })
            .await;
            let reply = reply(saved);
            out.change(move |data| data.agent_dialogs.replies.push(reply));
        });
    } else {
        let name = write
            .name
            .as_ref()
            .map(|_| wire::rename_reply(Err(no_link())));
        let avatar = write
            .avatar
            .as_ref()
            .filter(|_| name.is_none())
            .map(|_| wire::set_avatar_reply(Err(no_link())));
        s.data.agent_dialogs.replies.push(reply(SavedIdentity {
            write,
            name,
            avatar,
        }));
    }
}
