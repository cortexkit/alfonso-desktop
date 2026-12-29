//! The person can take minutes to verify their identity, but the original
//! press expires in seconds. Check with the original window before sending.

use super::{Event, Link, paired::Destination};
use crate::{shown::Shown, state::App};
use alfonso_core::wire::{
    conn::CancelWrite,
    projects::locate::{Answer, Block, Change},
};
use std::sync::Arc;

pub(crate) enum Route {
    Here(Link),
    Paired(Destination),
}

pub(crate) fn send(
    s: &mut App,
    number: u64,
    change: Change,
    route: Route,
    cancel: Arc<CancelWrite>,
) {
    #[cfg(test)]
    if matches!(route, Route::Here(Link::Test(_)))
        && let Some(call) = s.data.projects.calls.clone()
    {
        let answer = change.answer(call(change.request()));
        Shown::quiet(&mut s.data.projects)
            .events
            .push(Event::Located(number, answer));
        s.wake_for_poll();
        return;
    }
    let Some(live) = s.live.as_ref() else {
        Shown::quiet(&mut s.data.projects)
            .events
            .push(Event::Located(number, Answer::Blocked(Block::NotSent)));
        s.wake_for_poll();
        return;
    };
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let may_send = async || {
            let (answer, result) = tokio::sync::oneshot::channel();
            out.change(move |data| {
                Shown::quiet(&mut data.projects)
                    .events
                    .push(Event::MayLocate(number, answer))
            });
            result.await.unwrap_or(false) && !cancel.cancelled()
        };
        let answer = match route {
            Route::Here(Link::Live(connection, epoch)) => match connection.upgrade() {
                Some(consumer) => change.send(&consumer, epoch, may_send).await,
                None => Answer::Blocked(Block::NotSent),
            },
            #[cfg(test)]
            Route::Here(Link::Test(_)) => Answer::Blocked(Block::NotSent),
            Route::Paired(to) => {
                if may_send().await {
                    change.send_paired(&to.catalog, &to.binding, &cancel).await
                } else {
                    Answer::Blocked(Block::NotSent)
                }
            }
        };
        out.change(move |data| {
            Shown::quiet(&mut data.projects)
                .events
                .push(Event::Located(number, answer))
        });
    });
}
