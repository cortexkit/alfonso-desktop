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
mod store;
mod tls;

pub use runtime::BatchRun;
pub use runtime::{
    Attempt, CancelEnrollment, CatalogKind, CatalogOp, CatalogView, CatalogWatch, ChangeOrder,
    EnrollmentEnd, FedRuntime, JoinInput, JoinPlatform, LeaveEnd, LeaveFailures, Left, Link,
    LinkError, LinkWatch, ListedComputer, NotGrantedReason, OlderSide, PairedComputer,
    PairingDetails, PairingFailure, PairingOutcome, PairingPrompt, PairingReceipt,
    PairingResponder, PairingSession, PairingStartError, PairingState, PairingStatus,
    PairingTarget, PendingApproval, PresenceReplyRoute, PresenceWatchMode, PromptId, ProviderError,
    PublicKey, RuntimeError, RuntimeState, StoppedJoin,
};
pub use secrets::Secrets;
pub use store::FedStore;
pub use {
    device_key::DeviceKey,
    key_store::{KeyError, KeyStoreFailure, check_key_store},
};
