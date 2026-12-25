//! Which computer the live route holding an approval card reaches, as the
//! approval dialog checks an automation install's key uses against it.
//!
//! One computer has two independent identifiers, each read here from its own
//! source on the same route, and only while that source is current for the
//! route. The Connected Devices static-key fingerprint of a paired computer
//! is the one its current binding holds, under the binding number and link
//! the dialog's place names and the pairing the registration rules know now;
//! this computer's is the one its Connected Devices inventory gave the
//! connection the connection callback reports now. A paired computer's
//! daemon machine ID is the box id of the account's one paired entry with
//! that fingerprint; this computer's is the one the daemon described to that
//! same connection (`describe.machine_id`, through the Settings reads).
//!
//! Nothing here is read for the purpose: these are the observations the
//! approval and Settings reads already keep. An identifier that can't be
//! vouched for is left out, and the card's uses then stay unlisted.

use std::sync::{Arc, Weak};

use alfonso_core::approval_registration::PairingStamp;
use alfonso_core::panes::ask_dialog::approval::flow_keys::FilingRoute;
use alfonso_core::wire::conn::PairedLink;

use super::card_demand::{bound_link, local_computer};
use crate::source::Data;
use crate::source::reach::WritePlace;

/// The route that holds one approval card, as far as the window can vouch
/// for it now. Two of these are equal only for the same connection or link,
/// so a reconnection, a new link or a new pairing is a change even where
/// every identifier reads the same.
#[derive(Clone)]
pub(crate) enum Filing {
    Here {
        /// The connection's epoch, as the connection callback reported it.
        epoch: u64,
        fingerprint: String,
        machine: Option<String>,
    },
    Paired {
        fingerprint: String,
        number: u64,
        link: Weak<dyn PairedLink>,
        pairing: PairingStamp,
        machine: Option<String>,
    },
}

impl PartialEq for Filing {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::Here {
                    epoch,
                    fingerprint,
                    machine,
                },
                Self::Here {
                    epoch: other_epoch,
                    fingerprint: other_fingerprint,
                    machine: other_machine,
                },
            ) => {
                epoch == other_epoch && fingerprint == other_fingerprint && machine == other_machine
            }
            (
                Self::Paired {
                    fingerprint,
                    number,
                    link,
                    pairing,
                    machine,
                },
                Self::Paired {
                    fingerprint: other_fingerprint,
                    number: other_number,
                    link: other_link,
                    pairing: other_pairing,
                    machine: other_machine,
                },
            ) => {
                fingerprint == other_fingerprint
                    && number == other_number
                    && Weak::ptr_eq(link, other_link)
                    && pairing == other_pairing
                    && machine == other_machine
            }
            _ => false,
        }
    }
}

impl Filing {
    /// The route that holds card `id`, whose answers go to `place`. None
    /// unless the list that holds the card and the place agree on the
    /// computer, and that computer's route is current.
    pub(crate) fn of(data: &Data, id: &str, place: &WritePlace) -> Option<Self> {
        match (data.approvals.computer_of(id), place) {
            (None, WritePlace::Here) => here(data),
            (
                Some(origin),
                WritePlace::Paired {
                    fingerprint,
                    number,
                },
            ) if origin == fingerprint => paired(data, fingerprint, *number),
            _ => None,
        }
    }

    /// The identifiers to check a card's uses against.
    pub(crate) fn route(&self) -> FilingRoute<'_> {
        let (Self::Here {
            fingerprint,
            machine,
            ..
        }
        | Self::Paired {
            fingerprint,
            machine,
            ..
        }) = self;
        FilingRoute {
            fingerprint: Some(fingerprint),
            machine_id: machine.as_deref(),
        }
    }
}

/// This computer, over the connection the connection callback reports now.
fn here(data: &Data) -> Option<Filing> {
    let keys = &data.approval_keys;
    let target = keys.here_target.as_ref()?;
    if data.sign_ins_transport_epoch != Some(target.epoch)
        || local_computer(data) != Some(target.computer.as_str())
    {
        return None;
    }
    // A description from an earlier connection says nothing of this one.
    let machine = keys
        .shared_reviews
        .machine()
        .filter(|(epoch, _)| *epoch == target.epoch)
        .map(|(_, id)| id.to_owned());
    Some(Filing::Here {
        epoch: target.epoch,
        fingerprint: target.computer.clone(),
        machine,
    })
}

/// The paired computer `fingerprint`, over the link its binding holds now
/// under `number`, while this desktop's account key and the pairing are
/// known.
fn paired(data: &Data, fingerprint: &str, number: u64) -> Option<Filing> {
    let link = bound_link(data, fingerprint, number)?;
    let keys = &data.approval_keys;
    keys.current_device()?;
    let pairing = keys
        .registration
        .pairing_identity(fingerprint)?
        .stamp()
        .clone();
    // The daemon's machine ID only when exactly one paired entry has this
    // fingerprint and no other entry has its box id: two entries that share
    // either leave the computer's daemon uncertain.
    let entries = data.links.paired_entries();
    let mut matching = entries
        .iter()
        .filter(|entry| entry.fingerprint == fingerprint);
    let machine = match (matching.next(), matching.next()) {
        (Some(entry), None) => entry.box_id.filter(|machine| {
            entries
                .iter()
                .filter(|other| other.box_id == Some(*machine))
                .count()
                == 1
        }),
        _ => None,
    };
    Some(Filing::Paired {
        fingerprint: fingerprint.to_owned(),
        number,
        link: Arc::downgrade(link),
        pairing,
        machine: machine.map(str::to_owned),
    })
}
