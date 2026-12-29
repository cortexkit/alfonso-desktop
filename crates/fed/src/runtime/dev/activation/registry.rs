use std::sync::Arc;

use cortexkit_fed_client::{
    ClientStore, PeerEpoch, SendLogRow, SettlementTransition, StoreIdentity, UnrecordedSettlement,
    control::{RegistryStore, RegistryUpdate},
};
use fed_core::{
    cpair::MachineId,
    frame::{CallFrameKind, EffectRef},
    identity::PublicKey,
    rdv::RegistryRow,
};
use tokio::sync::watch;

use crate::{FedStore, RuntimeState, runtime::dev::link::Links, store::Result};

pub(super) struct Store {
    pub(super) store: Arc<FedStore>,
    pub(super) links: Arc<Links>,
    pub(super) state: watch::Sender<RuntimeState>,
}

impl RegistryStore for Store {
    fn apply_registry(&self, binding: &str, key: PublicKey, update: RegistryUpdate) -> Result<()> {
        self.store.apply_registry(binding, key, update)?;
        // A caller that sees this change's state and then uses a link must
        // find the link already brought up to date, so the links go first.
        self.links.refresh(binding);
        self.state.send_if_modified(|state| {
            if let RuntimeState::Joined {
                device_list_revision,
                ..
            } = state
            {
                *device_list_revision = device_list_revision.wrapping_add(1);
                true
            } else {
                false
            }
        });
        Ok(())
    }

    fn registry_row(&self, binding: &str, peer: PublicKey) -> Result<Option<RegistryRow>> {
        self.store.registry_row(binding, peer)
    }
}

impl ClientStore for Store {
    fn local_identity(&self) -> Result<StoreIdentity> {
        self.store.local_identity()
    }

    fn next_sequence(&self) -> Result<u64> {
        self.store.next_sequence()
    }

    fn next_catalog_generation(&self) -> Result<u64> {
        self.store.next_catalog_generation()
    }

    fn record_intent(
        &self,
        peer: &PeerEpoch,
        effect: &EffectRef,
        module: &str,
        name: &str,
    ) -> Result<()> {
        self.store.record_intent(peer, effect, module, name)
    }

    fn effect(&self, effect: &EffectRef) -> Result<Option<SendLogRow>> {
        self.store.effect(effect)
    }

    fn unsettled(&self, peer: &str) -> Result<Vec<SendLogRow>> {
        self.store.unsettled(peer)
    }

    fn has_unsettled(&self, peer: &str) -> Result<bool> {
        self.store.has_unsettled(peer)
    }

    fn recorded_sentinel(&self, peer: &str, epoch: &str) -> Result<Option<EffectRef>> {
        self.store.recorded_sentinel(peer, epoch)
    }

    fn settle_recorded(
        &self,
        effect: &EffectRef,
        kind: CallFrameKind,
        body: &[u8],
        binary: bool,
    ) -> Result<SettlementTransition> {
        self.store.settle_recorded(effect, kind, body, binary)
    }

    fn settle_without_outcome(
        &self,
        effect: &EffectRef,
        outcome: UnrecordedSettlement,
    ) -> Result<SettlementTransition> {
        self.store.settle_without_outcome(effect, outcome)
    }

    fn poison_epoch(&self, peer: &str, epoch: &str, reason: &str) -> Result<()> {
        self.store.poison_epoch(peer, epoch, reason)
    }

    fn is_epoch_poisoned(&self, peer: &str, epoch: &str) -> Result<bool> {
        self.store.is_epoch_poisoned(peer, epoch)
    }

    fn settled_watermark(&self, peer: &str) -> Result<Option<EffectRef>> {
        self.store.settled_watermark(peer)
    }

    fn earlier_watermarks(&self, peer: &str) -> Result<Vec<EffectRef>> {
        self.store.earlier_watermarks(peer)
    }

    fn is_pinned(&self, peer: PublicKey) -> Result<bool> {
        self.store.is_pinned(peer)
    }

    fn peer_machine_id(&self, peer: PublicKey) -> Result<Option<MachineId>> {
        self.store.peer_machine_id(peer)
    }

    fn keep_first_machine_id(&self, peer: PublicKey, id: &MachineId) -> Result<()> {
        self.store.keep_first_machine_id(peer, id)
    }

    fn is_tombstoned(&self, peer: PublicKey) -> Result<bool> {
        self.store.is_tombstoned(peer)
    }

    fn pin_peer(&self, peer: PublicKey) -> Result<()> {
        self.store.pin_peer(peer)
    }
}

#[cfg(test)]
mod tests {
    //! The rules the client library sets for an app's store, run through this
    //! wrapper, so that it passes every call on unchanged.

    use cortexkit_fed_client::{
        ClientCoordinator, control::relay_control_channel, store_rules::StoreFiles,
    };
    use fed_core::identity::DeviceKeypair;

    use super::*;

    struct Files(tempfile::TempDir);

    impl StoreFiles for Files {
        type Store = Store;

        fn open(&self) -> Arc<Store> {
            let store = Arc::new(FedStore::open(self.0.path().join("fed.db")).unwrap());
            let key = Arc::new(DeviceKeypair::generate().unwrap());
            let (relay, _) = relay_control_channel();
            Arc::new(Store {
                links: Arc::new(Links::new(
                    store.clone(),
                    key.clone(),
                    Arc::new(ClientCoordinator::new(store.clone())),
                    (relay, key),
                    None,
                )),
                store,
                state: watch::Sender::new(RuntimeState::joined()),
            })
        }
    }

    fn files() -> Files {
        Files(tempfile::tempdir().unwrap())
    }

    cortexkit_fed_client::store_tests!(RestorableClientStore, files());
    cortexkit_fed_client::store_tests!(RegistryStore, files());
}
