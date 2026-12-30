//! What the Permissions page's dialog asks of this computer: preparing what
//! would be signed, the one check of the person with its signature, and the
//! one call that publishes. Core's rules (`alfonso_core::permission_sign`)
//! decide each step, the dialog (`dialog::permission_confirm`) takes what
//! comes back, and the key, the check and the vault are the ones that sign a
//! permission card.
//!
//! The form that adds a rule on a connection's page signs and publishes here,
//! too (`dialog::connection_rules`).
//!
//! For the plugins that a Save switches on, Service Connections prepares what
//! would be signed, and the Save goes with the publishing call: it goes on
//! only once Approvals has taken the records.

use std::sync::Arc;

use alfonso_core::panes::permissions::everywhere::asked::Switched;
use alfonso_core::permission_sign::plugins::{self, Answer, Fonso, Sorted};
use alfonso_core::permission_sign::prepare::{self, Prepared};
use alfonso_core::permission_sign::publish::{Outcome, Publication};
use alfonso_core::permission_sign::{Action, Current, SigningJob, SigningResult, Target};
use alfonso_core::wire::{Op, no_link, plugin_access, request, withheld};
use subc_client_rs::CallError;

use super::settings::send_once;
use super::{Live, Planned, store};
use crate::shown::Shown;
use crate::source::Data;
use crate::source::agent_dialogs::persona_config::SignedSave;
use crate::state::{App, WindowId};

/// Which kind of dialog asked. Each takes only its own steps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Asker {
    /// The one that confirms permissions, or lifts a "no".
    Permissions,
    /// The one of a connection, whose form adds a rule
    /// (`dialog::connection_rules`).
    Rule,
}

/// The one opening of the dialog that asked. What comes back for another one
/// is dropped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Opening {
    pub(crate) window: WindowId,
    pub(crate) serial: u64,
    pub(crate) asker: Asker,
}

/// One step that ended away from the window.
pub(crate) enum Returned {
    /// The answer to the reading numbered `asked`.
    Prepared {
        opening: Opening,
        asked: u64,
        answer: Result<Prepared, prepare::Refusal>,
    },
    /// The check ended; none when the work that asks for it broke off.
    Signed {
        opening: Opening,
        result: Option<Box<SigningResult>>,
    },
    Sent {
        opening: Opening,
        outcome: Outcome,
        /// The Save that waits for it.
        save: Option<Box<SignedSave>>,
    },
}

impl Returned {
    pub(crate) fn opening(&self) -> Opening {
        match self {
            Self::Prepared { opening, .. }
            | Self::Signed { opening, .. }
            | Self::Sent { opening, .. } => *opening,
        }
    }
}

impl Data {
    /// The epoch of this computer's connection; none while there is none.
    pub(crate) fn page_epoch(&self) -> Option<u64> {
        self.sign_ins_transport_epoch.filter(|epoch| *epoch != 0)
    }

    /// Everything that a press rests on which asks for the check, at `now_ms`.
    pub(crate) fn page_current(&self, now_ms: i64) -> Current<'_> {
        let _ = self.approval_keys.seen();
        Current {
            inventory: self.permissions.inventory.as_ref(),
            registration: &self.approval_keys.registration,
            epoch: self.page_epoch(),
            vault_lifts: self.module_names.vault_signs_lifts(),
            second_key: None,
            now_ms,
        }
    }

    fn page_returns(&mut self, step: Returned) {
        if matches!(step, Returned::Sent { .. }) {
            // Whatever the answer, or none, says: what counts is what the
            // list shows after it, also with the dialog long closed.
            self.force_permission_read(true);
        }
        self.approval_keys.page_returned.push(step);
    }

    /// What came back for dialogs of the kind `asker` since the last poll.
    pub(crate) fn page_returned(&mut self, asker: Asker) -> Vec<Returned> {
        let held = &mut self.approval_keys.page_returned;
        held.extract_if(.., |step| step.opening().asker == asker)
            .collect()
    }

    /// Keeps `steps` for the poll of the windows they are for.
    pub(crate) fn page_return_later(&mut self, steps: Vec<Returned>) {
        self.approval_keys.page_returned.extend(steps);
    }
}

impl App {
    /// Asks Approvals to prepare `targets`, for the reading numbered `asked`
    /// of the dialog `opening`, over the connection as it is now.
    pub(crate) fn prepare_permissions(
        &mut self,
        opening: Opening,
        asked: u64,
        action: Action,
        targets: Vec<Target>,
    ) {
        #[cfg(test)]
        if !self.sample()
            && let Some(epoch) = self.data.page_epoch()
            && let Some(calls) = &mut self.computer_calls
        {
            let params = prepare::params(action, &targets);
            calls.call(Op::PermissionsPrepare, params, move |s, reply| {
                s.data.page_returns(Returned::Prepared {
                    opening,
                    asked,
                    answer: prepare::read(action, targets, epoch, reply.as_deref()),
                });
            });
            return;
        }
        let started = Shown::peek(&self.live)
            .as_ref()
            .is_some_and(|live| live.page_prepare(&self.data, opening, asked, action, targets));
        if !started {
            self.data.page_returns(Returned::Prepared {
                opening,
                asked,
                answer: Err(prepare::Refusal::Failed),
            });
        }
    }

    /// Asks Service Connections what would be signed for `fonso` to use each
    /// of the plugins `packages` on all of the person's computers, and gives
    /// `land` its answers. It goes the way Save's own calls go, so a plugin
    /// with nothing to sign is turned on wherever it was before; what is
    /// signed counts only over the connection it was asked on. Without a
    /// connection the answers are there at once.
    pub(crate) fn prepare_switches(
        &mut self,
        fonso: Fonso,
        packages: Vec<String>,
        land: impl FnOnce(&mut Data, Sorted) + Send + 'static,
    ) {
        if !self.data.signs_shared_permissions() {
            let answers = packages
                .into_iter()
                .map(|package| (package, Answer::ThisComputerOnly));
            let epoch = self.data.page_epoch().unwrap_or_default();
            return land(
                &mut self.data,
                plugins::sort(&fonso, epoch, answers.collect()),
            );
        }
        #[cfg(test)]
        if let Some(calls) = &mut self.data.agent_dialogs.calls {
            let answers = packages.into_iter().map(|package| {
                let request = plugin_access::prepare(&fonso.id, &package);
                let reply = calls(request.op(), request.params().clone());
                let answer = plugins::read(&fonso, &package, reply.as_deref());
                (package, answer)
            });
            let answers = answers.collect();
            let epoch = self.data.page_epoch().unwrap_or_default();
            return land(&mut self.data, plugins::sort(&fonso, epoch, answers));
        }
        let live = Shown::peek(&self.live).as_ref();
        let Some((live, consumer)) =
            live.and_then(|live| Some((live, Arc::clone(live.consumer.get()?))))
        else {
            let unsent = |package: String| {
                let answer = plugins::read(&fonso, &package, Err(&no_link()));
                (package, answer)
            };
            let answers = packages.into_iter().map(unsent).collect();
            return land(&mut self.data, plugins::sort(&fonso, 0, answers));
        };
        let epoch = consumer.current_epoch();
        let revision = self.data.approval_keys.settings.features().revision;
        let out = live.out.clone();
        live.runtime.spawn(async move {
            let asked: Vec<_> = packages
                .into_iter()
                .map(|package| {
                    let (consumer, fonso) = (consumer.clone(), fonso.clone());
                    let name = package.clone();
                    let answer = tokio::spawn(async move {
                        let asks = plugin_access::prepare(&fonso.id, &name);
                        let reply = asks.call(&consumer).await;
                        plugins::read(&fonso, &name, reply.as_deref())
                    });
                    (package, answer)
                })
                .collect();
            let mut answers = Vec::new();
            for (package, answer) in asked {
                let broken = || Answer::Refused(plugin_access::Refusal::NotPrepared);
                answers.push((package, answer.await.unwrap_or_else(|_| broken())));
            }
            out.change(move |data| {
                if data.approval_keys.settings.features().revision != revision {
                    for (_, answer) in &mut answers {
                        *answer = Answer::Refused(plugin_access::Refusal::GrantChanged);
                    }
                }
                land(data, plugins::sort(&fonso, epoch, answers));
            });
        });
    }

    /// [`Self::prepare_switches`] for the reading numbered `asked` of the
    /// dialog `opening`, whose plugins `switched` are prepared once more.
    pub(crate) fn prepare_switches_again(
        &mut self,
        opening: Opening,
        asked: u64,
        switched: Switched,
    ) {
        let Switched { fonso, packages } = switched;
        self.prepare_switches(fonso, packages, move |data, sorted| {
            data.page_returns(Returned::Prepared {
                opening,
                asked,
                answer: sorted.whole(),
            });
        });
    }

    /// The signer for `job`: this computer's key store as it is now, or its
    /// Credential Vault where that keeps the key. None when the question
    /// can't be put.
    pub(crate) fn page_signer(&self, job: &SigningJob) -> Option<store::Signer> {
        let keys = &self.data.approval_keys;
        let vault = Shown::peek(&self.live)
            .as_ref()
            .and_then(|live| live.vault_link(&self.data));
        #[cfg(test)]
        let vault = vault.or_else(|| Some(keys.second.played.as_ref()?.link()));
        store::Signer::for_card(
            keys.store.clone(),
            keys.opener.clone(),
            keys.system,
            keys.daemon.clone(),
            job.confirmation(),
            alfonso_core::panes::approval_key::THIS_COMPUTER,
        )
        .map(|signer| signer.with_vault(vault))
    }

    /// Plans the check and the signature of one press.
    pub(crate) fn sign_page(&mut self, job: SigningJob, signer: store::Signer, opening: Opening) {
        let keys = &mut self.data.approval_keys;
        keys.planned.push(Planned::PageSign {
            job: Box::new(job),
            signer,
            opening,
        });
        keys.changed();
        self.wake_for_poll();
    }

    /// Sends the signed records of one press, once and in one call. `save` is
    /// the Save that waits for it, where one does.
    pub(crate) fn publish_permissions(
        &mut self,
        opening: Opening,
        publication: Arc<Publication>,
        save: Option<Box<SignedSave>>,
    ) {
        #[cfg(test)]
        if !self.sample()
            && let Some(calls) = &mut self.computer_calls
        {
            calls.call(publication.op(), publication.params(), move |s, reply| {
                let outcome = publication.outcome(reply.as_deref());
                s.data.page_returns(Returned::Sent {
                    opening,
                    outcome,
                    save,
                });
            });
            return;
        }
        let sent = match Shown::peek(&self.live).as_ref() {
            Some(live) => live.page_publish(&self.data, opening, publication, save),
            None => Err(save),
        };
        if let Err(save) = sent {
            self.data.page_returns(Returned::Sent {
                opening,
                outcome: Outcome::NotSent,
                save,
            });
        }
    }
}

impl Live {
    /// False when there is no connection to ask over.
    fn page_prepare(
        &self,
        data: &Data,
        opening: Opening,
        asked: u64,
        action: Action,
        targets: Vec<Target>,
    ) -> bool {
        let Some((epoch, consumer)) = self.shared_consumer(data) else {
            return false;
        };
        let out = self.out.clone();
        let parts = request(Op::PermissionsPrepare, &prepare::params(action, &targets));
        self.runtime.spawn(async move {
            // A read, but one that only counts over the connection it was
            // asked on.
            let reply = tokio::spawn(async move { send_once(&consumer, epoch, parts).await });
            let reply = reply
                .await
                .unwrap_or_else(|_| Err(withheld("it broke off")));
            let answer = match &reply {
                Ok(reply) => prepare::read(action, targets, epoch, reply.as_deref()),
                Err(_) => Err(prepare::Refusal::Failed),
            };
            out.change(move |data| {
                data.page_returns(Returned::Prepared {
                    opening,
                    asked,
                    answer,
                });
            });
        });
        true
    }

    pub(super) fn page_sign(&self, job: SigningJob, signer: store::Signer, opening: Opening) {
        let out = self.out.clone();
        let signed = self
            .runtime
            .spawn_blocking(move || Box::new(job.run(&signer)));
        self.runtime.spawn(async move {
            let result = signed.await.ok();
            out.change(move |data| data.page_returns(Returned::Signed { opening, result }));
        });
    }

    /// Sends `publication` once, over the very connection its records were
    /// prepared on. Gives `save` back when that is already another one, and
    /// nothing left.
    fn page_publish(
        &self,
        data: &Data,
        opening: Opening,
        publication: Arc<Publication>,
        save: Option<Box<SignedSave>>,
    ) -> Result<(), Option<Box<SignedSave>>> {
        let Some((epoch, consumer)) = self.shared_consumer(data) else {
            return Err(save);
        };
        let out = self.out.clone();
        let parts = request(publication.op(), &publication.params());
        self.runtime.spawn(async move {
            let sent = tokio::spawn(async move { send_once(&consumer, epoch, parts).await })
                .await
                .unwrap_or_else(|error| Ok(Err(CallError::OutcomeUnknown(error.into()))));
            let outcome = match sent {
                Err(error) => {
                    alfonso_core::log_line!("permissions: what was signed didn't leave: {error}");
                    Outcome::NotSent
                }
                Ok(reply) => publication.outcome(reply.as_deref()),
            };
            out.change(move |data| {
                data.page_returns(Returned::Sent {
                    opening,
                    outcome,
                    save,
                });
            });
        });
        Ok(())
    }
}

#[cfg(test)]
impl App {
    /// This desktop's key in a store in memory, whose check of the person ends
    /// as `outcome`, each one counted in `checks`; registered on this computer, or none at all.
    pub(crate) fn test_page_key(
        &mut self,
        epoch: u64,
        outcome: alfonso_approval_key::CheckOutcome,
        registered: bool,
        checks: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    ) {
        let guard = alfonso_approval_key::GuardKind::PasswordOnly;
        self.test_page_key_asking(guard, epoch, outcome, registered, checks);
    }

    /// The same with a store whose keys ask as `guard` says.
    pub(crate) fn test_page_key_asking(
        &mut self,
        guard: alfonso_approval_key::GuardKind,
        epoch: u64,
        outcome: alfonso_approval_key::CheckOutcome,
        registered: bool,
        checks: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    ) {
        use alfonso_approval_key::{KeyForm, memory::MemoryStore};
        use alfonso_core::approval_registration::{LocalAction, LocalTarget, Rules, Slot};
        use alfonso_core::wire::paired_approval::local::{LocalRegistration, LocalStatus};

        let memory = MemoryStore::default();
        let form = KeyForm::P256;
        memory
            .open(form, guard)
            .make_approval_if_absent(&store::slot())
            .unwrap();
        let keys = &mut self.data.approval_keys;
        keys.settings.test_account(true);
        keys.opener = store::Opener::Memory(memory, form, guard);
        keys.store = store::Store::default();
        keys.store.check_in_memory = Some(std::sync::Arc::new(move |_| {
            checks.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            outcome
        }));
        keys.system = alfonso_core::panes::approval_key::System::Linux;
        keys.manual_replies = true;
        let (found, _) = store::look(&keys.store, &keys.opener);
        let Slot::Found(approval) = &found.approval else {
            panic!("the key in memory")
        };
        let fingerprint = hex::encode(approval.fingerprint());
        let mut rules = Rules::new(found);
        rules.observe_local_target(Some(LocalTarget {
            computer: "1".repeat(32),
            epoch,
        }));
        rules.observe_local_check(true);
        let Some(LocalAction::Status(ticket, _)) = rules.read_local_status() else {
            panic!("a status read")
        };
        let status = if registered {
            LocalStatus::Registered(LocalRegistration {
                fingerprint,
                registered_at_ms: 100,
                computer: None,
            })
        } else {
            LocalStatus::Absent { computer: None }
        };
        rules.local_status_finished(&ticket, Ok(status));
        keys.registration = rules;
    }

    /// Runs the planned checks and signatures on the key store in memory, as
    /// the computer would, leaving the results for the next poll. How many
    /// there were.
    pub(crate) fn test_page_signs(&mut self) -> usize {
        let keys = &mut self.data.approval_keys;
        let (ours, others) = std::mem::take(&mut keys.planned)
            .into_iter()
            .partition::<Vec<_>, _>(|work| matches!(work, Planned::PageSign { .. }));
        keys.planned = others;
        let count = ours.len();
        for work in ours {
            if let Planned::PageSign {
                job,
                signer,
                opening,
            } = work
            {
                let result = Some(Box::new(job.run(&signer)));
                self.data.page_returns(Returned::Signed { opening, result });
            }
        }
        count
    }
}
