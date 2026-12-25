//! A fleet card's signed Allow on a paired computer's list, as far as the
//! connection and the key store go: the link its answer may go over
//! ([`live_route`]), what this computer knows of that computer's readiness
//! to take this computer's approval key for it ([`ApprovalKeys::fleet_state`],
//! from the status reads `fleet_ready` asks for), this computer's check of
//! the person and its signature, run off the window's thread, and the one
//! signed answer handed to that link. Core's `fleet_secret_card::paired`
//! decides each step and the ask dialog runs them; nothing here sends
//! anything again by itself.
//!
//! No vault is asked anything on either computer: the answer goes to
//! Approvals on the computer whose list holds the card, signed here.

use std::collections::BTreeMap;
use std::sync::Arc;

use alfonso_core::approval_registration::{ApprovalKey, LiveRoute, RouteGeneration, Slot, Ticket};
#[cfg(test)]
use alfonso_core::fleet_secret_card::paired::Readiness;
use alfonso_core::fleet_secret_card::paired::{
    AttemptKey, Sent, Served, SignError, SigningJob, ready,
};
use alfonso_core::wire::conn::{CancelWrite, Conn};
use alfonso_core::wire::paired_approval::registration::StatusObservation;
use alfonso_core::wire::{Op, call_options};
use subc_client_rs::CallError;

use super::{ApprovalKeys, store};
use crate::source::{Data, Live, PairedFleetReply, VaultReply};
use crate::state::WindowId;

/// What the approval owner holds for paired fleet Allows.
#[derive(Default)]
pub(crate) struct FleetAllows {
    /// Raised each time a fact a paired fleet Allow's review reads from
    /// here changes: this computer's own description, the key store's
    /// approval key, a paired computer's answer to a status read, or a call
    /// planned for that computer since. A review drawn before never stands
    /// for one drawn after, even when the earlier value returns.
    inputs: u64,
    /// The approval key slot as the key store showed it when last looked
    /// at; none before it was.
    key: Option<Slot<ApprovalKey>>,
    /// The status read out to each paired computer, by its fingerprint, as
    /// it was sent: its number and link.
    out: BTreeMap<String, ready::Read>,
    /// The registration rules' own status read out to each paired computer,
    /// as after a set-up: its ticket, the number it was given among the
    /// reads and how many calls the rules had planned there when it went.
    rules_out: BTreeMap<String, (Ticket, u64, u64)>,
    /// What each paired computer last answered to a status read, with how
    /// many calls the registration rules had planned for it when that read
    /// was sent: a call planned since may have changed what it holds.
    answered: BTreeMap<String, (ready::Status, u64)>,
    /// Each fleet card a review shows waiting on readiness, by its id, as
    /// its list's watch delivery served it, with the last status read sent
    /// before it was first shown.
    demands: BTreeMap<String, ready::Demand>,
    /// The readiness a test supplies for served cards in place of status
    /// reads: once a test supplies any, this window asks no paired
    /// computer about fleet cards and takes only what was supplied.
    #[cfg(test)]
    readiness: Option<Vec<Readiness>>,
    /// What a test's paired computer answers a signed Allow with, made from
    /// what was sent: it stands in for the link's own reply when the link
    /// gave one, so a test can answer with the very envelope and signature
    /// that went.
    #[cfg(test)]
    answer: Option<TestAnswer>,
}

/// See [`FleetAllows::answer`].
#[cfg(test)]
type TestAnswer = Arc<dyn Fn(&serde_json::Value) -> Vec<u8> + Send + Sync>;

impl FleetAllows {
    /// Whether a test supplies readiness in place of status reads.
    #[cfg(test)]
    pub(super) fn supplied(&self) -> bool {
        self.readiness.is_some()
    }

    #[cfg(not(test))]
    pub(super) fn supplied(&self) -> bool {
        false
    }
}

impl ApprovalKeys {
    /// How often the facts a paired fleet Allow's review reads from here
    /// changed ([`FleetAllows::inputs`]). Read by a draw, so the draw is
    /// built again when they change.
    pub(crate) fn fleet_inputs(&self) -> u64 {
        let _ = self.seen();
        self.fleet.inputs
    }

    /// A fact a paired fleet Allow's review reads from here changed: every
    /// screen that draws from here is built again, so a drawn review never
    /// outlives it.
    pub(super) fn fleet_inputs_changed(&mut self) {
        self.fleet.inputs += 1;
        self.changed();
    }

    /// Where this desktop stands with the paired computer that served fleet
    /// card `id` as `served`, filed at `created_at_ms`, while a review shows
    /// the card with every check of its signed Allow passed but this one:
    /// what that computer answered to a status read sent after the card was
    /// first shown, over the link that served it, for this desktop's
    /// pairing there and the approval key the key store holds. An answer
    /// that a call planned since may have changed counts for nothing but
    /// the setup step it led to, which stays while that setup runs.
    pub(crate) fn fleet_state(
        &self,
        id: &str,
        served: &Served,
        created_at_ms: i64,
    ) -> ready::State {
        #[cfg(test)]
        if let Some(supplied) = &self.fleet.readiness {
            return supplied
                .iter()
                .find(|ready| ready.serves(served))
                .cloned()
                .map_or(ready::State::Unread, |ready| {
                    ready::State::Ready(Box::new(ready))
                });
        }
        let Some(demand) = self
            .fleet
            .demands
            .get(id)
            .filter(|demand| demand.served() == served)
        else {
            return ready::State::Unread;
        };
        let computer = served.computer();
        let answered = self.fleet.answered.get(computer);
        let current = answered.is_some_and(|(_, writes)| self.writes_now(computer) == *writes);
        let state = ready::state(
            demand,
            answered.map(|(status, _)| status),
            self.registration.pairing_identity(computer).as_ref(),
            self.fleet.key.as_ref(),
            created_at_ms,
        );
        match state {
            ready::State::SetUp => ready::State::SetUp,
            _ if !current => ready::State::Unread,
            state => state,
        }
    }

    /// How many calls the registration rules have planned for `computer`.
    fn writes_now(&self, computer: &str) -> u64 {
        self.computers.get(computer).map_or(0, |held| held.writes)
    }

    /// Whether a status read sent after fleet card `id`, as `served`, was
    /// first shown, over the link that served it, is out now or answered
    /// with no call planned for that computer since.
    pub(super) fn fleet_covered(&self, id: &str, served: &Served) -> bool {
        let Some(demand) = self
            .fleet
            .demands
            .get(id)
            .filter(|demand| demand.served() == served)
        else {
            return false;
        };
        let computer = served.computer();
        let reading = self
            .computers
            .get(computer)
            .and_then(|held| held.reading.as_ref());
        let out = reading
            .zip(self.fleet.out.get(computer))
            .is_some_and(|(reading, read)| {
                reading.number == read.number() && demand.answered_by(read)
            });
        let answered = self
            .fleet
            .answered
            .get(computer)
            .is_some_and(|(status, writes)| {
                *writes == self.writes_now(computer) && demand.answered_by(status.read())
            });
        out || answered
    }

    /// Notes each fleet card in `shown` (by id, as served) that a review
    /// shows for the first time as served so: only a status read sent from
    /// now on answers for it. Forgets each card `served` no longer finds
    /// served as it was noted.
    pub(super) fn fleet_shown(
        &mut self,
        shown: &[(String, Served)],
        served: impl Fn(&str) -> Option<Served>,
    ) {
        self.fleet
            .demands
            .retain(|id, demand| served(id).as_ref() == Some(demand.served()));
        let after = self.reads;
        for (id, served) in shown {
            if self
                .fleet
                .demands
                .get(id)
                .is_none_or(|demand| demand.served() != served)
            {
                self.fleet
                    .demands
                    .insert(id.clone(), ready::Demand::new(served.clone(), after));
            }
        }
    }

    /// Background status read `read` went to `computer` over `conn`, the
    /// link its binding numbered `number` holds.
    pub(super) fn fleet_read_sent(&mut self, computer: &str, read: u64, number: u64, conn: &Conn) {
        match LiveRoute::paired(number, conn.clone()) {
            Some(live) => {
                self.fleet
                    .out
                    .insert(computer.to_owned(), ready::Read::sent(read, &live));
            }
            None => {
                self.fleet.out.remove(computer);
            }
        }
    }

    /// The registration rules' own status read `ticket` went out over
    /// `conn`. A set-up ends with one, sent after its last change there, so
    /// it answers for every card shown before it and none of them asks for
    /// another.
    pub(super) fn fleet_rules_read_sent(&mut self, ticket: &Ticket, conn: &Conn) {
        let Some(number) = ticket.link() else {
            return;
        };
        let computer = ticket.computer();
        self.reads += 1;
        let read = self.reads;
        self.fleet_read_sent(computer, read, number, conn);
        let writes = self.writes_now(computer);
        self.fleet
            .rules_out
            .insert(computer.to_owned(), (ticket.clone(), read, writes));
    }

    /// The rules' own status read `ticket` said `observation`, or failed
    /// (none). It counts for the fleet cards only while the rules still
    /// wait for it and have planned nothing there since. A failed one
    /// doesn't: the rules make it once, and a card's own read is tried
    /// again after a pause.
    pub(super) fn fleet_rules_read_answered(
        &mut self,
        ticket: &Ticket,
        observation: Option<&StatusObservation>,
    ) {
        let computer = ticket.computer();
        if self
            .fleet
            .rules_out
            .get(computer)
            .is_none_or(|(out, ..)| out != ticket)
        {
            return;
        }
        let Some((_, read, writes)) = self.fleet.rules_out.remove(computer) else {
            return;
        };
        match observation
            .filter(|_| self.registration.is_out(ticket) && self.writes_now(computer) == writes)
        {
            Some(observation) => {
                self.fleet_status_answered(computer, read, writes, Some(observation.clone()));
            }
            None => self.fleet_read_set_aside(computer, read),
        }
    }

    /// What `computer` answered to status read `read`, sent with `writes`
    /// calls planned for it: kept for its fleet cards when it is the read
    /// noted as out there. Takes the note either way.
    pub(super) fn fleet_status_answered(
        &mut self,
        computer: &str,
        read: u64,
        writes: u64,
        observation: Option<StatusObservation>,
    ) {
        let Some(sent) = self
            .fleet
            .out
            .remove(computer)
            .filter(|sent| sent.number() == read)
        else {
            return;
        };
        let status = ready::Status::answered(sent, observation);
        // A review drawn before stands no more once the answer it rests on
        // changes; the same answer again, as from a read tried again after
        // a failure, changes nothing drawn. A call planned since the last
        // answer has already set every earlier review aside
        // ([`Self::fleet_call_planned`]).
        let changed = self
            .fleet
            .answered
            .get(computer)
            .is_none_or(|(held, _)| !held.says_the_same(&status));
        self.fleet
            .answered
            .insert(computer.to_owned(), (status, writes));
        if changed {
            self.fleet_inputs_changed();
        }
    }

    /// A background status read of `computer` was set aside unanswered.
    pub(super) fn fleet_read_set_aside(&mut self, computer: &str, read: u64) {
        if self
            .fleet
            .out
            .get(computer)
            .is_some_and(|sent| sent.number() == read)
        {
            self.fleet.out.remove(computer);
        }
    }

    /// A call was planned for `computer`: what it answered before may no
    /// longer stand, so a review drawn on it doesn't either.
    pub(super) fn fleet_call_planned(&mut self, computer: &str) {
        if self.fleet.answered.contains_key(computer) {
            self.fleet_inputs_changed();
        }
    }

    /// `computer` is no longer paired here: nothing it answered stands.
    pub(super) fn fleet_unpaired(&mut self, computer: &str) {
        self.fleet.out.remove(computer);
        self.fleet.rules_out.remove(computer);
        self.fleet.answered.remove(computer);
    }

    /// The key store was looked at and showed `approval` in the approval
    /// key's slot.
    pub(super) fn fleet_key_looked_at(&mut self, approval: &Slot<ApprovalKey>) {
        if self.fleet.key.as_ref() != Some(approval) {
            self.fleet.key = Some(approval.clone());
            self.fleet_inputs_changed();
        }
    }
}

/// The link `computer`'s binding holds now, under that binding's number,
/// while this desktop's account key is known: the only link a paired fleet
/// card's signed answer may go over, and only while it is the very link
/// the card was served over.
pub(crate) fn live_route(data: &Data, computer: &str) -> Option<LiveRoute> {
    data.approval_keys.current_device()?;
    let binding = data.computer_bindings.get(computer)?;
    let conn = crate::source::computer_lists::paired_conn(data, binding)?;
    LiveRoute::paired(binding.number, conn)
}

/// This computer's check of the person for an Allow of `title`, a card on
/// `computer`'s list, in the words its paired approvals already use, and
/// the key store's signature after it. None where the check can't be made.
pub(crate) fn signer(data: &Data, computer: &str, title: &str) -> Option<store::Signer> {
    let name = data.approval_computer_name(computer);
    let keys = &data.approval_keys;
    store::Signer::new(
        keys.store.clone(),
        keys.opener.clone(),
        keys.system,
        keys.daemon.clone(),
        alfonso_core::wire::app_confirm::approve_for_computer(&name, title),
        Some((&name, title)),
    )
}

impl Live {
    /// Runs this computer's check of the person, and then the signature,
    /// for the Allow `key` that window `window` issued, off the window's
    /// thread. The signature, or why none came, lands for the ask dialog,
    /// which alone decides whether anything goes.
    pub(crate) fn sign_paired_fleet(
        &self,
        signer: store::Signer,
        job: SigningJob,
        key: AttemptKey,
        window: WindowId,
    ) {
        let out = self.out.clone();
        self.runtime.spawn_blocking(move || {
            let signature: Result<Vec<u8>, SignError> = job.run(&signer);
            out.change(move |data| {
                data.vault_replies
                    .push(VaultReply::PairedFleet(PairedFleetReply::Signed {
                        key,
                        window,
                        signature,
                    }))
            });
        });
    }

    /// Hands the one signed answer of the Allow `handed` names, `op` with
    /// `params`, to the link `live` holds, as one change, once. That link
    /// must still be the one `live.computer()`'s binding holds; a link that
    /// replaced it, even under the same number, takes nothing, and the
    /// link's replacement stops the write before it leaves. The raw result
    /// lands for the ask dialog, marked in the order the paired watches'
    /// deliveries are, as it arrives, before it is handed to the window.
    /// False when nothing was handed on.
    pub(crate) fn send_paired_fleet_allow(
        &self,
        data: &mut Data,
        live: &LiveRoute,
        op: Op,
        params: serde_json::Value,
        handed: Handed,
    ) -> bool {
        let RouteGeneration::Paired(number) = live.generation() else {
            return false;
        };
        let cancel = Arc::<CancelWrite>::default();
        let Some(write) = self.write_to_computer(data, live.computer(), number, &cancel) else {
            return false;
        };
        if !live.matches_conn(write.conn()) {
            cancel.cancel();
            return false;
        }
        let out = self.out.clone();
        let order = self.received.clone();
        #[cfg(test)]
        let made = data.approval_keys.fleet.answer.clone();
        self.runtime.spawn(async move {
            let reply: Result<Vec<u8>, CallError> = write.call(op, &params, call_options()).await;
            #[cfg(test)]
            let reply = match &made {
                Some(made) => reply.map(|_| made(&params)),
                None => reply,
            };
            let received = order.reply();
            out.change(move |data| {
                data.vault_replies
                    .push(VaultReply::PairedFleet(PairedFleetReply::Answered {
                        sent: handed.sent,
                        window: handed.window,
                        opening: handed.opening,
                        received,
                        reply,
                    }))
            });
        });
        true
    }
}

/// The Allow whose signed answer is handed on: what a record of it must
/// show, and the window and dialog opening whose press it was, so what
/// comes back speaks only to that opening.
pub(crate) struct Handed {
    pub(crate) sent: Box<Sent>,
    pub(crate) window: WindowId,
    pub(crate) opening: u64,
}

/// Stand-ins for a window test that supplies a paired computer's readiness
/// itself, in place of the status reads that give it.
#[cfg(test)]
impl ApprovalKeys {
    /// Makes this desktop's keys in a fresh store in memory, takes this
    /// desktop's test account key as the account's, and records `computer`
    /// as paired under `pairing_id`, with nothing registered or read. From
    /// then on readiness is only what the test supplies
    /// ([`Self::test_fleet_ready`]): no status read is asked for a card.
    pub(crate) fn test_fleet_keys(&mut self, computer: &str, pairing_id: &str) {
        use alfonso_approval_key::{GuardKind, KeyForm, memory::MemoryStore};
        let memory = MemoryStore::default();
        let opened = memory.open(KeyForm::P256, GuardKind::BiometryOrPassword);
        opened.make_approval_if_absent(&store::slot()).unwrap();
        opened.make_deposit_if_absent(&store::slot()).unwrap();
        self.store = store::Store::default();
        self.opener = store::Opener::Memory(memory, KeyForm::P256, GuardKind::BiometryOrPassword);
        let (found, password_only) = store::look(&self.store, &self.opener);
        self.looked = true;
        self.looked_at(found, password_only);
        self.device_key = Some(super::TEST_DEVICE_KEY);
        self.device_for_test = Some(super::TEST_DEVICE_KEY);
        self.test_pair(computer, pairing_id);
        self.fleet.readiness.get_or_insert_with(Vec::new);
    }

    /// Supplies `ready` as the only readiness known, or none, in place of
    /// what status reads would say.
    pub(crate) fn test_fleet_ready(&mut self, ready: Option<Readiness>) {
        self.fleet.readiness = Some(ready.into_iter().collect());
        self.fleet_inputs_changed();
    }

    /// Has the paired computer answer every signed Allow with what `made`
    /// makes of the answer sent, in place of its own reply, once it gave
    /// one.
    pub(crate) fn test_fleet_answer(
        &mut self,
        made: impl Fn(&serde_json::Value) -> Vec<u8> + Send + Sync + 'static,
    ) {
        self.fleet.answer = Some(Arc::new(made));
    }

    /// The readiness of `computer` for the card `served` captured: this
    /// desktop's pairing there, its approval key in the key store in
    /// memory, registered under that pairing, eligible since `since_ms`.
    pub(crate) fn test_fleet_readiness(
        &self,
        served: &Served,
        computer: &str,
        since_ms: u64,
    ) -> Readiness {
        use alfonso_core::wire::paired_approval::PairingFacts;
        use alfonso_core::wire::paired_approval::registration::RegisteredFacts;
        let pairing = self
            .registration
            .pairing_identity(computer)
            .expect("paired with the card's computer");
        let (keys, _) = store::look(&self.store, &self.opener);
        let Slot::Found(key) = keys.approval else {
            panic!("an approval key in the store");
        };
        let registration = RegisteredFacts {
            pairing: PairingFacts {
                computer: pairing.remote_static_key().into(),
                device_fingerprint: pairing.device_fingerprint().into(),
                pairing_id: pairing.pairing_id().into(),
            },
            approval_key_fingerprint: hex::encode(key.fingerprint()),
        };
        Readiness::for_tests(served, pairing, key, registration, since_ms)
    }
}
