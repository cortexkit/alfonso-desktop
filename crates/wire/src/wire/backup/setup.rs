//! Turning on backup for a computer: `setup`, the member of
//! `backup.overview` and its watch that says how that stands, and the three
//! operations that change it. `engram.backup_enable` starts an account's
//! first backup with a storage limit, `engram.backup_join` uses the backups
//! the account already has, and `engram.backup_enable_cancel` stops either.
//! Each answers `{setup}`, the same object as on the overview, and some
//! refusals carry the current one in `detail.setup`.
//!
//! engram leaves out what it doesn't know. Its list of the account's other
//! computers can be missing, which means the list isn't known yet, or empty,
//! which means that no paired computer has the backups: the two stay apart
//! here.

use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::{Failure, Request, answer};
use crate::{gate::Operation, wire::Op};

/// The computer the app runs on, as a gate operation names it. A paired one
/// is named by its fingerprint, which is never this word.
pub const THIS_COMPUTER: &str = "this computer";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Setup {
    pub state: State,
    /// Backup is off here, and engram hasn't heard from the account yet
    /// whether it has backups already. It says so for a moment after a start;
    /// an engram from before it did leaves it out.
    pub checking: bool,
    /// Whether the account may start a first backup. engram leaves it out for
    /// an account that has backups, and an engram from before it did never
    /// says it.
    pub invitation: Invitation,
    pub reason: Option<Reason>,
    /// The key of the attempt that runs, or of the last one.
    pub request_key: Option<String>,
    pub quota_bytes: Option<u64>,
    pub confirm_by_ms: Option<i64>,
    /// When the account's deleted backup is gone, beside
    /// [`Reason::OldBackupCleanup`]. Backup can't be turned on before.
    pub cleanup_until_ms: Option<i64>,
    /// When engram asks again by itself, with [`Reason::AskedTooOften`].
    pub retry_at_ms: Option<i64>,
    pub first_computer: Option<First>,
    /// The paired computers that have the account's backups. None while that
    /// isn't known, which is not an empty list: only an empty one means
    /// that the person has to pair a computer first.
    pub computers: Option<Vec<PairedComputer>>,
    /// This computer lost its keys, and no other one is in the backup that
    /// could give it new ones. engram knows that from the account's own
    /// list, so an empty [`Self::computers`] never stands for it.
    pub alone: bool,
    /// Only this computer itself can answer the question (`onlyHere`): neither
    /// another computer nor a phone can. engram sends it while a computer
    /// that shares its backup entry with another one asks on itself.
    pub only_here: bool,
    /// The other computer the person is asked on, as an empty name when
    /// engram can't name it.
    pub waiting_for: Option<String>,
    /// Which computer [`Self::waiting_for`] is, by the id Connected Devices has
    /// for it. An engram before 0.1.10 never says it.
    pub waiting_for_id: Option<String>,
    /// Backups that were made on this computer and never uploaded, beside
    /// [`State::Removed`], [`State::KeysLost`] and [`State::Copied`]. Absent
    /// when none wait, and from an engram older than this member.
    pub waiting_backups: Option<WaitingBackups>,
    pub offer: Option<Offer>,
}

/// What the account service said about cloud backup for the account. Anything
/// but a clear yes offers no first backup.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Invitation {
    Invited,
    NotInvited,
    #[default]
    Unknown,
}

/// Backups that can't be uploaded any more, because the computer isn't in the
/// account's backup as it was. A new one takes their place once it's back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WaitingBackups {
    pub count: u64,
    pub newest_at_ms: Option<i64>,
}

/// What starts turning on backup: a first backup with a storage limit,
/// the use of the backups the account already has, or a backup of this
/// computer's own apart from one whose entry it shares.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Start {
    TurnOn {
        quota_bytes: u64,
    },
    /// `computer` hands over the keys, by its id in [`Setup::computers`].
    /// engram would pick the first ready one itself, but after a try that
    /// failed because of that computer it would pick the same one again.
    Join {
        computer: String,
    },
    /// Give a computer that shares its backup entry with a copied one a
    /// backup of its own: `engram.backup_join` with a `requestKey` alone and
    /// no `computer`. This computer asks the person itself.
    Own,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairedComputer {
    pub id: String,
    pub name: Option<String>,
    pub state: ComputerState,
    pub last_seen_ms: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComputerState {
    Ready,
    Away,
    Unavailable,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Off,
    NeedsCredit,
    NeedsAccount,
    NeedsRecoveryKey,
    WaitingForPerson,
    SettingUp,
    On,
    NeedsApproval,
    /// The person took this computer out of the backup.
    Removed,
    /// This computer was backed up and has no keys for it any more.
    KeysLost,
    /// Another computer is backing up under this computer's entry in the
    /// account's backups, after a copied disk or moved computer, so backups
    /// here are refused until this one gets a backup of its own.
    Copied,
    Failed,
    Unknown,
}

impl State {
    /// Whether the computer was in the account's backup before, and comes
    /// back the way another computer joins.
    pub fn returns(self) -> bool {
        matches!(self, Self::Removed | Self::KeysLost)
    }

    /// Whether the account has no backup yet, and this is what stands before
    /// its first one.
    pub fn before_the_first(self) -> bool {
        matches!(
            self,
            Self::Off | Self::NeedsAccount | Self::NeedsCredit | Self::NeedsRecoveryKey
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    Declined,
    TimedOut,
    NobodyCanConfirm,
    Cancelled,
    ComputerAway,
    NotPaired,
    Interrupted,
    /// The computer that was asked knows another history of the account than
    /// this one does. Another computer may know the same.
    ComputersDisagree,
    UpdateRequired,
    AccountNotActive,
    /// The account service turned the first backup down: the account isn't
    /// invited. Another try answers the same.
    NotInvited,
    VaultUnavailable,
    CloudUnavailable,
    /// The proxy set on the computer that turns on backup stands between it
    /// and the cloud: it doesn't answer, doesn't let engram through, or
    /// wants a sign-in.
    CloudProxyUnreachable,
    CloudProxyRefused,
    CloudProxySignIn,
    /// The computer that was asked takes no request for a while, because
    /// several of the last ones weren't allowed there.
    AskedTooOften,
    /// The person deleted the account's backup, and it is still being removed.
    OldBackupCleanup,
    Internal,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct First {
    pub name: Option<String>,
    /// The id Connected Devices has for it, where engram knows it.
    pub fingerprint: Option<String>,
    pub since_ms: Option<i64>,
}

/// What the service charges, and the account's credit. No page shows it yet:
/// what a month of backups costs isn't settled.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub currency: String,
    pub storage_per_gb_month_nanos: i64,
    pub credit_nanos: Option<i64>,
}

/// Reads one `setup` object. A state or a reason this app doesn't know is
/// kept as unknown beside the rest, a row of `computers` it can't read is
/// logged and left out, and so are prices and waiting backups it can't
/// read; anything else malformed fails the whole object.
pub fn setup(value: Value) -> Result<Setup, String> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Raw {
        state: String,
        checking: Option<bool>,
        // Absent for an account that has backups, and from an older engram.
        invitation: Option<Value>,
        reason: Option<String>,
        request_key: Option<String>,
        quota_bytes: Option<u64>,
        confirm_by_ms: Option<i64>,
        cleanup_until_ms: Option<i64>,
        retry_at_ms: Option<i64>,
        first_computer: Option<RawFirst>,
        computers: Option<Vec<Value>>,
        // Only an engram that knows it, and only while it is so, says it.
        alone: Option<bool>,
        only_here: Option<bool>,
        waiting_for: Option<RawWaitingFor>,
        waiting_backups: Option<Value>,
        offer: Option<Value>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct RawFirst {
        name: Option<String>,
        fingerprint: Option<String>,
        since_ms: Option<i64>,
    }
    #[derive(Deserialize)]
    struct RawWaitingFor {
        name: Option<String>,
        fingerprint: Option<String>,
    }
    let raw: Raw = serde_json::from_value(value).map_err(|error| error.to_string())?;
    Ok(Setup {
        state: state(&raw.state),
        checking: raw.checking == Some(true),
        invitation: match raw.invitation.as_ref().and_then(Value::as_str) {
            Some("invited") => Invitation::Invited,
            Some("not_invited") => Invitation::NotInvited,
            _ => Invitation::Unknown,
        },
        reason: raw.reason.as_deref().map(reason),
        request_key: raw.request_key,
        quota_bytes: raw.quota_bytes,
        confirm_by_ms: raw.confirm_by_ms,
        cleanup_until_ms: raw.cleanup_until_ms,
        retry_at_ms: raw.retry_at_ms,
        first_computer: raw.first_computer.map(|first| First {
            name: first.name,
            fingerprint: first.fingerprint,
            since_ms: first.since_ms,
        }),
        computers: raw
            .computers
            .map(|rows| rows.into_iter().filter_map(paired_computer).collect()),
        alone: raw.alone == Some(true),
        only_here: raw.only_here == Some(true),
        waiting_for_id: raw
            .waiting_for
            .as_ref()
            .and_then(|waiting| waiting.fingerprint.clone()),
        // Another computer is asked even when engram can't name it, and only
        // a join asks one, so an unnamed one stays as an empty name.
        waiting_for: raw
            .waiting_for
            .map(|waiting| waiting.name.unwrap_or_default()),
        waiting_backups: raw.waiting_backups.and_then(waiting_backups),
        offer: raw.offer.and_then(offer),
    })
}

fn state(word: &str) -> State {
    match word {
        "off" => State::Off,
        "needs_credit" => State::NeedsCredit,
        "needs_account" => State::NeedsAccount,
        "needs_recovery_key" => State::NeedsRecoveryKey,
        "waiting_for_person" => State::WaitingForPerson,
        "setting_up" => State::SettingUp,
        "on" => State::On,
        "needs_approval" => State::NeedsApproval,
        "removed" => State::Removed,
        "keys_lost" => State::KeysLost,
        "copied" => State::Copied,
        "failed" => State::Failed,
        other => {
            log_line!("backup: a setup state this app doesn't know: {other:?}");
            State::Unknown
        }
    }
}

fn reason(word: &str) -> Reason {
    match word {
        "declined" => Reason::Declined,
        "timed_out" => Reason::TimedOut,
        "nobody_can_confirm" => Reason::NobodyCanConfirm,
        "cancelled" => Reason::Cancelled,
        "computer_away" => Reason::ComputerAway,
        "not_paired" => Reason::NotPaired,
        "interrupted" => Reason::Interrupted,
        "computers_disagree" => Reason::ComputersDisagree,
        "update_required" => Reason::UpdateRequired,
        "account_not_active" => Reason::AccountNotActive,
        "not_invited" => Reason::NotInvited,
        "vault_unavailable" => Reason::VaultUnavailable,
        "cloud_unavailable" => Reason::CloudUnavailable,
        "cloud_proxy_unreachable" => Reason::CloudProxyUnreachable,
        "cloud_proxy_refused" => Reason::CloudProxyRefused,
        "cloud_proxy_sign_in" => Reason::CloudProxySignIn,
        "asked_too_often" => Reason::AskedTooOften,
        "old_backup_cleanup" => Reason::OldBackupCleanup,
        "internal" => Reason::Internal,
        other => {
            log_line!("backup: a setup reason this app doesn't know: {other:?}");
            Reason::Unknown
        }
    }
}

/// One row of `computers`, or nothing for one this app can't read.
fn paired_computer(row: Value) -> Option<PairedComputer> {
    #[derive(Deserialize)]
    #[serde(rename_all = "snake_case")]
    enum RawState {
        Ready,
        Away,
        Unavailable,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Raw {
        id: String,
        name: Option<String>,
        state: RawState,
        last_seen_ms: Option<i64>,
    }
    match serde_json::from_value::<Raw>(row.clone()) {
        Ok(raw) => Some(PairedComputer {
            id: raw.id,
            name: raw.name,
            state: match raw.state {
                RawState::Ready => ComputerState::Ready,
                RawState::Away => ComputerState::Away,
                RawState::Unavailable => ComputerState::Unavailable,
            },
            last_seen_ms: raw.last_seen_ms,
        }),
        Err(error) => {
            log_line!("backup: left out a setup computer this app cannot read ({error}): {row}");
            None
        }
    }
}

/// The backups that wait, or nothing when that can't be read.
fn waiting_backups(value: Value) -> Option<WaitingBackups> {
    let read = serde_json::from_value(value.clone()).ok();
    if read.is_none() {
        log_line!("backup: left out waiting backups this app cannot read: {value}");
    }
    read
}

/// The prices, or nothing when they can't be read: the setup goes on without
/// them, as it does when engram doesn't know them.
fn offer(value: Value) -> Option<Offer> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Raw {
        currency: String,
        storage_per_gb_month_nanos: Value,
        credit_nanos: Option<Value>,
    }
    // engram records amounts as decimal strings, so that a large one keeps
    // every digit on its way through JSON.
    fn nanos(value: &Value) -> Option<i64> {
        match value {
            Value::String(digits) => digits.parse().ok(),
            Value::Number(number) => number.as_i64(),
            _ => None,
        }
    }
    let read = |value: Value| {
        let raw: Raw = serde_json::from_value(value).ok()?;
        Some(Offer {
            storage_per_gb_month_nanos: nanos(&raw.storage_per_gb_month_nanos)?,
            credit_nanos: match raw.credit_nanos {
                Some(credit) => Some(nanos(&credit)?),
                None => None,
            },
            currency: raw.currency,
        })
    };
    let read = read(value.clone());
    if read.is_none() {
        log_line!("backup: left out backup prices this app cannot read: {value}");
    }
    read
}

/// The overview's `setup`. One this app can't read still says that this
/// engram turns on backup, so it shows as an unknown state, which offers
/// nothing to press, and the rest of the overview stays.
pub(super) fn member<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Setup>, D::Error> {
    let Some(value) = Option::<Value>::deserialize(from)? else {
        return Ok(None);
    };
    Ok(Some(setup(value).unwrap_or_else(|error| {
        log_line!("backup: the overview's setup could not be read: {error}");
        Setup {
            state: State::Unknown,
            ..Setup::default()
        }
    })))
}

/// The setup in the answer of one of the three operations.
pub fn setup_answer(result: Result<Vec<u8>, CallError>) -> Result<Setup, Failure> {
    #[derive(Deserialize)]
    struct Raw {
        setup: Value,
    }
    let raw: Raw = answer(result, "setup")?;
    setup(raw.setup).map_err(|error| {
        log_line!("backup: the answer's setup could not be read: {error}");
        Failure::Unreadable
    })
}

/// The current setup a refusal carries in `detail.setup`, when it does.
pub fn refused_setup(failure: &Failure) -> Option<Setup> {
    let value = failure.refusal()?.detail.as_ref()?.get("setup")?.clone();
    setup(value)
        .inspect_err(|error| log_line!("backup: a refusal's setup could not be read: {error}"))
        .ok()
}

/// Whether a paired computer turned down the watch of its overview: it
/// doesn't share it, or its engram doesn't have it. Asking again over the
/// same link would only get the same answer. A module that is starting, or
/// busy, has not turned it down.
pub fn declines_watch(error: &CallError) -> bool {
    match error {
        CallError::Module(refusal) => !matches!(
            refusal.code.as_str(),
            "module_reloading" | "module_warming" | "busy" | "transient" | "unavailable"
        ),
        other => crate::wire::conn::ReadNotShared::from_call(other).is_some(),
    }
}

/// Starts turning on backup: a first backup, joining an existing computer's
/// backups, or giving a computer whose entry is shared a backup of its own.
/// The same key and details again answer how that attempt stands now and
/// start nothing.
pub fn setup_start(start: Start, request_key: &str) -> Request {
    match start {
        Start::TurnOn { quota_bytes } => (
            Op::BackupEnable,
            json!({"requestKey": request_key, "quotaBytes": quota_bytes}),
        ),
        Start::Join { computer } => (
            Op::BackupJoin,
            json!({"requestKey": request_key, "computer": computer}),
        ),
        Start::Own => (Op::BackupJoin, json!({"requestKey": request_key})),
    }
}

/// Stops the setup that runs under `request_key`, or, without one, whichever
/// runs: one started from another device has a key this app never made.
pub fn setup_cancel(request_key: Option<&str>) -> Request {
    let params = match request_key {
        Some(key) => json!({"requestKey": key}),
        None => json!({}),
    };
    (Op::BackupEnableCancel, params)
}

/// What a press that starts turning on backup authorises, on `computer`
/// ([`THIS_COMPUTER`] or a paired one's fingerprint): for a first backup
/// with the storage limit the person saw, for the account's own backups
/// with the computer that hands over the keys, and for a computer of its
/// own apart from a copied one with no choice, since no helper is named.
pub fn setup_start_operation(start: Start, computer: &str) -> Operation {
    let (kind, choice) = match start {
        Start::TurnOn { quota_bytes } => (Op::BackupEnable, quota_bytes.to_string()),
        Start::Join { computer } => (Op::BackupJoin, computer),
        Start::Own => (Op::BackupJoin, String::new()),
    };
    Operation {
        kind: kind.name(),
        target: computer.into(),
        choice,
    }
}

/// What a press on the setup's Cancel authorises, on `computer`.
pub fn setup_cancel_operation(computer: &str) -> Operation {
    Operation {
        kind: Op::BackupEnableCancel.name(),
        target: computer.into(),
        choice: String::new(),
    }
}
