//! The writes and reads behind Catalog → Add MCP Server…, apart from any
//! window: the holds on each address while one press's writes are out
//! (`alfonso_core::panes::catalog::add_server::reserve`), the key's create
//! and the add they send, the overview reads that follow, and what each
//! answer comes to for the dialog that pressed.
//!
//! The dialog (`crate::dialog::add_server`) asks the gate, then hands the
//! press here. Nothing here sends a write by itself: a create goes once,
//! for one press; an add goes once, after the press or after its create;
//! and a read of the overview goes when core says one is due, or when the
//! person presses Check again. A completion that comes after its dialog
//! closed or moved still ends the hold, and reaches no window.
//!
//! Every overview answer, whoever's read it was, goes to the holds and to
//! every open dialog with the stamp its read was sent at
//! (`Shared::overview_sent`), so only reads sent after an add count for it.
//! When the daemon link changes, the holds and every dialog are told before
//! any read goes on the new link.

use std::time::Duration;

use add_mcp::Outcome;
use alfonso_core::panes::catalog::add_server::dialog::InventoryRead;
use alfonso_core::panes::catalog::add_server::local::{Adopts, After, LocalApproval};
use alfonso_core::panes::catalog::add_server::reserve::{
    AttemptId, Held as Hold, Refused, Report, Reservations, Step, Why,
};
use alfonso_core::panes::catalog::add_server::{Approval, picks};
use alfonso_core::panes::connections::tools::shared::Stamp;
use alfonso_core::wire::connections::{self as wire, Overview, ToolTargets, add_mcp};
use alfonso_core::wire::login::create::{KeyRequest, KeyText};
use alfonso_core::wire::{Request, call_options};
use subc_client_rs::CallError;

use super::Event;
use crate::dialog::add_server as dialog;
use crate::shown::Shown;
use crate::state::App;

pub(crate) mod stdio;

/// What the app holds for adding servers, shared by every window.
#[derive(Default)]
pub(crate) struct Adding {
    reservations: Reservations,
    /// The adds of programs in this computer's MCP server settings that are
    /// out now, by slug.
    adopts: Adopts,
    /// The daemon link the last poll saw: its number, or none with no link.
    /// Unset before the first poll.
    link: Option<Option<u64>>,
    /// The link a test's stand-in for Service Connections answers on; none
    /// for a test with no link.
    #[cfg(test)]
    pub(crate) link_for_test: Option<u64>,
    /// The writes and reads this file sent in a test, by method, oldest
    /// first.
    #[cfg(test)]
    pub(crate) sent_for_test: Vec<String>,
}

impl Adding {
    /// How the hold on `url` shows, if a press holds it.
    pub(crate) fn held(&self, url: &str) -> Option<Hold> {
        self.reservations.held(url)
    }
}

/// The number of the daemon link the reads and writes go through now, or
/// none without one.
pub(crate) fn link(s: &App) -> Option<u64> {
    #[cfg(test)]
    {
        let held = Shown::peek(&s.data.connections);
        if held.calls.is_some() {
            return held.adding.link_for_test;
        }
    }
    super::consumer(s).map(|consumer| consumer.current_epoch())
}

/// The Alfonsos that may be picked now, in the fleet's order.
pub(crate) fn candidates(s: &App) -> Vec<picks::Candidate> {
    picks::candidates(s.model.agents.iter().map(|agent| picks::Fact {
        id: &agent.id,
        name: &agent.name,
        workspace: agent.workspace.as_ref().map(|space| space.name.as_str()),
        standing: standing(s, &agent.id, agent.place.as_ref()),
    }))
}

/// Where one Alfonso stands for this computer's picks. Only a binding to
/// this computer offers it; nothing is read into an Alfonso's absence from
/// another computer.
fn standing(s: &App, agent: &str, place: Option<&alfonso_core::model::Place>) -> picks::Standing {
    use crate::source::reach::Away;
    if let Some(place) = place {
        if place.stale {
            return picks::Standing::Stale;
        }
        if place.moving.is_some() {
            return picks::Standing::Moving;
        }
        if place.status == "archived" {
            return picks::Standing::Archived;
        }
        if place.status == "held_elsewhere" {
            return picks::Standing::Elsewhere;
        }
    }
    match s.data.away(agent) {
        Some(Away::Waiting) => picks::Standing::Waiting,
        Some(Away::Paired) => picks::Standing::Elsewhere,
        None => match s.data.binding_number(agent) {
            Some(binding) => picks::Standing::Here { binding },
            None => picks::Standing::Undecided,
        },
    }
}

/// A press the gate let through: holds its address, and returns the
/// attempt's number with its first write, the key's create for a new key or
/// else the add, for [`dispatch`] to send once the opening knows the
/// attempt. `key` is the protected field's text, moved out of it, for a new
/// key; it is dropped for any other way. Why nothing started otherwise.
pub(crate) fn begin(
    s: &mut App,
    approval: &Approval,
    key: Option<KeyText>,
) -> Result<(AttemptId, Step), Refused> {
    Shown::quiet(&mut s.data.connections)
        .adding
        .reservations
        .start(approval, key)
}

/// Sends the first write [`begin`] returned.
pub(crate) fn dispatch(s: &mut App, step: Step) {
    run(s, vec![step]);
}

/// Whether a press, from any opening, is adding the program `server` now.
pub(crate) fn local_held(s: &App, server: &str) -> bool {
    Shown::peek(&s.data.connections).adding.adopts.held(server)
}

/// A local press the gate let through: holds its slug, and returns the
/// press's number; none while another press holds the slug.
pub(crate) fn begin_local(s: &mut App, approval: &LocalApproval) -> Option<u64> {
    Shown::quiet(&mut s.data.connections)
        .adding
        .adopts
        .start(&approval.plan.server)
}

/// Sends the local add the press numbered `attempt` approved, once, waiting
/// as long as this computer's check may take. When it can't go, or this
/// app wouldn't build it, the press ends as not sent, which says for certain
/// that nothing was added.
pub(crate) fn send_local(s: &mut App, approval: &LocalApproval, attempt: u64) {
    let opening = approval.opening;
    let sent = match approval.plan.request() {
        Ok(request) => {
            note_for_test(s, "connections.add_mcp");
            super::send_with(
                s,
                request,
                Duration::ZERO,
                add_mcp::options(),
                move |reply| Event::Adopted(opening, attempt, reply),
            )
        }
        Err(invalid) => {
            alfonso_core::log_line!("connections.add_mcp: not built ({invalid:?})");
            false
        }
    };
    if !sent {
        adopted(s, opening, attempt, Err(alfonso_core::wire::no_link()));
    }
}

/// The local add `attempt`, pressed in the opening `opening`, ended. Its
/// slug is free again, and the opening that pressed hears what it came to:
/// an add closes it, and the overview is read when what it lists must
/// show what Service Connections has now.
pub(super) fn adopted(s: &mut App, opening: u64, attempt: u64, reply: Result<Vec<u8>, CallError>) {
    ended(s, opening, attempt, &add_mcp::adopt_reply(reply));
}

/// The dialog's page after a program is saved hears it when that page
/// pressed, and otherwise the dialog in local mode.
fn ended(s: &mut App, opening: u64, attempt: u64, outcome: &Outcome) {
    Shown::quiet(&mut s.data.connections)
        .adding
        .adopts
        .ended(attempt);
    let mut after = After::Nothing;
    dialog::with_opening(s, opening, |opened| {
        after = match opened.stdio.install_mut() {
            Some(install) => install.report(attempt, outcome),
            None => opened.core.local_report(attempt, outcome),
        };
    });
    if matches!(outcome, Outcome::Added(_)) {
        // The picked Alfonsos' plugins changed, and the program leaves the
        // list of those not added yet.
        crate::source::agent_dialogs::persona_config::plugins_stale(s);
        super::read_overview_again(s);
    }
    match after {
        After::Nothing => {}
        After::Close => {
            for window in s.windows.ids() {
                if dialog::opened(s, window).is_some_and(|opened| opened.core.opening() == opening)
                {
                    s.close_dialog(window);
                }
            }
        }
        After::ReadOverview => super::read_overview_again(s),
        After::Settle => match read_overview(s) {
            Some(sent) => dialog::with_opening(s, opening, |opened| {
                match opened.stdio.install_mut() {
                    Some(install) => install.settle_sent(sent),
                    None => opened.core.local_settle_sent(sent),
                };
            }),
            None => dialog::with_opening(s, opening, |opened| {
                match opened.stdio.install_mut() {
                    Some(install) => install.settle_unsent(),
                    None => opened.core.local_settle_unsent(),
                };
            }),
        },
    }
}

/// Check again on an add whose outcome is unknown: one more overview read.
pub(crate) fn check_again(s: &mut App, url: &str) {
    let steps = Shown::quiet(&mut s.data.connections)
        .adding
        .reservations
        .check_again(url);
    run(s, steps);
}

/// Reads the vault's list for a key a press kept, which another press may
/// use once the list confirms it. A read that can't go counts as failed.
pub(crate) fn read_inventory(s: &mut App, read: InventoryRead) {
    note_for_test(s, "connectors.list");
    let sent = super::send(s, read.request(), Duration::ZERO, move |reply| {
        Event::Inventory(read, reply)
    });
    if !sent {
        let unsent = alfonso_core::wire::no_link();
        dialog::each_mut(s, |opened| {
            opened.core.inventory_answered(read, Err(&unsent))
        });
    }
}

/// Reads the overview once for the sign-in page's Check again; the read's
/// stamp goes to the dialog of `opening`.
pub(crate) fn check_overview(s: &mut App, opening: u64) {
    match read_overview(s) {
        Some(sent) => dialog::with_opening(s, opening, |opened| {
            opened.core.checked_overview_sent(sent);
        }),
        None => dialog::with_opening(s, opening, |opened| {
            opened.core.checked_overview_unsent();
        }),
    };
}

/// Sends one overview read now, outside the watch's own reads, stamped as
/// it goes. None when it can't go.
fn read_overview(s: &mut App) -> Option<Stamp> {
    let sent = super::connection_tools::overview_sent(s);
    note_for_test(s, "connections.overview");
    super::send(s, wire::overview(), Duration::ZERO, move |reply| {
        Event::Read(sent, wire::overview_and_targets(reply))
    })
    .then_some(sent)
}

/// Does what core asks for, in order.
fn run(s: &mut App, steps: Vec<Step>) {
    for step in steps {
        match step {
            Step::Create { attempt, request } => {
                if !send_key(s, request, move |reply| Event::Created(attempt, reply)) {
                    let steps = reservations(s).not_dispatched(attempt, no_link());
                    run(s, steps);
                }
            }
            Step::Add { attempt, request } => {
                if !send_add(s, attempt, request) {
                    let steps = reservations(s).not_dispatched(attempt, no_link());
                    run(s, steps);
                }
            }
            Step::ReadOverview(Why::Settle { url }) => match read_overview(s) {
                Some(sent) => reservations(s).settle_sent(&url, sent),
                None => reservations(s).settle_unsent(&url),
            },
            Step::ReadOverview(Why::Added { opening, attempt }) => match read_overview(s) {
                Some(sent) => dialog::with_opening(s, opening, |opened| {
                    opened.core.overview_sent(attempt, sent);
                }),
                // A read that can't go is a failed one: Sign in… waits, and
                // Check again offers the read once more.
                None => {
                    let sent = super::connection_tools::overview_sent(s);
                    dialog::with_opening(s, opening, |opened| {
                        opened.core.overview_sent(attempt, sent);
                        opened.core.overview_answered(sent, None);
                    });
                }
            },
            Step::StaleAccess => crate::source::agent_dialogs::persona_config::plugins_stale(s),
            Step::Report(report) => reported(s, &report),
            Step::Settled { url, in_list } => {
                dialog::each_mut(s, |opened| opened.core.settled(&url, in_list));
            }
        }
    }
}

fn reservations(s: &mut App) -> &mut Reservations {
    &mut Shown::quiet(&mut s.data.connections).adding.reservations
}

/// What the person reads when a write can't go: there is no link.
fn no_link() -> String {
    alfonso_core::wire::out_of_reach(wire::MODULE_ID, &alfonso_core::wire::no_link())
}

/// Tells the opening that pressed what its press came to; a read of the
/// vault's list follows when a key it kept may be used again. An opening
/// that closed or moved hears nothing.
fn reported(s: &mut App, report: &Report) {
    let mut read = None;
    dialog::with_opening(s, report.opening, |opened| {
        read = opened.core.report(report);
    });
    if let Some(read) = read {
        read_inventory(s, read);
    }
}

/// Sends a key's create, once, and hands what it came to, as `answer` makes
/// it, to the next poll. Its body holds the key: the transport's own copy
/// can't be erased, but this one is as soon as it is handed over.
fn send_key<F>(s: &mut App, request: KeyRequest, answer: F) -> bool
where
    F: FnOnce(Result<Vec<u8>, CallError>) -> Event + Send + 'static,
{
    note_for_test(s, "apikey.create");
    let (target, identity, body) = request;
    #[cfg(test)]
    if Shown::peek(&s.data.connections).calls.is_some() {
        let request: Request = (target, identity, body.as_ref().to_vec());
        drop(body);
        return super::send(s, request, Duration::ZERO, answer);
    }
    let (Some(consumer), Some(live)) = (super::consumer(s), s.live.as_ref()) else {
        return false;
    };
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let send = consumer.call(target, identity, body.as_ref().to_vec(), call_options());
        drop(body);
        let reply = send.await;
        let event = answer(reply);
        out.change(move |data| Shown::quiet(&mut data.connections).events.push(event));
    });
    true
}

/// Sends the add, once, waiting as long as this computer's check may take.
fn send_add(s: &mut App, attempt: AttemptId, request: Request) -> bool {
    note_for_test(s, "connections.add_mcp");
    super::send_with(
        s,
        request,
        Duration::ZERO,
        add_mcp::options(),
        move |reply| Event::Added(attempt, reply),
    )
}

#[cfg(test)]
fn note_for_test(s: &mut App, method: &str) {
    Shown::quiet(&mut s.data.connections)
        .adding
        .sent_for_test
        .push(method.to_owned());
}

#[cfg(not(test))]
fn note_for_test(_: &mut App, _: &str) {}

/// Runs before a poll applies any answer. A press whose dialog is gone
/// sends nothing more, and when the daemon link changed or went since the
/// last poll, every hold and every open dialog hears it before any read goes
/// on the new link. True when the link changed.
pub(super) fn follow_link(s: &mut App) -> bool {
    stdio::sweep(s);
    stdio::side::sweep(s);
    let now = link(s);
    let adding = &mut Shown::quiet(&mut s.data.connections).adding;
    let changed = adding.link.is_some_and(|was| was != now);
    adding.link = Some(now);
    if changed {
        adding.reservations.link_changed();
        let at = crate::gate::now(s);
        dialog::each_mut(s, |opened| {
            opened.core.link_changed();
            opened.stdio.link_changed(at);
        });
        stdio::link_changed(s, now.is_some());
    }
    changed | stdio::side::follow_link(s, now)
}

/// The key's create for `attempt` answered. The add goes only while the
/// opening that pressed still shows exactly what it approved.
pub(super) fn created(s: &mut App, attempt: AttemptId, reply: Result<Vec<u8>, CallError>) {
    let candidates = candidates(s);
    let link = link(s);
    let current = dialog::any(s, |opened| {
        opened.core.current_for(attempt, &candidates, link)
    });
    let rows = s.panes.sign_ins.vault.rows().map(<[_]>::to_vec);
    let steps = reservations(s).created(attempt, reply.as_deref(), rows.as_deref(), current);
    run(s, steps);
}

/// The add for `attempt` ended.
pub(super) fn added(s: &mut App, attempt: AttemptId, reply: Result<Vec<u8>, CallError>) {
    let steps = reservations(s).added(attempt, reply);
    run(s, steps);
}

/// An overview read stamped `sent` answered, or failed (`None`): it counts
/// for every hold settling an add and every dialog following an added
/// server, as long as it was sent late enough. True when a dialog or a hold
/// changed.
pub(super) fn overview_answered(s: &mut App, sent: Stamp, overview: Option<&Overview>) -> bool {
    let steps = reservations(s).overview_answered(sent, overview);
    let mut changed = !steps.is_empty();
    dialog::each_mut(s, |opened| {
        changed |= opened.core.overview_answered(sent, overview);
        changed |= match opened.stdio.install_mut() {
            Some(install) => install.overview_answered(sent, overview),
            None => opened.stdio.names().overview_answered(sent, overview),
        };
    });
    run(s, steps);
    changed | stdio::side::overview_answered(s, sent, overview)
}

/// One of this file's own overview reads answered.
pub(super) fn read_answered(
    s: &mut App,
    sent: Stamp,
    result: &Result<(Overview, ToolTargets), String>,
) {
    if let Err(reason) = result {
        alfonso_core::log_line!("connections.overview for an added server: {reason}");
    }
    overview_answered(s, sent, result.as_ref().ok().map(|(overview, _)| overview));
}

/// The vault's list read for a saved key answered.
pub(super) fn inventory_answered(
    s: &mut App,
    read: InventoryRead,
    reply: &Result<Vec<u8>, CallError>,
) {
    let reply = reply.as_deref();
    dialog::each_mut(s, |opened| opened.core.inventory_answered(read, reply));
}
