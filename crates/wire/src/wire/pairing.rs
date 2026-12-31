//! Pairing this computer with another computer on the account, through
//! callosum's pairing ceremony.
//!
//! Both computers open a pairing window for each other
//! (`callosum.pairing_computer_open`, for a computer the candidates list
//! shows as `available`). The window's watch
//! (`callosum.pairing_computer_watch`) sends its state at once and on each
//! change: waiting for the other computer, connecting, then a six-digit code
//! both people compare. Each person answers on their own computer
//! (`callosum.pairing_computer_confirm`): "They don't match" ends it, and
//! "They match" first asks the daemon to confirm with the person, which on a
//! system with no such prompt leaves the person's answer here as the
//! confirmation. The watch ends with the pairing paired, declined, expired
//! or failed. `callosum.pairing_cancel` ends a window early.
//!
//! "They match" can name this app too ([`WithApp`]). The daemon's one question
//! then covers the pairing of the computers, adding this app to the other
//! computer and, with its approval key, letting it answer there. Where the
//! window's opening says so (`app_may_allow_introductions`), the same answer
//! can also let the other computer add computers here ([`Allows`]).
//!
//! A window lives five minutes, and the code must be answered within 120
//! seconds of appearing. Opening a window ends any older one, so the app
//! holds one pairing at a time. Callosum answers these only for a direct
//! caller, which this app is. The contract is Connected Devices'
//! [push-wire.md](https://github.com/cortexkit/callosum); its computer
//! pairing test cases are pinned in the fixtures.

use std::{sync::Arc, time::Duration};

use serde::Deserialize;
use serde_json::Value;
use subc_client_rs::{CallError, CallOptions, SubcConsumer, SubscribeOptions};
use tokio::sync::mpsc;

use super::{Op, call_options, request};

/// How long "They match" waits for callosum's reply. Callosum first asks
/// the daemon to confirm with the person, and its contract gives that
/// confirmation up to 290 seconds, so the reply may take as long.
#[cfg(test)]
pub(super) const CONFIRM_TIMEOUT: Duration = Duration::from_secs(300);

/// What a pairing says when there is no link to the daemon to send it on.
pub const NO_LINK: &str = super::reconnect::THERE_IS_NO_LINK;

/// Where a pairing stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// The window is being opened.
    Opening,
    /// Nothing to reach yet, or waiting for the other computer to call.
    Waiting {
        peer_still_paired: bool,
    },
    Connecting {
        peer_still_paired: bool,
    },
    /// Compare `code` with the other computer's; answer by `confirm_by`.
    Code {
        code: String,
        confirm_by: i64,
        peer_confirmed: bool,
        takes_place_of: Option<OldDevice>,
    },
    /// The two computers are paired. `typed` when this system has no
    /// confirmation prompt, so the person's answer here confirmed it.
    Paired {
        name: String,
        typed: bool,
        took_place_of: Option<OldDevice>,
    },
    /// Someone said the codes don't match, here or on the other computer.
    Declined {
        here: bool,
    },
    /// The deadline passed or the window was cancelled or replaced.
    Expired {
        here: bool,
    },
    /// The pairing broke, for one of callosum's reasons.
    Failed {
        reason: String,
        /// The paired device that has the other computer's ID, when the
        /// pairing failed because of that ([`ALREADY_PAIRED`]).
        old_device: Option<OldDevice>,
    },
    /// The other computer has this computer's own ID, not an old peer's ID.
    CopyOfThisComputer,
    /// The window could not be opened or followed, and why.
    Refused(String),
}

/// A device paired here that has the same computer ID as the one the pairing
/// was with: that computer before it was set up again, or a working one it is
/// a copy of.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct OldDevice {
    pub name: String,
    pub fingerprint: String,
}

/// The reason of a pairing that failed because a device with the other
/// computer's ID is paired here under another key, or was until lately.
pub const ALREADY_PAIRED: &str = "machine_already_paired";

impl Step {
    /// The earlier pairing the service offers to replace with this answer.
    pub fn takes_place_of(&self) -> Option<&OldDevice> {
        match self {
            Self::Code { takes_place_of, .. } => takes_place_of.as_ref(),
            _ => None,
        }
    }

    /// Whether the pairing has ended.
    pub fn ended(&self) -> bool {
        matches!(
            self,
            Step::Paired { .. }
                | Step::Declined { .. }
                | Step::Expired { .. }
                | Step::Failed { .. }
                | Step::CopyOfThisComputer
                | Step::Refused(_)
        )
    }
}

/// The pairing under way, or the last one, until the person puts it away.
#[derive(Clone, Debug)]
pub struct Session {
    pub fingerprint: String,
    pub name: String,
    pub window: Option<u64>,
    /// When the window lapses.
    pub expires_at: Option<i64>,
    /// "They match" may name this app and allow introductions at once
    /// ([`Window::app_may_allow_introductions`]).
    pub app_may_allow_introductions: bool,
    pub step: Step,
    /// The other computers named with the code, kept once the pairing succeeds.
    pub also_pairs: Option<Vec<AlsoPair>>,
    /// "They match" is waiting for the daemon's confirmation.
    pub confirming: bool,
    /// This computer's "They match" went through. The code stands until the
    /// other computer has answered, too, and isn't asked about again here.
    pub confirmed: bool,
    /// Why the person's last answer or cancel did not go through.
    pub refusal: Option<String>,
    /// How a "They match" that named this app was answered, until the app has
    /// taken it: some refusals are followed by the same answer without the
    /// app, so none shows before that is decided.
    pub answer: Option<Result<(), Unconfirmed>>,
    /// The person cancelled it, so its end reads as cancelled.
    pub cancelled: bool,
    /// An answer or a cancel is on its way, so another isn't sent over it.
    pub sending: bool,
}

#[derive(Default)]
pub struct Pairing {
    pub session: Option<Session>,
    /// Tells a watch of an older window from the current one's.
    generation: u64,
}

impl Pairing {
    /// Starts a pairing with the computer `fingerprint`, called `name`, in
    /// place of any before it, and returns its generation: answers about an
    /// older pairing ([`Self::change`]) are dropped.
    pub fn begin(&mut self, fingerprint: &str, name: &str) -> u64 {
        self.generation += 1;
        self.session = Some(Session {
            fingerprint: fingerprint.to_string(),
            name: name.to_string(),
            window: None,
            expires_at: None,
            app_may_allow_introductions: false,
            step: Step::Opening,
            also_pairs: None,
            confirming: false,
            confirmed: false,
            refusal: None,
            answer: None,
            cancelled: false,
            sending: false,
        });
        self.generation
    }

    /// The current pairing's generation.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Applies `change` to the pairing under way, if it is still the one of
    /// `generation`.
    pub fn change(&mut self, generation: u64, change: impl FnOnce(&mut Session)) {
        if self.generation == generation
            && let Some(session) = self.session.as_mut()
        {
            change(session);
        }
    }

    /// Puts away a pairing that has ended.
    pub fn put_away(&mut self) {
        if self.session.as_ref().is_some_and(|s| s.step.ended()) {
            self.session = None;
        }
    }

    /// Applies what the watch of the pairing of `generation` sent: its next
    /// step, or why it can't be followed. A pairing that has ended keeps its
    /// end. Returns whether the pairing changed.
    pub fn apply(&mut self, generation: u64, event: Result<Step, String>) -> bool {
        self.apply_notice(
            generation,
            event.map(|step| Notice {
                step,
                also_pairs: None,
            }),
        )
    }

    pub fn apply_notice(&mut self, generation: u64, event: Result<Notice, String>) -> bool {
        let Notice { step, also_pairs } = event.unwrap_or_else(|words| Notice {
            step: Step::Refused(words),
            also_pairs: None,
        });
        let mut changed = false;
        self.change(generation, |session| {
            if !session.step.ended() {
                // A paired notice needn't repeat the other computers named beside the code.
                if (!matches!(step, Step::Paired { .. }) || also_pairs.is_some())
                    && session.also_pairs != also_pairs
                {
                    session.also_pairs = also_pairs;
                    changed = true;
                }
                if session.step != step {
                    session.step = step;
                    changed = true;
                }
            }
        });
        changed
    }
}

#[derive(Deserialize)]
struct Opened {
    window_id: u64,
    expires_at_ms: i64,
    /// Read as it comes, so that one this app can't read still opens the
    /// window.
    #[serde(default)]
    app_may_allow_introductions: Value,
}

/// A pairing window that callosum opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    pub id: u64,
    /// When it lapses.
    pub expires_at: i64,
    /// The answer to its code may carry this app and `allow_introductions`
    /// together. A version that doesn't say so refuses the two at once.
    pub app_may_allow_introductions: bool,
}

#[derive(Deserialize)]
struct Event {
    state: String,
    // An unreadable hint must not hide the rest of the event.
    peer_still_paired: Option<Value>,
    code: Option<String>,
    confirm_by_ms: Option<i64>,
    name: Option<String>,
    confirmed_with: Option<String>,
    by: Option<String>,
    reason: Option<String>,
    /// Read on its own, so that one this app can't read still leaves the end.
    old_device: Option<Value>,
    takes_place_of: Option<Value>,
    took_place_of: Option<Value>,
    this_computer: Option<bool>,
    also_pairs: Option<Value>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct AlsoPair {
    pub fingerprint: String,
    pub name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub step: Step,
    /// Old services omit the member; an explicitly empty list is kept.
    pub also_pairs: Option<Vec<AlsoPair>>,
}

/// One watch event as a step. A state this app does not know is skipped.
pub fn step(bytes: &[u8]) -> Result<Option<Step>, String> {
    Ok(notice(bytes)?.map(|notice| notice.step))
}

/// A pairing notice, including any computers the service named beside the code.
pub fn notice(bytes: &[u8]) -> Result<Option<Notice>, String> {
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|error| format!("a pairing state this app cannot read: {error}"))?;
    let mut event = Event::deserialize(value.get("result").unwrap_or(&value))
        .map_err(|error| format!("a pairing state this app cannot read: {error}"))?;
    let also_pairs = event
        .also_pairs
        .take()
        .and_then(|rows| match serde_json::from_value(rows) {
            Ok(rows) => Some(rows),
            Err(_) => {
                log_line!("pairing: skipped an unreadable list of other computers");
                None
            }
        });
    let step = event_step(event)?;
    Ok(step.map(|step| Notice { step, also_pairs }))
}

fn event_step(event: Event) -> Result<Option<Step>, String> {
    let code = |peer_confirmed| match (event.code.clone(), event.confirm_by_ms) {
        (Some(code), Some(confirm_by)) => Ok(Some(Step::Code {
            code,
            confirm_by,
            peer_confirmed,
            takes_place_of: replacement(event.takes_place_of),
        })),
        _ => Err("a code without its deadline".to_string()),
    };
    let here = event.by.as_deref() == Some("here");
    let peer_still_paired = event.peer_still_paired == Some(Value::Bool(true));
    Ok(match event.state.as_str() {
        "waiting_for_device" => Some(Step::Waiting { peer_still_paired }),
        "connecting" => Some(Step::Connecting { peer_still_paired }),
        "code" => return code(false),
        "peer_confirmed" => return code(true),
        "paired" => Some(Step::Paired {
            name: event.name.unwrap_or_default(),
            typed: event.confirmed_with.as_deref() == Some("typed"),
            took_place_of: replacement(event.took_place_of),
        }),
        "declined" => Some(Step::Declined { here }),
        "expired" => Some(Step::Expired { here }),
        "failed"
            if event.reason.as_deref() == Some(ALREADY_PAIRED)
                && event.old_device.is_none()
                && event.this_computer == Some(true) =>
        {
            Some(Step::CopyOfThisComputer)
        }
        "failed" => Some(Step::Failed {
            reason: event.reason.unwrap_or_default(),
            old_device: event
                .old_device
                .and_then(|device| OldDevice::deserialize(device).ok()),
        }),
        _ => None,
    })
}

// An incomplete entry can't tell the person what their answer would replace.
fn replacement(value: Option<Value>) -> Option<OldDevice> {
    let device = OldDevice::deserialize(value?).ok()?;
    (!device.name.trim().is_empty() && !device.fingerprint.trim().is_empty()).then_some(device)
}

/// A refusal from callosum in words for the person.
fn refusal(error: &CallError) -> String {
    refusal_for(error, None)
}

pub fn refusal_for(error: &CallError, write: Option<Op>) -> String {
    let CallError::Module(refused) = error else {
        return super::out_of_reach("callosum", error);
    };
    if let Some(op) = write {
        super::log_write_refusal("callosum", op.name(), refused);
    }
    if let Some(sentence) = super::operator_confirmation::sentence(refused) {
        return sentence;
    }
    match refused.code.as_str() {
        "fed_bad_request" => {
            "This computer can\u{2019}t be paired now: it is not available on the account.".into()
        }
        "fed_not_ready" => {
            "This computer isn\u{2019}t ready to pair yet. Try again in a moment.".into()
        }
        "fed_pairing_not_pending" => "The code is no longer waiting for an answer.".into(),
        "fed_pairing_not_found" => "This pairing has ended.".into(),
        "fed_operator_confirmation_refused" => {
            "Verifying it\u{2019}s you didn\u{2019}t complete, so nothing was paired.".into()
        }
        "fed_operator_confirmation_backoff" => {
            let wait = refused
                .detail
                .as_ref()
                .and_then(|d| d.get("retry_after_ms"))
                .and_then(Value::as_u64);
            match wait {
                Some(ms) => format!(
                    "Wait {} seconds before you verify it\u{2019}s you again.",
                    ms.div_ceil(1000)
                ),
                None => "Wait a moment before you verify it\u{2019}s you again.".into(),
            }
        }
        _ if write.is_some() => {
            super::refusal_words(refused.detail.as_ref(), "This computer refused it.").into()
        }
        code => super::read_refusal(
            "callosum",
            "the pairing status",
            code,
            &refused.message,
            false,
            None,
        ),
    }
}

/// Opens a pairing window with the computer `fingerprint` and starts
/// following it, sending each step to `tx`; returns the window.
pub async fn open_window(
    consumer: Arc<SubcConsumer>,
    fingerprint: &str,
    tx: mpsc::UnboundedSender<Result<Notice, String>>,
) -> Result<Window, String> {
    let window = open_using(fingerprint, async |op, params| {
        let (target, identity, body) = request(op, &params);
        super::call(&consumer, target, identity, body, call_options()).await
    })
    .await?;
    tokio::spawn(watch(consumer, window.id, tx));
    Ok(window)
}

/// Asks callosum to open a pairing window with the computer `fingerprint`
/// through `call`, and reads its answer. A test passes a `call` that plays back callosum's recorded replies.
pub async fn open_using(
    fingerprint: &str,
    call: impl AsyncFnOnce(Op, Value) -> Result<Vec<u8>, CallError>,
) -> Result<Window, String> {
    let params = serde_json::json!({ "fingerprint": fingerprint });
    match call(Op::CallosumPairOpen, params).await {
        Ok(bytes) => serde_json::from_slice::<Opened>(&bytes)
            .map(|opened| Window {
                id: opened.window_id,
                expires_at: opened.expires_at_ms,
                app_may_allow_introductions: opened.app_may_allow_introductions == true,
            })
            .map_err(|error| {
                format!(
                    "{module}\u{2019}s answer could not be read: {error}",
                    module = crate::module_names::CALLOSUM
                )
            }),
        Err(error) => Err(refusal_for(&error, Some(Op::CallosumPairOpen))),
    }
}

/// Follows window `window` until it ends. A watch that drops before then is
/// opened again: it sends the window's state at once, so nothing is lost.
async fn watch(
    consumer: Arc<SubcConsumer>,
    window: u64,
    tx: mpsc::UnboundedSender<Result<Notice, String>>,
) {
    let params = serde_json::json!({ "window_id": window });
    for attempt in 0..5u32 {
        let (target, identity, body) = request(Op::CallosumPairWatch, &params);
        let options = SubscribeOptions {
            event_buffer: 8,
            ..Default::default()
        };
        let mut stream = match consumer.subscribe(target, identity, body, options).await {
            Ok(stream) => stream,
            Err(error) if super::watch_route_dead("callosum", &error) => {
                tokio::time::sleep(Duration::from_millis(500 * u64::from(attempt + 1))).await;
                continue;
            }
            Err(error) => {
                let _ = tx.send(Err(refusal(&error)));
                return;
            }
        };
        while let Some(bytes) = stream.events().recv().await {
            match notice(&bytes) {
                Ok(Some(notice)) => {
                    let ended = notice.step.ended();
                    if tx.send(Ok(notice)).is_err() || ended {
                        return;
                    }
                }
                Ok(None) => {}
                Err(reason) => log_line!("pairing: skipped {reason}"),
            }
        }
        // A refusal, such as a window callosum no longer has, is final.
        match super::ended(&mut stream).await {
            Err(error @ CallError::Module(_)) => {
                let _ = tx.send(Err(refusal(&error)));
                return;
            }
            Err(error @ CallError::RouteDead(_)) => {
                super::watch_route_dead("callosum", &error);
            }
            Ok(()) | Err(_) => {}
        }
        tokio::time::sleep(Duration::from_millis(500 * u64::from(attempt + 1))).await;
    }
    let _ = tx.send(Err(concat!(
        crate::module_name!(CALLOSUM),
        " stopped sending this pairing\u{2019}s progress."
    )
    .into()));
}

/// This app, named in "They match" so that the daemon's one question covers
/// it as well.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WithApp {
    /// This app's account key, 64 lowercase hex characters.
    pub device_key: String,
    /// Its approval key in standard base64; none when it isn't to answer the
    /// other computer's confirmations.
    pub approval_key: Option<String>,
}

/// What a "They match" allows beside the pairing of the two computers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Allows {
    /// This app on the other computer.
    pub app: Option<WithApp>,
    /// That the other computer may add computers here.
    pub introductions: bool,
    /// The earlier pairing the person saw would end, by fingerprint.
    pub take_place_of: Option<String>,
}

/// What a replacement answer says when the earlier pairing can no longer end.
pub const REPLACEMENT_CHANGED: &str =
    "Something changed in the meantime. Look at it again, then answer.";

/// Why an answer to a window's code did not go through.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unconfirmed {
    /// Callosum's code when it refused. Without one, nothing says what the
    /// request did, or it was never sent.
    pub code: Option<String>,
    /// The reason in words for the person.
    pub words: String,
}

/// Answers window `window`'s code: `matches` when the person sees the same
/// code on both computers, with all that this answer `allows`. "They match"
/// waits for the daemon's confirmation.
pub async fn send_confirm(
    consumer: &SubcConsumer,
    window: u64,
    matches: bool,
    allows: &Allows,
) -> Result<(), Unconfirmed> {
    send_confirm_using(window, matches, allows, async |op, params, options| {
        let (target, identity, body) = request(op, &params);
        super::call(consumer, target, identity, body, options).await
    })
    .await
}

/// Answers window `window`'s code through `call`, which a test supplies to
/// play back callosum's recorded replies.
pub async fn send_confirm_using(
    window: u64,
    matches: bool,
    allows: &Allows,
    call: impl AsyncFnOnce(Op, Value, CallOptions) -> Result<Vec<u8>, CallError>,
) -> Result<(), Unconfirmed> {
    let mut params = serde_json::Map::new();
    if allows.introductions {
        params.insert("allow_introductions".into(), true.into());
    }
    if let Some(app) = &allows.app {
        let mut named = serde_json::Map::new();
        if let Some(key) = &app.approval_key {
            named.insert("approval_key".into(), key.as_str().into());
        }
        named.insert("device_key".into(), app.device_key.as_str().into());
        params.insert("app".into(), named.into());
    }
    params.insert("match".into(), matches.into());
    let replacement = allows.take_place_of.as_deref().filter(|_| matches);
    if let Some(fingerprint) = replacement {
        params.insert("take_place_of".into(), fingerprint.into());
    }
    params.insert("window_id".into(), window.into());
    let options = super::operation_options(Op::CallosumPairConfirm, call_options(), Some(matches));
    call(Op::CallosumPairConfirm, params.into(), options)
        .await
        .map(|_| ())
        .map_err(|error| {
            let code = match &error {
                CallError::Module(refused) => Some(refused.code.clone()),
                _ => None,
            };
            let mut words = refusal_for(&error, Some(Op::CallosumPairConfirm));
            if replacement.is_some() && code.as_deref() == Some("fed_pairing_not_pending") {
                words = REPLACEMENT_CHANGED.into();
            }
            Unconfirmed { code, words }
        })
}

/// Ends window `window` early.
pub async fn send_cancel(consumer: &SubcConsumer, window: u64) -> Result<(), String> {
    send_cancel_using(window, async |op, params| {
        let (target, identity, body) = request(op, &params);
        super::call(consumer, target, identity, body, call_options()).await
    })
    .await
}

/// Ends window `window` early through `call`, which a test supplies to play
/// back callosum's recorded replies.
pub async fn send_cancel_using(
    window: u64,
    call: impl AsyncFnOnce(Op, Value) -> Result<Vec<u8>, CallError>,
) -> Result<(), String> {
    call(
        Op::CallosumPairCancel,
        serde_json::json!({ "window_id": window }),
    )
    .await
    .map(|_| ())
    .map_err(|error| refusal_for(&error, Some(Op::CallosumPairCancel)))
}

#[cfg(any(test, feature = "test-support"))]
pub mod fixtures;

#[cfg(test)]
mod replacement_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use fixtures::{answer, case, error};
    use serde_json::json;

    const WAITING: Step = Step::Waiting {
        peer_still_paired: false,
    };
    const CONNECTING: Step = Step::Connecting {
        peer_still_paired: false,
    };

    fn steps(id: &str) -> Vec<Step> {
        case(id)["events"]
            .as_array()
            .unwrap()
            .iter()
            .map(|event| step(&serde_json::to_vec(event).unwrap()).unwrap().unwrap())
            .collect()
    }

    #[test]
    fn a_window_opens_as_callosum_records_it() {
        let opened = case("computer_open_success");
        assert_eq!(
            opened["request"]["params"],
            serde_json::json!({ "fingerprint": "02d449a31fbb267c8f352e9968a79e3e" })
        );
        let reply: Opened = serde_json::from_value(opened["reply"].clone()).unwrap();
        assert_eq!(
            (reply.window_id, reply.expires_at_ms),
            (4294967297, 4000000300000)
        );
        assert_eq!(reply.app_may_allow_introductions, Value::Null);
    }

    #[test]
    fn a_window_goes_from_waiting_through_the_code_to_paired() {
        let code = |peer_confirmed| Step::Code {
            code: "082 917".into(),
            confirm_by: 4000000120000,
            peer_confirmed,
            takes_place_of: None,
        };
        assert_eq!(
            steps("watch_live_to_paired"),
            [
                WAITING,
                CONNECTING,
                code(false),
                code(true),
                Step::Paired {
                    name: "Build box".into(),
                    typed: false,
                    took_place_of: None,
                },
            ]
        );
        // With no confirmation prompt on this system, the answer typed here
        // stood as the confirmation.
        assert_eq!(
            steps("watch_paired_typed"),
            [Step::Paired {
                name: "Build box".into(),
                typed: true,
                took_place_of: None,
            }]
        );
    }

    #[test]
    fn pairing_watch_applies_changes_to_peer_still_paired_within_a_step() {
        let recorded = fixtures::v17_case("watch_peer_still_paired");
        let events = recorded["events"].as_array().unwrap();
        let expected = [
            WAITING,
            Step::Waiting {
                peer_still_paired: true,
            },
            Step::Connecting {
                peer_still_paired: true,
            },
            CONNECTING,
            Step::Expired { here: true },
        ];
        assert_eq!(events.len(), expected.len());

        let mut pairing = Pairing::default();
        let generation = pairing.begin("box", "Build box");
        for (event, expected) in events.iter().zip(expected) {
            let notice = notice(&serde_json::to_vec(event).unwrap())
                .unwrap()
                .unwrap();
            assert_eq!(notice.step, expected);
            assert!(pairing.apply_notice(generation, Ok(notice.clone())));
            assert!(!pairing.apply_notice(generation, Ok(notice)));
            assert_eq!(pairing.session.as_ref().unwrap().step, expected);
        }
    }

    #[test]
    fn pairing_watch_only_takes_a_boolean_true_hint_while_waiting_or_connecting() {
        let read = |event| step(&serde_json::to_vec(&event).unwrap()).unwrap();
        for (state, expected) in [("waiting_for_device", WAITING), ("connecting", CONNECTING)] {
            for value in [
                json!(false),
                json!(null),
                json!("true"),
                json!(1),
                json!({}),
            ] {
                assert_eq!(
                    read(json!({"result": {"state": state, "peer_still_paired": value}})),
                    Some(expected.clone())
                );
            }
        }
        assert_eq!(
            read(
                json!({"result": {"state": "connecting", "peer_still_paired": true, "future": {}}})
            ),
            Some(Step::Connecting {
                peer_still_paired: true
            })
        );
        assert_eq!(
            read(
                json!({"state": "code", "code": "082 917", "confirm_by_ms": 123, "peer_still_paired": true})
            ),
            Some(Step::Code {
                code: "082 917".into(),
                confirm_by: 123,
                peer_confirmed: false,
                takes_place_of: None,
            })
        );
        assert_eq!(
            read(json!({"state": "expired", "by": "here", "peer_still_paired": true})),
            Some(Step::Expired { here: true })
        );
        assert_eq!(
            read(json!({"state": "future", "peer_still_paired": true})),
            None
        );
    }

    /// The watch advances the pairing until it ends; an end stays, a
    /// watch of a pairing that has been replaced changes nothing, and a
    /// watch that can't be followed ends the pairing with why.
    #[test]
    fn a_pairing_keeps_its_end_and_ignores_a_replaced_ones_watch() {
        let mut pairing = Pairing::default();
        let old = pairing.begin("02d449a31fbb267c8f352e9968a79e3e", "Build box");
        let new = pairing.begin("02d449a31fbb267c8f352e9968a79e3e", "Build box");
        assert!(
            !pairing.apply(old, Ok(WAITING)),
            "a replaced pairing's step"
        );
        assert!(pairing.apply(new, Ok(WAITING)));
        assert!(!pairing.apply(new, Ok(WAITING)), "the same step again");
        for step in steps("watch_declined_peer") {
            assert!(pairing.apply(new, Ok(step)));
        }
        assert!(!pairing.apply(new, Err("the watch broke off".into())));
        let session = pairing.session.as_ref().unwrap();
        assert_eq!(session.step, Step::Declined { here: false });
        pairing.put_away();
        assert!(pairing.session.is_none());
        let generation = pairing.begin("02d449a31fbb267c8f352e9968a79e3e", "Build box");
        assert!(pairing.apply(generation, Err("the watch broke off".into())));
        assert_eq!(
            pairing.session.unwrap().step,
            Step::Refused("the watch broke off".into())
        );
    }

    /// Opening a window, answering its code and cancelling it send the
    /// params callosum recorded, and read its replies and refusals.
    #[tokio::test]
    async fn the_calls_send_what_callosum_recorded_and_read_its_replies() {
        use std::cell::RefCell;
        let sent = RefCell::new(Vec::new());
        let reply = |id: &str| answer(case(id));
        let opened = open_using("02d449a31fbb267c8f352e9968a79e3e", async |op, params| {
            sent.borrow_mut().push((op, params));
            reply("computer_open_success")
        })
        .await;
        assert_eq!(
            opened,
            Ok(Window {
                id: 4294967297,
                expires_at: 4000000300000,
                app_may_allow_introductions: false,
            })
        );
        let refused = open_using("9f72ea0cf49536e3c66c787f705186df", async |_, _| {
            reply("computer_open_not_available")
        })
        .await;
        assert_eq!(
            refused,
            Err("This computer can’t be paired now: it is not available on the account.".into())
        );
        let answered = send_confirm_using(
            4294967297,
            true,
            &Allows::default(),
            async |op, params, options| {
                assert_eq!(options.timeout, CONFIRM_TIMEOUT);
                sent.borrow_mut().push((op, params));
                reply("computer_confirm_success")
            },
        )
        .await;
        assert_eq!(answered, Ok(()));
        let cancelled = send_cancel_using(4294967298, async |op, params| {
            sent.borrow_mut().push((op, params));
            reply("cancel_computer_window")
        })
        .await;
        assert_eq!(cancelled, Ok(()));
        let sent = sent.into_inner();
        assert_eq!(sent.len(), 3);
        for ((op, params), id) in sent.iter().zip([
            "computer_open_success",
            "computer_confirm_success",
            "cancel_computer_window",
        ]) {
            assert_eq!(op.name(), case(id)["request"]["method"], "{id}");
            assert_eq!(*params, case(id)["request"]["params"], "{id}");
        }
    }

    /// "They match" with this app sends what callosum recorded, to the byte,
    /// and each refusal keeps its code, which decides what may follow.
    #[tokio::test]
    async fn an_answer_that_names_this_app_sends_what_callosum_recorded() {
        for (id, code) in [
            (
                "computer_confirm_app_not_from_alfonso",
                Some("fed_not_authorized"),
            ),
            (
                "computer_confirm_app_without_match",
                Some("fed_bad_request"),
            ),
            (
                "computer_confirm_app_bad_approval_key",
                Some("fed_bad_request"),
            ),
            (
                "computer_confirm_app_not_in_account",
                Some("fed_not_account_device"),
            ),
            (
                "computer_confirm_app_is_a_phone",
                Some("fed_class_not_allowed"),
            ),
            (
                "computer_confirm_app_question_too_long",
                Some("fed_bad_request"),
            ),
            ("computer_confirm_app_success", None),
        ] {
            let recorded = &case(id)["request"]["params"];
            let allows = Allows {
                app: Some(recorded_app(recorded)),
                introductions: false,
                take_place_of: None,
            };
            let window = recorded["window_id"].as_u64().unwrap();
            let matches = recorded["match"].as_bool().unwrap();
            let answered =
                send_confirm_using(window, matches, &allows, async |op, params, options| {
                    assert_eq!(op.name(), case(id)["request"]["method"], "{id}");
                    // This app never asks for both at once, so the member
                    // that callosum refuses beside it is only the sample's.
                    let mut recorded = recorded.as_object().unwrap().clone();
                    recorded.shift_remove("allow_remote_pairing");
                    assert_eq!(
                        serde_json::to_string(&params).unwrap(),
                        serde_json::to_string(&recorded).unwrap(),
                        "{id}"
                    );
                    if matches {
                        assert_eq!(options.timeout, CONFIRM_TIMEOUT);
                    }
                    answer(case(id))
                })
                .await;
            assert_eq!(
                answered.map_err(|refused| refused.code),
                code.map_or(Ok(()), |code| Err(Some(code.to_owned()))),
                "{id}"
            );
        }
    }

    fn recorded_app(params: &Value) -> WithApp {
        WithApp {
            device_key: params["app"]["device_key"].as_str().unwrap().into(),
            approval_key: params["app"]["approval_key"].as_str().map(Into::into),
        }
    }

    /// Callosum says as it opens the window that one answer can carry both
    /// this app and introductions, and takes exactly this request then.
    #[tokio::test]
    async fn one_answer_carries_the_app_and_introductions() {
        let cases: Value =
            serde_json::from_str(fixture!("computer-pairing-ops-v14/cases.json")).unwrap();
        let case = |id: &str| {
            let cases = cases["cases"].as_array().unwrap();
            cases.iter().find(|case| case["id"] == id).unwrap().clone()
        };
        let opens = async |reply: Value| {
            let answer = async |_, _| Ok(serde_json::to_vec(&reply).unwrap());
            open_using("02d449a31fbb267c8f352e9968a79e3e", answer)
                .await
                .unwrap()
                .app_may_allow_introductions
        };
        let mut reply = case("computer_open_success")["reply"].clone();
        assert!(opens(reply.clone()).await);
        for odd in [Value::Null, false.into(), "true".into(), 1.into()] {
            reply["app_may_allow_introductions"] = odd.clone();
            assert!(!opens(reply.clone()).await, "{odd}");
        }

        let recorded = case("computer_confirm_app_and_introductions");
        let params = &recorded["request"]["params"];
        let allows = Allows {
            app: Some(recorded_app(params)),
            introductions: true,
            take_place_of: None,
        };
        let window = params["window_id"].as_u64().unwrap();
        let answered = send_confirm_using(window, true, &allows, async |op, sent, _| {
            assert_eq!(op.name(), recorded["request"]["method"]);
            assert_eq!(
                serde_json::to_string(&sent).unwrap(),
                serde_json::to_string(params).unwrap()
            );
            answer(&recorded)
        })
        .await;
        assert_eq!(answered, Ok(()));
    }

    /// Without an approval key the member is left out, not sent empty; and an
    /// answer that never came has no code.
    #[tokio::test]
    async fn an_app_without_an_approval_key_leaves_the_member_out() {
        let allows = Allows {
            app: Some(WithApp {
                device_key: "99".repeat(32),
                approval_key: None,
            }),
            introductions: false,
            take_place_of: None,
        };
        let lost = send_confirm_using(7, true, &allows, async |_, params, _| {
            assert_eq!(
                params["app"],
                serde_json::json!({ "device_key": "99".repeat(32) })
            );
            Err(CallError::NotSent("gone".into()))
        })
        .await;
        assert_eq!(lost.unwrap_err().code, None);
    }

    #[test]
    fn every_end_says_where_it_happened_and_why() {
        assert_eq!(
            steps("watch_declined_here"),
            [Step::Declined { here: true }]
        );
        assert_eq!(
            steps("watch_declined_peer"),
            [Step::Declined { here: false }]
        );
        assert_eq!(steps("watch_expired_peer"), [Step::Expired { here: false }]);
        assert_eq!(steps("watch_expired_here"), [Step::Expired { here: true }]);
        for reason in [
            "commit_mismatch",
            "protocol",
            "device_changed",
            "confirm_failed",
            "peer_failed",
            "interrupted",
        ] {
            assert_eq!(
                steps(&format!("watch_failed_{reason}")),
                [Step::Failed {
                    reason: reason.into(),
                    old_device: None,
                }]
            );
        }
    }

    /// A computer with the ID of one paired here: the end names that one
    /// until it is unpaired.
    #[test]
    fn an_old_key_names_the_device_to_unpair_while_it_is_paired() {
        assert_eq!(
            steps("watch_failed_machine_already_paired"),
            [Step::Failed {
                reason: ALREADY_PAIRED.into(),
                old_device: Some(OldDevice {
                    name: "Build box".into(),
                    fingerprint: "9f72ea0cf49536e3c66c787f705186df".into(),
                }),
            }]
        );
        assert_eq!(
            steps("watch_failed_machine_unpaired_since"),
            [Step::Failed {
                reason: ALREADY_PAIRED.into(),
                old_device: None,
            }]
        );
        let unreadable = br#"{"state":"failed","reason":"machine_already_paired","old_device":7}"#;
        assert_eq!(
            step(unreadable).unwrap().unwrap(),
            Step::Failed {
                reason: ALREADY_PAIRED.into(),
                old_device: None,
            }
        );
    }

    /// This app can read every reply, notice and refusal among the recorded
    /// samples in full.
    #[test]
    fn this_app_reads_every_recorded_reply() {
        use crate::wire::computers::{inventory, list_reply};
        let bytes = |value: &Value| serde_json::to_vec(value).unwrap();
        let (mut lists, mut inventories, mut ends, mut refusals, mut plain) = (0, 0, 0, 0, 0);
        for case in fixtures::cases() {
            let id = case["id"].as_str().unwrap();
            if case.get("error").is_some() {
                let CallError::Module(refused) = error(case) else {
                    panic!("{id}");
                };
                assert!(
                    !refused.code.is_empty() && !refused.message.is_empty(),
                    "{id}"
                );
                assert!(!refusal_for(&error(case), Some(Op::CallosumPairConfirm)).is_empty());
                refusals += 1;
                continue;
            }
            let method = case["request"]["method"].as_str().unwrap();
            let told = case.get("notices").or_else(|| case.get("events"));
            let told: Vec<&Value> = match told {
                Some(told) => told.as_array().unwrap().iter().collect(),
                None => vec![&case["reply"]],
            };
            assert!(!told.is_empty(), "{id}");
            for value in told {
                match method {
                    "callosum.pairing_candidates_read" => {
                        let (_, unreadable) = list_reply(&bytes(value)).unwrap();
                        assert!(unreadable.is_empty(), "{id}: {unreadable:?}");
                        lists += 1;
                    }
                    "callosum.devices_watch" | "callosum.devices_read" => {
                        let (read, unreadable) = inventory(&bytes(value)).unwrap();
                        assert!(unreadable.is_empty(), "{id}: {unreadable:?}");
                        assert!(read.devices.iter().all(|d| d.trust.is_some()), "{id}");
                        inventories += 1;
                    }
                    "callosum.pairing_computer_watch" => {
                        assert!(step(&bytes(value)).unwrap().is_some(), "{id}");
                        ends += 1;
                    }
                    "callosum.pairing_computer_open" => {
                        serde_json::from_value::<Opened>(value.clone()).unwrap();
                        plain += 1;
                    }
                    "callosum.unpair"
                    | "callosum.pairing_computer_confirm"
                    | "callosum.pairing_cancel"
                    | "callosum.sharing_set" => plain += 1,
                    other => panic!("{id}: no reader for {other}"),
                }
            }
        }
        assert!(
            [lists, inventories, ends, refusals, plain]
                .iter()
                .all(|&count| count > 1),
            "{lists} lists, {inventories} inventories, {ends} steps, {refusals} refusals, {plain}"
        );
    }

    #[test]
    fn an_answer_and_a_cancel_carry_what_callosum_recorded() {
        let confirmed = case("computer_confirm_success");
        assert_eq!(
            confirmed["request"]["params"],
            serde_json::json!({ "match": true, "window_id": 4294967297u64 })
        );
        assert_eq!(
            case("cancel_computer_window")["request"]["params"],
            serde_json::json!({ "window_id": 4294967298u64 })
        );
        assert_eq!(
            case("cancel_qr_window")["request"]["params"],
            serde_json::json!({ "window_id": 1 })
        );
        for id in [
            "computer_confirm_success",
            "cancel_computer_window",
            "cancel_qr_window",
        ] {
            assert_eq!(case(id)["reply"], serde_json::json!({}), "{id}");
        }
    }

    #[test]
    fn pairing_operations_read_each_recorded_refusal() {
        for (id, write, words) in [
            (
                "computer_open_not_direct",
                Some(Op::CallosumPairOpen),
                "This computer refused it.",
            ),
            (
                "computer_open_not_available",
                Some(Op::CallosumPairOpen),
                "This computer can’t be paired now: it is not available on the account.",
            ),
            (
                "computer_watch_not_direct",
                None,
                "Connected Devices couldn’t give the pairing status.",
            ),
            (
                "computer_confirm_not_pending",
                Some(Op::CallosumPairConfirm),
                "The code is no longer waiting for an answer.",
            ),
            (
                "computer_confirm_not_direct",
                Some(Op::CallosumPairConfirm),
                "This computer refused it.",
            ),
            (
                "computer_confirm_already_answered",
                Some(Op::CallosumPairConfirm),
                "The code is no longer waiting for an answer.",
            ),
            (
                "cancel_not_direct",
                Some(Op::CallosumPairCancel),
                "This computer refused it.",
            ),
            (
                "cancel_unknown_window",
                Some(Op::CallosumPairCancel),
                "This pairing has ended.",
            ),
        ] {
            assert_eq!(refusal_for(&error(case(id)), write), words, "{id}");
        }
    }

    /// Why the person's confirmation is missing shows in Callosum's own
    /// sentence; an older Callosum's refusal keeps the words it had.
    #[tokio::test]
    async fn a_missing_confirmation_shows_callosums_sentence() {
        use crate::wire::operator_confirmation::samples::{older, refusals};
        let confirmed = async |refusal| {
            send_confirm_using(4294967297, true, &Allows::default(), async |_, _, _| {
                Err(CallError::Module(refusal))
            })
            .await
            .map_err(|refused| refused.words)
        };
        let refusals = refusals("Nothing was paired.");
        for refusal in &refusals {
            assert_eq!(
                confirmed(refusal.clone()).await,
                Err(refusal.message.clone())
            );
        }
        assert_eq!(
            confirmed(older(&refusals[0])).await,
            Err("Verifying it\u{2019}s you didn\u{2019}t complete, so nothing was paired.".into())
        );
    }

    #[test]
    fn a_backoff_says_how_long_to_wait() {
        let mut body =
            subc_protocol::ErrorBody::new("fed_operator_confirmation_backoff", "backed off");
        body.detail = Some(serde_json::json!({ "retry_after_ms": 29000 }));
        assert_eq!(
            refusal(&CallError::Module(body)),
            "Wait 29 seconds before you verify it\u{2019}s you again."
        );
        let without =
            subc_protocol::ErrorBody::new("fed_operator_confirmation_backoff", "backed off");
        assert_eq!(
            refusal(&CallError::Module(without)),
            "Wait a moment before you verify it\u{2019}s you again."
        );
    }
}
