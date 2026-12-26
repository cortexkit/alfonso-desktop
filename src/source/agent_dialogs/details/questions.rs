//! The Questions row in Details changes what the Fonso does when a question
//! goes unanswered. It shares a configuration read with the persona editor
//! ([`super::super::persona_config`]). Both editors reserve the revision for
//! one save and retire it on reply, so neither can overwrite the other's edit.
//!
//! A Fonso on this computer is changed here. One a paired computer holds is
//! changed there only through the offers that computer shares with Details,
//! on the session that gave them, and only while it shares the read, the
//! watch and the change together; never through a generic paired call, and
//! never here instead.

use std::sync::Arc;

use alfonso_core::panes::details_dialog::remote_actions::Offer;
use alfonso_core::panes::details_dialog::shown_source::ShownSource;
use alfonso_core::wire::agent_configuration::{self as wire, Configured, Refused};
use alfonso_core::wire::agent_details::Request;
use alfonso_core::wire::conn::CancelWrite;
use alfonso_core::wire::{no_link, no_paired_link};
use subc_client_rs::CallError;

use super::{Answer, Reply};
use crate::shown::Shown;
use crate::source::Data;
use crate::source::agent_dialogs::persona_config::{self, PairedAccess, ReadStamp};
use crate::state::{App, Which};

/// Where a change goes: this computer, or the paired computer that holds
/// the Fonso over one binding, one link and the offers that link last gave.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    Here,
    Paired(PairedAccess),
}

/// The answer to one attempt, by the number its revision was reserved
/// under: an answer to an earlier attempt never settles a later one, even
/// when both carry the same request.
pub(crate) struct Saved {
    pub(crate) attempt: u64,
    pub(crate) request: Request,
    pub(crate) result: Result<Configured, Refused>,
}

/// Where a change to `agent` would go now. A paired holder counts only
/// while its observed offers share the configuration's read, watch and
/// change; with any missing, or none observed, there is nowhere, and
/// certainly not this computer.
pub(crate) fn place(data: &Data, agent: &str) -> Option<Place> {
    let holder = match data.shown_source(agent) {
        ShownSource::Local => return Some(Place::Here),
        ShownSource::Paired(holder) => holder,
        ShownSource::Unavailable(_) => return None,
    };
    let link = data.computer_bindings.get(&holder.fingerprint)?;
    let offers = &data.details_actions.offers;
    let receipt = offers.receipt(&holder.fingerprint, link)?;
    let catalog = offers.catalog(&holder.fingerprint, link)?;
    (catalog.configuration(link) == Offer::Shared).then_some(Place::Paired(PairedAccess {
        link: link.number,
        offers: receipt,
        binding: holder.agent_binding,
        computer: holder.fingerprint,
    }))
}

/// Sends `request`, made against `drawn` for `agent` at `place`, once, and
/// queues its answer for the details that opened as `opening`. Returns the
/// attempt's number, or `None` when nothing was sent: the read or the place
/// is no longer what the press was drawn for, or the window only looks.
#[allow(clippy::too_many_arguments)]
pub(crate) fn send(
    s: &mut App,
    which: impl Which,
    agent: &str,
    drawn: ReadStamp,
    at: &Place,
    request: Request,
    opening: &str,
    phase: usize,
) -> Option<u64> {
    if s.windows.get(which).gate.looks_only() || place(&s.data, agent).as_ref() != Some(at) {
        return None;
    }
    let attempt = persona_config::begin_configure(s, agent, drawn)?;
    let land = Landing {
        opening: opening.to_owned(),
        phase,
        agent: agent.to_owned(),
        attempt,
    };
    match at {
        Place::Here => here(s, request, land),
        Place::Paired(at) => there(s, at, request, land),
    }
    Some(attempt)
}

/// What an answer needs to land where its attempt was made.
struct Landing {
    opening: String,
    phase: usize,
    agent: String,
    attempt: u64,
}

impl Landing {
    /// Retires or keeps the shared revision first, whether or not the
    /// details are still open, then hands the answer to them.
    fn land(self, data: &mut Data, request: Request, mut result: Result<Configured, Refused>) {
        persona_config::name_move_refusal(data, &self.agent, self.attempt, &mut result);
        let result =
            match persona_config::finish_configure(data, &self.agent, self.attempt, &result) {
                Some(true) => result,
                Some(false) if matches!(result, Err(Refused::Move(..))) => result,
                // The Fonso moved while the change was on its way.
                Some(false) => Err(Refused::Move(
                    alfonso_core::wire::change_move::Refusal::Moving,
                    None,
                )),
                None => return,
            };
        data.agent_dialogs
            .replies
            .push(super::super::Reply::Details(Box::new(Reply {
                opening: self.opening,
                phase: self.phase,
                answer: Answer::Questions(Box::new(Saved {
                    attempt: self.attempt,
                    request,
                    result,
                })),
            })));
    }
}

/// The answer to a change that `error` kept from leaving the app.
fn unsent(error: CallError) -> Result<Configured, Refused> {
    wire::configure_reply(Err(error))
}

fn here(s: &mut App, request: Request, land: Landing) {
    #[cfg(test)]
    if let Some(record) = &mut s.data.agent_dialogs.calls {
        let result = wire::configure_reply(record(request.op(), request.params().clone()));
        land.land(&mut s.data, request, result);
        return;
    }
    let consumer = s
        .live
        .as_ref()
        .and_then(|live| live.consumer.get().map(Arc::clone));
    let (Some(live), Some(consumer)) = (s.live.as_ref(), consumer) else {
        land.land(&mut s.data, request, unsent(no_link()));
        return;
    };
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let result = wire::configure_reply(request.call(&consumer).await);
        out.change(move |data| land.land(data, request, result));
    });
}

fn there(s: &mut App, at: &PairedAccess, request: Request, land: Landing) {
    let route = (|| {
        let link = s
            .data
            .computer_bindings
            .get(&at.computer)
            .filter(|link| link.number == at.link)?
            .clone();
        let offers = &Shown::peek(&s.data.details_actions).offers;
        if offers.receipt(&at.computer, &link)? != at.offers {
            return None;
        }
        let catalog = offers.catalog(&at.computer, &link)?.clone();
        let cancel = Arc::<CancelWrite>::default();
        let write = s
            .live
            .as_ref()?
            .write_to_cancelled_by(&mut s.data, &land.agent, &cancel)?;
        (write.conn().paired_fingerprint() == Some(at.computer.as_str()))
            .then_some((write, link, catalog))
    })();
    let (Some(live), Some((write, link, catalog))) = (s.live.as_ref(), route) else {
        land.land(&mut s.data, request, unsent(no_paired_link()));
        return;
    };
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let sent = write
            .with_move_retry()
            .send_configuration_change(&link, &catalog, &request)
            .await;
        let result = wire::configure_reply(sent);
        out.change(move |data| land.land(data, request, result));
    });
}
