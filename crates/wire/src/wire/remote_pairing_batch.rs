//! Callosum's operations for pairing a phone or app with several of this
//! computer's paired computers in one step: opening the batch, following its
//! states, and cancelling it. This computer asks its person once, with its own
//! Touch ID or password prompt, for every computer it lists.
//!
//! The payloads are closed objects. An unknown field, hex of the wrong length
//! or case, or a state that carries what it can't, makes the whole reply
//! unreadable, so a reply this app half understands is never shown as fact.
//! The samples these readers are tested against are Callosum's
//! `fixtures/remote-pairing-batch-v1`.

mod lifecycle;
#[cfg(test)]
mod tests;

pub use lifecycle::{Batch, WriteStatus};

use std::{collections::HashSet, fmt, future::Future, time::Duration};

use serde_json::{Map, Value, json};
use subc_client_rs::{CallError, CallOptions, SubcConsumer, SubscribeOptions, Subscription};
use subc_protocol::ErrorBody;
use tokio::sync::mpsc;

use super::remote_pairing::Class;
use super::{Op, call_options, ended, maybe_sent, operator_confirmation, request};

/// At most this many computers are paired in one batch.
pub const MAX_TARGETS: usize = 16;

/// The phone or app being paired, as this computer names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    /// Its key fingerprint, 32 lowercase hex characters.
    pub fingerprint: String,
    pub name: String,
    pub class: Class,
}

/// A computer this computer offers to confirm the device for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offered {
    /// The computer's public key, 64 lowercase hex characters.
    pub target_key: String,
    /// This computer's name for it.
    pub name: String,
    /// The first 8 hex characters of its key fingerprint.
    pub short_fp: String,
}

/// The answer to opening a batch.
#[derive(Clone, PartialEq)]
pub enum Opened {
    /// This app asked to be paired itself. The whole reply travels on to the
    /// account library, which runs this app's side of the batch with the
    /// capability in it.
    Local {
        batch_id: String,
        device: Device,
        targets: Vec<Offered>,
        /// The one-use id this app sent with its open, echoed back.
        request_id: String,
        /// The bare reply object, capability included.
        reply: Value,
    },
    /// This app asked for a phone or app paired with this computer.
    Device {
        batch_id: String,
        device: Device,
        targets: Vec<Offered>,
    },
}

impl fmt::Debug for Opened {
    // The local reply carries a capability that stands for this app's side
    // of the batch, so it is never written to a log.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (kind, batch_id, targets) = match self {
            Self::Local {
                batch_id, targets, ..
            } => ("Local", batch_id, targets.len()),
            Self::Device {
                batch_id, targets, ..
            } => ("Device", batch_id, targets.len()),
        };
        f.debug_struct(kind)
            .field("batch_id", batch_id)
            .field("targets", &targets)
            .finish_non_exhaustive()
    }
}

impl Opened {
    pub fn batch_id(&self) -> &str {
        match self {
            Self::Local { batch_id, .. } | Self::Device { batch_id, .. } => batch_id,
        }
    }

    pub fn device(&self) -> &Device {
        match self {
            Self::Local { device, .. } | Self::Device { device, .. } => device,
        }
    }

    pub fn targets(&self) -> &[Offered] {
        match self {
            Self::Local { targets, .. } | Self::Device { targets, .. } => targets,
        }
    }
}

/// Why a computer wasn't opened, or didn't let the device in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Code {
    /// The person didn't confirm on this computer.
    Declined,
    Expired,
    Busy,
    TargetUnavailable,
    NotPaired,
    /// The computer doesn't let this one add devices for it.
    NotAllowed,
    NotAccountDevice,
    /// The computer doesn't let this one add devices of this kind.
    ClassNotAllowed,
    Failed,
}

impl Code {
    fn decode(word: &str) -> Option<Self> {
        Some(match word {
            "fed_pairing_declined" => Self::Declined,
            "fed_pairing_expired" => Self::Expired,
            "fed_pairing_busy" => Self::Busy,
            "fed_target_unavailable" => Self::TargetUnavailable,
            "fed_not_paired" => Self::NotPaired,
            "fed_not_allowed" => Self::NotAllowed,
            "fed_not_account_device" => Self::NotAccountDevice,
            "fed_class_not_allowed" => Self::ClassNotAllowed,
            "fed_pairing_failed" => Self::Failed,
            _ => return None,
        })
    }
}

/// Where one computer stands, as this computer sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetState {
    Waiting,
    /// Never opened, for the reason given.
    Skipped(Code),
    Opened,
    Matched,
    Granted,
    /// Opened, and ended without letting the device in.
    NotGranted(Code),
    Expired,
    /// The two sides saw different connections: something may sit between.
    Mismatch,
    /// The device's copy of the account list doesn't show this computer's key.
    KeyDisagrees,
    AlreadyPaired,
    /// This computer saw a match but never saw the result.
    ResultUnknown,
    /// The person left it out on the device.
    Declined,
}

/// One computer in the batch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    /// Its key fingerprint, 32 lowercase hex characters.
    pub fingerprint: String,
    pub name: String,
    pub target_key: String,
    pub state: TargetState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Completed,
    Declined,
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// This computer shows its own prompt; nothing has gone to any computer.
    Confirming,
    /// The device has the list and has not accepted it yet.
    Offered,
    Pairing,
    Ended(Outcome),
}

/// The batch as this computer reports it on each change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub batch_id: String,
    pub state: State,
    pub device: Device,
    pub targets: Vec<Target>,
}

/// A request this app sends about a batch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Write {
    /// Pair this app itself. Callosum takes this only from the app its
    /// daemon vouches for on this computer.
    OpenLocal {
        /// This app's account key, 64 lowercase hex characters.
        device_key: String,
        /// A fresh one-use id for this press, 32 lowercase hex characters.
        request_id: String,
        /// The window of a pairing with another computer whose question also
        /// named this app. The batch then has that computer alone and asks
        /// nothing, or is refused as [`Refusal::ConfirmationStale`].
        window_id: Option<u64>,
    },
    /// Pair a phone or app paired with this computer, by its fingerprint.
    OpenDevice {
        device: String,
    },
    Cancel {
        batch_id: String,
    },
}

impl Write {
    pub fn op(&self) -> Op {
        match self {
            Self::OpenLocal { .. } | Self::OpenDevice { .. } => Op::CallosumRemotePairingBatchOpen,
            Self::Cancel { .. } => Op::CallosumRemotePairingBatchCancel,
        }
    }

    /// The request payload. A confirmation token is never sent: this app
    /// doesn't redeem one (see [`Refusal::TypedConfirmationRequired`]).
    pub fn params(&self) -> Value {
        match self {
            Self::OpenLocal {
                device_key,
                request_id,
                window_id,
            } => {
                let mut params = json!({ "device_key": device_key, "request_id": request_id });
                if let Some(window) = window_id {
                    params["window_id"] = json!(window);
                }
                params
            }
            Self::OpenDevice { device } => json!({ "device": device }),
            Self::Cancel { batch_id } => json!({ "batch_id": batch_id }),
        }
    }
}

/// The answer to a write.
#[derive(Debug, PartialEq)]
pub enum Reply {
    Opened(Opened),
    Cancelled,
}

/// Callosum's reasons for refusing a batch request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    BadRequest,
    NotAuthorized,
    NotAccountDevice,
    NotPaired,
    ClassNotAllowed,
    DeviceUnavailable,
    LimitsUnsupported,
    Busy,
    /// This computer has no Touch ID or password prompt to show, and asks for
    /// the summary to be confirmed by typing instead. This app doesn't offer
    /// that step, so it reads as a refusal: nothing was paired.
    TypedConfirmationRequired,
    ConfirmationStale,
    PromptTooLong,
    NotFound,
    /// The one computer of a batch that names a pairing's window isn't
    /// connected. When `retryable`, nothing ran and the same request may go
    /// again.
    PeerUnreachable {
        retryable: bool,
    },
    /// The person didn't confirm it on this computer, or couldn't be asked:
    /// Callosum's own sentence saying why.
    Unconfirmed(String),
    Other(String),
}

impl Refusal {
    fn of(refusal: &ErrorBody) -> Self {
        if refusal.code == "fed_peer_unreachable" {
            let detail = refusal.detail.as_ref();
            return Self::PeerUnreachable {
                retryable: detail.is_some_and(|detail| detail["retryable"] == true),
            };
        }
        match operator_confirmation::sentence(refusal) {
            Some(sentence) => Self::Unconfirmed(sentence),
            None => Self::decode(&refusal.code),
        }
    }

    fn decode(code: &str) -> Self {
        match code {
            "fed_bad_request" | "fed_bad_call" => Self::BadRequest,
            "fed_not_authorized" => Self::NotAuthorized,
            "fed_not_account_device" => Self::NotAccountDevice,
            "fed_not_paired" => Self::NotPaired,
            "fed_class_not_allowed" => Self::ClassNotAllowed,
            "fed_device_unavailable" => Self::DeviceUnavailable,
            "fed_limits_unsupported" => Self::LimitsUnsupported,
            "fed_pairing_busy" => Self::Busy,
            "fed_operator_typed_confirmation_required" => Self::TypedConfirmationRequired,
            "fed_operator_confirmation_stale" => Self::ConfirmationStale,
            "fed_prompt_too_long" => Self::PromptTooLong,
            "fed_pairing_not_found" => Self::NotFound,
            other => Self::Other(other.into()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    Refused(Refusal),
    Unavailable,
    Unreadable,
    /// The request may have arrived, and no answer says what it did.
    OutcomeUnknown,
    /// Updates stopped before the batch ended.
    WatchEnded,
}

fn failure(error: &CallError, write: bool) -> Failure {
    if let CallError::Module(refusal) = error {
        Failure::Refused(Refusal::of(refusal))
    } else if write && maybe_sent(error) {
        Failure::OutcomeUnknown
    } else {
        Failure::Unavailable
    }
}

/// The reply inside a `{"result": …}` success body, or the bare reply. A
/// batch payload never has a `result` field of its own, so only an object
/// with that one field is a wrapper.
fn unwrapped(value: Value) -> Value {
    match value {
        Value::Object(mut fields) if fields.len() == 1 && fields.contains_key("result") => {
            fields.remove("result").unwrap_or_default()
        }
        other => other,
    }
}

/// The object's fields, when it is an object with no field but `allowed`.
fn closed<'a>(value: &'a Value, allowed: &[&str]) -> Option<&'a Map<String, Value>> {
    let fields = value.as_object()?;
    fields
        .keys()
        .all(|key| allowed.contains(&key.as_str()))
        .then_some(fields)
}

fn text(fields: &Map<String, Value>, key: &str) -> Option<String> {
    fields.get(key)?.as_str().map(str::to_owned)
}

/// Exactly `chars` lowercase hex characters.
fn hex(fields: &Map<String, Value>, key: &str, chars: usize) -> Option<String> {
    let value = fields.get(key)?.as_str()?;
    (value.len() == chars
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
    .then(|| value.to_owned())
}

fn device(value: &Value) -> Option<Device> {
    let fields = closed(value, &["fingerprint", "name", "class"])?;
    Some(Device {
        fingerprint: hex(fields, "fingerprint", 32)?,
        name: text(fields, "name")?,
        class: match fields.get("class")?.as_str()? {
            "phone" => Class::Phone,
            "app" => Class::App,
            _ => return None,
        },
    })
}

fn offered(value: &Value) -> Option<Offered> {
    let fields = closed(value, &["target_key", "name", "short_fp"])?;
    Some(Offered {
        target_key: hex(fields, "target_key", 64)?,
        name: text(fields, "name")?,
        short_fp: hex(fields, "short_fp", 8)?,
    })
}

/// At most [`MAX_TARGETS`] computers, each named once.
fn distinct<'a>(keys: impl IntoIterator<Item = &'a str>) -> bool {
    let mut seen = HashSet::new();
    keys.into_iter()
        .all(|key| seen.len() < MAX_TARGETS && seen.insert(key))
}

fn list<T>(value: Option<&Value>, item: impl Fn(&Value) -> Option<T>) -> Option<Vec<T>> {
    value?.as_array()?.iter().map(item).collect()
}

/// Reads the answer to opening a batch.
pub fn open_reply(bytes: &[u8]) -> Option<Opened> {
    let value = unwrapped(serde_json::from_slice(bytes).ok()?);
    let local = ["request_id", "capability", "confirmer_key"];
    let fields = value.as_object()?;
    let opened = if local.iter().any(|key| fields.contains_key(*key)) {
        let fields = closed(
            &value,
            &[
                "batch_id",
                "device",
                "targets",
                "request_id",
                "capability",
                "confirmer_key",
            ],
        )?;
        let device = device(fields.get("device")?)?;
        // Callosum opens a batch for this app itself only as a desktop app.
        if device.class != Class::App {
            return None;
        }
        hex(fields, "capability", 64)?;
        hex(fields, "confirmer_key", 64)?;
        Opened::Local {
            batch_id: hex(fields, "batch_id", 32)?,
            device,
            targets: list(fields.get("targets"), offered)?,
            request_id: hex(fields, "request_id", 32)?,
            reply: value.clone(),
        }
    } else {
        let fields = closed(&value, &["batch_id", "device", "targets"])?;
        Opened::Device {
            batch_id: hex(fields, "batch_id", 32)?,
            device: device(fields.get("device")?)?,
            targets: list(fields.get("targets"), offered)?,
        }
    };
    distinct(opened.targets().iter().map(|t| t.target_key.as_str())).then_some(opened)
}

fn target(value: &Value) -> Option<Target> {
    let fields = closed(
        value,
        &["fingerprint", "name", "target_key", "state", "code"],
    )?;
    let code = match fields.get("code") {
        Some(code) => Some(Code::decode(code.as_str()?)?),
        None => None,
    };
    let state = match (fields.get("state")?.as_str()?, code) {
        ("skipped", Some(code)) => TargetState::Skipped(code),
        ("not_granted", Some(code)) => TargetState::NotGranted(code),
        ("expired", Some(Code::Expired)) => TargetState::Expired,
        (_, Some(_)) => return None,
        ("waiting", None) => TargetState::Waiting,
        ("opened", None) => TargetState::Opened,
        ("matched", None) => TargetState::Matched,
        ("granted", None) => TargetState::Granted,
        ("mismatch", None) => TargetState::Mismatch,
        ("key_disagrees", None) => TargetState::KeyDisagrees,
        ("already_paired", None) => TargetState::AlreadyPaired,
        ("result_unknown", None) => TargetState::ResultUnknown,
        ("declined", None) => TargetState::Declined,
        _ => return None,
    };
    Some(Target {
        fingerprint: hex(fields, "fingerprint", 32)?,
        name: text(fields, "name")?,
        target_key: hex(fields, "target_key", 64)?,
        state,
    })
}

/// Reads one state of the batch from its watch.
pub fn snapshot(bytes: &[u8]) -> Option<Snapshot> {
    let value = unwrapped(serde_json::from_slice(bytes).ok()?);
    let fields = closed(
        &value,
        &["batch_id", "state", "outcome", "device", "targets"],
    )?;
    let outcome = match fields.get("outcome") {
        Some(outcome) => Some(match outcome.as_str()? {
            "completed" => Outcome::Completed,
            "declined" => Outcome::Declined,
            "cancelled" => Outcome::Cancelled,
            _ => return None,
        }),
        None => None,
    };
    let state = match (fields.get("state")?.as_str()?, outcome) {
        ("confirming", None) => State::Confirming,
        ("offered", None) => State::Offered,
        ("pairing", None) => State::Pairing,
        ("ended", Some(outcome)) => State::Ended(outcome),
        _ => return None,
    };
    let targets = list(fields.get("targets"), target)?;
    distinct(targets.iter().map(|t| t.target_key.as_str())).then_some(())?;
    Some(Snapshot {
        batch_id: hex(fields, "batch_id", 32)?,
        state,
        device: device(fields.get("device")?)?,
        targets,
    })
}

fn write_reply(write: &Write, bytes: &[u8]) -> Result<Reply, Failure> {
    // A bad answer can't tell whether the write took effect.
    match write {
        Write::OpenLocal { .. } | Write::OpenDevice { .. } => open_reply(bytes)
            .map(Reply::Opened)
            .ok_or(Failure::OutcomeUnknown),
        Write::Cancel { .. } => match serde_json::from_slice::<Value>(bytes).map(unwrapped) {
            Ok(Value::Object(fields)) if fields.is_empty() => Ok(Reply::Cancelled),
            _ => Err(Failure::OutcomeUnknown),
        },
    }
}

/// Sends a write once. If the answer is lost after the request may have
/// arrived, the app reports that rather than sending it again.
pub async fn send(consumer: &SubcConsumer, write: &Write) -> Result<Reply, Failure> {
    send_using(write, |op, params, options| async move {
        let (target, identity, body) = request(op, &params);
        super::call(consumer, target, identity, body, options).await
    })
    .await
}

/// The same request and reader with a supplied sender.
pub async fn send_using(
    write: &Write,
    call: impl AsyncFnOnce(Op, Value, CallOptions) -> Result<Vec<u8>, CallError>,
) -> Result<Reply, Failure> {
    let op = write.op();
    let bytes = call(op, write.params(), call_options())
        .await
        .map_err(|error| {
            if let CallError::Module(refusal) = &error {
                super::log_write_refusal("callosum", op.name(), refusal);
            }
            failure(&error, true)
        })?;
    write_reply(write, &bytes)
}

/// Follows one batch until it ends. The watch closes after the batch's last
/// state; a route that dies on the way is opened again, and Callosum answers
/// a batch it no longer keeps with a refusal.
pub async fn watch(
    consumer: &SubcConsumer,
    batch_id: &str,
    tx: mpsc::UnboundedSender<Snapshot>,
) -> Result<(), Failure> {
    watch_using(
        batch_id,
        tx,
        |op, params| async move {
            let (target, identity, body) = request(op, &params);
            consumer
                .subscribe(target, identity, body, SubscribeOptions::default())
                .await
        },
        receive,
        ended,
    )
    .await
}

async fn receive(watch: &mut Subscription) -> Option<Vec<u8>> {
    watch.events().recv().await
}

/// The same watch with a supplied subscription. Only states of `batch_id`
/// are passed on.
pub async fn watch_using<S, B: AsRef<[u8]>, F: Future<Output = Result<S, CallError>>>(
    batch_id: &str,
    tx: mpsc::UnboundedSender<Snapshot>,
    mut subscribe: impl FnMut(Op, Value) -> F,
    mut receive: impl AsyncFnMut(&mut S) -> Option<B>,
    mut end: impl AsyncFnMut(&mut S) -> Result<(), CallError>,
) -> Result<(), Failure> {
    let mut pause = super::REOPEN_AFTER;
    let mut terminal = false;
    loop {
        let params = json!({ "batch_id": batch_id });
        let closed = match subscribe(Op::CallosumRemotePairingBatchWatch, params).await {
            Ok(mut watch) => loop {
                tokio::select! {
                    _ = tx.closed() => return Ok(()),
                    bytes = receive(&mut watch) => {
                        let Some(bytes) = bytes else { break end(&mut watch).await; };
                        let state = snapshot(bytes.as_ref()).ok_or(Failure::Unreadable)?;
                        if state.batch_id != batch_id {
                            continue;
                        }
                        pause = super::REOPEN_AFTER;
                        terminal |= matches!(state.state, State::Ended(_));
                        if tx.send(state).is_err() {
                            return Ok(());
                        }
                    }
                }
            },
            Err(error) => Err(error),
        };
        if terminal {
            return Ok(());
        }
        if !matches!(&closed, Err(error) if super::watch_route_dead("callosum", error)) {
            closed.map_err(|error| failure(&error, false))?;
            return Err(Failure::WatchEnded);
        }
        tokio::select! {
            _ = tx.closed() => return Ok(()),
            () = tokio::time::sleep(pause) => {}
        }
        pause = (pause * 2).min(Duration::from_secs(60));
    }
}
