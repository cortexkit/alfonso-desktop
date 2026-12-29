//! CortexKit's signed list of signing keys, which proves that the signing key
//! of an account this app joins comes from CortexKit and not from somebody who
//! answers in its place on the network.
//!
//! The CortexKit service on this computer keeps the list and hands it out as it
//! was signed. This app never fetches it from the internet, and it checks the
//! signature itself, with the root key that is built into it. The first signed
//! list ships with the app so an older or offline service need not supply it.

use std::{
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex},
};

use cortexkit_fed_client::{
    cortexkit_trust::{TrustRoot, VerifiedKeyList, VerifyingKey, check_successor, verify},
    enrollment::SigningKeyList,
};
use futures_util::future::BoxFuture;

/// Asks the CortexKit service on this computer for the newest list. The answer
/// is the signed text exactly as it came, or for the log why there is none.
pub type KeyListCall = Arc<dyn Fn() -> BoxFuture<'static, Result<String, String>> + Send + Sync>;

const ROOT_KEY_ID: &str = "fleet-root-1";
const FIRST_LIST: &[u8] = include_bytes!("../../../fixtures/cortexkit-keys-1/list.json");
/// The public half of CortexKit's root key. Never the key of a recorded
/// sample: anybody can sign with that one.
const ROOT_PUBLIC_KEY: [u8; 32] = [
    0xb5, 0x5b, 0xb5, 0x10, 0xe0, 0xe1, 0xb5, 0x1d, 0xd5, 0xd2, 0x8d, 0x1e, 0x0d, 0x9b, 0x27, 0x70,
    0xd5, 0x9b, 0x35, 0xda, 0xea, 0x64, 0x1f, 0xb5, 0x2e, 0x3c, 0xd9, 0x0c, 0xb3, 0x97, 0x42, 0xdb,
];

fn root() -> Option<TrustRoot> {
    Some(TrustRoot {
        key_id: ROOT_KEY_ID.into(),
        public_key: VerifyingKey::from_bytes(&ROOT_PUBLIC_KEY).ok()?,
    })
}

/// The newest list this run of the app has checked.
pub(crate) struct SigningKeys {
    ask: KeyListCall,
    root: Option<TrustRoot>,
    /// Kept from one join to the next, so that a refused key can't pass at the
    /// next try only because the service doesn't answer just then.
    held: Mutex<Option<VerifiedKeyList>>,
}

impl SigningKeys {
    /// With the root key that is built into the app.
    pub(crate) fn shipped(ask: KeyListCall) -> Arc<Self> {
        Self::with_first_list(ask, root(), FIRST_LIST)
    }

    fn with_first_list(ask: KeyListCall, root: Option<TrustRoot>, first: &[u8]) -> Arc<Self> {
        let keys = Self::new(ask, root);
        if let Err(why) = keys.accept(first) {
            // The service can still supply a verified list. Without either
            // source the enrollment client will refuse an account key.
            tracing::warn!("unusable built-in list of CortexKit's signing keys: {why}");
        }
        keys
    }

    pub(crate) fn new(ask: KeyListCall, root: Option<TrustRoot>) -> Arc<Self> {
        Arc::new(Self {
            ask,
            root,
            held: Mutex::default(),
        })
    }

    /// Asks for the newest list and says whether there is one to check with.
    /// `said` is what was logged about it before in the same join, which isn't
    /// logged again.
    pub(crate) async fn look(&self, said: &mut Option<String>) -> bool {
        let answer = self.newest().await;
        let held = self.held().is_some();
        if let Err(why) = answer
            && said.as_ref() != Some(&why)
        {
            if held {
                tracing::warn!("no newer list of CortexKit's signing keys, using the last: {why}");
            } else {
                tracing::warn!("no verified list to check the account's signing key: {why}");
            }
            *said = Some(why);
        }
        held
    }

    async fn newest(&self) -> Result<(), String> {
        let signed = (self.ask)().await?;
        self.accept(signed.as_bytes())
    }

    fn accept(&self, signed: &[u8]) -> Result<(), String> {
        let root = self
            .root
            .as_ref()
            .ok_or("this build has no root key for CortexKit's list of signing keys")?;
        let list =
            verify(signed, root).map_err(|error| format!("the list doesn't verify ({error})"))?;
        let mut held = self.held.lock().expect("signing key list lock");
        // The service could give an older list, which still names a key that was
        // withdrawn since.
        if let Some(held) = &*held {
            check_successor(held, &list)
                .map_err(|error| format!("the service's list doesn't follow the last ({error})"))?;
        }
        *held = Some(list);
        Ok(())
    }

    fn held(&self) -> Option<VerifiedKeyList> {
        self.held.lock().expect("signing key list lock").clone()
    }
}

type Boxed<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

// The account library declares this trait with `async_trait`, whose methods
// take these boxed futures; they are written out here.
impl SigningKeyList for SigningKeys {
    fn stored<'life0, 'async_trait>(&'life0 self) -> Boxed<'async_trait, Option<VerifiedKeyList>>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move { self.held() })
    }

    /// The library asks this once for an answer whose certificate names a key
    /// that the list doesn't have as active, and refuses the answer only if
    /// the newest list doesn't have it either.
    fn refreshed<'life0, 'async_trait>(&'life0 self) -> Boxed<'async_trait, Option<VerifiedKeyList>>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            self.look(&mut None).await;
            self.held()
        })
    }
}

#[cfg(test)]
pub(crate) mod tests;
