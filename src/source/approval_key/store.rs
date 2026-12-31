//! This computer's approval and deposit keys (`alfonso-approval-key`), opened
//! on first need and used off the window's thread: each call may wait for
//! the system's own check of the person.

use std::sync::{Arc, Mutex};

use alfonso_approval_key::{
    self as keys, CheckOutcome, GuardKind, KeyError, KeyForm, KeyKind, KeyStore, Slot,
};
use alfonso_core::approval_registration::{self as registration, KeyFailure, Keys, MadeKey};
use alfonso_core::grant_approval;
use alfonso_core::log_line;
use alfonso_core::panes::approval_key::{System, check_reason};
use alfonso_core::panes::lasting::PRESS_ENOUGH;
use alfonso_core::permission_sign::Second;
use alfonso_core::second_key::{self, Statement};
use alfonso_core::wire::app_confirm::{self, Confirmed};
use alfonso_core::wire::paired_approval::local::LocalPlan;
use alfonso_core::wire::paired_approval::registration::ApprovalPublicKey;
use alfonso_core::wire::paired_approval::vault_kept::{
    SignRefusal, read_signature, read_signatures,
};
use alfonso_core::wire::setting_status::SigningInput;
use subc_client_rs::{AppConfirmAction, AppConfirmTargets};

use super::here::{HereLink, Step};
use super::keyboard::Keyboard;

/// The one key pair this app keeps per user account, whichever computers it
/// is registered with. On macOS it lives in the app's own keychain group,
/// so the development app keeps keys of its own.
pub(crate) fn slot() -> Slot {
    #[cfg(target_os = "macos")]
    let group = alfonso_core::instance::bundle_id().map(|id| format!("5R5846NBPW.{id}"));
    #[cfg(not(target_os = "macos"))]
    let group = None;
    Slot::new("io.cortexkit.alfonso.approval", "desktop", group)
}

/// How long the vault may take to make the second key at a press.
const MAKES_WITHIN: std::time::Duration = std::time::Duration::from_secs(5);

/// How to open the store, chosen when it is first needed.
#[derive(Clone)]
pub(crate) enum Opener {
    /// The system's own store. On Windows it needs the window Windows
    /// Hello's prompt belongs to, by its native handle.
    System {
        #[cfg_attr(
            not(windows),
            allow(dead_code, reason = "only Windows Hello needs a window")
        )]
        window: Option<usize>,
    },
    /// A test's store in memory, which never asks the person.
    #[cfg(test)]
    Memory(keys::memory::MemoryStore, KeyForm, GuardKind),
}

impl Opener {
    /// Whether the store can't be opened yet, only because this window has no
    /// native handle so far. That says nothing about the store.
    pub(super) fn waits_for_window(&self) -> bool {
        cfg!(windows) && matches!(self, Self::System { window: None })
    }

    fn open(&self) -> Result<KeyStore, KeyError> {
        match self {
            #[cfg(target_os = "macos")]
            Self::System { .. } => Ok(keys::macos::open()),
            #[cfg(target_os = "linux")]
            Self::System { .. } => Ok(keys::linux::open()),
            #[cfg(windows)]
            Self::System { window } => window
                .map(|hwnd| {
                    keys::windows::open_for_window_handle_with_creation_hook(hwnd, || {
                        super::keyboard::SYSTEM.wait();
                    })
                })
                .ok_or(KeyError::StoreUnavailable),
            #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
            Self::System { .. } => Err(KeyError::StoreUnavailable),
            #[cfg(test)]
            Self::Memory(store, form, guard) => Ok(store.open(*form, *guard)),
        }
    }
}

/// The store, opened once and shared by every job.
#[derive(Clone, Default)]
pub(crate) struct Store {
    held: Arc<Mutex<Option<KeyStore>>>,
    /// Supplies the answer after a memory store's prompt is built, without
    /// sending anything to a daemon. With no override the check succeeds.
    #[cfg(test)]
    pub(crate) check_in_memory: Option<MemoryCheck>,
    #[cfg(test)]
    pub(crate) played_keyboard: Option<Arc<Keyboard>>,
}

#[cfg(test)]
type MemoryCheck = Arc<dyn Fn(AppConfirmAction) -> CheckOutcome + Send + Sync>;

impl Store {
    pub(crate) fn keyboard(&self) -> Option<&Keyboard> {
        #[cfg(not(test))]
        {
            Some(&super::keyboard::SYSTEM)
        }
        #[cfg(test)]
        {
            self.played_keyboard.as_deref()
        }
    }

    fn get(&self, opener: &Opener) -> Result<KeyStore, KeyError> {
        let mut held = self.held.lock().map_err(|_| KeyError::Backend)?;
        if let Some(store) = &*held {
            return Ok(store.clone());
        }
        let store = opener.open()?;
        *held = Some(store.clone());
        Ok(store)
    }
}

/// What the store holds, as the registration rules see it, and whether
/// the approval key takes only the computer's password.
pub(crate) fn look(store: &Store, opener: &Opener) -> (Keys, Option<bool>) {
    let store = match store.get(opener) {
        Ok(store) => store,
        Err(error) => {
            let blocked = registration::Slot::Blocked(failure(error));
            return (
                Keys {
                    approval: blocked.clone(),
                    deposit: registration::Slot::Blocked(failure(error)),
                },
                None,
            );
        }
    };
    let slot = slot();
    let (approval, password_only) = match store.find_approval(&slot) {
        Ok(key) => (
            approval_slot(&key),
            Some(key.guard() == GuardKind::PasswordOnly),
        ),
        Err(error) => (missing(error), None),
    };
    let deposit = match store.find_deposit(&slot) {
        Ok(key) => registration::Slot::Found(*key.public().as_bytes()),
        Err(error) => missing(error),
    };
    (Keys { approval, deposit }, password_only)
}

fn approval_slot(key: &keys::ApprovalKey) -> registration::Slot<registration::ApprovalKey> {
    let bytes = key.public().as_bytes();
    let public = match key.form() {
        KeyForm::P256 => bytes.try_into().ok().map(ApprovalPublicKey::P256),
        KeyForm::Rsa2048 => Some(ApprovalPublicKey::Rsa(bytes)),
    };
    match public.and_then(|public| registration::ApprovalKey::from_public(public).ok()) {
        Some(key) => registration::Slot::Found(key),
        None => registration::Slot::Blocked(KeyFailure::UnsupportedApprovalForm),
    }
}

fn missing<K>(error: KeyError) -> registration::Slot<K> {
    match error {
        KeyError::Gone(_) => registration::Slot::Missing,
        KeyError::HalfMade(_) => registration::Slot::HalfMade(None),
        other => registration::Slot::Blocked(failure(other)),
    }
}

fn failure(error: KeyError) -> KeyFailure {
    match error {
        KeyError::NoStore => KeyFailure::NoStore,
        KeyError::StoreUnavailable | KeyError::Gone(_) => KeyFailure::LockedOrUnavailable,
        KeyError::CheckUnavailable => KeyFailure::CheckUnavailable,
        KeyError::CancelledOrDeclined => KeyFailure::Cancelled,
        KeyError::HalfMade(_) | KeyError::Backend => KeyFailure::Backend,
    }
}

/// Makes the key the rules asked for, or repairs a half-made one by
/// removing what is left of it first.
pub(crate) fn make(
    store: &Store,
    opener: &Opener,
    kind: registration::KeyKind,
    action: registration::KeyAction,
) -> Result<MadeKey, KeyFailure> {
    let store = store.get(opener).map_err(failure)?;
    let slot = slot();
    let stored = match kind {
        registration::KeyKind::Approval => KeyKind::Approval,
        registration::KeyKind::Deposit => KeyKind::Deposit,
    };
    if let registration::KeyAction::RepairHalfMade(_) = action {
        store.delete(&slot, stored).map_err(failure)?;
    }
    match kind {
        registration::KeyKind::Approval => {
            let key = store.make_approval_if_absent(&slot).map_err(failure)?;
            match approval_slot(&key) {
                registration::Slot::Found(key) => Ok(MadeKey::Approval(key)),
                _ => Err(KeyFailure::UnsupportedApprovalForm),
            }
        }
        registration::KeyKind::Deposit => {
            let key = store.make_deposit_if_absent(&slot).map_err(failure)?;
            Ok(MadeKey::Deposit(*key.public().as_bytes()))
        }
    }
}

/// A permission review can make an absent key but never repair a slot.
pub(super) fn make_grant_approval(
    store: &Store,
    opener: &Opener,
) -> Result<(registration::ApprovalKey, keys::KeyOrigin), KeyFailure> {
    let store = store.get(opener).map_err(failure)?;
    let (key, origin) = store.make_approval_with_origin(&slot()).map_err(failure)?;
    match approval_slot(&key) {
        registration::Slot::Found(key) => Ok((key, origin)),
        _ => Err(KeyFailure::UnsupportedApprovalForm),
    }
}

/// The removal of both keys, after the last computer they were registered
/// with let them go.
pub(crate) fn delete_both(store: &Store, opener: &Opener) -> Result<(), KeyError> {
    let store = store.get(opener)?;
    let slot = slot();
    store.delete(&slot, KeyKind::Approval)?;
    store.delete(&slot, KeyKind::Deposit)
}

/// How the daemon's own check is asked for, on a system whose key store
/// leaves the check to the app (Linux): over this app's connection, naming
/// the computer and what is asked. None where the daemon doesn't offer it.
#[derive(Clone)]
pub(crate) struct DaemonCheck {
    pub(crate) runtime: tokio::runtime::Handle,
    pub(crate) consumer: Arc<subc_client_rs::SubcConsumer>,
}

/// The way to this computer's Credential Vault, which signs on a computer
/// whose approval key it keeps: over this computer's own connection, while it
/// is still the one at `epoch`.
pub(super) struct VaultLink {
    pub(super) runtime: tokio::runtime::Handle,
    pub(super) link: Arc<dyn HereLink>,
    pub(super) epoch: u64,
}

/// Why a signature didn't come, beyond cancelled or failed, so the screen
/// can say it in the check's own terms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Unsigned {
    /// The person declined this computer's check.
    Declined,
    /// No check of the person could be shown.
    Unavailable,
    Failed,
}

/// Each check must name the operation that produced the signing input.
#[derive(PartialEq, Eq)]
enum Kind {
    Paired,
    Shared,
    /// A whole card: a permission's, or an automation's.
    Card,
    /// A change of settings on the computer named in the review.
    Settings,
}

impl Kind {
    /// Whether the signature must come from one exact registered key, which
    /// the store is then checked for before the person is asked.
    fn names_its_key(&self) -> bool {
        matches!(self, Self::Card | Self::Settings)
    }
}

/// What one check of the person covers beside the text itself.
enum Also<'a> {
    Nothing,
    /// The statement about the second key, which the check then names.
    SecondKey(&'a Statement),
    /// The other shared settings of the same press.
    Settings(&'a [&'a [u8]]),
}

/// The signature over the text, and one for each text beside it, none where
/// the check couldn't cover it.
type Signed = (Vec<u8>, Vec<Option<Vec<u8>>>);

/// Signs one approval after this computer's check of the person.
pub(crate) struct Signer {
    store: Store,
    opener: Opener,
    system: System,
    daemon: Option<DaemonCheck>,
    action: AppConfirmAction,
    kind: Kind,
    reason: String,
    /// Only a whole card's signer has one.
    vault: Option<VaultLink>,
    /// Why the last signature didn't come, read after the job.
    pub(crate) unsigned: Arc<Mutex<Option<Unsigned>>>,
}

impl Signer {
    /// For a shared spending limit, use the action built from the checked
    /// change, with no paired details. For a paired approval, also pass the
    /// original name and summary so the native prompt keeps its wording even
    /// when the daemon's action needs whitespace removed.
    pub(crate) fn new(
        store: Store,
        opener: Opener,
        system: System,
        daemon: Option<DaemonCheck>,
        action: AppConfirmAction,
        paired: Option<(&str, &str)>,
    ) -> Option<Self> {
        let (kind, reason) = match (&action, paired) {
            (AppConfirmAction::ApproveForComputer { .. }, Some((name, summary)))
                if app_confirm::approve_for_computer(name, summary) == action =>
            {
                (Kind::Paired, check_reason(name, summary))
            }
            (
                AppConfirmAction::ApproveGrant {
                    targets: AppConfirmTargets::EveryComputer,
                    summary,
                },
                None,
            ) => (Kind::Shared, format!("{summary} on all computers.")),
            (AppConfirmAction::ApproveGrant { targets, summary }, None) => {
                // Name the computers that will receive the bot permissions,
                // not the computer that filed the permission request.
                let scope = match targets {
                    AppConfirmTargets::Names(names) if (1..=6).contains(&names.len()) => {
                        let (last, rest) = names.split_last()?;
                        if rest.is_empty() {
                            last.clone()
                        } else {
                            format!("{} and {last}", rest.join(", "))
                        }
                    }
                    AppConfirmTargets::Count {
                        count: count @ 7..=64,
                    } => counted_scope(count),
                    _ => return None,
                };
                (Kind::Card, format!("Approve on {scope}: {summary}"))
            }
            _ => return None,
        };
        Some(Self {
            store,
            opener,
            system,
            daemon,
            action,
            kind,
            reason,
            vault: None,
            unsigned: Default::default(),
        })
    }

    /// The same signer, for a card that the vault behind `vault` may have to
    /// sign.
    pub(super) fn with_vault(self, vault: Option<VaultLink>) -> Self {
        Self { vault, ..self }
    }

    /// For the card whose one check asks for `facts`; none when that can't be
    /// asked. `filed` names the computer that filed it, which the daemon's
    /// own prompt says of an automation.
    pub(crate) fn for_card(
        store: Store,
        opener: Opener,
        system: System,
        daemon: Option<DaemonCheck>,
        facts: &grant_approval::ConfirmationFacts,
        filed: &str,
    ) -> Option<Self> {
        if facts.is_automation() {
            let reason = facts.summary();
            return Some(Self {
                action: app_confirm::approve_for_computer(filed, &reason),
                store,
                opener,
                system,
                daemon,
                kind: Kind::Card,
                reason,
                vault: None,
                unsigned: Default::default(),
            });
        }
        let action = app_confirm::approve_bot_permissions(facts);
        if matches!(
            action,
            AppConfirmAction::ApproveGrant {
                targets: AppConfirmTargets::EveryComputer,
                ..
            }
        ) {
            // Only the lifting of a "no" that holds on every computer. Not
            // all of them may be known here, so no words name them.
            return Some(Self {
                reason: facts.summary(),
                action,
                store,
                opener,
                system,
                daemon,
                kind: Kind::Card,
                vault: None,
                unsigned: Default::default(),
            });
        }
        let mut signer = Self::new(store, opener, system, daemon, action, None)?;
        if facts.signed_things() > 1 {
            signer.reason = fitted(signer.reason, &signer.action, facts.computers().len());
        }
        Some(signer)
    }

    /// For the statement about the second key, where the system asks at every
    /// signature.
    pub(super) fn for_second_key(
        store: Store,
        opener: Opener,
        system: System,
        daemon: Option<DaemonCheck>,
    ) -> Option<Self> {
        let here = alfonso_core::panes::approval_key::THIS_COMPUTER;
        let action = app_confirm::approve_for_computer(here, PRESS_ENOUGH);
        let paired = Some((here, PRESS_ENOUGH));
        let own = Self::new(store, opener, system, daemon, action, paired)?;
        Some(Self {
            kind: Kind::Card,
            ..own
        })
    }

    /// One Settings approval. The system prompt names the same computer
    /// as the review, even when the approval is given elsewhere.
    pub(crate) fn for_settings(
        store: Store,
        opener: Opener,
        system: System,
        daemon: Option<DaemonCheck>,
        title: &str,
        computer: Option<&str>,
    ) -> Option<Self> {
        let name = computer.unwrap_or(alfonso_core::panes::approval_key::THIS_COMPUTER);
        let action = app_confirm::approve_for_computer(name, title);
        let paired = Self::new(store, opener, system, daemon, action, Some((name, title)))?;
        Some(Self {
            kind: Kind::Settings,
            ..paired
        })
    }

    /// The private path to the key store's one raw signing call. Core creates
    /// each signing job only after it uses the person's press to authorize
    /// that operation once. Only the job can create the typed signing input.
    /// The one check also covers what `also` holds, of which a text comes back
    /// unsigned where it couldn't. `ready` says, just before the person is
    /// asked, whether the signature is still wanted.
    fn sign_bytes(
        &self,
        bytes: &[u8],
        also: Also<'_>,
        kind: Kind,
        public: Option<&[u8]>,
        ready: impl FnOnce() -> Result<(), Unsigned>,
        check: impl FnOnce() -> CheckOutcome,
    ) -> Result<Signed, Unsigned> {
        let result = if self.kind == kind && kind.names_its_key() == public.is_some() {
            self.sign_inner(bytes, also, public, ready, check)
        } else {
            log_line!("approval key: nothing signed, the text is for another kind of request");
            Err(Unsigned::Failed)
        };
        if let Err(why) = &result
            && let Ok(mut held) = self.unsigned.lock()
        {
            *held = Some(*why);
        }
        result
    }

    fn sign_inner(
        &self,
        bytes: &[u8],
        also: Also<'_>,
        public: Option<&[u8]>,
        ready: impl FnOnce() -> Result<(), Unsigned>,
        check: impl FnOnce() -> CheckOutcome,
    ) -> Result<Signed, Unsigned> {
        let (store, key) = approval_for_signing(&self.store, &self.opener)?;
        if public.is_some_and(|expected| key.public().as_bytes() != expected) {
            log_line!(
                "approval key: nothing signed, the store holds another key than the registered one"
            );
            return Err(Unsigned::Failed);
        }
        let sign = |also: &[&[u8]], reason: &str| {
            sign_with_check(
                &self.store,
                (&store, &key),
                bytes,
                also,
                reason,
                ready,
                check,
            )
        };
        match also {
            Also::Nothing => sign(&[], &self.reason),
            Also::Settings(others) => sign(others, &self.reason),
            Also::SecondKey(second) => {
                let own = self.reason.trim_end_matches('.');
                let reason = format!("{own}. {PRESS_ENOUGH}");
                sign(&[second.text()], &reason)
            }
        }
    }

    /// Whether the system asks the person at every signature, so that no
    /// check covers two texts.
    fn asks_each_time(&self) -> bool {
        approval_for_signing(&self.store, &self.opener)
            .is_ok_and(|(_, key)| key.guard() == GuardKind::WindowsHello)
    }

    /// The statement about the second key, which the vault here makes and
    /// keeps, for a press that offered it. None leaves the permission to be
    /// signed as without it.
    fn second_statement(&self, offer: &second_key::Offer) -> Option<Statement> {
        let vault = self.vault.as_ref()?;
        let call = vault.link.call(Step::SecondKey, offer.call(), vault.epoch);
        // The person waits for the check meanwhile, so a vault that takes long
        // is left out.
        let reply = vault
            .runtime
            .block_on(async { tokio::time::timeout(MAKES_WITHIN, call).await })
            .ok()?;
        offer.statement(reply.as_deref())
    }

    /// The check the daemon shows when the key store leaves the prompt to
    /// the app, and the daemon offers it.
    fn daemon_check(&self) -> CheckOutcome {
        let action = self.action.clone();
        self.check_result(action)
    }

    fn check_result(&self, action: AppConfirmAction) -> CheckOutcome {
        #[cfg(test)]
        if matches!(self.opener, Opener::Memory(..)) {
            return self
                .store
                .check_in_memory
                .as_ref()
                .map_or(CheckOutcome::Approved, |check| check(action));
        }
        confirm_with_daemon(self.system, self.daemon.as_ref(), action)
    }
}

fn approval_for_signing(
    store: &Store,
    opener: &Opener,
) -> Result<(KeyStore, keys::ApprovalKey), Unsigned> {
    let store = store.get(opener).map_err(|error| {
        log_line!("approval key: nothing signed, the key store didn't open: {error}");
        Unsigned::Unavailable
    })?;
    let key = store.find_approval(&slot()).map_err(|error| match error {
        KeyError::CancelledOrDeclined => Unsigned::Declined,
        _ => {
            log_line!("approval key: nothing signed, the key store didn't give the key: {error}");
            Unsigned::Failed
        }
    })?;
    Ok((store, key))
}

fn sign_with_check(
    store: &Store,
    (opened, key): (&KeyStore, &keys::ApprovalKey),
    bytes: &[u8],
    also: &[&[u8]],
    reason: &str,
    ready: impl FnOnce() -> Result<(), Unsigned>,
    check: impl FnOnce() -> CheckOutcome,
) -> Result<Signed, Unsigned> {
    // macOS and Windows ask inside the signing call, without the callback
    // Linux uses. Wait before either kind of prompt can take focus.
    if let Some(keyboard) = store.keyboard() {
        keyboard.wait();
    }
    ready()?;
    sign_checked(opened, key, bytes, also, reason, check)
}

/// Signs at once, without waiting for a quiet keyboard.
fn sign_checked(
    opened: &KeyStore,
    key: &keys::ApprovalKey,
    bytes: &[u8],
    also: &[&[u8]],
    reason: &str,
    check: impl FnOnce() -> CheckOutcome,
) -> Result<Signed, Unsigned> {
    let mut declined = false;
    let result = keys::sign_desktop_approval_texts(opened, key, bytes, also, reason, |_| {
        let outcome = check();
        declined = outcome == CheckOutcome::CancelledOrDeclined;
        outcome
    });
    result.map_err(|error| match error {
        KeyError::CancelledOrDeclined => Unsigned::Declined,
        KeyError::CheckUnavailable => Unsigned::Unavailable,
        _ if declined => Unsigned::Declined,
        _ => {
            log_line!("approval key: nothing signed after the check: {error}");
            Unsigned::Failed
        }
    })
}

fn confirm_with_daemon(
    system: System,
    daemon: Option<&DaemonCheck>,
    action: AppConfirmAction,
) -> CheckOutcome {
    let Some(daemon) = daemon.filter(|_| system == System::Linux) else {
        log_line!("approval key: no connection to ask the person through");
        return CheckOutcome::Unavailable;
    };
    let answer = daemon.runtime.block_on(daemon.consumer.app_confirm(action));
    match app_confirm::confirmed(&answer) {
        Confirmed::Yes => CheckOutcome::Approved,
        Confirmed::Declined => CheckOutcome::CancelledOrDeclined,
        Confirmed::Unavailable => {
            match &answer {
                Err(error) => log_line!("approval key: the person couldn't be asked: {error}"),
                Ok(_) => log_line!("approval key: an answer to the check this app doesn't know"),
            }
            CheckOutcome::Unavailable
        }
    }
}

/// A separate signing purpose: the key lookup does not expose bytes to sign
/// until core compares the job's opaque prompt and the registered slot key.
pub(super) struct ReviewSigner {
    pub(super) store: Store,
    pub(super) opener: Opener,
    pub(super) system: System,
    pub(super) daemon: Option<(DaemonCheck, u64)>,
    pub(super) prompt: alfonso_core::presence_approval::ReviewPrompt,
}

impl ReviewSigner {
    pub(super) fn with_check(
        &self,
        current: impl Fn() -> bool,
    ) -> impl alfonso_core::presence_approval::ReviewSigner {
        GuardedReviewSigner {
            signer: self,
            current,
        }
    }
}

struct GuardedReviewSigner<'a, F> {
    signer: &'a ReviewSigner,
    current: F,
}

impl<F: Fn() -> bool> alfonso_core::presence_approval::ReviewSigner for GuardedReviewSigner<'_, F> {
    fn sign(
        &self,
        input: alfonso_core::presence_approval::ReviewSigningInput<'_>,
    ) -> Result<Vec<u8>, alfonso_core::presence_approval::SignError> {
        use alfonso_core::presence_approval::SignError;
        let signer = self.signer;
        let (store, key) =
            approval_for_signing(&signer.store, &signer.opener).map_err(review_sign_error)?;
        let material = input
            .authorize(&signer.prompt, key.public().as_bytes())
            .map_err(|_| SignError::Failed)?;
        sign_with_check(
            &signer.store,
            (&store, &key),
            material.as_bytes(),
            &[],
            &material.check_reason(),
            || (self.current)().then_some(()).ok_or(Unsigned::Failed),
            || {
                let action = material.app_confirm_action();
                #[cfg(test)]
                if matches!(signer.opener, Opener::Memory(..))
                    && let Some(check) = &signer.store.check_in_memory
                {
                    return check(action);
                }
                let daemon = signer.daemon.as_ref().and_then(|(daemon, epoch)| {
                    (daemon.consumer.current_epoch() == *epoch).then_some(daemon)
                });
                let outcome = confirm_with_daemon(signer.system, daemon, action);
                if signer
                    .daemon
                    .as_ref()
                    .is_some_and(|(daemon, epoch)| daemon.consumer.current_epoch() != *epoch)
                {
                    CheckOutcome::Unavailable
                } else {
                    outcome
                }
            },
        )
        .map(|(signature, _)| signature)
        .map_err(review_sign_error)
    }
}

fn review_sign_error(why: Unsigned) -> alfonso_core::presence_approval::SignError {
    use alfonso_core::presence_approval::SignError;
    match why {
        Unsigned::Declined => SignError::Cancelled,
        _ => SignError::Failed,
    }
}

impl alfonso_core::presence_approval::Signer for Signer {
    fn sign(
        &self,
        input: alfonso_core::presence_approval::SigningInput,
    ) -> Result<Vec<u8>, alfonso_core::presence_approval::SignError> {
        use alfonso_core::presence_approval::SignError;
        self.sign_bytes(
            input.as_bytes(),
            Also::Nothing,
            Kind::Paired,
            None,
            || Ok(()),
            || self.daemon_check(),
        )
        .map(|(signature, _)| signature)
        .map_err(|why| match why {
            Unsigned::Declined => SignError::Cancelled,
            _ => SignError::Failed,
        })
    }
}

impl alfonso_core::vault_card_approval::Signer for Signer {
    fn sign(
        &self,
        input: alfonso_core::vault_card_approval::SigningInput<'_>,
    ) -> Result<Vec<u8>, alfonso_core::vault_card_approval::SignError> {
        use alfonso_core::vault_card_approval::SignError;
        self.sign_bytes(
            input.as_bytes(),
            Also::Nothing,
            Kind::Paired,
            None,
            || Ok(()),
            || self.daemon_check(),
        )
        .map(|(signature, _)| signature)
        .map_err(|why| match why {
            Unsigned::Declined => SignError::Cancelled,
            _ => SignError::Failed,
        })
    }
}

/// A paired computer's fleet card, signed for that computer as its other
/// paired approvals are, after the same check of the person.
impl alfonso_core::fleet_secret_card::paired::Signer for Signer {
    fn sign(
        &self,
        input: alfonso_core::fleet_secret_card::paired::SigningInput<'_>,
    ) -> Result<Vec<u8>, alfonso_core::fleet_secret_card::paired::SignError> {
        use alfonso_core::fleet_secret_card::paired::SignError;
        self.sign_bytes(
            input.as_bytes(),
            Also::Nothing,
            Kind::Paired,
            None,
            || Ok(()),
            || self.daemon_check(),
        )
        .map(|(signature, _)| signature)
        .map_err(|why| match why {
            Unsigned::Declined => SignError::Cancelled,
            Unsigned::Unavailable => SignError::Unavailable,
            Unsigned::Failed => SignError::Failed,
        })
    }
}

/// Shared settings may arrive as separate signing texts or one list. One check
/// covers the press except on Windows Hello, which asks at every signature.
/// A refusal of any check leaves nothing to send.
impl alfonso_core::wire::setting_status::Signer for Signer {
    fn sign(
        &self,
        input: SigningInput<'_>,
    ) -> Result<Vec<u8>, alfonso_core::vault_card_approval::SignError> {
        let mut signed = self.sign_each(vec![input], &|| true)?;
        signed
            .pop()
            .ok_or(alfonso_core::vault_card_approval::SignError::Failed)
    }

    fn sign_each(
        &self,
        inputs: Vec<SigningInput<'_>>,
        wanted: &dyn Fn() -> bool,
    ) -> Result<Vec<Vec<u8>>, alfonso_core::vault_card_approval::SignError> {
        use alfonso_core::vault_card_approval::SignError;
        let texts: Vec<&[u8]> = inputs.iter().map(SigningInput::as_bytes).collect();
        let at_once = if texts.len() > 1 && self.asks_each_time() {
            1
        } else {
            texts.len().max(1)
        };
        let mut all = Vec::with_capacity(texts.len());
        for group in texts.chunks(at_once) {
            let (first, others) = group.split_first().ok_or(SignError::Failed)?;
            let check = || {
                let outcome = self.daemon_check();
                if wanted() {
                    outcome
                } else {
                    CheckOutcome::CancelledOrDeclined
                }
            };
            let signed = self.sign_bytes(
                first,
                Also::Settings(others),
                Kind::Shared,
                None,
                || wanted().then_some(()).ok_or(Unsigned::Declined),
                check,
            );
            let (own, others) = signed.map_err(|why| match why {
                Unsigned::Declined => SignError::Cancelled,
                _ => SignError::Failed,
            })?;
            all.push(own);
            for other in others {
                all.push(other.ok_or(SignError::Failed)?);
            }
        }
        Ok(all)
    }
}

impl alfonso_core::settings_card_approval::Signer for Signer {
    fn sign(
        &self,
        input: alfonso_core::settings_card_approval::SigningInput<'_>,
    ) -> Result<Vec<u8>, alfonso_core::settings_card_approval::SignError> {
        use alfonso_core::settings_card_approval::SignError;
        self.sign_bytes(
            input.as_bytes(),
            Also::Nothing,
            Kind::Settings,
            Some(input.public()),
            || Ok(()),
            || self.daemon_check(),
        )
        .map(|(signature, _)| signature)
        .map_err(|why| match why {
            Unsigned::Declined => SignError::Cancelled,
            Unsigned::Unavailable => SignError::Unavailable,
            Unsigned::Failed => SignError::Failed,
        })
    }
}

/// The most characters the check for a card with several records shows.
const CHECK_TEXT: usize = 200;

/// `reason`, or when it is longer than [`CHECK_TEXT`] the same with its
/// `computers` counted: up to six long names can leave the question no room.
/// The daemon lays its own prompt out and refuses a count of so few
/// computers, so only this app's own text counts them.
fn fitted(reason: String, action: &AppConfirmAction, computers: usize) -> String {
    match action {
        AppConfirmAction::ApproveGrant { summary, .. } if reason.chars().count() > CHECK_TEXT => {
            format!("Approve on {}: {summary}", counted_scope(computers))
        }
        _ => reason,
    }
}

fn counted_scope(count: impl std::fmt::Display) -> String {
    format!("the {count} computers listed in the app")
}

/// Has the vault ask the person and sign what `call` holds, once. A lost
/// answer isn't asked for again: the person would be asked twice.
fn signed_by_the_vault(
    vault: Option<&VaultLink>,
    call: LocalPlan,
) -> Result<Vec<u8>, grant_approval::SignError> {
    use grant_approval::SignError;
    let vault = vault.ok_or(SignError::Failed)?;
    let reply = vault
        .runtime
        .block_on(vault.link.call(Step::VaultSign, call, vault.epoch));
    read_signature(reply.as_deref()).map_err(unsigned_by_the_vault)
}

fn unsigned_by_the_vault(why: SignRefusal) -> grant_approval::SignError {
    use grant_approval::SignError;
    if why != SignRefusal::Declined {
        log_line!("approval key: the vault didn't sign an answer: {why:?}");
    }
    match why {
        SignRefusal::Declined => SignError::Cancelled,
        SignRefusal::PresenceUnavailable | SignRefusal::StoreError => SignError::Unavailable,
        SignRefusal::PasswordMissing => SignError::NoPassword,
        SignRefusal::KeyMissing | SignRefusal::NotServed => SignError::KeyGone,
        SignRefusal::NotSignable => SignError::NotSignable,
        SignRefusal::Refused(_) | SignRefusal::NotSent | SignRefusal::Lost => SignError::Failed,
    }
}

/// Signs one text for a whole card, after one check of the person. The
/// registered key decides who asks and signs: the system's store with this
/// app, or the Credential Vault with the CortexKit service.
impl grant_approval::Signer for Signer {
    fn sign(
        &self,
        input: grant_approval::SigningInput<'_>,
    ) -> Result<Vec<u8>, grant_approval::SignError> {
        use grant_approval::SignError;
        if !app_confirm::asks_for(&self.action, input.confirmation()) {
            return Err(SignError::Failed);
        }
        if !input.is_reserved() {
            return Err(SignError::Cancelled);
        }
        if let Some(call) = input.vault_call() {
            return signed_by_the_vault(self.vault.as_ref(), call);
        }
        // The card can be given back while the person is asked: then nothing
        // is signed, whatever they answered.
        let check = || {
            let outcome = self.daemon_check();
            if input.is_reserved() {
                outcome
            } else {
                CheckOutcome::CancelledOrDeclined
            }
        };
        self.sign_bytes(
            input.text(),
            Also::Nothing,
            Kind::Card,
            Some(input.public()),
            || input.is_reserved().then_some(()).ok_or(Unsigned::Declined),
            check,
        )
        .map(|(signature, _)| signature)
        .map_err(|why| match why {
            Unsigned::Declined => SignError::Cancelled,
            Unsigned::Unavailable => SignError::Unavailable,
            Unsigned::Failed => SignError::Failed,
        })
    }
}

/// Signs what the Permissions page's dialog or an approval card showed, as a
/// permission card is signed. Either can close while the person is asked:
/// then nothing is signed, whatever they answered.
///
/// A card's everyday permission may be one that the second key signs, which
/// the vault keeps and asks nobody for; or its check may set that key up.
/// Nothing that goes wrong with that costs the permission.
impl alfonso_core::permission_sign::Signer for Signer {
    fn sign(
        &self,
        input: alfonso_core::permission_sign::SigningInput<'_>,
    ) -> Result<Vec<u8>, grant_approval::SignError> {
        self.sign_with_second(input).map(|(signature, _)| signature)
    }

    fn sign_with_second(
        &self,
        input: alfonso_core::permission_sign::SigningInput<'_>,
    ) -> Result<(Vec<u8>, Option<Second>), grant_approval::SignError> {
        use grant_approval::SignError;
        if !app_confirm::asks_for(&self.action, input.confirmation()) {
            return Err(SignError::Failed);
        }
        let statement = input
            .second_key()
            .and_then(|offer| self.second_statement(offer));
        if !input.is_wanted() {
            return Err(SignError::Cancelled);
        }
        let call = |second: Option<&Statement>| input.vault_call(second);
        if let Some(both) = call(statement.as_ref()) {
            let vault = self.vault.as_ref();
            return match statement {
                None => signed_by_the_vault(vault, both).map(|signature| (signature, None)),
                Some(statement) => {
                    both_by_the_vault(vault, both, || call(None)).map(|(signature, second)| {
                        let signed = second.map(|second| Second::Signed(statement, second));
                        (signature, signed)
                    })
                }
            };
        }
        let check = || {
            let outcome = self.daemon_check();
            if input.is_wanted() {
                outcome
            } else {
                CheckOutcome::CancelledOrDeclined
            }
        };
        let later = statement.is_some() && self.asks_each_time();
        let second = statement.as_ref().filter(|_| !later);
        let signed = self.sign_bytes(
            input.text(),
            second.map_or(Also::Nothing, Also::SecondKey),
            Kind::Card,
            Some(input.public()),
            || input.is_wanted().then_some(()).ok_or(Unsigned::Declined),
            check,
        );
        let (signature, mut own) = signed.map_err(|why| match why {
            Unsigned::Declined => SignError::Cancelled,
            Unsigned::Unavailable => SignError::Unavailable,
            Unsigned::Failed => SignError::Failed,
        })?;
        let second = match (statement, own.pop().flatten()) {
            (Some(statement), Some(own)) => Some(Second::Signed(statement, own)),
            (Some(statement), None) if later => Some(Second::Ask(statement)),
            _ => None,
        };
        Ok((signature, second))
    }
}

/// Has the vault sign a permission and the statement about the second key
/// after one question. A vault that doesn't know the statement refuses the
/// call before it asks anybody, and gets `alone`, the permission's own.
fn both_by_the_vault(
    vault: Option<&VaultLink>,
    both: LocalPlan,
    alone: impl FnOnce() -> Option<LocalPlan>,
) -> Result<(Vec<u8>, Option<Vec<u8>>), grant_approval::SignError> {
    use grant_approval::SignError;
    let link = vault.ok_or(SignError::Failed)?;
    let call = link.link.call(Step::VaultSign, both, link.epoch);
    let reply = link.runtime.block_on(call);
    match read_signatures(reply.as_deref()) {
        Ok(signed) => Ok(signed),
        Err(why) if refused_unasked(&why) => {
            log_line!("second key: the vault doesn't sign its statement: {why:?}");
            let alone = alone().ok_or(SignError::Failed)?;
            signed_by_the_vault(vault, alone).map(|signature| (signature, None))
        }
        Err(why) => Err(unsigned_by_the_vault(why)),
    }
}

/// Whether the vault gave the refusal `why` before it asked the person, so
/// that the permission alone may still be signed with one question.
fn refused_unasked(why: &SignRefusal) -> bool {
    match why {
        SignRefusal::Refused(code) => code == "invalid_params",
        SignRefusal::NotSignable | SignRefusal::KeyMissing => true,
        _ => false,
    }
}

/// Signs the statement about the second key after a question of its own,
/// where the system asks at every signature.
impl alfonso_core::second_key::Signer for Signer {
    fn sign(&self, input: second_key::SigningInput<'_>) -> Option<Vec<u8>> {
        let check = || self.daemon_check();
        self.sign_bytes(
            input.text(),
            Also::Nothing,
            Kind::Card,
            Some(input.public()),
            || Ok(()),
            check,
        )
        .ok()
        .map(|(signature, _)| signature)
    }
}

/// A signature by the approval key in `memory`, which a test gives to a
/// stand-in for the Credential Vault, and the key's public half.
#[cfg(test)]
pub(crate) fn test_vault_signature(
    memory: &keys::memory::MemoryStore,
    bytes: &[u8],
) -> (Vec<u8>, Vec<u8>) {
    let store = memory.open(KeyForm::P256, GuardKind::PasswordOnly);
    let key = store.make_approval_if_absent(&slot()).unwrap();
    let signed = sign_checked(&store, &key, bytes, &[], "test", || CheckOutcome::Approved);
    (signed.unwrap().0, key.public().as_bytes().to_vec())
}

#[cfg(test)]
tests_in! { source: mod tests; }
