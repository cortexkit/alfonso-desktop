//! The rules the client library sets for an app's store, run against the
//! file this app really keeps. A failure names the broken rule.

use std::sync::Arc;

use cortexkit_fed_client::store_rules::StoreFiles;

use super::FedStore;

struct Files(tempfile::TempDir);

impl StoreFiles for Files {
    type Store = FedStore;

    fn open(&self) -> Arc<FedStore> {
        Arc::new(FedStore::open(self.0.path().join("fed.db")).unwrap())
    }
}

fn files() -> Files {
    Files(tempfile::tempdir().unwrap())
}

cortexkit_fed_client::store_tests!(RestorableClientStore, files());
cortexkit_fed_client::store_tests!(RegistryStore, files());
cortexkit_fed_client::store_tests!(RemotePairingStore, files());
