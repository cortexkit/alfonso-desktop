//! Runs the Mail queue here. This app never asks another computer to read mail.

#[cfg(test)]
pub(crate) use again::{poll_ready, refuse};
mod again;
mod calls;
mod watches;

use std::collections::{BTreeMap, BTreeSet};

use alfonso_core::panes::details_dialog::mail::{self as page, Answer, Read, Request, Source};
use alfonso_core::wire::{Op, mail as wire};
use rune::Tx;
use subc_client_rs::CatalogList;

use super::super::Out;
use super::{Call, held_here, refresh, reply};
use crate::state::App;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Offer {
    Missing,
    Old,
    Stopped,
    Ready,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct ProviderOffer {
    addresses: Offer,
    state: Offer,
    watch: Offer,
    gap: Offer,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Offers {
    /// Whether a Fonso would hear of the mail: Automations looks for it, and
    /// Agent Coordination tells the Fonso.
    delivery: bool,
    /// Whether Gmail gives its addresses to Fonsos. A version that lists the
    /// operations can still answer that this comes later.
    gmail_gives: bool,
    registry_read: Offer,
    registry_watch: Offer,
    prepare: Offer,
    commit: Offer,
    result: Offer,
    gmail: ProviderOffer,
    apple: ProviderOffer,
}

impl Offers {
    fn from_catalog(catalog: &CatalogList) -> Self {
        let operation = |op: Op| {
            let mut rows = catalog
                .modules
                .iter()
                .filter(|row| row.module_id == op.module());
            match rows.next().filter(|_| rows.next().is_none()) {
                Some(row) if alfonso_core::wire::served::lists(row, op) => {
                    if row.is_running() {
                        Offer::Ready
                    } else {
                        Offer::Stopped
                    }
                }
                Some(_) => Offer::Old,
                None => Offer::Missing,
            }
        };
        let source = |provider| ProviderOffer {
            addresses: operation(wire::Operation::Addresses.op(provider)),
            state: operation(wire::Operation::State.op(provider)),
            watch: operation(wire::Operation::Watch.op(provider)),
            gap: operation(wire::Operation::GapSeen.op(provider)),
        };
        let provides = |module: &str, capability: &str| {
            (catalog.modules.iter())
                .filter(|row| row.module_id == module)
                .filter_map(|row| row.capabilities.as_ref())
                .any(|has| has.provides.iter().any(|one| one == capability))
        };
        Self {
            delivery: provides("basal", "mail-delivery/v1")
                && provides("prefrontal", "mail-notices/v1"),
            gmail_gives: provides(Op::GmailSourceAddresses.module(), "gmail-addresses/v1"),
            registry_read: operation(Op::MailAssignmentsRead),
            registry_watch: operation(Op::MailAssignmentsWatch),
            prepare: operation(Op::MailPrepare),
            commit: operation(Op::MailCommit),
            result: operation(Op::MailResult),
            gmail: source(wire::Provider::Gmail),
            apple: source(wire::Provider::AppleMail),
        }
    }

    #[cfg(test)]
    fn ready() -> Self {
        let source = ProviderOffer {
            addresses: Offer::Ready,
            state: Offer::Ready,
            watch: Offer::Ready,
            gap: Offer::Ready,
        };
        Self {
            delivery: true,
            gmail_gives: true,
            registry_read: Offer::Ready,
            registry_watch: Offer::Ready,
            prepare: Offer::Ready,
            commit: Offer::Ready,
            result: Offer::Ready,
            gmail: source,
            apple: source,
        }
    }

    fn offered(self) -> bool {
        let supported = |offer| matches!(offer, Offer::Ready | Offer::Stopped);
        self.delivery
            && supported(self.registry_read)
            && supported(self.prepare)
            && (self.gmail_gives && supported(self.gmail.addresses)
                || supported(self.apple.addresses))
    }

    /// Whether the service behind `source` can be asked for addresses now.
    fn gives(self, source: Source) -> bool {
        self.source(source).addresses == Offer::Ready
    }

    fn source(self, source: Source) -> ProviderOffer {
        match source {
            Source::Gmail => self.gmail,
            Source::AppleMail => self.apple,
        }
    }
}

#[derive(Default)]
pub(super) struct Transport {
    offers: Option<(u64, Offers)>,
    following: Option<(u64, Offers)>,
    generation: u64,
    watches: BTreeMap<watches::Watch, tokio::task::JoinHandle<()>>,
    subscribed: BTreeSet<watches::Watch>,
    notices: BTreeSet<watches::Watch>,
    answers: Vec<(Call, u64, calls::Reply)>,
    local_agents: BTreeSet<String>,
    again: again::Again,
}

impl Transport {
    pub(super) fn connected(&self) -> bool {
        self.following.is_some()
    }
}

impl Drop for Transport {
    fn drop(&mut self) {
        for (_, task) in std::mem::take(&mut self.watches) {
            task.abort();
        }
    }
}

pub(in crate::source) fn catalog(data: &mut crate::source::Data, epoch: u64, list: &CatalogList) {
    if data.sign_ins_transport_epoch == Some(epoch) {
        let offers = Offers::from_catalog(list);
        data.mail.transport.offers = Some((epoch, offers));
        data.mail.offer(offers.offered());
    }
}

pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    if s.run().looks_only()
        || s.run().draws_pictures()
        || s.run().is_setup()
        || s.windows.get(tx.window_key()).gate.looks_only()
    {
        return false;
    }
    let result_changed = super::result::poll(s, tx);
    let Some(live) = s.live.as_ref() else {
        return result_changed;
    };
    let Some(consumer) = live.consumer.get().cloned() else {
        return result_changed;
    };
    let epoch = consumer.current_epoch();
    let out = live.out.clone();
    let runtime = live.runtime.handle().clone();
    let active = s.data.mail.transport.offers.filter(|(for_epoch, offers)| {
        s.data.mail.available() && epoch != 0 && *for_epoch == epoch && offers.offered()
    });
    let before = s.data.mail.transport.following;
    if let Some((before_epoch, before_offers)) = before
        && active != before
    {
        let next = active.filter(|(epoch, _)| *epoch == before_epoch);
        let agents: Vec<_> = s
            .model
            .agents
            .iter()
            .map(|agent| agent.id.clone())
            .collect();
        for agent in &agents {
            if next.is_none_or(|(_, offers)| offers.registry_read != before_offers.registry_read) {
                s.data
                    .mail
                    .assignment_answer(agent, Err(page::Refusal::Other));
            }
            for source in [Source::Gmail, Source::AppleMail] {
                if next
                    .is_none_or(|(_, offers)| offers.source(source) != before_offers.source(source))
                {
                    s.data
                        .mail
                        .source_answer(agent, source, Err(page::Refusal::Other));
                }
            }
        }
        // A prepared review is never carried across the loss of its link.
        // A commit already sent is looked up by its original request ID.
        let mut queued = std::mem::take(&mut s.data.mail.queued);
        for call in queued.drain(..) {
            let answer = match call.request {
                Request::Result { .. } => {
                    s.data.mail.queued.push(call);
                    continue;
                }
                Request::Prepare(_) => {
                    Some(Answer::Prepared(Box::new(Err(page::Refusal::Changed))))
                }
                Request::Commit(_) => Some(Answer::Commit(page::Outcome::NotDone(Some(
                    page::Refusal::Changed,
                )))),
                Request::GapSeen(_) => Some(Answer::GapSeen(Err(page::Refusal::Changed))),
                Request::AskAutomation { .. } => {
                    Some(Answer::Automation(super::PermissionAnswer::Failed))
                }
                _ => None,
            };
            if let Some(answer) = answer {
                reply(s, call.ticket, answer, tx);
            } else {
                s.data.mail.flight.remove(&call.ticket);
            }
        }
        let queued = &s.data.mail.queued;
        s.data.mail.flight.retain(|_, (call, _)| {
            !matches!(
                call.request,
                Request::Overview { .. } | Request::Addresses { .. }
            ) || queued.iter().any(|queued| queued.ticket == call.ticket)
        });
    }
    let transport = &mut s.data.mail.transport;
    if transport.following != active {
        transport.following = active;
        transport.generation += 1;
        transport.notices.clear();
        transport.subscribed.clear();
        transport.again.all_at_once();
        for (_, watch) in std::mem::take(&mut transport.watches) {
            watch.abort();
        }
        if let Some((_, offers)) = active {
            for watch in watches::Watch::for_offers(offers) {
                transport.watches.insert(
                    watch,
                    runtime.spawn(watches::follow(
                        consumer.clone(),
                        out.clone(),
                        watch,
                        epoch,
                        transport.generation,
                    )),
                );
            }
            // A service may offer reads but not notifications yet. Still read
            // that service on this connection, without trying an unlisted watch.
            for watch in watches::Watch::ALL {
                if !transport.watches.contains_key(&watch) {
                    transport.notices.insert(watch);
                }
            }
        }
    }
    let generation = transport.generation;
    let answers = std::mem::take(&mut transport.answers);
    let mut changed = result_changed;
    for (call, from, answer) in answers {
        if !s.data.mail.flight.contains_key(&call.ticket) {
            continue;
        }
        let local = held_here(s, &call.agent);
        if local
            && (from == generation
                || matches!(
                    call.request,
                    Request::Commit(_) | Request::Prepare(_) | Request::Result { .. }
                ))
        {
            let answer = match answer {
                calls::Reply::Prepared(..) if from != generation => {
                    Answer::Prepared(Box::new(Err(page::Refusal::Changed)))
                }
                other => other.land(s, &call),
            };
            let now = crate::gate::now(s);
            s.data
                .mail
                .transport
                .again
                .answered(&call.request, &answer, now);
            let assignments = matches!(&answer, Answer::Overview(Ok(rows)) if s.data.mail.inbox(&call.agent)
                .is_none_or(|inbox| inbox.assignments.last() != Some(rows)));
            reply(s, call.ticket, answer, tx);
            if assignments {
                s.data.mail.retire_reads(&call.agent, false, None);
                s.data.mail.addresses(&call.agent);
            }
            changed = true;
        } else if let Request::Commit(commit) = call.request {
            // The Fonso moved while this was on its way. Hold the request
            // for a result lookup if it comes back, not a second commit.
            s.data.mail.flight.remove(&call.ticket);
            let now = crate::gate::now(s);
            s.data
                .mail
                .outcome(&call.agent, &commit.request_id, page::Outcome::Unknown, now);
        } else {
            s.data.mail.flight.remove(&call.ticket);
            if matches!(call.request, Request::AskAutomation { .. }) {
                s.data
                    .mail
                    .finish_automation(&call.agent, call.ticket, None);
                changed = true;
            }
        }
    }
    let Some((_, offers)) = active else {
        return changed;
    };
    let Some(machine) = s.data.project_computers.this_computer().map(str::to_owned) else {
        return changed;
    };
    let transport = &mut s.data.mail.transport;
    let notices = std::mem::take(&mut transport.notices);
    transport.subscribed.extend(notices.iter().copied());
    let ready = transport.subscribed.contains(&watches::Watch::Registry);
    let agents: BTreeSet<_> = s
        .model
        .agents
        .iter()
        .filter(|agent| held_here(s, &agent.id))
        .map(|agent| agent.id.clone())
        .collect();
    let newly_local: BTreeSet<_> = agents
        .difference(&s.data.mail.transport.local_agents)
        .cloned()
        .collect();
    if ready {
        s.data.mail.transport.local_agents.clone_from(&agents);
    }
    for agent in &agents {
        if notices.contains(&watches::Watch::Registry) {
            s.data.mail.retire_reads(agent, true, None);
            refresh(s, agent);
        } else {
            if ready && newly_local.contains(agent) {
                refresh(s, agent);
            }
            if ready
                && s.data
                    .mail
                    .inbox(agent)
                    .is_none_or(|inbox| matches!(inbox.assignments, Read::Unread))
            {
                s.data.mail.overview(agent);
                s.data.mail.addresses(agent);
            }
            for source in [Source::Gmail, Source::AppleMail] {
                if notices.contains(&watches::Watch::Source(source)) {
                    s.data.mail.retire_reads(agent, false, Some(source));
                    s.data.mail.addresses_from(agent, source);
                }
            }
        }
    }
    if ready {
        again::poll(s, offers, tx);
    }
    for call in s.data.mail.take_requests() {
        if !agents.contains(&call.agent) {
            s.data.mail.flight.remove(&call.ticket);
            if matches!(call.request, Request::AskAutomation { .. }) {
                s.data
                    .mail
                    .finish_automation(&call.agent, call.ticket, None);
            }
            continue;
        }
        if matches!(call.request, Request::Result { .. })
            && !s
                .data
                .mail
                .flight
                .get(&call.ticket)
                .and_then(|(_, window)| *window)
                .and_then(|window| super::result::shown(s, window))
                .is_some_and(|agent| agent == call.agent)
        {
            s.data.mail.flight.remove(&call.ticket);
            continue;
        }
        if matches!(call.request, Request::AskAutomation { .. })
            && !automation_shown(s, &call, &machine)
        {
            s.data.mail.flight.remove(&call.ticket);
            s.data
                .mail
                .finish_automation(&call.agent, call.ticket, None);
            changed = true;
            continue;
        }
        let watch = match call.request {
            Request::Overview { .. } => Some(watches::Watch::Registry),
            Request::Addresses { source, .. } => Some(watches::Watch::Source(source)),
            _ => None,
        };
        if watch.is_some_and(|watch| !ready || !s.data.mail.transport.subscribed.contains(&watch)) {
            s.data.mail.queued.push(call);
            continue;
        }
        let job = calls::Job::for_call(&s.data.mail, &call, &machine, offers);
        let (consumer, out) = (consumer.clone(), out.clone());
        runtime.spawn(async move {
            let answer = job.run(&consumer, epoch).await;
            out.change(move |data| data.mail.transport.answers.push((call, generation, answer)));
        });
    }
    changed
}

fn automation_shown(s: &App, call: &Call, machine: &str) -> bool {
    let data = &s.data.mail;
    let Some((_, Some(window))) = data.flight.get(&call.ticket) else {
        return false;
    };
    data.inbox(&call.agent).is_some_and(|inbox| {
        use super::AutomationTarget;

        inbox
            .automation
            .values()
            .chain(inbox.picker_automation.get(window))
            .any(|press| {
                press.ticket == call.ticket
                    && match &press.drawn {
                        AutomationTarget::Assignment(row) => row.mailbox.computer.id == machine,
                        AutomationTarget::Picker(drawn) => {
                            drawn.computer == machine
                                && inbox.apple_permission.as_ref() == Some(drawn)
                        }
                    }
                    && crate::dialog::details::mail_list_shown(
                        s,
                        *window,
                        &call.agent,
                        &press.opening,
                    )
            })
    })
}

#[cfg(test)]
#[test]
fn the_mail_page_is_offered_on_a_computer_whose_services_have_it() {
    // What the list held on the computer of the first joint trial, cut to the
    // operations about mail, with the two parts that say they deliver it.
    let mut catalog: CatalogList = serde_json::from_str(include_str!("live_catalog.json")).unwrap();
    let offers = Offers::from_catalog(&catalog);
    assert!(offers.offered());
    assert!(matches!(offers.registry_read, Offer::Ready));
    assert!(matches!(offers.registry_watch, Offer::Ready));
    assert!(matches!(offers.prepare, Offer::Ready));
    assert!(matches!(offers.commit, Offer::Ready));
    assert!(matches!(offers.result, Offer::Ready));
    assert!(matches!(offers.gmail.addresses, Offer::Ready));
    assert!(matches!(offers.gmail.state, Offer::Ready));
    assert!(matches!(offers.gmail.watch, Offer::Ready));
    assert!(matches!(offers.gmail.gap, Offer::Ready));
    assert!(matches!(offers.apple.addresses, Offer::Missing));
    // A Fonso would never hear of the mail while one of the two is older. And
    // with an older Gmail alone, the page would have no address to give.
    for part in ["basal", "prefrontal", "plexus"] {
        let row = |catalog: &CatalogList| {
            (catalog.modules.iter())
                .position(|row| row.module_id == part)
                .unwrap()
        };
        let at = row(&catalog);
        let says = catalog.modules[at].capabilities.take();
        assert!(!Offers::from_catalog(&catalog).offered(), "{part}");
        catalog.modules[at].capabilities = says;
        assert!(Offers::from_catalog(&catalog).offered());
    }
}

#[cfg(test)]
#[test]
fn mail_catalog_needs_both_registry_operations_and_a_source() {
    use serde_json::json;
    let catalog = |registry: Vec<&str>, source: Vec<&str>, ready: bool| {
        let roles = |operations: Vec<&str>| {
            let operations: Vec<_> = operations
                .into_iter()
                .map(|name| json!({"name": name, "kind": "query"}))
                .collect();
            json!([{"role": "management_surface", "config_schema": {"type": "object"},
                    "concurrency": "serial", "identity_scope": [], "observability": [],
                    "operations": operations}])
        };
        serde_json::from_value::<CatalogList>(
            json!({"op":"catalog.list", "generation":1, "modules":[
                {"module_id":"entorhinal", "state":"running", "roles":roles(registry), "control_ops":[], "ready":true},
                {"module_id":"cerebellum", "state":if ready { "running" } else { "restarting" }, "roles":roles(source), "control_ops":[], "ready":ready},
                {"module_id":"basal", "state":"running", "roles":[], "control_ops":[], "ready":true,
                 "capabilities":{"provides":["mail-delivery/v1"], "requires":[], "must_never_reach":[]}},
                {"module_id":"prefrontal", "state":"running", "roles":[], "control_ops":[], "ready":true,
                 "capabilities":{"provides":["mail-notices/v1"], "requires":[], "must_never_reach":[]}}
            ]}),
        )
        .unwrap()
    };
    let registry = vec![
        "mail.assignments_read",
        "mail.assignments_watch",
        "mail.prepare",
    ];
    let source = vec![
        "mail.source_addresses",
        "mail.source_state",
        "mail.source_state_watch",
    ];
    let ready = Offers::from_catalog(&catalog(registry.clone(), source.clone(), true));
    assert!(ready.offered());
    assert_eq!(watches::Watch::for_offers(ready).count(), 2);
    let restarting = Offers::from_catalog(&catalog(registry.clone(), source, false));
    assert!(restarting.offered());
    assert_eq!(watches::Watch::for_offers(restarting).count(), 1);
    assert!(matches!(restarting.apple.state, Offer::Stopped));
    assert!(matches!(restarting.gmail.state, Offer::Missing));
    let old = Offers::from_catalog(&catalog(registry, vec![], true));
    assert!(matches!(old.apple.state, Offer::Old));
    assert!(!old.offered());
    assert!(
        !Offers::from_catalog(&catalog(
            vec!["mail.assignments_read"],
            vec!["mail.source_addresses"],
            true
        ))
        .offered()
    );
}
