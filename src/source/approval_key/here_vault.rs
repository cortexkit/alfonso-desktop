//! Tells the Credential Vault on this computer which approval key this
//! desktop has here.
//!
//! Setting up approvals registers the key with Connected Devices. The vault
//! verifies the person's answers itself and takes the key from this app
//! alone, so without this an answer given here waits in the vault and never
//! takes effect. It is told over each new connection for as long as Connected
//! Devices says the key is registered, which also repairs a set-up made
//! before this app told it. Nobody is asked anything: the vault takes no key
//! but the one Connected Devices names.

use std::time::Duration;

use alfonso_core::approval_registration::{Fingerprint, LocalState};
use alfonso_core::log_line;
use alfonso_core::wire::paired_approval::{
    local::{LocalPlan, VaultKeyReply, vault_key_remove},
    registration::BuildError,
};
use tokio::task::AbortHandle;

use super::here::{Here, Step};
use super::{ApprovalKeys, Data, Live};

/// How long to wait after each try the vault couldn't take, the last one
/// again and again.
#[cfg(not(test))]
const PAUSES: [Duration; 5] = [
    Duration::from_secs(5),
    Duration::from_secs(15),
    Duration::from_secs(60),
    Duration::from_secs(300),
    Duration::from_secs(600),
];
#[cfg(test)]
const PAUSES: [Duration; 1] = [Duration::from_millis(20)];

/// What the vault is being told, or was told, over one connection.
pub(super) struct Told {
    epoch: u64,
    /// The key's fingerprint; none for having no key.
    key: Option<Fingerprint>,
    word: Word,
    run: AbortHandle,
}

/// What the vault has said so far to what it is being told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Word {
    /// It hasn't answered, or couldn't look just now and is asked again.
    Waiting,
    Told,
    /// It has no such operation ([`VaultKeyReply::NotOffered`]).
    NotOffered,
    Refused,
}

impl Drop for Told {
    fn drop(&mut self) {
        // A later word replaces one that hasn't got through.
        self.run.abort();
    }
}

impl ApprovalKeys {
    /// Whether the vault knows the key that is registered here now, as far
    /// as it has said over the connection that is current now.
    pub(super) fn vault_word(&self) -> Word {
        // A key the vault keeps itself needs no telling.
        if self.registration.vault_keeps_key()
            && self.registration.local_state() == Some(LocalState::On)
        {
            return Word::Told;
        }
        let key = self.registration.vault_key().map(|key| key.fingerprint());
        self.vault_told
            .as_ref()
            .filter(|told| {
                key.is_some()
                    && told.key == key
                    && self.here_target.as_ref().map(|target| target.epoch) == Some(told.epoch)
            })
            .map_or(Word::Waiting, |told| told.word)
    }

    /// The vault answered what was told over the connection at `epoch`.
    fn vault_said(&mut self, epoch: u64, key: Option<Fingerprint>, word: Word) {
        if let Some(told) = &mut self.vault_told
            && told.epoch == epoch
            && told.key == key
            && told.word != word
        {
            told.word = word;
            self.changed();
        }
    }

    /// What the vault has to hear over the connection at `epoch` now, if it
    /// hasn't: the key, or that it is gone when this app told it one before.
    fn owed_to_vault(&self, epoch: u64) -> Option<Option<Fingerprint>> {
        if self.here_target.as_ref()?.epoch != epoch {
            return None;
        }
        let told = self.vault_told.as_ref();
        let key = match self.registration.vault_key() {
            Some(key) => Some(key.fingerprint()),
            None if self.registration.local_state() == Some(LocalState::Off)
                && told.is_some_and(|told| told.key.is_some()) =>
            {
                None
            }
            None => return None,
        };
        (!told.is_some_and(|told| told.epoch == epoch && told.key == key)).then_some(key)
    }
}

impl Live {
    /// Starts telling the vault what it hasn't heard, over `here`.
    pub(super) fn tell_vault(&self, data: &mut Data, here: Option<&Here>) {
        let Some(here) = here else {
            return;
        };
        // The stand-ins for a daemon in window tests know no vault, except
        // where a test stands in for the connection itself.
        #[cfg(test)]
        if data.approval_keys.here_for_test.is_none() && !data.approval_keys.vault_in_test {
            return;
        }
        let keys = &mut data.approval_keys;
        let epoch = here.epoch;
        let Some(owed) = keys.owed_to_vault(epoch) else {
            return;
        };
        let key = keys.registration.vault_key().cloned();
        let plan = move || -> Result<LocalPlan, BuildError> {
            key.as_ref()
                .map_or_else(|| Ok(vault_key_remove()), |key| key.for_vault())
        };
        let link = here.link();
        let what = if owed.is_some() {
            "this computer’s approval key"
        } else {
            "that this computer has no approval key"
        };
        let out = self.out.clone();
        let run = self.runtime.spawn(async move {
            let said = |word| {
                out.change(move |data| data.approval_keys.vault_said(epoch, owed, word));
            };
            for tries in 0.. {
                let Ok(plan) = plan() else {
                    return;
                };
                let reply = link.call(Step::Vault, plan, epoch).await;
                if link.epoch() != epoch {
                    return;
                }
                let why = match VaultKeyReply::of(reply.as_deref()) {
                    VaultKeyReply::Told => {
                        said(Word::Told);
                        log_line!("approval key: the vault was told {what}");
                        return;
                    }
                    VaultKeyReply::Refused(why) => {
                        said(Word::Refused);
                        log_line!("approval key: the vault refused {what}: {why}");
                        return;
                    }
                    VaultKeyReply::NotOffered(why) => {
                        said(Word::NotOffered);
                        why
                    }
                    VaultKeyReply::Later(why) => why,
                };
                let pause = PAUSES[tries.min(PAUSES.len() - 1)];
                log_line!(
                    "approval key: telling the vault {what} again in {} s: {why}",
                    pause.as_secs()
                );
                tokio::time::sleep(pause).await;
            }
        });
        keys.vault_told = Some(Told {
            epoch,
            key: owed,
            word: Word::Waiting,
            run: run.abort_handle(),
        });
    }
}
