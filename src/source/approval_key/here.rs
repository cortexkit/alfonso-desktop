//! This computer's own registration of the desktop's approval key with its
//! Connected Devices: the status reads, registration and removal the rules
//! plan for it ([`LocalAction`]). They go only over this computer's own
//! connection ([`Live::here_conn`]), never over a pairing or any other
//! connection, and only while that connection is still the one the rules were
//! told of: its epoch is checked before a call goes out and again when its
//! answer comes back. An answer from an earlier connection settles nothing.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, Instant};

use alfonso_core::approval_registration::{
    Failure, KeyKind, LiveRoute, LocalAction, LocalState, LocalTarget, RouteGeneration, Ticket,
};
use alfonso_core::log_line;
use alfonso_core::panes::approval_key::System;
use alfonso_core::wire::conn::Conn;
use alfonso_core::wire::paired_approval::local::{
    LocalPlan, LocalStatus, decode_local_register, decode_local_remove, decode_local_status,
};
use alfonso_core::wire::paired_approval::registration::ConfirmRefusal;
use alfonso_core::wire::paired_approval::vault_kept::read_key;
use alfonso_core::wire::{maybe_sent, withheld};
use subc_client_rs::CallError;

use super::{ApprovalKeys, Data, Live, Planned, Registration, ask_window, key_in_turn};

/// The pauses before this computer's own status is read again after a read
/// that failed, the last one for every read after it.
const AGAIN: [Duration; 4] = [
    Duration::from_secs(2),
    Duration::from_secs(5),
    Duration::from_secs(15),
    Duration::from_secs(60),
];

/// A call's answer as the connection gives it.
pub(crate) type Reply = Result<Vec<u8>, CallError>;
pub(crate) type Call<'a> = Pin<Box<dyn Future<Output = Reply> + Send + 'a>>;

/// This computer's own connection, as the local work goes over it. A test
/// stands a recording one in, since no daemon connection can be made there.
pub(crate) trait HereLink: Send + Sync {
    /// The epoch of the connection now. Each reconnection gives a new one.
    fn epoch(&self) -> u64;
    /// Sends `plan` once, unless the connection is no longer at `epoch`.
    fn call(&self, step: Step, plan: LocalPlan, epoch: u64) -> Call<'_>;
}

/// Which local call a plan is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    Status,
    Register,
    Remove,
    /// Telling this computer's vault about the key, or that it is gone.
    Vault,
    /// Reading the registration within a Set up again.
    Look,
    /// Asking the vault which key it keeps for this computer.
    VaultStatus,
    /// Having the vault make its key and register it.
    VaultCreate,
    /// Having the vault remove its key.
    VaultDelete,
    /// Having the vault ask the person and sign one answer.
    VaultSign,
    /// Any call about the second key, which asks nobody.
    SecondKey,
}

/// The connection to this computer's own Connected Devices and its epoch,
/// as the poll found them.
#[derive(Clone)]
pub(crate) struct Here {
    link: Arc<dyn HereLink>,
    pub(crate) epoch: u64,
}

impl Here {
    pub(super) fn link(&self) -> Arc<dyn HereLink> {
        self.link.clone()
    }
}

/// Subconscious's connection on this computer, as `Live::here_conn` gives it.
struct ThisComputer {
    conn: Conn,
    consumer: Arc<subc_client_rs::SubcConsumer>,
}

impl HereLink for ThisComputer {
    fn epoch(&self) -> u64 {
        self.consumer.current_epoch()
    }

    fn call(&self, _: Step, plan: LocalPlan, epoch: u64) -> Call<'_> {
        Box::pin(async move {
            let (op, params) = plan
                .for_connection(&self.conn)
                .map(|(op, params)| (op, params.clone()))
                .map_err(|_| not_sent())?;
            if self.epoch() != epoch {
                return Err(not_sent());
            }
            self.conn.call(op, &params, plan.options()).await
        })
    }
}

/// Nothing went out: the connection changed before the call could go.
fn not_sent() -> CallError {
    withheld("this computer’s connection changed")
}

impl Live {
    /// Shared settings require the reported epoch as well as the consumer's epoch.
    pub(in crate::source) fn shared_consumer(
        &self,
        data: &Data,
    ) -> Option<(u64, Arc<subc_client_rs::SubcConsumer>)> {
        let here = self.here_route(data)?;
        if !is_reported_epoch(here.epoch, data.sign_ins_transport_epoch) {
            return None;
        }
        let Conn::Here(consumer) = self.here_conn()? else {
            return None;
        };
        (consumer.current_epoch() == here.epoch).then_some((here.epoch, consumer))
    }

    /// This computer's own connection, while the connection callback agrees
    /// that its epoch is the current one; none while it has dropped, or
    /// before Subconscious answered. There is no other connection to fall
    /// back on.
    pub(super) fn here_route(&self, data: &Data) -> Option<Here> {
        #[cfg(test)]
        let link = data.approval_keys.here_for_test.clone();
        #[cfg(not(test))]
        let link = None;
        let link = link.or_else(|| match self.here_conn()? {
            Conn::Here(consumer) => Some(Arc::new(ThisComputer {
                conn: Conn::Here(consumer.clone()),
                consumer,
            }) as Arc<dyn HereLink>),
            Conn::Paired { .. } => None,
        })?;
        let epoch = link.epoch();
        let reported = data.sign_ins_transport_epoch;
        (reported.is_none() || reported == Some(epoch)).then_some(Here { link, epoch })
    }

    /// The way to this computer's vault for one signature, over the connection
    /// as it is now and no later one.
    pub(super) fn vault_link(&self, data: &Data) -> Option<super::store::VaultLink> {
        let here = self.here_route(data)?;
        Some(super::store::VaultLink {
            runtime: self.runtime.handle().clone(),
            link: here.link,
            epoch: here.epoch,
        })
    }

    /// Runs one local step the rules planned, over `here` only, and only
    /// while it is still the connection the rules were told of and the step
    /// is still theirs to run. A registration waiting in the queue is checked
    /// once more as it goes out; a stale one ends as not sent.
    pub(super) fn run_local(&self, data: &mut Data, action: LocalAction, here: Option<&Here>) {
        let Some(here) = here.filter(|here| {
            data.approval_keys
                .local_current(ticket(&action), here.epoch)
        }) else {
            // The rules forgot this step with the connection it was for.
            return;
        };
        let (step, ticket, plan) = match action {
            LocalAction::Key(ticket, step) => return self.local_key(data, ticket, step),
            LocalAction::Status(ticket, plan) => (Step::Status, ticket, plan),
            LocalAction::Register(ticket, plan) => {
                let keys = &mut data.approval_keys;
                // A registration goes only while the check of the person has
                // stayed available since the press, and the surface that
                // pressed is still there to finish what it leads to.
                if !keys.registration.local_register_current(&ticket) || keys.orphaned(&ticket) {
                    let next = keys.registration_changed(|rules| {
                        rules.local_register_finished(
                            &ticket,
                            Err(Failure::Unreachable),
                            Instant::now(),
                        )
                    });
                    return keys.plan_local(next);
                }
                (Step::Register, ticket, plan)
            }
            LocalAction::Remove(ticket, plan) => (Step::Remove, ticket, plan),
            LocalAction::Look(ticket, plan) => (Step::Look, ticket, plan),
            LocalAction::VaultStatus(ticket, plan) => (Step::VaultStatus, ticket, plan),
            LocalAction::VaultCreate(ticket, plan) => (Step::VaultCreate, ticket, plan),
            LocalAction::VaultDelete(ticket, plan) => (Step::VaultDelete, ticket, plan),
        };
        let (link, epoch, out) = (here.link.clone(), here.epoch, self.out.clone());
        self.runtime.spawn(async move {
            let reply = link.call(step, plan, epoch).await;
            // An answer over a connection that has since been replaced
            // describes the old one.
            if link.epoch() != epoch {
                return;
            }
            out.change(move |data| {
                let reported = data.sign_ins_transport_epoch;
                if reported.is_none_or(|reported| reported == epoch) {
                    data.approval_keys
                        .local_answered(&ticket, step, reply, epoch);
                }
            });
        });
    }

    /// Sends a status read the rules bound to this computer's consumer over
    /// that consumer only, holding it for the call and checking its epoch
    /// just before the call goes. The answer is only kept for the poll,
    /// which settles it against the connection as it is then.
    pub(super) fn run_local_on(&self, route: LiveRoute, action: LocalAction) {
        // The rules bind only status reads to a consumer.
        let LocalAction::Status(ticket, plan) = action else {
            return;
        };
        let (Some(Conn::Here(consumer)), RouteGeneration::Here(epoch)) =
            (route.conn(), route.generation())
        else {
            return;
        };
        let link = ThisComputer {
            conn: Conn::Here(consumer.clone()),
            consumer: consumer.clone(),
        };
        let out = self.out.clone();
        self.runtime.spawn(async move {
            let status = super::live_routes::status_of(link.call(Step::Status, plan, epoch).await);
            out.change(move |data| data.approval_keys.bound_answered(ticket, status));
        });
    }

    /// Makes or repairs the approval key for a local set-up, off the
    /// window's thread and in the key store's turn. The rules are asked once
    /// the work holds the store whether it still goes ahead, and the look at
    /// the store afterwards reaches the rules before the work's result does.
    fn local_key(
        &self,
        data: &mut Data,
        ticket: Ticket,
        step: alfonso_core::approval_registration::KeyAction,
    ) {
        let keys = &data.approval_keys;
        let (store, opener, changes) = (
            keys.store.clone(),
            keys.opener.clone(),
            keys.changes.clone(),
        );
        let out = self.out.clone();
        self.runtime.spawn_blocking(move || {
            let asked = out.clone();
            let begun = ticket.clone();
            let Some((made, found, password_only)) = key_in_turn(
                &changes,
                &store,
                &opener,
                KeyKind::Approval,
                step,
                move || {
                    ask_window(&asked, move |data| {
                        let paired: Vec<String> =
                            data.links.paired_computers().into_iter().collect();
                        let keys = &mut data.approval_keys;
                        let begins = keys.registration_changed(|rules| {
                            rules.begin_local_key(&begun, paired.iter().map(String::as_str))
                        });
                        keys.changed();
                        begins
                    })
                    .unwrap_or(false)
                },
            ) else {
                return;
            };
            out.change(move |data| {
                let keys = &mut data.approval_keys;
                keys.looked_at(found, password_only);
                let next =
                    keys.registration_changed(|rules| rules.local_key_finished(&ticket, made));
                keys.plan_local(next);
            });
        });
    }
}

fn is_reported_epoch(epoch: u64, reported: Option<u64>) -> bool {
    reported == Some(epoch)
}

pub(super) fn ticket(action: &LocalAction) -> &Ticket {
    match action {
        LocalAction::Key(ticket, _)
        | LocalAction::Status(ticket, _)
        | LocalAction::Register(ticket, _)
        | LocalAction::Remove(ticket, _)
        | LocalAction::Look(ticket, _)
        | LocalAction::VaultStatus(ticket, _)
        | LocalAction::VaultCreate(ticket, _)
        | LocalAction::VaultDelete(ticket, _) => ticket,
    }
}

impl ApprovalKeys {
    /// Let the budget review see each transition, even if a status read starts
    /// and finishes before the window drains its completed work.
    pub(super) fn registration_changed<T>(
        &mut self,
        update: impl FnOnce(&mut Registration) -> T,
    ) -> T {
        let review_bindings: Vec<_> = self
            .computers
            .iter()
            .filter_map(|(computer, held)| {
                held.watch.as_ref().filter(|run| run.may_carry_reviews())?;
                Some((
                    computer.clone(),
                    self.registration.pairing_identity(computer),
                    self.registration.presence_binding(computer),
                    self.registration.connected_devices(computer),
                ))
            })
            .collect();
        let value = update(&mut self.registration);
        // Check each transition here, not just the final key at poll time.
        // In particular, queued notices on the retired watch must not restore
        // an opening after the same registration comes back.
        for (computer, pairing, binding, status) in review_bindings {
            if self.registration.pairing_identity(&computer) != pairing
                || self.registration.presence_binding(&computer) != binding
                || self.registration.connected_devices(&computer) != status
            {
                self.presence.invalidate_review_registration(&computer);
                self.retire_presence(&computer);
            }
        }
        self.shared_reviews.observe_registration(&self.registration);
        value
    }

    /// Takes this computer's machine id from its own description on the
    /// connection at `epoch`, or forgets it (`None`) when that connection
    /// changed. Tests stand in for the description with it too.
    pub(crate) fn shared_description(&mut self, machine: Option<(u64, String)>) {
        self.described_epoch = machine.as_ref().map(|(epoch, _)| *epoch);
        self.shared_reviews.describe(machine, &self.registration);
        // A paired fleet card's Allow reads this computer's machine id too:
        // a review drawn before the change never stands after it.
        self.fleet_inputs_changed();
    }

    /// Marks a description read as finished, including a failed read or one
    /// that didn't name a machine. A failed read can't erase a description
    /// that another reader already got over the same connection.
    pub(crate) fn shared_description_answered(&mut self, epoch: u64, machine: Option<String>) {
        if machine.is_none() && self.described_epoch == Some(epoch) {
            return;
        }
        self.shared_description(machine.map(|id| (epoch, id)));
        self.described_epoch = Some(epoch);
    }

    /// Only a description still due on the current connection can keep a
    /// local fleet card's Allow visible while its machine is unknown.
    pub(crate) fn local_description_pending(&self, epoch: u64) -> bool {
        let _ = self.seen();
        self.described_epoch != Some(epoch)
    }

    /// M: this computer's machine id as its own description reported it on
    /// the connection at `epoch`, the current one, for checking that a
    /// fleet card filed here names this very computer. None while it isn't
    /// known on that connection, so a description from before a reconnect
    /// never stands for the new one. The one copy is the one the Settings
    /// reviews also use ([`crate::source::settings_reads::shared`]).
    pub(crate) fn local_machine(&self, epoch: Option<u64>) -> Option<&str> {
        let epoch = epoch.filter(|epoch| *epoch != 0)?;
        self.shared_reviews
            .machine()
            .filter(|(described, _)| *described == epoch)
            .map(|(_, machine)| machine)
    }

    /// Whether it isn't known yet which computer this is, so that its own
    /// approval key can't be looked up and the vault hears nothing of it.
    pub(in crate::source) fn unnamed_here(&self) -> bool {
        self.here_target.is_none()
    }

    #[cfg(test)]
    pub(in crate::source) fn name_here_for_test(&mut self, computer: &str) {
        self.here_target = Some(LocalTarget {
            computer: computer.into(),
            epoch: 1,
        });
    }

    /// Whether a window reviews a limit for all computers now.
    pub(in crate::source) fn reviews_shared(&self) -> bool {
        self.shared_reviews.reviewing()
    }

    pub(in crate::source) fn shared_not_sent() -> CallError {
        not_sent()
    }

    /// Tells the rules which connection to this computer's own Connected
    /// Devices is current, and whether it can check the person now. A new
    /// connection starts from no answer and no check, and is read once.
    pub(super) fn observe_here(&mut self, target: Option<LocalTarget>, check: bool) {
        if self.here_target != target {
            self.registration_changed(|rules| rules.observe_local_target(target.clone()));
            self.here_target = target;
            let read = self.registration_changed(Registration::read_local_status);
            self.plan_local(read);
        }
        if self.registration_changed(|rules| rules.observe_local_check(check)) {
            self.changed();
        }
    }

    /// The connection to this computer changed or dropped: what was read,
    /// pressed or asked for over the old one is forgotten, and so is the
    /// daemon's check of the person, which belonged to it.
    pub(crate) fn connection_changed(&mut self) {
        self.daemon = None;
        self.unbind();
        if self.here_target.take().is_some() {
            self.registration_changed(|rules| rules.observe_local_target(None));
            self.changed();
        }
    }

    /// The read of this computer's own status that is due after one that
    /// failed, and how long until the next look, when that was just decided.
    /// A connection is read once, and that read can meet Connected Devices
    /// while it starts, as during an update of CortexKit: without this it
    /// would stay unknown until somebody opened Computers. While a person
    /// waits in a review for the answer, no pause grows long.
    pub(super) fn local_retry(&mut self, now: i64) -> (Option<LocalAction>, Option<Duration>) {
        // A set-up that Connected Devices couldn't be asked about waits for
        // the person, not for another read.
        if self.registration.local_state() != Some(LocalState::CheckFailed)
            || self.registration.local_setup_unavailable()
        {
            self.here_retry = None;
            return (None, None);
        }
        let Some((tries, last)) = self.here_retry else {
            self.here_retry = Some((0, now));
            return (None, Some(AGAIN[0]));
        };
        let tries_so_far = if self.shared_reviews.reviewing() {
            0
        } else {
            tries
        };
        let pause = AGAIN[tries_so_far.min(AGAIN.len() - 1)];
        if now < last + pause.as_millis() as i64 {
            return (None, None);
        }
        let read = self.registration_changed(Registration::read_local_status);
        if read.is_none() {
            // Another read or a write is on its way and says it.
            return (None, None);
        }
        self.here_retry = Some((tries + 1, now));
        (read, Some(AGAIN[(tries + 1).min(AGAIN.len() - 1)]))
    }

    /// Runs a due retry. A look with nothing due changes nothing, so that a
    /// quiet window draws nothing again.
    pub(super) fn plan_local_retry(&mut self, read: Option<LocalAction>) {
        if read.is_some() {
            self.plan_local(read);
        }
    }

    /// Keeps a local step for the poll to run, which has the connection. Key
    /// work or a registration continues the set-up under way, and a typed
    /// confirmation that no live seat owns is forgotten.
    pub(super) fn plan_local(&mut self, action: Option<LocalAction>) {
        if let Some(action) = action {
            if let LocalAction::Key(ticket, _)
            | LocalAction::Register(ticket, _)
            | LocalAction::Look(ticket, _)
            | LocalAction::VaultCreate(ticket, _) = &action
            {
                self.continued_here(ticket);
            }
            self.planned.push(Planned::Local(action));
        }
        self.forget_unowned();
        self.changed();
    }

    /// Whether a step with `ticket` is for this computer over the connection
    /// at `epoch`, the one the rules were last told of.
    fn local_current(&self, ticket: &Ticket, epoch: u64) -> bool {
        self.here_target.as_ref().is_some_and(|target| {
            target.epoch == epoch
                && ticket.epoch() == Some(epoch)
                && ticket.computer() == target.computer
        })
    }

    /// Whether this computer's status needs a look at the key store. A key
    /// registered here may be this desktop's own. With none registered,
    /// Windows and Linux may have no store at all, and then the vault keeps
    /// the key: what set-up does, and what it says, depends on it. The look
    /// asks the person nothing.
    pub(super) fn wants_keys_after(
        &self,
        status: &Result<LocalStatus, Failure<ConfirmRefusal>>,
    ) -> bool {
        match status {
            Ok(LocalStatus::Registered(_)) => true,
            Ok(LocalStatus::Absent { .. }) => self.system != System::Mac,
            Err(_) => false,
        }
    }

    /// A local call answered over the connection at `epoch`. Only while that
    /// is still the connection the rules know does it settle anything.
    pub(super) fn local_answered(&mut self, ticket: &Ticket, step: Step, reply: Reply, epoch: u64) {
        #[cfg(test)]
        if step == Step::Status {
            self.local_answers += 1;
        }
        if !self.local_current(ticket, epoch) {
            return;
        }
        let next = match step {
            Step::Status => {
                let status = local_status(reply);
                // An answer to a read the rules set aside says nothing, so it
                // looks at nothing.
                if self.registration.local_read_out(ticket) && self.wants_keys_after(&status) {
                    self.need_keys();
                }
                self.registration_changed(|rules| rules.local_status_finished(ticket, status));
                None
            }
            Step::Register => self.registration_changed(|rules| {
                rules.local_register_finished(
                    ticket,
                    written(reply, decode_local_register),
                    Instant::now(),
                )
            }),
            Step::Remove => self.registration_changed(|rules| {
                rules.local_remove_finished(ticket, written(reply, decode_local_remove))
            }),
            Step::Look => {
                let status = local_status(reply);
                self.registration_changed(|rules| rules.local_look_finished(ticket, status))
            }
            Step::VaultStatus => {
                let answer = read_key(reply.as_deref());
                if let Err(why) = &answer {
                    log_line!("approval key: the vault didn't say which key it keeps: {why:?}");
                }
                self.registration_changed(|rules| rules.vault_key_finished(ticket, answer));
                None
            }
            Step::VaultCreate => {
                let answer = read_key(reply.as_deref());
                if let Err(why) = &answer {
                    log_line!("approval key: the vault made no key: {why:?}");
                }
                self.registration_changed(|rules| rules.vault_create_finished(ticket, answer))
            }
            Step::VaultDelete => {
                let answer = read_key(reply.as_deref());
                if let Err(why) = &answer {
                    log_line!("approval key: the vault didn't remove its key: {why:?}");
                }
                self.registration_changed(|rules| rules.vault_delete_finished(ticket, answer))
            }
            // No step of the rules: whoever tells the vault, or has it sign,
            // reads its answer.
            Step::Vault | Step::VaultSign | Step::SecondKey => return,
        };
        self.follow_grant_local_read(ticket, &next);
        self.plan_local(next);
    }
}

fn local_status(reply: Reply) -> Result<LocalStatus, Failure<ConfirmRefusal>> {
    match reply {
        Ok(bytes) => decode_local_status(&bytes).map_err(Failure::from),
        Err(error) => Err(refused(&error).unwrap_or(Failure::Unreachable)),
    }
}

/// What Connected Devices refused, when the call ended in its refusal.
pub(super) fn refused(error: &CallError) -> Option<Failure<ConfirmRefusal>> {
    let CallError::Module(body) = error else {
        return None;
    };
    Some(match ConfirmRefusal::from_error(body) {
        Ok(refusal) => Failure::Refused(refusal),
        Err(error) => Failure::from(error),
    })
}

/// A write's answer. One proven never to have gone is not sent; any other
/// without an answer may have applied, which a read decides. The client can
/// send a call again after an attempt that may have arrived, so its `NotSent`
/// alone is no proof.
fn written<T>(
    reply: Reply,
    decode: impl FnOnce(
        &[u8],
    )
        -> Result<T, alfonso_core::wire::paired_approval::ReplyError<ConfirmRefusal>>,
) -> Result<T, Failure<ConfirmRefusal>> {
    match reply {
        Ok(bytes) => decode(&bytes).map_err(Failure::from),
        Err(error) => Err(refused(&error).unwrap_or(if maybe_sent(&error) {
            Failure::Refused(ConfirmRefusal::OutcomeUnknown)
        } else {
            Failure::Unreachable
        })),
    }
}

#[cfg(test)]
mod written_tests {
    use super::*;

    /// A key change on this computer goes over a client that can send it
    /// again. Only proof that nothing left settles it as not made; otherwise
    /// a read has to say whether it was.
    #[test]
    fn a_key_change_is_unsent_only_with_proof_that_no_attempt_left() {
        let read = |error| written(Err(error), |_| -> Result<(), _> { unreachable!() });
        assert_eq!(
            read(CallError::NotSent("the last attempt never left".into())),
            Err(Failure::Refused(ConfirmRefusal::OutcomeUnknown))
        );
        assert_eq!(read(not_sent()), Err(Failure::Unreachable));
        assert_eq!(
            read(alfonso_core::wire::no_link()),
            Err(Failure::Unreachable)
        );
    }
}

#[cfg(test)]
mod shared_budget_tests {
    use super::is_reported_epoch;

    #[test]
    fn shared_budget_calls_require_an_exact_reported_epoch() {
        assert!(!is_reported_epoch(14, None));
        assert!(!is_reported_epoch(14, Some(13)));
        assert!(!is_reported_epoch(14, Some(15)));
        assert!(is_reported_epoch(14, Some(14)));
    }
}
