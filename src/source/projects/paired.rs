//! What the Projects place sends to a paired computer, over that computer's
//! own link and never through this computer's daemon: a change a form or a
//! workspace's folder row confirmed, step by step, and the reads of the
//! folder browser a form opens on that computer.
//!
//! A change goes only through the computer's catalog of offers, which
//! checks before every step that the computer still shares that step, every
//! step after it and its list of projects. Before every step the place's
//! poll is asked too, since only it knows whether the form or review the
//! change was pressed in still stands; a step it holds back never leaves.

use std::sync::Arc;

use alfonso_core::wire::bindings::Binding;
use alfonso_core::wire::conn::{CancelWrite, DetailsCatalog};
use alfonso_core::wire::projects::{PairedStop, Pending};
use alfonso_core::wire::{call_options, folder_browse, no_paired_link};
use tokio::sync::oneshot;

use super::Event;
use crate::shown::Shown;
use crate::source::Data;
use crate::source::agent_dialogs::details::Browsed;
use crate::state::App;

/// The paired computer a change or a read goes to: its pairing's
/// fingerprint, the link the person pressed on, and the offers that link
/// gave then.
#[derive(Clone)]
pub(crate) struct Destination {
    pub(crate) binding: Binding,
    pub(crate) catalog: DetailsCatalog,
}

/// The paired computer with `fingerprint`, over its link and with the offers
/// that link gave, while it has both.
pub(crate) fn destination(s: &App, fingerprint: &str) -> Option<Destination> {
    let binding = s.data.computer_bindings.get(fingerprint)?.clone();
    let catalog = Shown::peek(&s.data.details_actions)
        .offers
        .catalog(fingerprint, &binding)
        .cloned()?;
    Some(Destination { binding, catalog })
}

fn push(data: &mut Data, event: Event) {
    Shown::quiet(&mut data.projects).events.push(event);
}

/// Sends `pending`, the change pressed as attempt `attempt`, to `to`. The
/// poll is asked before each step whether it may leave
/// ([`Event::MaySend`]), and `cancel` holds back every step not yet sent.
/// How it ended comes back as [`Event::PairedWritten`].
pub(crate) fn send(
    s: &mut App,
    attempt: u64,
    to: Destination,
    mut pending: Pending,
    cancel: Arc<CancelWrite>,
) {
    let Some(live) = s.live.as_ref() else {
        push(
            &mut s.data,
            Event::PairedWritten(attempt, pending, Err(PairedStop::Unsent)),
        );
        s.wake_for_poll();
        return;
    };
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let asks = out.clone();
        let result = pending
            .send_paired_checked(&to.catalog, &to.binding, &cancel, |step| {
                let (answer, answered) = oneshot::channel();
                asks.change(move |data| push(data, Event::MaySend(attempt, step, answer)));
                // An app that never answers holds the step back.
                async move { answered.await.unwrap_or(false) }
            })
            .await;
        out.change(move |data| push(data, Event::PairedWritten(attempt, pending, result)));
    });
}

/// Reads one page for the folder browser numbered `browser`, its read
/// numbered `request`, over `to`'s link and the offers the browser opened
/// on. The answer comes back as [`Event::Browsed`].
pub(crate) fn browse(
    s: &mut App,
    browser: u64,
    request: u64,
    read: folder_browse::Request,
    to: &Destination,
) {
    read_folders(s, &read, to, move |data, reply| {
        push(data, Event::Browsed(browser, request, reply));
    });
}

/// Reads one page of a paired computer's folders, for any folder browser,
/// over `to`'s link and the offers the browser opened on, and gives the
/// answer to `deliver`.
pub(crate) fn read_folders(
    s: &mut App,
    read: &folder_browse::Request,
    to: &Destination,
    deliver: impl FnOnce(&mut Data, Browsed) + Send + 'static,
) {
    let page = read.path().is_some();
    let answer = move |result| {
        if page {
            Browsed::Page(folder_browse::page_reply(result))
        } else {
            Browsed::Places(folder_browse::places_reply(result))
        }
    };
    let (Some(conn), Some(live)) = (
        crate::source::computer_lists::paired_conn(&s.data, &to.binding),
        s.live.as_ref(),
    ) else {
        let reply = answer(Err(no_paired_link()));
        deliver(&mut s.data, reply);
        s.wake_for_poll();
        return;
    };
    let out = live.out.clone();
    let to = to.clone();
    let read = read.clone();
    live.runtime.spawn(async move {
        let result = conn
            .call_details(
                &to.binding,
                &to.catalog,
                read.op(),
                &read.params(),
                call_options(),
            )
            .await;
        let reply = answer(result);
        out.change(move |data| deliver(data, reply));
    });
}
