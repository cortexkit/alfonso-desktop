//! What the permissions behind an approval card's answers and ticks ask of
//! this computer: the key that signs them, the one read of what the ticks
//! give, and the one check of the person with its signature. Core's rules
//! (`alfonso_core::permission_sign::answer`) decide each step, and the ask
//! dialog (`panes::ask_dialog::lasting`) takes what comes back.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use alfonso_core::approval_registration::LiveRoutes;
use alfonso_core::panes::lasting::KeyAt;
use alfonso_core::permission_sign::answer::{Attempt, NotPicked, OnCard, Ticks, picked_params};
use alfonso_core::permission_sign::permission::Permission;
use alfonso_core::permission_sign::{Key, SigningJob, SigningResult};
use alfonso_core::wire::{Op, call_options};

use super::{Live, Planned, store};
use crate::shown::Shown;
use crate::source::Data;
use crate::source::reach::WritePlace;
use crate::state::{App, WindowId};

/// The one opening of a card or a review whose press or ticks asked. What
/// comes back for another one is dropped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Asker {
    Card {
        id: String,
        window: WindowId,
        serial: u64,
    },
    /// The review of the opening `id` over `window`.
    Review { window: WindowId, id: u64 },
}

/// The one read that says what a card's ticks give.
pub(crate) struct Asked {
    pub(crate) asker: Asker,
    /// The number of the preparation that waits for it.
    pub(crate) number: u64,
    pub(crate) card: Arc<OnCard>,
    pub(crate) id: String,
    pub(crate) ticks: Ticks,
}

pub(crate) struct Picked {
    pub(crate) asker: Asker,
    pub(crate) number: u64,
    pub(crate) permissions: Result<Vec<Permission>, NotPicked>,
}

/// A press whose signature is still to come, after a check of the person or
/// by the press alone.
pub(crate) struct Checking {
    pub(crate) attempt: Attempt,
    pub(crate) window: WindowId,
    pub(crate) serial: u64,
    /// The row that was pressed.
    pub(crate) row: usize,
}

/// The lasting permissions that are being prepared or signed, for all windows.
#[derive(Default)]
pub(crate) struct Lasting {
    /// By card: the person is asked one thing at a time about it, from
    /// whichever window.
    pub(crate) checking: BTreeMap<String, Checking>,
    /// The cards, by id and round, whose answer went out by the press alone.
    pub(crate) by_press: BTreeSet<(String, u64)>,
    /// The cards on which the press alone turned out not to be enough. The
    /// check is always enough, so they ask for it from then on.
    pub(crate) asks_check: BTreeSet<(String, u64)>,
    /// What came back, for the ask dialog's next poll.
    pub(crate) picked: Vec<Picked>,
    pub(crate) signed: Vec<(Asker, Option<Box<SigningResult>>)>,
}

impl App {
    /// The name of the Fonso `id`, while no other one is called the same.
    pub(crate) fn lasting_fonso(&self, id: &str) -> Option<String> {
        let name = &self.model.agent(id)?.name;
        let alike = self.model.agents.iter().filter(|one| one.name == *name);
        (alike.count() == 1).then(|| name.clone())
    }

    /// What this computer, or one paired with it, is called, by its id; empty
    /// for one without a name.
    pub(crate) fn lasting_computer(&self, id: &str) -> Option<String> {
        let inventory = self.data.computers.inventory.as_ref()?;
        let here = inventory.fingerprint.as_deref() == Some(id);
        let mut devices = inventory.devices.iter();
        if !here && !devices.any(|device| device.fingerprint == id) {
            return None;
        }
        Some(self.data.computer_label(id).unwrap_or_default().to_owned())
    }

    /// Takes what came back for the checks that `ours` says are its own.
    pub(crate) fn lasting_signed(
        &mut self,
        ours: impl Fn(&Asker) -> bool,
    ) -> Vec<Option<Box<SigningResult>>> {
        let signed = &mut self.data.approval_keys.lasting.signed;
        if signed.is_empty() {
            return Vec::new();
        }
        let (own, others) = std::mem::take(signed)
            .into_iter()
            .partition::<Vec<_>, _>(|(asker, _)| ours(asker));
        *signed = others;
        own.into_iter().map(|(_, result)| result).collect()
    }

    /// This desktop's approval key as the computer that filed a card has it
    /// registered now: this one, or the paired one `computer`.
    pub(crate) fn lasting_key(&self, computer: Option<&str>) -> Option<Key> {
        let data = &self.data;
        let _ = data.approval_keys.seen();
        let registration = &data.approval_keys.registration;
        let Some(computer) = computer else {
            if !data.signs_shared_permissions() {
                return None;
            }
            let key = registration.signing_key()?;
            return (Some(key.epoch()) == data.page_epoch()).then_some(Key::Here(key));
        };
        let live = Shown::peek(&self.live).as_ref()?;
        let device = data.approval_keys.current_device();
        let routes = live.routes(
            &data.sign_ins_transport_epoch,
            Shown::peek(&data.computers),
            &data.computer_bindings,
            device.as_ref(),
        );
        let route = routes.paired(computer)?;
        registration.grant_binding(&route, &routes).map(Key::There)
    }

    /// How this desktop's approval key is registered on `computer`, or on this
    /// one, for the words of an answer that can't be signed.
    pub(crate) fn lasting_key_at(&self, computer: Option<&str>) -> KeyAt {
        let _ = self.data.approval_keys.seen();
        let registration = &self.data.approval_keys.registration;
        match computer {
            None => KeyAt::Here(registration.local_state()),
            Some(computer) => KeyAt::There(registration.permission(computer)),
        }
    }

    /// Asks the card's own Approvals what its ticks give, over the link the
    /// card's answer goes by. Without one it couldn't be prepared.
    pub(crate) fn ask_picked(&mut self, asked: Asked, place: &WritePlace) {
        let sent = match Shown::peek(&self.live).as_ref() {
            Some(live) => live.ask_picked(&mut self.data, Box::new(asked), place),
            None => Err(Box::new(asked)),
        };
        if let Err(asked) = sent {
            self.data.approval_keys.lasting.picked.push(Picked {
                asker: asked.asker,
                number: asked.number,
                permissions: Err(NotPicked::Failed),
            });
        }
    }

    /// Plans the check and the signature of one press.
    pub(crate) fn sign_lasting(&mut self, job: SigningJob, signer: store::Signer, asker: Asker) {
        let keys = &mut self.data.approval_keys;
        keys.planned.push(Planned::LastingSign {
            job: Box::new(job),
            signer,
            asker,
        });
        keys.changed();
        self.wake_for_poll();
    }
}

impl Live {
    fn ask_picked(
        &self,
        data: &mut Data,
        asked: Box<Asked>,
        place: &WritePlace,
    ) -> Result<(), Box<Asked>> {
        let Some(write) = self.write_at(data, place) else {
            return Err(asked);
        };
        let out = self.out.clone();
        self.runtime.spawn(async move {
            let params = picked_params(&asked.id, &asked.ticks);
            let reply = write
                .conn()
                .call(Op::ConsentPickedGrants, &params, call_options())
                .await;
            let permissions = asked.card.picked(&asked.ticks, reply.as_deref());
            out.change(move |data| {
                data.approval_keys.lasting.picked.push(Picked {
                    asker: asked.asker,
                    number: asked.number,
                    permissions,
                });
            });
        });
        Ok(())
    }

    pub(super) fn lasting_sign(&self, job: SigningJob, signer: store::Signer, asker: Asker) {
        let out = self.out.clone();
        let signed = self
            .runtime
            .spawn_blocking(move || Box::new(job.run(&signer)));
        self.runtime.spawn(async move {
            let result = signed.await.ok();
            out.change(move |data| {
                data.approval_keys.lasting.signed.push((asker, result));
            });
        });
    }
}

#[cfg(test)]
impl App {
    /// Runs the planned checks and signatures on the key store in memory, as
    /// the computer would, leaving the results for the next poll. How many
    /// there were.
    pub(crate) fn test_lasting_signs(&mut self) -> usize {
        let keys = &mut self.data.approval_keys;
        let (ours, others) = std::mem::take(&mut keys.planned)
            .into_iter()
            .partition::<Vec<_>, _>(|work| matches!(work, Planned::LastingSign { .. }));
        keys.planned = others;
        let count = ours.len();
        for work in ours {
            if let Planned::LastingSign { job, signer, asker } = work {
                let result = Some(Box::new(job.run(&signer)));
                self.data.approval_keys.lasting.signed.push((asker, result));
            }
        }
        count
    }
}
