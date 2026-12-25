//! Adding a phone to this computer by a code it scans, through Callosum.
//!
//! `callosum.pairing_qr_open` makes a window and the code for it, which works
//! for five minutes. `callosum.pairing_qr_watch` sends the window's state at
//! once and on each change: open, a phone that used the code, then granted,
//! declined or expired, after which it ends. The phone shows four words; the
//! person types them here, and `callosum.pairing_qr_confirm` sends them.
//! Callosum then asks the system to check that it's the person.
//! `callosum.pairing_qr_cancel` ends a window early, before a scan and after
//! one. Opening a window ends any older one. A phone that was added before
//! and couldn't prove itself can try again: its window names its fingerprint
//! and takes no other phone.
//!
//! Callosum answers these only for a program on this computer, never over a
//! link. The contract is Connected Devices'
//! [push-wire.md](https://github.com/cortexkit/callosum), "Local QR pairing";
//! its samples are `fixtures/pairing-qr-ops-v2` and
//! `fixtures/pairing-qr-watch-v3-pretag`.
//!
//! The code's text holds a secret that lets a phone in, and the four words
//! prove which phone it is. Both travel as [`Secret`]s here, and nothing in
//! this file puts either into a log line or an error.

use std::future::Future;

use serde::Deserialize;
use serde_json::{Value, json};
use subc_client_rs::{CallError, CallOptions, SubcConsumer, SubscribeOptions, Subscription};
use tokio::sync::mpsc;

use super::computers::{self, Inventory, Proof};
use super::operator_confirmation as confirmation;
use super::{Op, call_options, confirmation_options, request};
pub use crate::account_login::Secret;

/// What a window is opened for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Purpose {
    /// Adding a phone.
    Add,
    /// Letting the added phone with this fingerprint prove itself again.
    Check(String),
}

/// A write a press sends, once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Write {
    Open(Purpose),
    /// The four words, as Callosum takes them: small letters, one space
    /// between them.
    Confirm {
        window: u64,
        words: Secret,
    },
    Cancel {
        window: u64,
    },
}

impl Write {
    pub fn op(&self) -> Op {
        match self {
            Self::Open(_) => Op::CallosumPhoneCodeOpen,
            Self::Confirm { .. } => Op::CallosumPhoneCodeConfirm,
            Self::Cancel { .. } => Op::CallosumPhoneCodeCancel,
        }
    }

    /// The exact params of the request.
    pub fn params(&self) -> Value {
        match self {
            Self::Open(Purpose::Add) => json!({ "class": "phone" }),
            Self::Open(Purpose::Check(fingerprint)) => json!({ "attest": fingerprint }),
            Self::Confirm { window, words } => {
                json!({ "window_id": window, "words": words.expose() })
            }
            Self::Cancel { window } => json!({ "window_id": window }),
        }
    }

    /// How long it waits for its answer: the words wait while the system
    /// asks the person.
    fn options(&self) -> CallOptions {
        match self {
            Self::Confirm { .. } => confirmation_options(),
            Self::Open(_) | Self::Cancel { .. } => call_options(),
        }
    }
}

/// A window that opened, with the text to draw as its code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opened {
    pub window: u64,
    pub code: Secret,
    /// When the code stops working, by this computer's clock.
    pub expires_at: i64,
}

/// Callosum's answer to a write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    Opened(Opened),
    /// The phone is added, or proved itself. `proof` says how this computer
    /// took what an Android phone sent to prove itself.
    Granted {
        proof: Option<Proof>,
    },
    /// The words weren't the phone's, or the phone that tried to prove
    /// itself again couldn't, as `proof` then says. `reason` is there only
    /// when the words were right and Connected Devices still granted
    /// nothing; the window has ended then.
    Mismatch {
        proof: Option<Proof>,
        reason: Option<String>,
    },
    Cancelled,
}

/// Why a write came to nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The system's check of the person didn't happen, or they declined.
    /// Callosum's own sentence for them says which.
    Said(String),
    /// The same, from a Callosum that gives no sentence.
    Declined,
    /// The system asks no new question for a while after a decline: how
    /// long, where Callosum gave no sentence of its own.
    Wait(Option<u64>),
    /// The computer's safety level takes this change only from the app.
    AppOnly,
    /// Another confirmation of the same window is waiting for its answer.
    Busy,
    /// The window isn't waiting for an answer any more, or isn't known.
    Ended,
    /// Nothing came back, or nothing this app can read. The write may have
    /// gone through.
    Unanswered,
    /// Anything else: it wasn't done.
    Refused,
}

impl Refusal {
    /// Reads how the write `op` failed.
    pub fn of(error: &CallError, op: Op) -> Self {
        let CallError::Module(refused) = error else {
            super::out_of_reach("callosum", error);
            return if super::maybe_sent(error) {
                Self::Unanswered
            } else {
                Self::Refused
            };
        };
        super::log_write_refusal("callosum", op.name(), refused);
        if let Some(sentence) = confirmation::sentence(refused) {
            return Self::Said(sentence);
        }
        let wait = || refused.detail.as_ref()?.get("retry_after_ms")?.as_u64();
        match refused.code.as_str() {
            confirmation::REFUSED => Self::Declined,
            confirmation::BACKOFF => Self::Wait(wait()),
            "fed_operator_app_only" => Self::AppOnly,
            "fed_pairing_busy" => Self::Busy,
            "fed_pairing_not_pending" | "fed_pairing_not_found" => Self::Ended,
            _ => Self::Refused,
        }
    }
}

/// Reads the answer to `write`. An answer it can't read says only that: the
/// decoder's own error could quote the code.
pub fn reply(write: &Write, bytes: &[u8]) -> Option<Reply> {
    #[derive(Deserialize)]
    struct Window {
        window_id: u64,
        qr_payload: Secret,
        expires_at_ms: i64,
    }
    #[derive(Deserialize)]
    struct Ended {
        result: String,
        proof: Option<Proof>,
        reason: Option<String>,
    }
    match write {
        Write::Open(_) => {
            let opened: Window = serde_json::from_slice(bytes).ok()?;
            Some(Reply::Opened(Opened {
                window: opened.window_id,
                code: opened.qr_payload,
                expires_at: opened.expires_at_ms,
            }))
        }
        Write::Confirm { .. } => {
            let ended: Ended = serde_json::from_slice(bytes).ok()?;
            match ended.result.as_str() {
                "granted" => Some(Reply::Granted { proof: ended.proof }),
                "mismatch" => Some(Reply::Mismatch {
                    proof: ended.proof,
                    reason: ended.reason,
                }),
                _ => None,
            }
        }
        Write::Cancel { .. } => {
            let ended: Ended = serde_json::from_slice(bytes).ok()?;
            (ended.result == "cancelled").then_some(Reply::Cancelled)
        }
    }
}

/// Sends `write` once.
pub async fn send(consumer: &SubcConsumer, write: &Write) -> Result<Reply, Refusal> {
    send_using(write, async |op, params, options| {
        let (target, identity, body) = request(op, &params);
        super::call(consumer, target, identity, body, options).await
    })
    .await
}

/// The same with a supplied sender, for a test to play back Callosum's
/// recorded answers.
pub async fn send_using(
    write: &Write,
    call: impl AsyncFnOnce(Op, Value, CallOptions) -> Result<Vec<u8>, CallError>,
) -> Result<Reply, Refusal> {
    let op = write.op();
    let bytes = call(op, write.params(), write.options())
        .await
        .map_err(|error| Refusal::of(&error, op))?;
    reply(write, &bytes).ok_or_else(|| {
        log_line!("adding a phone: {} gave no answer it knows", op.name());
        Refusal::Unanswered
    })
}

/// One state of a window. The first three can be followed by others; the
/// rest are the last.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    Open,
    /// A device that isn't on the account tried the code, and was refused.
    Stranger,
    /// A phone used the code and waits for its words.
    Claimed {
        /// Its name on the account, when one is known.
        name: Option<String>,
        fingerprint: String,
        /// This computer is paired with the device already, so confirming
        /// starts its pairing afresh. Absent (never `false`) otherwise.
        already_paired: bool,
    },
    Granted,
    Declined,
    Expired,
}

impl Notice {
    pub fn last(&self) -> bool {
        matches!(self, Self::Granted | Self::Declined | Self::Expired)
    }
}

/// Reads one state from the watch. None for a state this app doesn't know.
pub fn notice(bytes: &[u8]) -> Result<Option<Notice>, String> {
    #[derive(Deserialize)]
    struct Event {
        state: String,
        device_name: Option<String>,
        fingerprint: Option<String>,
        already_paired: Option<bool>,
    }
    let event: Event =
        serde_json::from_slice(bytes).map_err(|_| "a state it can\u{2019}t read".to_string())?;
    Ok(match event.state.as_str() {
        "open" => Some(Notice::Open),
        "foreign_attempt" => Some(Notice::Stranger),
        "claimed" => Some(Notice::Claimed {
            name: event.device_name,
            fingerprint: event.fingerprint.ok_or("a phone without its fingerprint")?,
            already_paired: event.already_paired == Some(true),
        }),
        "granted" => Some(Notice::Granted),
        "declined" => Some(Notice::Declined),
        "expired" => Some(Notice::Expired),
        _ => None,
    })
}

/// Follows window `window` until its last state. The watch isn't opened
/// again when it ends before that: whoever follows it looks at the device
/// list then.
pub async fn watch(consumer: &SubcConsumer, window: u64, tx: mpsc::UnboundedSender<Notice>) {
    watch_using(
        window,
        tx,
        |op, params| async move {
            let (target, identity, body) = request(op, &params);
            let options = SubscribeOptions {
                event_buffer: 8,
                ..Default::default()
            };
            consumer.subscribe(target, identity, body, options).await
        },
        async |watch: &mut Subscription| watch.events().recv().await,
        async |watch| super::ended(watch).await,
    )
    .await;
}

/// The same watch with a supplied subscription.
pub async fn watch_using<S, B: AsRef<[u8]>, F: Future<Output = Result<S, CallError>>>(
    window: u64,
    tx: mpsc::UnboundedSender<Notice>,
    subscribe: impl FnOnce(Op, Value) -> F,
    mut receive: impl AsyncFnMut(&mut S) -> Option<B>,
    end: impl AsyncFnOnce(&mut S) -> Result<(), CallError>,
) {
    let params = json!({ "window_id": window });
    let mut stream = match subscribe(Op::CallosumPhoneCodeWatch, params).await {
        Ok(stream) => stream,
        Err(error) => return stopped(&error),
    };
    loop {
        tokio::select! {
            () = tx.closed() => return,
            bytes = receive(&mut stream) => {
                let Some(bytes) = bytes else { break };
                match notice(bytes.as_ref()) {
                    Ok(Some(notice)) => {
                        let last = notice.last();
                        if tx.send(notice).is_err() || last {
                            return;
                        }
                    }
                    Ok(None) => {}
                    Err(reason) => log_line!("adding a phone: skipped {reason}"),
                }
            }
        }
    }
    if let Err(error) = end(&mut stream).await {
        stopped(&error);
    }
}

fn stopped(error: &CallError) {
    if let CallError::Module(refused) = error {
        super::log_write_refusal("callosum", Op::CallosumPhoneCodeWatch.name(), refused);
    } else {
        super::out_of_reach("callosum", error);
    }
}

/// Reads this computer's devices once.
pub async fn look(consumer: &SubcConsumer) -> Option<Inventory> {
    look_using(async |op, params| {
        let (target, identity, body) = request(op, &params);
        super::call(consumer, target, identity, body, call_options()).await
    })
    .await
}

/// The same read with a supplied sender.
pub async fn look_using(
    call: impl AsyncFnOnce(Op, Value) -> Result<Vec<u8>, CallError>,
) -> Option<Inventory> {
    let read = match call(Op::CallosumDevicesRead, json!({})).await {
        Ok(bytes) => computers::inventory(&bytes),
        Err(CallError::Module(refused)) => Err(format!("refused: {}", refused.code)),
        Err(error) => Err(super::out_of_reach("callosum", &error)),
    };
    match read {
        Ok((inventory, unreadable)) => {
            for line in unreadable {
                log_line!("computers: skipped {line}");
            }
            Some(inventory)
        }
        Err(reason) => {
            log_line!("computers: the devices couldn\u{2019}t be read: {reason}");
            None
        }
    }
}

#[cfg(test)]
mod tests;
