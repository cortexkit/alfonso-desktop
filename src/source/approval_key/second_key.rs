//! The second key, with which a press alone gives one everyday permission:
//! which one the Credential Vault here keeps, where Connected Devices has it
//! registered, and bringing its registration to every paired computer. Core's
//! rules (`alfonso_core::second_key`) decide each step; this file runs their
//! calls, each once and over the connection it was planned for, and keeps
//! the public registration beside the app's other settings.
//!
//! Nobody is asked anything here. The person's yes comes with the check of
//! the permission that sets it up (`panes::ask_dialog::lasting`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use alfonso_core::approval_registration::{LocalState, Permission};
use alfonso_core::log_line;
use alfonso_core::permission_sign::{Key, offered};
use alfonso_core::second_key::{
    Call, Kind, Landed, Now, Offer, Paired, Place, Registration, Rules, Served, StatementJob,
    TapKey,
};
use alfonso_core::wire::bindings::Computer;
use alfonso_core::wire::conn::{CatalogOp, Conn};
use alfonso_core::wire::{call_options, no_paired_link};
use tokio::task::AbortHandle;

#[cfg(test)]
use super::here::HereLink as _;
use super::here::{Here, Step};
use super::{ApprovalKeys, Data, Live, Planned, request, send_change, store};
use crate::shown::Shown;
use crate::state::App;

#[cfg(test)]
pub(crate) mod played;

/// Everything the app keeps for the second key.
#[derive(Default)]
pub(crate) struct SecondKey {
    pub(crate) rules: Rules,
    /// Where the registration is saved; none in a window that saves nothing.
    dir: Option<PathBuf>,
    writes: crate::snapshot_writer::Writes,
    /// What each paired computer's list of operations says, by its
    /// fingerprint.
    catalogs: BTreeMap<String, Catalog>,
    /// Stands in for this computer's services where a window test has no
    /// connection.
    #[cfg(test)]
    pub(crate) played: Option<std::sync::Arc<played::Services>>,
}

struct Catalog {
    link: u64,
    /// Its Connected Devices reads and takes a second key.
    offered: bool,
    watch: Option<AbortHandle>,
}

impl Drop for Catalog {
    fn drop(&mut self) {
        if let Some(watch) = &self.watch {
            watch.abort();
        }
    }
}

impl ApprovalKeys {
    /// Reads the registration that was kept.
    pub(crate) fn load_second_key(&mut self, dir: &Path) {
        self.second.dir = Some(dir.to_owned());
        match Registration::load(dir) {
            Ok(kept) => self.second.rules.restore(kept),
            Err(error) => log_line!("second key: its registration couldn't be read: {error}"),
        }
    }

    fn save_second_key(&mut self) {
        let Some(dir) = self.second.dir.clone().filter(|_| !self.look_only) else {
            return;
        };
        let kept = self.second.rules.kept().cloned();
        let saved = self.second.writes.queue(move || {
            Registration::save(kept.as_ref(), &dir)
                .inspect_err(|error| {
                    log_line!("second key: its registration couldn't be saved: {error}");
                })
                .is_ok()
        });
        if let Err(error) = saved {
            log_line!("second key: saving its registration didn't start: {error}");
        }
    }

    /// Takes what the services on this computer list over the connection at
    /// `epoch`.
    pub(in crate::source) fn second_key_served(&mut self, epoch: u64, served: Served) {
        if self.second.rules.observe_served(epoch, served) && offered() {
            self.changed();
        }
    }

    fn second_key_landed(&mut self, landed: Landed) {
        if landed.kept_changed {
            self.save_second_key();
        }
        if let Some(pause) = landed.again {
            self.planned.push(Planned::WakeIn(pause));
        }
        self.changed();
    }

    /// The person's check also signed for the second key: it is kept, and the
    /// next poll registers it.
    pub(super) fn second_key_signed(&mut self, registration: Option<Registration>) {
        let Some(registration) = registration else {
            log_line!("second key: its statement wasn't signed");
            return;
        };
        if self.second.rules.hold(registration) {
            self.save_second_key();
            self.changed();
        }
    }
}

impl Live {
    /// Follows this computer's approval key and connection and the paired
    /// computers that take a second key, and runs the calls that are due.
    /// `account_changed`: this desktop left its account, or joined another.
    pub(super) fn follow_second_key(
        &self,
        data: &mut Data,
        here: Option<&Here>,
        ready: &[(String, u64, Conn)],
        account_changed: bool,
        now: i64,
    ) {
        if !offered() {
            return;
        }
        let keys = &mut data.approval_keys;
        let first = keys.registration.signing_key();
        let epoch = here.map(|here| here.epoch);
        let first = first.filter(|key| Some(key.epoch()) == epoch);
        let mut ended = keys.second.rules.observe_here(Now {
            epoch,
            first: first.as_ref().map(|key| key.approval_key()),
            off: keys.registration.local_state() == Some(LocalState::Off),
        });
        if account_changed {
            ended |= keys.second.rules.forget();
        }
        if ended {
            keys.save_second_key();
            keys.changed();
        }
        let paired = self.paired_for_second_key(data, ready);
        let keys = &mut data.approval_keys;
        keys.second.rules.observe_paired(paired);
        for call in keys.second.rules.due(now) {
            match call {
                Call::Vault(epoch, plan) => {
                    let Some(here) = here else { continue };
                    let (link, out) = (here.link(), self.out.clone());
                    self.runtime.spawn(async move {
                        let reply = link.call(Step::SecondKey, plan, epoch).await;
                        out.change_at(move |data, now| {
                            let keys = &mut data.approval_keys;
                            let rules = &mut keys.second.rules;
                            let landed = rules.vault_answered(epoch, reply.as_deref(), now);
                            keys.second_key_landed(landed);
                        });
                    });
                }
                Call::Here(epoch, kind, plan) => {
                    let Some(here) = here else { continue };
                    let (link, out) = (here.link(), self.out.clone());
                    self.runtime.spawn(async move {
                        let reply = link.call(Step::SecondKey, plan, epoch).await;
                        out.change_at(move |data, now| {
                            let keys = &mut data.approval_keys;
                            let rules = &mut keys.second.rules;
                            let landed =
                                rules.answered(&Place::Here, epoch, kind, reply.as_deref(), now);
                            keys.second_key_landed(landed);
                        });
                    });
                }
                Call::There(computer, link, kind, plan) => {
                    let out = self.out.clone();
                    let write = (kind == Kind::Write)
                        .then(|| self.write_there(data, &plan, Some(link)))
                        .flatten();
                    let read = ready
                        .iter()
                        .find(|(id, number, _)| *id == computer && *number == link)
                        .and_then(|(.., conn)| Some((request(&plan, conn)?, conn.clone())));
                    self.runtime.spawn(async move {
                        let reply = match (kind, write, read) {
                            (Kind::Write, Some((op, params, write)), _) => {
                                send_change(&write, op, &params).await
                            }
                            (Kind::Read, _, Some(((op, params), conn))) => {
                                conn.call(op, &params, call_options()).await
                            }
                            // The link went before the call could go.
                            _ => Err(no_paired_link()),
                        };
                        out.change_at(move |data, now| {
                            let keys = &mut data.approval_keys;
                            let place = Place::There(computer);
                            let rules = &mut keys.second.rules;
                            let landed = rules.answered(&place, link, kind, reply.as_deref(), now);
                            keys.second_key_landed(landed);
                        });
                    });
                }
            }
        }
    }

    /// The paired computers that take this desktop's second key now: their
    /// list of operations says so, and this desktop's approval key counts
    /// there.
    fn paired_for_second_key(&self, data: &mut Data, ready: &[(String, u64, Conn)]) -> Vec<Paired> {
        let bindings = Shown::peek(&data.computer_bindings);
        let keys = &mut data.approval_keys;
        keys.second.catalogs.retain(|computer, held| {
            ready
                .iter()
                .any(|(id, link, _)| id == computer && *link == held.link)
        });
        let mut paired = Vec::new();
        for (computer, link, _) in ready {
            if keys.registration.permission(computer) != Some(Permission::Eligible) {
                continue;
            }
            let Some(binding) = bindings.get(computer) else {
                continue;
            };
            if !keys.second.catalogs.contains_key(computer) {
                let watch = match &binding.computer {
                    Computer::Paired { link, .. } => link.second_key_catalog(),
                    Computer::Here => None,
                };
                let watch = watch.map(|watch| self.watch_second_key(computer, *link, watch));
                let catalog = Catalog {
                    link: *link,
                    offered: false,
                    watch,
                };
                keys.second.catalogs.insert(computer.clone(), catalog);
            }
            let offered = keys.second.catalogs[computer].offered;
            if let Some(pairing_id) = keys.pairing_id(computer).filter(|_| offered) {
                paired.push(Paired {
                    computer: computer.clone(),
                    link: *link,
                    pairing_id: pairing_id.to_owned(),
                });
            }
        }
        paired
    }

    /// Follows what `computer` lists over the link `number`, which asks it
    /// nothing.
    fn watch_second_key(
        &self,
        computer: &str,
        number: u64,
        mut watch: Box<dyn alfonso_core::wire::conn::PairedCatalogWatch>,
    ) -> AbortHandle {
        let (out, computer) = (self.out.clone(), computer.to_owned());
        let task = self.runtime.spawn(async move {
            loop {
                let view = watch.next().await;
                let offered = view
                    .is_some_and(|view| CatalogOp::second_key().iter().all(|op| view.offers(*op)));
                let computer = computer.clone();
                let sent = out.change(move |data| {
                    let held = data.approval_keys.second.catalogs.get_mut(&computer);
                    if let Some(held) = held.filter(|held| held.link == number) {
                        held.offered = offered;
                    }
                });
                if !sent {
                    return;
                }
            }
        });
        task.abort_handle()
    }

    pub(super) fn second_sign(&self, job: StatementJob, signer: store::Signer) {
        let out = self.out.clone();
        self.runtime.spawn_blocking(move || {
            let registration = job.run(&signer);
            out.change(move |data| data.approval_keys.second_key_signed(registration));
        });
    }
}

/// Where the second key stands for one card.
#[derive(Default)]
pub(crate) struct Standing {
    pub(crate) ready: Option<TapKey>,
    pub(crate) offer: Option<Offer>,
}

impl App {
    /// Where the second key stands for a card on `computer`, or on this one,
    /// whose permission the approval key `first` would sign.
    pub(crate) fn second_key_at(&self, computer: Option<&str>, first: Option<&Key>) -> Standing {
        let Some(first) = first.map(Key::approval_key) else {
            return Standing::default();
        };
        let _ = self.data.approval_keys.seen();
        let rules = &self.data.approval_keys.second.rules;
        let at = match computer {
            None => self.data.page_epoch().map(|epoch| (Place::Here, epoch)),
            Some(computer) => {
                let bindings = Shown::peek(&self.data.computer_bindings);
                let link = bindings.get(computer).map(|binding| binding.number);
                link.map(|link| (Place::There(computer.to_owned()), link))
            }
        };
        Standing {
            ready: at.and_then(|(place, link)| rules.ready(first, &place, link)),
            // One clock for the row and for its press: the one that moves
            // once a minute.
            offer: rules.offer(first, self.model.now),
        }
    }

    /// Has the statement about the second key signed after a question of its
    /// own, once its permission is on its way.
    pub(crate) fn sign_second_key(&mut self, job: StatementJob) {
        let keys = &mut self.data.approval_keys;
        let signer = store::Signer::for_second_key(
            keys.store.clone(),
            keys.opener.clone(),
            keys.system,
            keys.daemon.clone(),
        );
        if let Some(signer) = signer {
            let job = Box::new(job);
            keys.planned.push(Planned::SecondSign { job, signer });
            keys.changed();
            self.wake_for_poll();
        }
    }

    /// Keeps what the person's one check also signed, and has it registered.
    pub(crate) fn register_second_key(&mut self, registration: Registration) {
        self.data
            .approval_keys
            .second_key_signed(Some(registration));
        self.wake_for_poll();
    }
}

#[cfg(test)]
impl App {
    /// Has `services` stand in for this computer's, which list a second key.
    pub(crate) fn test_second_key(&mut self, services: &std::sync::Arc<played::Services>) {
        let epoch = self.data.page_epoch().expect("a connection");
        let keys = &mut self.data.approval_keys;
        keys.second.played = Some(services.clone());
        let both = Served {
            vault: true,
            devices: true,
        };
        keys.second_key_served(epoch, both);
        self.test_follow_second_key();
    }

    /// This computer has no key store of its own, and its approval key is the
    /// one with the public half `public`, which its vault keeps.
    pub(crate) fn test_vaults_page_key(&mut self, public: &[u8]) {
        use alfonso_core::approval_registration::{
            KeyFailure, Keys, LocalAction, LocalTarget, Rules, Slot, fingerprint,
        };
        use alfonso_core::wire::paired_approval::local::{LocalRegistration, LocalStatus};
        use alfonso_core::wire::paired_approval::vault_kept::KeyState;

        let mut rules = Rules::new(Keys {
            approval: Slot::Blocked(KeyFailure::NoStore),
            deposit: Slot::Missing,
        });
        rules.observe_local_target(Some(LocalTarget {
            computer: "1".repeat(32),
            epoch: self.data.page_epoch().expect("a connection"),
        }));
        rules.observe_local_check(true);
        let Some(LocalAction::Status(ticket, _)) = rules.read_local_status() else {
            panic!("a status read")
        };
        let registered = LocalStatus::Registered(LocalRegistration {
            fingerprint: hex::encode(fingerprint(public)),
            registered_at_ms: 100,
            computer: None,
        });
        rules.local_status_finished(&ticket, Ok(registered));
        let Some(LocalAction::VaultStatus(ticket, _)) = rules.read_vault_key() else {
            panic!("the vault is asked")
        };
        let held = KeyState::Held(Box::new(public.try_into().unwrap()));
        rules.vault_key_finished(&ticket, Ok(held));
        self.data.approval_keys.registration = rules;
    }

    /// Makes the calls that are due, as the poll does over a connection.
    pub(crate) fn test_follow_second_key(&mut self) {
        let now = self.model.now;
        let epoch = self.data.page_epoch();
        let keys = &mut self.data.approval_keys;
        let services = keys.second.played.clone().expect("the services");
        let first = keys.registration.signing_key();
        keys.second.rules.observe_here(Now {
            epoch,
            first: first.as_ref().map(|key| key.approval_key()),
            off: false,
        });
        loop {
            let due = keys.second.rules.due(now);
            if due.is_empty() {
                return;
            }
            for call in due {
                let (Call::Vault(_, plan) | Call::Here(_, _, plan)) = &call else {
                    panic!("no paired computer here");
                };
                let (op, params) = plan.for_test_connection(None).unwrap();
                let reply = services.answer(op.name(), params).unwrap();
                let reply = serde_json::to_vec(&reply).unwrap();
                let rules = &mut keys.second.rules;
                let landed = match call {
                    Call::Here(epoch, kind, _) => {
                        rules.answered(&Place::Here, epoch, kind, Ok(&reply), now)
                    }
                    _ => rules.vault_answered(services.epoch(), Ok(&reply), now),
                };
                keys.second_key_landed(landed);
            }
        }
    }

    /// Asks the person about the second key's statement, where that is a
    /// question of its own. How many there were.
    pub(crate) fn test_second_signs(&mut self) -> usize {
        let keys = &mut self.data.approval_keys;
        let (ours, others) = std::mem::take(&mut keys.planned)
            .into_iter()
            .partition::<Vec<_>, _>(|work| matches!(work, Planned::SecondSign { .. }));
        keys.planned = others;
        let count = ours.len();
        for work in ours {
            if let Planned::SecondSign { job, signer } = work {
                let registration = job.run(&signer);
                self.data.approval_keys.second_key_signed(registration);
            }
        }
        count
    }
}
