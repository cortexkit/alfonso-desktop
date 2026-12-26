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

/// Going back to an older app leaves a file that one can't read, which is told
/// apart from a file that can't be opened at all.
#[test]
fn a_file_from_a_newer_version_is_told_from_one_that_cant_be_opened() {
    let files = files();
    let path = files.0.path().join("fed.db");
    FedStore::open(&path)
        .unwrap()
        .write(|tx| {
            tx.pragma_update(None, "user_version", 1000)
                .map_err(super::backend)
        })
        .unwrap();
    let newer = FedStore::open(&path).err().expect("it opened");
    assert!(FedStore::written_by_newer(&newer), "{newer}");
    let missing = FedStore::open(files.0.path().join("no-folder").join("fed.db"));
    let missing = missing.err().expect("it opened");
    assert!(!FedStore::written_by_newer(&missing), "{missing}");
}

cortexkit_fed_client::store_tests!(RestorableClientStore, files());
cortexkit_fed_client::store_tests!(RegistryStore, files());
cortexkit_fed_client::store_tests!(RemotePairingStore, files());
