use super::*;
use crate::wire::operator_confirmation;

/// A caller-owned registration record. Only public identities and settled
/// states have a representation here; no local action or request can resume
/// from these bytes.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Snapshot {
    computer: String,
    remote_static_key: String,
    pairing_id: String,
    approval: Option<Fingerprint>,
    deposit: Option<Fingerprint>,
    facts: Option<RegisteredFacts>,
    devices: SavedDevices,
    vault: SavedVault,
    conflict: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
enum SavedDevices {
    Unknown,
    NotRegistered,
    ConfirmOutcomeUnknown,
    RegisteredElsewhere(String),
    Registered,
    Failed(DeviceFailure),
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
enum SavedVault {
    None,
    OutcomeUnknown,
    Held,
    Conflict,
    Ready,
    Failed(Failure<PhoneKeysRefusal>),
}

/// The failure as every version of the app can read it. Connected Devices'
/// sentence for a missing confirmation is shown until the app closes and
/// isn't saved; after a restart the row says what the code alone does.
fn saved_failure(failure: &DeviceFailure) -> DeviceFailure {
    match failure {
        DeviceFailure::Confirm(Failure::Refused(ConfirmReason::Unconfirmed { code, .. })) => {
            DeviceFailure::Confirm(Failure::Refused(
                if code == operator_confirmation::REFUSED {
                    ConfirmReason::ConfirmationRefused
                } else {
                    ConfirmReason::Unknown(code.clone())
                },
            ))
        }
        other => other.clone(),
    }
}

impl Rules {
    pub fn snapshot(&self, computer: &str) -> Option<Snapshot> {
        let record = self.records.get(computer)?;
        let devices = match &record.devices {
            ConnectedDevices::Unknown => SavedDevices::Unknown,
            ConnectedDevices::NotRegistered | ConnectedDevices::TypedConfirmationNeeded => {
                SavedDevices::NotRegistered
            }
            ConnectedDevices::Confirming | ConnectedDevices::ConfirmOutcomeUnknown => {
                SavedDevices::ConfirmOutcomeUnknown
            }
            ConnectedDevices::RegisteredElsewhere(key) => {
                SavedDevices::RegisteredElsewhere(key.clone())
            }
            ConnectedDevices::Registered => SavedDevices::Registered,
            ConnectedDevices::Failed(reason) => SavedDevices::Failed(saved_failure(reason)),
        };
        let vault = match &record.vault {
            Vault::None => SavedVault::None,
            Vault::Registering | Vault::OutcomeUnknown => SavedVault::OutcomeUnknown,
            Vault::Held => SavedVault::Held,
            Vault::Conflict => SavedVault::Conflict,
            Vault::Ready => SavedVault::Ready,
            Vault::Failed(reason) => SavedVault::Failed(reason.clone()),
        };
        Some(Snapshot {
            computer: computer.into(),
            remote_static_key: record.pairing.remote_static_key.clone(),
            pairing_id: record.pairing.pairing_id.clone(),
            approval: record.approval,
            deposit: record.deposit,
            facts: record.facts.clone(),
            devices,
            vault,
            conflict: record.conflict,
        })
    }

    /// Load a caller-owned record before any work for this computer. An existing
    /// live pairing is not overwritten by a snapshot.
    pub fn restore(&mut self, pairing: Pairing, snapshot: Snapshot) {
        if self.records.contains_key(&pairing.computer) {
            return;
        }
        let incarnation = self.next_pairing_incarnation();
        self.records
            .entry(pairing.computer.clone())
            .or_insert_with(|| {
                let mut record = Record::new(pairing, incarnation);
                if record.pairing.computer != snapshot.computer
                    || record.pairing.remote_static_key != snapshot.remote_static_key
                    || record.pairing.pairing_id != snapshot.pairing_id
                {
                    return record;
                }
                record.approval = snapshot.approval;
                record.deposit = snapshot.deposit;
                record.observed = true;
                record.conflict = snapshot.conflict || snapshot.vault == SavedVault::Conflict;
                record.facts = snapshot.facts;
                record.needs_status = matches!(
                    snapshot.devices,
                    SavedDevices::Unknown | SavedDevices::Registered
                );
                record.devices = match snapshot.devices {
                    SavedDevices::Unknown => ConnectedDevices::Unknown,
                    SavedDevices::NotRegistered => ConnectedDevices::NotRegistered,
                    SavedDevices::ConfirmOutcomeUnknown => ConnectedDevices::ConfirmOutcomeUnknown,
                    SavedDevices::RegisteredElsewhere(key) => {
                        ConnectedDevices::RegisteredElsewhere(key)
                    }
                    SavedDevices::Registered => ConnectedDevices::Registered,
                    SavedDevices::Failed(reason) => ConnectedDevices::Failed(reason),
                };
                record.vault = match snapshot.vault {
                    SavedVault::None => Vault::None,
                    SavedVault::OutcomeUnknown => Vault::OutcomeUnknown,
                    SavedVault::Held => Vault::Held,
                    SavedVault::Conflict => Vault::Conflict,
                    SavedVault::Ready => Vault::Ready,
                    SavedVault::Failed(reason) => Vault::Failed(reason),
                };
                record.waiting_for_store = matches!(self.keys.approval, Slot::Blocked(_))
                    || matches!(self.keys.deposit, Slot::Blocked(_));
                record.sync_keys(&self.keys);
                record
            });
    }
}
