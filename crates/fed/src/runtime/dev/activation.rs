use std::{
    convert::Infallible,
    future::Future,
    net::SocketAddr,
    pin::Pin,
    sync::{Arc, Mutex},
    time::Duration,
};

use cortexkit_fed_client::{
    ClientCoordinator, CredentialStore, OlderSide,
    control::{
        ControlClient, ControlCredential, ControlCredentials, ControlError, ControlHooks,
        ControlStatus, RegistryMirror, RegistryUpdate, RelayControlError, RelayControlHandle,
        account_binding_for_pin, relay_control_channel,
    },
    remote_pairing::{PairingHooks, RemotePairing},
    renewal::{Renewal, TerminalReason},
};
use fed_core::{
    identity::{CloudSigner, DeviceKeypair, PublicKey},
    profile::RendezvousConfig,
    rdv::{CandidateKind, RegistryRow, message::SignedPayload},
};
use reqwest::Url;
use tokio::{
    runtime::Handle,
    sync::{Mutex as AsyncMutex, watch},
    task::{AbortHandle, JoinHandle},
};
use tokio_util::sync::CancellationToken;

use crate::{FedStore, Secrets};

use super::{
    AccountProxyFault, ListedComputer, PairingTarget, RuntimeError, RuntimeState,
    link::{self, Links},
    set_too_old,
};

mod registry;

pub(in crate::runtime) struct Activation {
    store: Arc<FedStore>,
    secrets: Arc<Secrets>,
    key: Arc<DeviceKeypair>,
    coordinator: Arc<ClientCoordinator<FedStore>>,
    relay: RelayControlHandle,
    links: Arc<Links>,
    stop: CancellationToken,
    abort: AbortHandle,
    // The app may ask for a check from a thread outside the async runtime.
    runtime: Handle,
    control: AsyncMutex<Option<JoinHandle<()>>>,
}

/// Where the account connection publishes what it learns.
pub(super) struct Reports {
    pub(super) state: watch::Sender<RuntimeState>,
    pub(super) deleted: watch::Sender<bool>,
    pub(super) ended: watch::Sender<Option<crate::AccountEnded>>,
    pub(super) notices: watch::Sender<u64>,
    pub(super) too_old: watch::Sender<Option<OlderSide>>,
    pub(super) proxy_fault: watch::Sender<Option<AccountProxyFault>>,
}

/// How often the app looks whether this computer moved to another network.
const NETWORKS_EVERY: Duration = Duration::from_secs(10);

/// Look at the networks this computer is in, then check every link,
/// or, unless `always`, only when the computer moved. Returns without waiting for either.
fn look_and_check(links: Arc<Links>, always: bool) {
    // A device-list change holds the links' lock while it reads the store.
    tokio::task::spawn_blocking(move || {
        if links.look_at_networks() || always {
            for check in links.checks() {
                Handle::current().spawn(check);
            }
        }
    });
}

impl Activation {
    pub(super) fn spawn(
        control_url: &str,
        store: Arc<FedStore>,
        secrets: Arc<Secrets>,
        key: Arc<DeviceKeypair>,
        app_version: Option<cortexkit_fed_client::AppVersion>,
        reports: Reports,
    ) -> Self {
        let coordinator = Arc::new(ClientCoordinator::new(store.clone()));
        let (relay, mut relay_requests) = relay_control_channel();
        let links = Arc::new(Links::new(
            store.clone(),
            key.clone(),
            coordinator.clone(),
            (relay.clone(), key.clone()),
            app_version,
        ));
        let on_grant = Arc::downgrade(&links);
        store.on_pairing_grant(move |peer| {
            if let Some(links) = on_grant.upgrade() {
                links.repaired(peer);
            }
        });
        let stop = CancellationToken::new();
        let control = tokio::spawn({
            let config = control_config(control_url);
            let mirror = RegistryMirror::new(Arc::new(registry::Store {
                store: store.clone(),
                links: links.clone(),
                state: reports.state,
            }));
            let (secrets, key, stop) = (secrets.clone(), key.clone(), stop.clone());
            async move {
                let Some(config) = config else {
                    tracing::warn!("The account control endpoint is invalid");
                    return;
                };
                let renewal = Renewal::production(
                    secrets.clone(),
                    key.clone(),
                    key.clone(),
                    &config.control_url,
                );
                let hooks = Hooks {
                    mirror,
                    deleted: reports.deleted,
                    notices: reports.notices,
                    too_old: TooOld {
                        connection: Mutex::new(None),
                        renewal: renewal.terminal_changes(),
                        report: reports.too_old,
                    },
                    ending: Ending {
                        connected: Mutex::new(false),
                        renewal: renewal.terminal_changes(),
                        report: reports.ended,
                    },
                    proxy: ProxyReport {
                        report: reports.proxy_fault,
                    },
                };
                let client = ControlClient::new(&config, &*key, &*key, secrets, &hooks, &stop);
                tokio::select! {
                    () = client.run(&renewal, &mut relay_requests, None) => {}
                    never = hooks.too_old.follow_renewal() => match never {},
                    never = hooks.ending.follow_renewal() => match never {},
                }
                renewal.shutdown().await;
            }
        });
        tokio::spawn({
            let (links, stop) = (links.clone(), stop.clone());
            async move {
                while stop
                    .run_until_cancelled(tokio::time::sleep(NETWORKS_EVERY))
                    .await
                    .is_some()
                {
                    look_and_check(links.clone(), false);
                }
            }
        });
        Self {
            store,
            secrets,
            key,
            coordinator,
            relay,
            links,
            stop,
            abort: control.abort_handle(),
            runtime: Handle::current(),
            control: AsyncMutex::new(Some(control)),
        }
    }

    pub(super) async fn computers(&self) -> Result<Vec<ListedComputer>, RuntimeError> {
        let (store, secrets, own_key) =
            (self.store.clone(), self.secrets.clone(), self.key.public());
        tokio::task::spawn_blocking(move || {
            let (account, pin) = secrets
                .account_pin()
                .map_err(|_| RuntimeError::Unavailable)?
                .ok_or(RuntimeError::Unavailable)?;
            let rows = store
                .registry_rows(&account_binding_for_pin(&account, &pin))
                .map_err(|_| RuntimeError::Unavailable)?;
            Ok(rows
                .into_iter()
                .filter_map(|row| computer(row, own_key))
                .collect())
        })
        .await
        .map_err(|_| RuntimeError::Unavailable)?
    }

    pub(super) fn fingerprint(&self) -> String {
        self.key.public().fingerprint()
    }

    /// This desktop's device credential for rendezvous device routes.
    pub(super) async fn device_token(
        &self,
        account: Option<String>,
    ) -> Option<zeroize::Zeroizing<String>> {
        let secrets = self.secrets.clone();
        tokio::task::spawn_blocking(move || {
            let credential = secrets.control_credential().ok()??;
            if let Some(account) = account
                && crate::secrets::token_account(&credential.device_token).ok()? != account
            {
                return None;
            }
            Some(zeroize::Zeroizing::new(credential.device_token.clone()))
        })
        .await
        .ok()?
    }

    pub(super) async fn until_stopped<F: Future>(&self, work: F) -> Option<F::Output> {
        self.stop.run_until_cancelled(work).await
    }

    pub(super) fn public_key_hex(&self) -> String {
        self.key.public().to_hex()
    }

    /// The account's id, as the store keeps it beside the account's signing
    /// key.
    pub(super) fn account_id(&self) -> Result<String, RuntimeError> {
        self.secrets
            .account_pin()
            .map_err(|_| RuntimeError::Unavailable)?
            .map(|(account, _)| account)
            .ok_or(RuntimeError::Unavailable)
    }

    /// The binding that names this account's signed device list in the store.
    pub(super) async fn account_binding(&self) -> Result<String, RuntimeError> {
        let secrets = self.secrets.clone();
        tokio::task::spawn_blocking(move || {
            let (account, pin) = secrets
                .account_pin()
                .map_err(|_| RuntimeError::Unavailable)?
                .ok_or(RuntimeError::Unavailable)?;
            Ok(account_binding_for_pin(&account, &pin))
        })
        .await
        .map_err(|_| RuntimeError::Unavailable)?
    }

    /// The link to a pinned computer, made on first use.
    pub(super) async fn link(&self, peer: PublicKey) -> Result<Arc<link::Link>, RuntimeError> {
        let (secrets, links) = (self.secrets.clone(), self.links.clone());
        tokio::task::spawn_blocking(move || {
            let (account, pin) = secrets
                .account_pin()
                .map_err(|_| RuntimeError::Unavailable)?
                .ok_or(RuntimeError::Unavailable)?;
            links.link(&account_binding_for_pin(&account, &pin), peer)
        })
        .await
        .map_err(|_| RuntimeError::Unavailable)?
    }

    /// Start a check of the account connection and of every link, and return
    /// without waiting for any of them. The library joins a check to one that
    /// is already running.
    pub(super) fn check_connections(&self) {
        let (relay, stop) = (self.relay.clone(), self.stop.clone());
        self.runtime.spawn(async move {
            tokio::select! {
                () = stop.cancelled() => {}
                _ = relay.check_now() => {}
            }
        });
        let _in_runtime = self.runtime.enter();
        look_and_check(self.links.clone(), true);
    }

    #[cfg(test)]
    pub(in crate::runtime) fn links(&self) -> &Links {
        &self.links
    }

    pub(super) fn relay(&self) -> (RelayControlHandle, Arc<dyn CloudSigner>) {
        (self.relay.clone(), self.key.clone())
    }

    pub(in crate::runtime) fn pairing(
        &self,
        hooks: Arc<dyn PairingHooks>,
    ) -> RemotePairing<FedStore> {
        RemotePairing::new(
            self.coordinator.clone(),
            self.key.clone(),
            Some(self.relay()),
            hooks,
        )
    }

    pub(super) async fn stop_and_wait(&self) {
        self.links.close();
        self.stop.cancel();
        let mut control = self.control.lock().await;
        if let Some(task) = control.as_mut() {
            let _ = task.await;
            *control = None;
        }
        self.coordinator.shutdown().await;
    }

    pub(super) fn abort(&self) {
        self.links.close();
        self.abort.abort();
    }
}

impl ControlCredentials for Secrets {
    fn credential(&self) -> Result<ControlCredential, ControlError> {
        self.control_credential()
            .map_err(|_| {
                ControlError::LocalCredential(
                    "The saved device credential could not be read".into(),
                )
            })?
            .ok_or(ControlError::NotEnrolled)
    }

    fn enrollment_changes(&self) -> Option<watch::Receiver<()>> {
        Some(self.subscribe_enrollment())
    }

    fn waiting_for_approval(&self) -> Result<bool, ControlError> {
        self.renewal_blocked().map_err(|_| {
            ControlError::LocalCredential("The saved enrollment could not be read".into())
        })
    }
}

type Boxed<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// The control connection's callbacks: the registry mirror's, a note of the
/// service saying this account was deleted (close code 4011, or a renewal
/// refused with `account_deleted`), a count of the account's deletion notices,
/// and whether the service and this app share a version. The control runner
/// ends on a deleted account, as it does for any account that lost cloud
/// access for good.
struct Hooks {
    mirror: RegistryMirror<registry::Store>,
    deleted: watch::Sender<bool>,
    ending: Ending,
    notices: watch::Sender<u64>,
    too_old: TooOld,
    proxy: ProxyReport,
}

/// Which way the proxy set on this computer is keeping the account's control
/// connection down. The library reports a proxy fault after two failed
/// attempts in a row and another status as soon as an attempt ends another way.
struct ProxyReport {
    report: watch::Sender<Option<AccountProxyFault>>,
}

impl ProxyReport {
    fn status(&self, status: ControlStatus) {
        let fault = match status {
            ControlStatus::ProxyFault(fault) => Some(proxy_fault_kind(fault)),
            _ => None,
        };
        self.report.send_if_modified(|held| {
            let changed = *held != fault;
            *held = fault;
            changed
        });
    }
}

fn proxy_fault_kind(fault: cortexkit_tls::Fault) -> AccountProxyFault {
    match fault {
        cortexkit_tls::Fault::ProxyUnreachable => AccountProxyFault::Unreachable,
        cortexkit_tls::Fault::ProxyRefused => AccountProxyFault::Refused,
        cortexkit_tls::Fault::ProxyWantsSignIn => AccountProxyFault::WantsSignIn,
        // `Other` and any fault added later: the proxy can't be used as set.
        _ => AccountProxyFault::Unusable,
    }
}

/// Whether the service and this app share a version of their protocol. Two
/// things say so by themselves: the connection when it is refused, and the
/// renewal of the saved sign-in. Neither ends the sign-in, which the updated
/// app goes on with.
struct TooOld {
    connection: Mutex<Option<OlderSide>>,
    renewal: watch::Receiver<Option<TerminalReason>>,
    report: watch::Sender<Option<OlderSide>>,
}

impl TooOld {
    fn connection(&self, status: ControlStatus) {
        let mut connection = self.connection.lock().unwrap();
        *connection = match status {
            ControlStatus::NoCommonVersion(older) => Some(older),
            _ => None,
        };
        self.tell(*connection);
    }

    async fn follow_renewal(&self) -> Infallible {
        let mut renewal = self.renewal.clone();
        while renewal.changed().await.is_ok() {
            self.tell(*self.connection.lock().unwrap());
        }
        std::future::pending().await
    }

    fn tell(&self, connection: Option<OlderSide>) {
        let refused = *self.renewal.borrow() == Some(TerminalReason::AppTooOld);
        set_too_old(
            &self.report,
            connection.or(refused.then_some(OlderSide::Us)),
        );
    }
}

// fed-client declares `ControlHooks` with `async_trait`, whose methods take
// these lifetimes and return a boxed future.
impl ControlHooks for Hooks {
    type Candidates = ();

    fn status(&self, status: ControlStatus) {
        self.ending.connection(status);
        self.too_old.connection(status);
        self.proxy.status(status);
    }

    fn apply_registry<'life0, 'life1, 'async_trait>(
        &'life0 self,
        account_binding: Option<&'life1 str>,
        local_key: PublicKey,
        update: RegistryUpdate,
    ) -> Boxed<'async_trait, Result<(), ControlError>>
    where
        'life0: 'async_trait,
        'life1: 'async_trait,
        Self: 'async_trait,
    {
        self.mirror
            .apply_registry(account_binding, local_key, update)
    }

    fn before_relay_open<'life0, 'async_trait>(
        &'life0 self,
        peer: PublicKey,
    ) -> Boxed<'async_trait, Result<(), RelayControlError>>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        self.mirror.before_relay_open(peer)
    }

    fn terminal<'life0, 'life1, 'async_trait>(
        &'life0 self,
        _account: &'life1 str,
        reason: TerminalReason,
    ) -> Boxed<'async_trait, bool>
    where
        'life0: 'async_trait,
        'life1: 'async_trait,
        Self: 'async_trait,
    {
        if reason == TerminalReason::AccountDeleted {
            self.deleted.send_replace(true);
        }
        if reason == TerminalReason::DeviceRemoved {
            self.ending.tell(crate::AccountEnded::Removed);
        }
        // Keep the runner's own ending: this app stops connecting for the
        // account rather than waiting for a new sign-in here.
        Box::pin(async { false })
    }

    /// Asks for the deletion's notices; fed-client then also tells the
    /// service that this device takes them (`account-deletion-v1`).
    fn account_deletion_notices(&self) -> bool {
        true
    }

    fn notice<'life0, 'life1, 'async_trait>(
        &'life0 self,
        _binding: Option<&'life1 str>,
        payload: SignedPayload,
    ) -> Boxed<'async_trait, Result<bool, ControlError>>
    where
        'life0: 'async_trait,
        'life1: 'async_trait,
        Self: 'async_trait,
    {
        if matches!(
            payload,
            SignedPayload::AccountDeletionPending(_) | SignedPayload::AccountDeletionResolved(_)
        ) {
            // A notice only says the deletion changed: the app reads the
            // current view itself, as the service asks.
            self.notices.send_modify(|count| *count += 1);
        }
        // Nothing durable records the notice, so no receipt goes back: the
        // service sends its latest notice again on the next connection,
        // which only leads to another read.
        Box::pin(async { Ok(false) })
    }
}

/// A refused renewal describes an ending only once the previously issued
/// sign-in no longer has a working control connection.
struct Ending {
    connected: Mutex<bool>,
    renewal: watch::Receiver<Option<TerminalReason>>,
    report: watch::Sender<Option<crate::AccountEnded>>,
}

impl Ending {
    fn connection(&self, status: ControlStatus) {
        let mut connected = self.connected.lock().unwrap();
        *connected = matches!(status, ControlStatus::Connected);
        self.check(*connected);
    }

    async fn follow_renewal(&self) -> Infallible {
        let mut renewal = self.renewal.clone();
        while renewal.changed().await.is_ok() {
            self.check(*self.connected.lock().unwrap());
        }
        std::future::pending().await
    }

    fn check(&self, connected: bool) {
        if !connected && let Some(reason) = self.renewal.borrow().as_ref().and_then(account_ended) {
            self.tell(reason);
        }
    }

    fn tell(&self, reason: crate::AccountEnded) {
        self.report.send_if_modified(|held| {
            let changed = *held != Some(reason);
            *held = Some(reason);
            changed
        });
    }
}

fn account_ended(reason: &TerminalReason) -> Option<crate::AccountEnded> {
    use crate::AccountEnded;
    match reason {
        TerminalReason::DeviceRemoved => Some(AccountEnded::Removed),
        TerminalReason::Revoked | TerminalReason::SignatureInvalid => {
            Some(AccountEnded::SignInEnded)
        }
        _ => None,
    }
}

#[cfg(test)]
#[test]
fn computers_account_ending_needs_a_final_service_reply() {
    use crate::AccountEnded;
    let (renewal, watch) = watch::channel(None);
    let ending = Ending {
        connected: Mutex::new(false),
        renewal: watch,
        report: watch::Sender::new(None),
    };
    ending.connection(ControlStatus::Unreachable);
    assert_eq!(*ending.report.borrow(), None);
    for (reason, shown) in [
        (TerminalReason::DeviceRemoved, AccountEnded::Removed),
        (TerminalReason::Revoked, AccountEnded::SignInEnded),
        (TerminalReason::SignatureInvalid, AccountEnded::SignInEnded),
    ] {
        ending.report.send_replace(None);
        renewal.send_replace(Some(reason));
        ending.connection(ControlStatus::Connected);
        assert_eq!(*ending.report.borrow(), None);
        ending.connection(ControlStatus::Unreachable);
        assert_eq!(*ending.report.borrow(), Some(shown));
    }
}

pub(super) fn control_config(control_url: &str) -> Option<RendezvousConfig> {
    let mut ws = Url::parse(control_url).ok()?;
    if !ws.username().is_empty() || ws.password().is_some() || ws.host().is_none() {
        return None;
    }
    let host = ws.host_str()?.trim_matches(['[', ']']);
    let insecure = cfg!(test)
        && (host == "localhost"
            || host
                .parse::<std::net::IpAddr>()
                .is_ok_and(|ip| ip.is_loopback()));
    let scheme = match ws.scheme() {
        "https" | "wss" => "wss",
        "http" | "ws" if insecure => "ws",
        _ => return None,
    };
    ws.set_scheme(scheme).ok()?;
    ws.set_path("/v1/ws");
    ws.set_query(None);
    ws.set_fragment(None);
    Some(RendezvousConfig {
        relay_base_url: relay_origin(&ws),
        control_url: ws.into(),
        allow_insecure_relay: scheme == "ws",
        allow_insecure_enrollment: insecure,
    })
}

fn relay_origin(control: &Url) -> String {
    // The relay shares the control host. Set its pin from configuration so
    // the client can check a grant's origin rather than trusting the grant alone.
    control.origin().ascii_serialization()
}

fn computer(row: RegistryRow, own_key: PublicKey) -> Option<ListedComputer> {
    let joined_again = row.reenrolled_after_tombstone;
    let target = listed(row, own_key)?;
    if target.direct.is_empty() && !target.relay {
        tracing::warn!(peer = %target.key.to_hex(), "Skipping a computer with no route for pairing");
        return None;
    }
    Some(ListedComputer {
        target,
        joined_again,
    })
}

/// A computer the device list says serves, other than this desktop, with the
/// routes its row offers, which may be none.
pub(super) fn listed(row: RegistryRow, own_key: PublicKey) -> Option<PairingTarget> {
    let key = PublicKey::from_hex(&row.x25519_pubkey_hex).ok()?;
    if key == own_key
        || !row
            .capabilities
            .iter()
            .any(|capability| capability == "fed-serve")
    {
        return None;
    }
    let mut direct = Vec::new();
    let mut relay = false;
    for candidate in row.candidates {
        match candidate.kind {
            CandidateKind::Lan | CandidateKind::Public => {
                if let Some(addr) = candidate
                    .addr
                    .filter(|addr| addr.parse::<SocketAddr>().is_ok())
                {
                    direct.push(addr);
                }
            }
            CandidateKind::Relay => relay = true,
        }
    }
    Some(PairingTarget {
        key,
        name: row.name,
        direct,
        relay,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A renewal the service refuses as too old counts by itself, also while
    /// the connection only reads as refused. It ends once a renewal works.
    #[test]
    fn a_renewal_or_a_connection_says_that_the_app_is_too_old() {
        let (refusal, renewal) = watch::channel(None);
        let (report, now) = watch::channel(None);
        let too_old = TooOld {
            connection: Mutex::new(None),
            renewal,
            report,
        };
        for (reason, status, expected) in [
            (None, ControlStatus::Refused, None),
            (
                Some(TerminalReason::AppTooOld),
                ControlStatus::Refused,
                Some(OlderSide::Us),
            ),
            (Some(TerminalReason::Revoked), ControlStatus::Refused, None),
            (
                None,
                ControlStatus::NoCommonVersion(OlderSide::Them),
                Some(OlderSide::Them),
            ),
            (None, ControlStatus::Connected, None),
            (
                None,
                ControlStatus::ProxyFault(cortexkit_tls::Fault::ProxyRefused),
                None,
            ),
        ] {
            refusal.send_replace(reason.clone());
            too_old.connection(status);
            assert_eq!(*now.borrow(), expected, "{reason:?} {status:?}");
        }
    }

    #[test]
    fn a_proxy_fault_is_reported_until_an_attempt_ends_another_way() {
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(FedStore::open(dir.path().join("fed.db")).unwrap());
        let key = Arc::new(DeviceKeypair::generate().unwrap());
        let (relay, _) = relay_control_channel();
        let (state, _) = watch::channel(RuntimeState::joined());
        let links = Arc::new(Links::new(
            store.clone(),
            key.clone(),
            Arc::new(ClientCoordinator::new(store.clone())),
            (relay, key),
            None,
        ));
        let mirror = RegistryMirror::new(Arc::new(registry::Store {
            store: store.clone(),
            links,
            state,
        }));
        let (too_old_report, _) = watch::channel(None);
        let (_refusal, renewal) = watch::channel(None);
        let (proxy_report, mut now) = watch::channel(None);
        let (deleted, _) = watch::channel(false);
        let (notices, _) = watch::channel(0);
        let hooks = Hooks {
            mirror,
            deleted,
            notices,
            too_old: TooOld {
                connection: Mutex::new(None),
                renewal: renewal.clone(),
                report: too_old_report,
            },
            ending: Ending {
                connected: Mutex::new(false),
                renewal,
                report: watch::Sender::new(None),
            },
            proxy: ProxyReport {
                report: proxy_report,
            },
        };
        let cases = [
            (
                cortexkit_tls::Fault::ProxyUnreachable,
                AccountProxyFault::Unreachable,
                "Alfonso can’t reach the proxy that’s set on this computer.",
            ),
            (
                cortexkit_tls::Fault::ProxyRefused,
                AccountProxyFault::Refused,
                "The proxy that’s set on this computer doesn’t let Alfonso reach your account.",
            ),
            (
                cortexkit_tls::Fault::ProxyWantsSignIn,
                AccountProxyFault::WantsSignIn,
                "The proxy that’s set on this computer wants a sign-in that Alfonso doesn’t have.",
            ),
            (
                cortexkit_tls::Fault::Other,
                AccountProxyFault::Unusable,
                "The proxy that’s set on this computer can’t be used. Check it in this computer’s network settings.",
            ),
        ];
        for (fault, kind, words) in cases {
            hooks.status(ControlStatus::ProxyFault(fault));
            assert_eq!(*now.borrow(), Some(kind));
            assert_eq!(crate::desktop::proxy_fault_words(kind), words);
            let _ = now.borrow_and_update();
            hooks.status(ControlStatus::ProxyFault(fault));
            assert!(!now.has_changed().unwrap(), "same fault wakes nobody");

            hooks.status(ControlStatus::Unreachable);
            assert_eq!(*now.borrow(), None, "another failure ends the proxy report");
        }
        for status in [
            ControlStatus::Connected,
            ControlStatus::Refused,
            ControlStatus::WaitingForApproval,
        ] {
            hooks.status(ControlStatus::ProxyFault(
                cortexkit_tls::Fault::ProxyUnreachable,
            ));
            hooks.status(status);
            assert_eq!(*now.borrow(), None, "{status:?} ends the proxy report");
        }
    }

    #[test]
    fn relay_origin_is_the_bare_configured_websocket_origin() {
        let config = control_config("https://rdv.example:8443/old?query=yes#fragment").unwrap();
        assert_eq!(config.control_url, "wss://rdv.example:8443/v1/ws");
        assert_eq!(config.relay_base_url, "wss://rdv.example:8443");
        assert!(!config.allow_insecure_relay);
        assert!(control_config("http://rdv.example").is_none());
    }
}
