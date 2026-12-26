//! Account sign-in and local storage for the desktop's connection to other computers.

pub mod batch;
pub mod deletion;
pub mod desktop;
mod device_key;
mod key_store;
pub mod login;
mod pairing;
mod registry;
mod runtime;
mod secrets;
mod send_log;
mod signing_keys;
mod store;
mod tls;

pub use runtime::BatchRun;
pub use runtime::{
    AccountProxyFault, Attempt, CancelEnrollment, CatalogKind, CatalogOp, CatalogView,
    CatalogWatch, ChangeOrder, EnrollmentEnd, FedRuntime, JoinInput, JoinPlatform, LeaveEnd,
    LeaveFailures, Left, Link, LinkError, LinkWatch, ListedComputer, NotGrantedReason, OlderSide,
    PairedComputer, PairingDetails, PairingFailure, PairingOutcome, PairingPrompt, PairingReceipt,
    PairingResponder, PairingSession, PairingStartError, PairingState, PairingStatus,
    PairingTarget, PendingApproval, PresenceReplyRoute, PresenceWatchMode, PromptId, ProviderError,
    PublicKey, RuntimeError, RuntimeState, StoppedJoin,
};
pub use secrets::Secrets;
pub use signing_keys::KeyListCall;
pub use store::FedStore;
pub use tls::internet_proxy;
pub use {
    device_key::DeviceKey,
    key_store::{KeyError, KeyStoreFailure, check_key_store},
};
