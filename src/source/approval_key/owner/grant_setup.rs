//! Registration steps started from a permission review. The registration
//! owner remembers which window and dialog started setup; the grant proof
//! says whether that exact review still permits the next step.

use alfonso_approval_key::KeyOrigin;
use alfonso_core::approval_registration::{
    Action, Failure, KeyAction, KeyFailure, KeyKind, Keys, LiveRoutes, LocalAction, MadeKey,
    PairingStamp,
};
use alfonso_core::clock::Zone;
use alfonso_core::grant_approval::{Current, SetupOffer};

use super::{App, ApprovalKeys, Chain, Owned, Surface, Ticket, WindowId, observer, shown};
use crate::shown::Shown;
use crate::source::Data;
use crate::source::approval_key::{Live, Planned, live_routes::Routes, store};
use crate::source::reach::WritePlace;

pub(super) struct Attempt {
    offer: SetupOffer,
    pairing: Option<PairingStamp>,
    zone: Zone,
    read_allowed: bool,
    /// Where the review's answer goes, and how many times the paired
    /// computer's link had been lost, when Set up was pressed: the route a
    /// read after the attempt must still be on.
    place: WritePlace,
    losses: u64,
    /// A status read went out to settle what the attempt left. Once one
    /// has, the review is owed no other ([`Reread`]).
    settle_read: bool,
    /// Started by an Allow that also answers the review
    /// ([`super::super::first_allow`]). What the review does later ends that
    /// answer alone, so the read that finishes this set-up always goes.
    first_allow: bool,
}

/// A paired setup a permission review started has ended without a status
/// read since its first step, and that step used up the review's proof of
/// what the paired computer holds: a cancelled or expired typed
/// confirmation, or a step that was refused or failed. The review offered
/// setup on that proof, and nothing will offer it again until a new read
/// answers. That review, and only while it still shows the same card over
/// the same route and pairing, may form one more visit to read once
/// ([`super::super::card_demand::Visits`]).
pub(in crate::source::approval_key) struct Reread {
    /// Numbers each one in the order the attempts ended, so a review takes
    /// each one once.
    pub(in crate::source::approval_key) number: u64,
    pub(in crate::source::approval_key) window: WindowId,
    /// The opening of the review that pressed Set up.
    pub(in crate::source::approval_key) serial: u64,
    pub(in crate::source::approval_key) id: String,
    pub(in crate::source::approval_key) place: WritePlace,
    pub(in crate::source::approval_key) pairing: PairingStamp,
    pub(in crate::source::approval_key) losses: u64,
}

/// The rereads owed, and the number of the last one.
#[derive(Default)]
pub(super) struct Rereads {
    owed: Vec<Reread>,
    numbered: u64,
}

pub(super) struct KeyReply {
    ticket: Ticket,
    made: Result<MadeKey, KeyFailure>,
    origin: Option<KeyOrigin>,
    found: Keys,
    password_only: Option<bool>,
}

fn current<'a>(
    data: &'a Data,
    routes: &'a dyn LiveRoutes,
    zone: &'a Zone,
    now: i64,
) -> Current<'a, Zone> {
    Current {
        approvals: &data.approvals,
        registration: &data.approval_keys.registration,
        routes,
        zone,
        now_ms: now,
    }
}

fn valid(data: &Data, routes: &dyn LiveRoutes, owned: &Owned, now: i64) -> bool {
    !owned.gone
        && owned.grant.as_ref().is_some_and(|grant| {
            grant
                .offer
                .still_current(&current(data, routes, &grant.zone, now))
        })
}

impl ApprovalKeys {
    fn grant_step(&self, ticket: &Ticket) -> Option<(&Chain, &Owned)> {
        self.owners
            .0
            .iter()
            .find(|(_, owned)| owned.ticket == *ticket && owned.grant.is_some())
    }

    pub(in crate::source::approval_key) fn expire_setup_challenges(
        &mut self,
        now: std::time::Instant,
    ) {
        let waiting = |keys: &Self| {
            keys.owners
                .0
                .iter()
                .filter(|(chain, owned)| {
                    owned.grant.is_some() && keys.attempt(chain) == Some(Some(owned.ticket.clone()))
                })
                .count()
        };
        let before = waiting(self);
        self.registration_changed(|rules| rules.expire_tokens(now));
        if waiting(self) != before {
            self.changed();
        }
    }

    /// The setup `chain` that `owned` held is over. If a permission review
    /// started it on a paired computer, the owning review is still there
    /// and no status read settled the attempt, owe that review one read
    /// ([`Reread`]). A review that went first (closed, or no longer
    /// showing the card) is owed nothing.
    pub(super) fn grant_setup_over(&mut self, chain: &Chain, owned: &Owned) {
        let (Chain::SetUp(_) | Chain::SetUpAgain(_), Surface::Grant { serial, id }) =
            (chain, &owned.seat.surface)
        else {
            return;
        };
        let Some(attempt) = owned.grant.as_ref().filter(|_| !owned.gone) else {
            return;
        };
        let Some(pairing) = attempt.pairing.clone().filter(|_| !attempt.settle_read) else {
            return;
        };
        let rereads = &mut self.owners.2;
        rereads.numbered += 1;
        rereads.owed.push(Reread {
            number: rereads.numbered,
            window: owned.seat.window,
            serial: *serial,
            id: id.clone(),
            place: attempt.place.clone(),
            pairing,
            losses: attempt.losses,
        });
    }

    /// The newest read owed to the review opened as `serial` on the card
    /// at `id`.
    pub(in crate::source::approval_key) fn owed_reread(
        &self,
        serial: u64,
        id: &str,
    ) -> Option<&Reread> {
        self.owners
            .2
            .owed
            .iter()
            .rev()
            .find(|owed| owed.serial == serial && owed.id == id)
    }

    /// Keeps only the reads owed to reviews `open` says are still open.
    pub(in crate::source::approval_key) fn keep_rereads(&mut self, open: impl Fn(&Reread) -> bool) {
        self.owners.2.owed.retain(open);
    }

    pub(in crate::source::approval_key) fn follow_grant_local_read(
        &mut self,
        ticket: &Ticket,
        next: &Option<LocalAction>,
    ) {
        if self.grant_step(ticket).is_some()
            && let Some(LocalAction::Status(read, _)) = next
        {
            self.continued_here(read);
        }
    }
}

pub(in crate::source::approval_key) fn retire_filing(
    owners: &mut super::Owners,
    id: &str,
    computer: Option<&str>,
) {
    for owned in owners.0.values_mut() {
        if matches!(&owned.seat.surface, Surface::Grant { id: filing, .. } if filing == id)
            && owned
                .grant
                .as_ref()
                .is_some_and(|grant| Some(grant.offer.computer()) == computer)
        {
            owned.gone = true;
        }
    }
}

pub(super) fn sweep(s: &mut App, chain: &Chain) {
    let data = &s.data;
    let Some(owned) = data
        .approval_keys
        .owners
        .0
        .get(chain)
        .filter(|owned| owned.grant.is_some())
    else {
        return;
    };
    let device = data.approval_keys.current_device();
    let valid = Shown::peek(&s.live).as_ref().is_some_and(|live| {
        let routes = Routes::for_data(&live.consumer, data, device.as_ref());
        valid(data, &routes, owned, s.app_clock_ms())
    });
    if !valid {
        if !owned.gone {
            s.data.approval_keys.depart(chain);
        }
        return;
    }
    let read_allowed = shown(s, &owned.seat, chain.row())
        && Shown::peek(&s.windows.get(owned.seat.window).menu).is_none();
    if let Some(grant) = s
        .data
        .approval_keys
        .owners
        .0
        .get_mut(chain)
        .and_then(|owned| owned.grant.as_mut())
    {
        grant.read_allowed = read_allowed;
    }
}

pub(in crate::source::approval_key) fn challenge(
    keys: &ApprovalKeys,
    current: &Current<'_, Zone>,
    window: WindowId,
    serial: u64,
    id: &str,
    place: &WritePlace,
) -> Option<super::super::grant::Setup> {
    use super::super::grant::{Setup, setup::Typed};
    let row = match place {
        WritePlace::Here => alfonso_core::panes::computers::LOCAL_ROW,
        WritePlace::Paired { fingerprint, .. } => fingerprint,
        WritePlace::Waiting(_) => return None,
    };
    let rules = &keys.registration;
    let surface = Surface::Grant {
        serial,
        id: id.into(),
    };
    Chain::of_row(row).iter().find_map(|chain| {
        let owner = keys.owner_of(chain)??;
        let owned = keys.owners.0.get(chain)?;
        if owned
            .grant
            .as_ref()
            .is_some_and(|grant| !grant.offer.still_current(current))
        {
            return None;
        }
        if let Some(other) = observer(Some(owner), window, &surface) {
            return Some(Setup::Observer(other));
        }
        let words = match chain {
            Chain::Here => rules.local_confirmation()?.1,
            Chain::SetUp(computer) => rules.confirmation_summary(computer)?,
            Chain::SetUpAgain(computer) => rules.setup_again_confirmation(computer)?.1,
        };
        Some(Setup::Typed(Typed {
            words: words.to_owned(),
            attempt: keys.attempt(chain)??,
        }))
    })
}

mod control;
pub(crate) use control::{GrantControl, capture_grant};

impl Live {
    /// Return ordinary work to its usual dispatcher; take responsibility for
    /// setup work whose owner is a permission review.
    pub(in crate::source::approval_key) fn guard_grant_work(
        &self,
        data: &mut Data,
        work: Planned,
        now: i64,
    ) -> Option<Planned> {
        let ticket = match &work {
            Planned::Run(action) => action.ticket(),
            Planned::Local(action) => super::super::here::ticket(action),
            _ => return Some(work),
        };
        let Some((_, owned)) = data.approval_keys.grant_step(ticket) else {
            return Some(work);
        };
        let grant = owned.grant.as_ref().unwrap();
        let device = data.approval_keys.current_device();
        let routes = self.routes(
            &data.sign_ins_transport_epoch,
            Shown::peek(&data.computers),
            Shown::peek(&data.computer_bindings),
            device.as_ref(),
        );
        let reading = matches!(
            work,
            Planned::Local(LocalAction::Status(..)) | Planned::Run(Action::ReadStatus(..))
        );
        let current = valid(data, &routes, owned, now);
        if grant.first_allow && reading && (!current || !grant.read_allowed) {
            return Some(work);
        }
        if current
            && reading
            && (!grant.read_allowed || data.approval_keys.background_read_out(ticket.computer()))
        {
            data.approval_keys.planned.push(work);
            return None;
        }
        if !current {
            stop_unsent(&mut data.approval_keys, work);
            return None;
        }
        match work {
            Planned::Run(Action::Key(ticket, kind, KeyAction::MakeIfAbsent)) => {
                self.run_grant_key(data, ticket, kind, false)
            }
            Planned::Local(LocalAction::Key(ticket, KeyAction::MakeIfAbsent)) => {
                self.run_grant_key(data, ticket, KeyKind::Approval, true)
            }
            work @ (Planned::Run(Action::Key(..)) | Planned::Local(LocalAction::Key(..))) => {
                stop_unsent(&mut data.approval_keys, work)
            }
            Planned::Local(LocalAction::Status(ticket, plan)) => {
                let keys = &mut data.approval_keys;
                if let Some(route) = keys.registration_changed(|rules| {
                    rules.bind_local_status_after_setup(&ticket, &routes)
                }) {
                    keys.local_card_read = Some(ticket.clone());
                    self.run_local_on(route, LocalAction::Status(ticket, plan));
                } else {
                    stop_unsent(keys, Planned::Local(LocalAction::Status(ticket, plan)));
                }
            }
            Planned::Run(Action::ReadStatus(ticket, plan)) => {
                let pairing = grant.pairing.clone();
                let keys = &mut data.approval_keys;
                if let Some((route, device)) = pairing.zip(device).and_then(|(pairing, device)| {
                    keys.registration_changed(|rules| {
                        rules.bind_paired_status_after_setup(&ticket, &pairing, &routes)
                    })
                    .map(|route| (route, device))
                }) {
                    keys.paired_read_issued(&route, &ticket, device);
                    if let Some(owned) = keys
                        .owners
                        .0
                        .values_mut()
                        .find(|owned| owned.ticket == ticket)
                        && let Some(attempt) = owned.grant.as_mut()
                    {
                        attempt.settle_read = true;
                    }
                    self.send_paired_read(data, ticket, plan);
                } else {
                    stop_unsent(keys, Planned::Run(Action::ReadStatus(ticket, plan)));
                }
            }
            _ => return Some(work),
        }
        None
    }

    fn run_grant_key(&self, data: &mut Data, ticket: Ticket, kind: KeyKind, local: bool) {
        let keys = &data.approval_keys;
        let (store, opener, changes) = (
            keys.store.clone(),
            keys.opener.clone(),
            keys.changes.clone(),
        );
        let out = self.out.clone();
        let consumer = self.consumer.clone();
        self.runtime.spawn_blocking(move || {
            let _turn = changes.take();
            let begun = ticket.clone();
            let (answer, answered) = std::sync::mpsc::sync_channel(1);
            out.change_at(move |data, now| {
                let begin = begin_key(data, &consumer, &begun, now, kind, local);
                let _ = answer.send(begin);
            });
            if !answered.recv().unwrap_or(false) {
                return;
            }
            let (made, origin) = match kind {
                KeyKind::Approval => match store::make_grant_approval(&store, &opener) {
                    Ok((key, origin)) => (Ok(MadeKey::Approval(key)), Some(origin)),
                    Err(error) => (Err(error), None),
                },
                KeyKind::Deposit => (
                    store::make(&store, &opener, kind, KeyAction::MakeIfAbsent),
                    None,
                ),
            };
            let (found, password_only) = store::look(&store, &opener);
            out.change(move |data| {
                data.approval_keys.owners.1.push(KeyReply {
                    ticket,
                    made,
                    origin,
                    found,
                    password_only,
                });
            });
        });
    }

    /// Once the current connections are known, record what the store holds
    /// before letting a key creation result plan the next registration step.
    pub(in crate::source::approval_key) fn settle_grant_keys(&self, data: &mut Data, now: i64) {
        for reply in std::mem::take(&mut data.approval_keys.owners.1) {
            let KeyReply {
                ticket,
                made,
                origin,
                found,
                password_only,
            } = reply;
            data.approval_keys.looked_at(found, password_only);
            let keys = &data.approval_keys;
            let Some((chain, owned)) = keys.grant_step(&ticket) else {
                continue;
            };
            let grant = owned.grant.as_ref().unwrap();
            let mut proof = grant.offer.clone();
            let device = keys.current_device();
            let routes = Routes::for_data(&self.consumer, data, device.as_ref());
            let current = current(data, &routes, &grant.zone, now);
            let continued = !owned.gone
                && match &made {
                    Ok(MadeKey::Approval(key)) => {
                        origin == Some(KeyOrigin::Created)
                            && proof.key_created(&current, &ticket, key)
                    }
                    Ok(MadeKey::Deposit(_)) => proof.still_current(&current),
                    Err(_) => false,
                };
            let chain = chain.clone();
            let keys = &mut data.approval_keys;
            let made = if continued {
                made
            } else {
                made.and(Err(KeyFailure::Backend))
            };
            if continued {
                keys.owners
                    .0
                    .get_mut(&chain)
                    .unwrap()
                    .grant
                    .as_mut()
                    .unwrap()
                    .offer = proof;
            }
            finish_key(keys, &ticket, chain == Chain::Here, made);
        }
    }
}

fn begin_key(
    data: &mut Data,
    consumer: &crate::source::connection::Slot,
    ticket: &Ticket,
    now: i64,
    kind: KeyKind,
    local: bool,
) -> bool {
    let keys = &data.approval_keys;
    let Some((chain, owned)) = keys.grant_step(ticket) else {
        return false;
    };
    let grant = owned.grant.as_ref().unwrap();
    let mut proof = grant.offer.clone();
    let device = keys.current_device();
    let routes = Routes::for_data(consumer, data, device.as_ref());
    let current = current(data, &routes, &grant.zone, now);
    let begin = !owned.gone
        && match kind {
            KeyKind::Approval => proof.track_key_creation(&current, ticket),
            KeyKind::Deposit => proof.still_current(&current),
        };
    let chain = chain.clone();
    let keys = &mut data.approval_keys;
    if !begin {
        finish_key(keys, ticket, local, Err(KeyFailure::Backend));
        return false;
    }
    keys.owners
        .0
        .get_mut(&chain)
        .unwrap()
        .grant
        .as_mut()
        .unwrap()
        .offer = proof;
    let paired = data.links.paired_computers();
    keys.registration_changed(|rules| {
        if local {
            rules.begin_local_key(ticket, paired.iter().map(String::as_str))
        } else {
            rules.begin_key(ticket, paired.iter().map(String::as_str))
        }
    })
}

fn finish_key(
    keys: &mut ApprovalKeys,
    ticket: &Ticket,
    local: bool,
    made: Result<MadeKey, KeyFailure>,
) {
    if local {
        let next = keys.registration_changed(|rules| rules.local_key_finished(ticket, made));
        keys.plan_local(next);
    } else {
        let next = keys.registration_changed(|rules| rules.key_finished(ticket, made));
        keys.settled(next);
    }
}

fn stop_unsent(keys: &mut ApprovalKeys, work: Planned) {
    match work {
        Planned::Run(Action::Confirm(ticket, _)) => {
            keys.registration_changed(|rules| {
                rules.confirm_finished(
                    &ticket,
                    Err(Failure::Unreachable),
                    std::time::Instant::now(),
                )
            });
        }
        Planned::Run(Action::RegisterWithVault(ticket, _)) => {
            keys.registration_changed(|rules| {
                if let Some(read) = rules.vault_finished(&ticket, Err(Failure::Unreachable)) {
                    rules.cancel(read.ticket());
                }
            });
        }
        Planned::Run(action) => {
            let ticket = action.ticket();
            keys.registration_changed(|rules| rules.cancel(ticket));
        }
        Planned::Local(LocalAction::Key(ticket, _)) => {
            keys.registration_changed(|rules| {
                rules.local_key_finished(&ticket, Err(KeyFailure::Backend))
            });
        }
        Planned::Local(LocalAction::Register(ticket, _)) => {
            keys.registration_changed(|rules| {
                rules.local_register_finished(
                    &ticket,
                    Err(Failure::Unreachable),
                    std::time::Instant::now(),
                )
            });
        }
        Planned::Local(LocalAction::Status(ticket, _)) => {
            keys.registration_changed(|rules| {
                rules.local_status_finished(&ticket, Err(Failure::Unreachable))
            });
        }
        _ => {}
    }
    keys.changed();
}
