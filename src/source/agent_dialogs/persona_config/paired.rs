//! The plugins and abilities of a Fonso held on a paired computer, for its
//! configuration page: the lists that computer's Service Connections and
//! Browser and Computer Use give over the pairing (`plugin_access.list`,
//! `ability_access.list`), what one ability may reach there
//! (`ability_access.choices`), and each change Save sends there
//! (`plugin_access.grant`, `plugin_access.revoke`, `ability_access.grant`,
//! `ability_access.revoke`, and `agent.configure` for the page's other
//! changes). All go through the offers that computer shares with Details, on
//! the session that gave them (`Conn::call_details`,
//! `Conn::read_ability_choices`, `Write::send_plugin_switch`,
//! `Write::send_ability_change`, `Write::send_configuration_change`), never
//! through a generic paired call, which could reconnect to another session.
//!
//! A list, the changes the person made over it, a press on Save and each
//! change's answer belong to one place ([`AccessAt`]): the Fonso's
//! computer, the binding the Fonso is read through, that computer's link
//! and the offers the link last gave. Plugins and abilities find that place
//! the same way, and differ only in which operations the computer must
//! share for each. When any part of the place changes, nothing made over
//! the old one is sent, an answer read over it is passed over, and the list
//! is read again over the new one. Nothing sent is ever sent again by the
//! app itself.

use std::collections::BTreeMap;
use std::future::Future;
use std::sync::{Arc, Weak};

use alfonso_core::panes::details_dialog::remote_actions::Offer;
use alfonso_core::panes::details_dialog::shown_source::ShownSource;
use alfonso_core::wire::ability_access as abilities_wire;
use alfonso_core::wire::agent_configuration as wire;
use alfonso_core::wire::agent_details::Request;
use alfonso_core::wire::bindings::Binding;
use alfonso_core::wire::conn::{CancelWrite, Conn, DetailsCatalog, Write};
use alfonso_core::wire::plugin_access as plugins_wire;
use alfonso_core::wire::{Op, no_paired_link, withheld};
use subc_client_rs::CallError;

use super::{
    Call, GrantCheck, apply_abilities, apply_choices, apply_plugins, configure_answer, reply,
    unconfirmed,
};
use crate::shown::Shown;
use crate::source::Data;
use crate::source::reach::shown_computer_name;
use crate::state::App;

/// Where a configuration page's plugins and abilities are read and changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum AccessAt {
    /// This computer's Service Connections, and its Browser and Computer
    /// Use.
    Here,
    /// Those of the paired computer that holds the Fonso.
    Paired(PairedAccess),
}

impl AccessAt {
    /// The paired computer's fingerprint; none for this computer.
    pub(crate) fn computer(&self) -> Option<&str> {
        match self {
            Self::Here => None,
            Self::Paired(at) => Some(&at.computer),
        }
    }
}

/// The paired computer a Fonso's plugins and abilities are read from, as
/// one link and one set of offers reach it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PairedAccess {
    /// That computer's fingerprint.
    pub(crate) computer: String,
    /// The number of the binding the Fonso is read through: a move, even
    /// back to the same computer, gives a new one.
    pub(crate) binding: u64,
    /// The number of that computer's own link: a new link to it, even
    /// after the same computer pairs again, gives a new one.
    pub(crate) link: u64,
    /// The receipt of the offers that link last gave: a withdrawn or
    /// replaced offer comes with a new one.
    pub(crate) offers: u64,
}

/// Where a page's plugins are now, with what the page says of it.
pub(crate) struct PluginPlace {
    pub(crate) at: AccessAt,
    /// The paired computer's name, when it has one to show. A device id is
    /// never shown in its place.
    pub(crate) name: Option<String>,
    /// Whether the computer shares both switches beside the list.
    pub(crate) switchable: bool,
}

/// Where a page's abilities are now, with what the page says of it.
pub(crate) struct AbilityPlace {
    pub(crate) at: AccessAt,
    /// The paired computer's name, when it has one to show. A device id is
    /// never shown in its place.
    pub(crate) name: Option<String>,
    /// Whether the computer shares what an ability may reach beside the
    /// list, so those choices may be read.
    pub(crate) choices: bool,
    /// Whether it shares the choices and both changes as well, so a check
    /// may change.
    pub(crate) changeable: bool,
}

/// Where `agent`'s plugins or abilities are now, with that computer's name
/// and which of `ops` it shares: this computer, which shares all of them,
/// for a Fonso it holds, or the one paired computer that holds it, over
/// its link and the offers that link last gave. None while the Fonso's
/// computer can't be named, or its link hasn't answered or was lost: then
/// nothing is read or changed anywhere, here least of all.
fn find<const N: usize>(data: &Data, agent: &str, ops: [Op; N]) -> Option<Found<N>> {
    let holder = match data.shown_source(agent) {
        ShownSource::Local => {
            return Some(Found {
                at: AccessAt::Here,
                name: None,
                shared: [true; N],
            });
        }
        ShownSource::Paired(holder) => holder,
        ShownSource::Unavailable(_) => return None,
    };
    let link = data.computer_bindings.get(&holder.fingerprint)?;
    let offers = &data.details_actions.offers;
    let receipt = offers.receipt(&holder.fingerprint, link)?;
    Some(Found {
        name: shown_computer_name(holder.name.as_deref(), &holder.fingerprint).map(str::to_owned),
        shared: ops.map(|op| offers.offer(&holder.fingerprint, Some(link), op) == Offer::Shared),
        at: AccessAt::Paired(PairedAccess {
            link: link.number,
            offers: receipt,
            binding: holder.agent_binding,
            computer: holder.fingerprint,
        }),
    })
}

/// What [`find`] found.
struct Found<const N: usize> {
    at: AccessAt,
    name: Option<String>,
    shared: [bool; N],
}

/// Where `agent`'s plugins are read and switched now, while that computer
/// shares their list; see [`find`].
pub(crate) fn plugin_place(data: &Data, agent: &str) -> Option<PluginPlace> {
    let ops = [
        Op::PluginAccessList,
        Op::PluginAccessGrant,
        Op::PluginAccessRevoke,
    ];
    let Found {
        at,
        name,
        shared: [list, grant, revoke],
    } = find(data, agent, ops)?;
    list.then_some(PluginPlace {
        at,
        name,
        switchable: grant && revoke,
    })
}

/// Where `agent`'s plugins are read and switched now; see [`plugin_place`].
pub(crate) fn plugins_at(data: &Data, agent: &str) -> Option<AccessAt> {
    plugin_place(data, agent).map(|place| place.at)
}

/// Where `agent`'s abilities are read and changed now, while that computer
/// shares their list; see [`find`].
pub(crate) fn ability_place(data: &Data, agent: &str) -> Option<AbilityPlace> {
    let ops = [
        Op::AbilityAccessList,
        Op::AbilityAccessChoices,
        Op::AbilityAccessGrant,
        Op::AbilityAccessRevoke,
    ];
    let Found {
        at,
        name,
        shared: [list, choices, grant, revoke],
    } = find(data, agent, ops)?;
    list.then_some(AbilityPlace {
        at,
        name,
        choices,
        changeable: choices && grant && revoke,
    })
}

/// Where `agent`'s abilities are read and changed now; see
/// [`ability_place`].
pub(crate) fn abilities_at(data: &Data, agent: &str) -> Option<AccessAt> {
    ability_place(data, agent).map(|place| place.at)
}

/// Where `agent`'s configuration is changed now: this computer for one it
/// holds, or the paired computer that holds it, while that computer shares
/// the configuration's read, its watch and its change together. Details'
/// Questions row goes by the same rule.
fn configured_at(data: &Data, agent: &str) -> Option<AccessAt> {
    let ops = [
        Op::CoreAgentConfiguration,
        Op::CoreAgentConfigurationWatch,
        Op::CoreAgentConfigure,
    ];
    find(data, agent, ops)
        .filter(|found| found.shared == [true; 3])
        .map(|found| found.at)
}

/// Whether a batch of changes to `agent` has a computer to go to now; see
/// [`configured_at`].
pub(crate) fn changes_configuration(data: &Data, agent: &str) -> bool {
    configured_at(data, agent).is_some()
}

/// Why the paired computer that holds `agent` takes no batch of changes to
/// it from this app, in the words the Flows tab has for a list it doesn't
/// share. None while it takes one, and for an Alfonso no paired computer is
/// known to hold.
pub(crate) fn not_shared(data: &Data, agent: &str) -> Option<String> {
    let ShownSource::Paired(holder) = data.shown_source(agent) else {
        return None;
    };
    (!changes_configuration(data, agent)).then(|| {
        let name = shown_computer_name(holder.name.as_deref(), &holder.fingerprint);
        alfonso_core::wire::not_shared(name)
    })
}

/// The link and offers `at` names, while they are still the computer's.
fn route(data: &Data, at: &PairedAccess) -> Option<(Binding, DetailsCatalog)> {
    let link = data
        .computer_bindings
        .get(&at.computer)
        .filter(|link| link.number == at.link)?
        .clone();
    let offers = &Shown::peek(&data.details_actions).offers;
    if offers.receipt(&at.computer, &link)? != at.offers {
        return None;
    }
    let catalog = offers.catalog(&at.computer, &link)?.clone();
    Some((link, catalog))
}

/// Starts `call` over the connection `agent` is read through, with the
/// link and offers `at` names, while that connection reaches the computer
/// `at` names. Its answer goes to `land` while that connection is still
/// the Fonso's. Says whether the read started.
fn read_over<T, F>(
    s: &mut App,
    agent: &str,
    at: &PairedAccess,
    call: impl FnOnce(Conn, Binding, DetailsCatalog) -> F,
    land: impl FnOnce(&mut Data, &str, T) + Send + 'static,
) -> bool
where
    T: Send + 'static,
    F: Future<Output = T> + Send + 'static,
{
    let Some(live) = s.live.as_ref() else {
        return false;
    };
    let Some((link, catalog)) = route(&s.data, at) else {
        return false;
    };
    let Some(reached) = live.reach(&mut s.data, agent) else {
        return false;
    };
    if reached.conn.paired_fingerprint() != Some(at.computer.as_str()) {
        return false;
    }
    let (out, held) = (live.out.clone(), reached.clone());
    let read = call(reached.conn.clone(), link, catalog);
    live.spawn_reached(&mut s.data, &reached, async move {
        let result = read.await;
        out.change(move |data| {
            if held.current(data)
                && let Some(agent) = held.agent()
            {
                land(data, agent, result);
            }
        });
    });
    true
}

/// Reads `agent`'s plugins from the paired computer `at` names, over its
/// link and offers; the answer lands only while they are still where the
/// Fonso's plugins are. Says whether the read started.
pub(super) fn read(s: &mut App, agent: String, at: PairedAccess, asked: Option<u64>) -> bool {
    let request = plugins_wire::list(&agent);
    let over = at.clone();
    read_over(
        s,
        &agent,
        &over,
        |conn, link, catalog| async move {
            let reply = conn
                .call_details(
                    &link,
                    &catalog,
                    request.op(),
                    request.params(),
                    request.options(),
                )
                .await;
            plugins_wire::list_reply(reply)
        },
        move |data, agent, read| {
            let at = AccessAt::Paired(at);
            if plugins_at(data, agent).as_ref() != Some(&at) {
                alfonso_core::log_line!(
                    "plugin access read: an answer over an earlier link passed over"
                );
                return;
            }
            apply_plugins(data, agent, asked, at, read);
        },
    )
}

/// Reads `agent`'s abilities from the paired computer `at` names, as read
/// number `number`, over its link and offers; the answer lands only while they are still where the
/// Fonso's abilities are. Says whether the read started.
pub(super) fn read_abilities(
    s: &mut App,
    agent: &str,
    (at, number): (PairedAccess, u64),
    checks: BTreeMap<String, GrantCheck>,
) -> bool {
    let request = abilities_wire::list(agent);
    let over = at.clone();
    read_over(
        s,
        agent,
        &over,
        |conn, link, catalog| async move {
            let reply = conn
                .call_details(
                    &link,
                    &catalog,
                    request.op(),
                    request.params(),
                    request.options(),
                )
                .await;
            abilities_wire::listing_reply(reply)
        },
        move |data, agent, read| {
            let at = AccessAt::Paired(at);
            if abilities_at(data, agent).as_ref() != Some(&at) {
                alfonso_core::log_line!(
                    "ability access read: an answer over an earlier link passed over"
                );
                return;
            }
            apply_abilities(data, agent, (at, number), read, checks);
        },
    )
}

/// Reads what `ability` may reach for `agent` on the paired computer `at`
/// names, as read number `read_number`, over its link and offers, which
/// must share the list beside the choices. Reading them there sets
/// nothing up on that computer: one that needs access set up first says
/// so. The answer lands only while that computer still shares the choices
/// where the Fonso's abilities are. Says whether the read started.
pub(super) fn read_choices(
    s: &mut App,
    agent: String,
    ability: String,
    read_number: u64,
    at: PairedAccess,
) -> bool {
    let request = abilities_wire::choices(&agent, &ability);
    let over = at.clone();
    read_over(
        s,
        &agent,
        &over,
        |conn, link, catalog| async move {
            let reply = conn.read_ability_choices(&link, &catalog, &request).await;
            abilities_wire::choices_reply(reply)
        },
        move |data, agent, read| {
            let at = AccessAt::Paired(at);
            let current =
                ability_place(data, agent).is_some_and(|place| place.at == at && place.choices);
            if !current {
                alfonso_core::log_line!(
                    "ability access choices: an answer over an earlier link passed over"
                );
                return;
            }
            apply_choices(data, agent, &ability, read_number, &at, read);
        },
    )
}

/// What a write to a paired computer changes, each of which that computer
/// must go on sharing until the write leaves.
#[derive(Clone, Copy, Default)]
struct Changing {
    configuration: bool,
    plugins: bool,
    abilities: bool,
}

/// Changes on their way to a paired computer, which [`sweep`] stops before
/// they leave once the place they were made for is no longer where the
/// Fonso's configuration, its plugins or its abilities are.
pub(super) struct Sending {
    agent: String,
    at: PairedAccess,
    changing: Changing,
    cancel: Weak<CancelWrite>,
}

/// Whether `at` is still where everything in `changing` of `agent` is.
fn current(data: &Data, agent: &str, at: &PairedAccess, changing: Changing) -> bool {
    let there = Some(AccessAt::Paired(at.clone()));
    (!changing.configuration || configured_at(data, agent) == there)
        && (!changing.plugins || plugins_at(data, agent) == there)
        && (!changing.abilities || abilities_at(data, agent) == there)
}

/// Sends Save's `agent.configure` batch for `agent`, reserved as `serial`,
/// once, to the paired computer that holds it, on the session its offers
/// came from. When that computer doesn't share the change any more, or its
/// link or offers are gone, nothing is sent and it is answered as not sent.
pub(super) fn configure(s: &mut App, agent: &str, serial: u64, request: Request, opening: &str) {
    let (unsent, sending) = match configured_at(&s.data, agent) {
        Some(AccessAt::Paired(at)) => {
            let changing = Changing {
                configuration: true,
                ..Changing::default()
            };
            (no_paired_link(), to(s, agent, &at, changing))
        }
        _ => (
            withheld("its computer no longer takes the change from here"),
            None,
        ),
    };
    let (Some(live), Some((write, link, catalog))) = (s.live.as_ref(), sending) else {
        let result = wire::configure_reply(Err(unsent));
        configure_answer(&mut s.data, opening, agent, serial, request, result);
        return;
    };
    let (out, opening, agent) = (live.out.clone(), opening.to_owned(), agent.to_owned());
    live.runtime.spawn(async move {
        let sent = write
            .send_configuration_change(&link, &catalog, &request)
            .await;
        let result = wire::configure_reply(sent);
        out.change(move |data| configure_answer(data, &opening, &agent, serial, request, result));
    });
}

/// Sends `calls`, plugin switches and ability changes, to the paired
/// computer that holds `agent`, one after another and each once, over the
/// link and offers the lists they were made over came from. Each waits for
/// the one before it: a grant waits for the person to pass the check on this
/// computer, and one check at a time is what the person can answer. When the
/// calls were made over a place that is no longer where the Fonso's plugins
/// and abilities are, or that link or those offers are gone, none is sent,
/// and each is answered as not sent.
pub(super) fn send(s: &mut App, agent: &str, calls: Vec<Call>, opening: &str) {
    let changing = Changing {
        configuration: false,
        plugins: calls.iter().any(|call| matches!(call, Call::Switch(..))),
        abilities: calls.iter().any(|call| matches!(call, Call::Ability(..))),
    };
    let Some(at) = calls.first().map(|call| call.at().clone()) else {
        return;
    };
    let (unsent, sending): (fn() -> CallError, _) = match &at {
        AccessAt::Paired(paired)
            if calls.iter().all(|call| *call.at() == at)
                && current(&s.data, agent, paired, changing) =>
        {
            (no_paired_link, to(s, agent, paired, changing))
        }
        _ => (|| withheld("the lists were read from another place"), None),
    };
    let (Some(live), Some((write, link, catalog))) = (s.live.as_ref(), sending) else {
        for call in calls {
            let op = call.request(agent).op();
            let answer = call.answer(Err(unsent()), op);
            s.data.agent_dialogs.replies.push(reply(opening, answer));
        }
        return;
    };
    let (out, agent, opening) = (live.out.clone(), agent.to_owned(), opening.to_owned());
    live.runtime.spawn(async move {
        for call in calls {
            let request = call.request(&agent);
            let sent = match &call {
                Call::Switch(..) => write.send_plugin_switch(&link, &catalog, &request).await,
                Call::Ability(..) => write.send_ability_change(&link, &catalog, &request).await,
            };
            let answer = call.answer(sent, request.op());
            let (agent, opening) = (agent.clone(), opening.clone());
            if !out.change(move |data| unconfirmed::answered(data, &agent, &opening, answer)) {
                return;
            }
        }
    });
}

/// The write to the paired computer `at` names, over the binding the Fonso
/// is read through, with the link and offers it goes through. A replaced
/// binding stops it before it leaves, and so does [`sweep`].
fn to(
    s: &mut App,
    agent: &str,
    at: &PairedAccess,
    changing: Changing,
) -> Option<(Write, Binding, DetailsCatalog)> {
    let (link, catalog) = route(&s.data, at)?;
    let cancel = Arc::<CancelWrite>::default();
    let write = s
        .live
        .as_ref()?
        .write_to_cancelled_by(&mut s.data, agent, &cancel)?;
    if write.conn().paired_fingerprint() != Some(at.computer.as_str()) {
        return None;
    }
    Shown::quiet(&mut s.data.configurations)
        .sending
        .push(Sending {
            agent: agent.to_owned(),
            at: at.clone(),
            changing,
            cancel: Arc::downgrade(&cancel),
        });
    Some((write, link, catalog))
}

/// Stops every change not yet sent whose place is no longer where its
/// Fonso's configuration, plugins or abilities are: the Fonso moved, or its
/// computer's link or offers were lost or replaced. One already handed to
/// the link goes on; its answer says what came of it.
pub(super) fn sweep(s: &mut App) {
    let held = &Shown::peek(&s.data.configurations).sending;
    if held.is_empty() {
        return;
    }
    let stale: Vec<usize> = held
        .iter()
        .enumerate()
        .filter(|(_, sending)| !current(&s.data, &sending.agent, &sending.at, sending.changing))
        .map(|(at, _)| at)
        .collect();
    let held = &mut Shown::quiet(&mut s.data.configurations).sending;
    for at in stale {
        if let Some(cancel) = held[at].cancel.upgrade() {
            cancel.cancel();
        }
    }
    held.retain(|sending| {
        sending
            .cancel
            .upgrade()
            .is_some_and(|cancel| !cancel.cancelled())
    });
}
