//! Direct Callosum operations for adding a phone or app to a paired computer.

mod lifecycle;

pub use lifecycle::{RemotePairing, WriteStatus, notice_belongs_to_attempt};

use std::{future::Future, time::Duration};

use serde::Deserialize;
use serde_json::{Value, json};
use subc_client_rs::{CallError, CallOptions, SubcConsumer, SubscribeOptions, Subscription};
use subc_protocol::ErrorBody;
use tokio::sync::mpsc;

use super::pairing::CONFIRM_TIMEOUT;
use super::{Op, call_options, ended, maybe_sent, operator_confirmation, request};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Class {
    Phone,
    App,
}

impl Class {
    fn word(self) -> &'static str {
        match self {
            Self::Phone => "phone",
            Self::App => "app",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Confirm,
    Decline,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Candidate {
    pub fingerprint: String,
    pub short_fingerprint: String,
    pub name: String,
    pub platform: String,
    pub class: Class,
}

#[derive(Deserialize)]
struct Candidates {
    devices: Vec<Candidate>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct OpenReply {
    pub attempt_id: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum WriteReply {
    Opened(OpenReply),
    Acknowledged,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Write {
    Open {
        target: String,
        device: String,
        class: Class,
    },
    Confirm {
        attempt_id: String,
        decision: Decision,
    },
    Cancel {
        attempt_id: String,
    },
    PermissionSet {
        fingerprint: String,
        phone: bool,
        app: bool,
        /// None leaves the permission unchanged and works with older services.
        computer: Option<bool>,
    },
    VaultHoldClear {
        fingerprint: String,
    },
}

impl Write {
    pub fn op(&self) -> Op {
        match self {
            Self::Open { .. } => Op::CallosumRemotePairingOpen,
            Self::Confirm { .. } => Op::CallosumRemotePairingConfirm,
            Self::Cancel { .. } => Op::CallosumRemotePairingCancel,
            Self::PermissionSet { .. } => Op::CallosumRemotePairingPermissionSet,
            Self::VaultHoldClear { .. } => Op::CallosumVaultHoldClear,
        }
    }

    fn params(&self) -> Value {
        match self {
            Self::Open {
                target,
                device,
                class,
            } => {
                json!({ "class": class.word(), "device": device, "target": target })
            }
            Self::Confirm {
                attempt_id,
                decision,
            } => json!({ "attempt_id": attempt_id,
                "decision": match decision {
                    Decision::Confirm => "confirm",
                    Decision::Decline => "decline",
                }
            }),
            Self::Cancel { attempt_id } => json!({ "attempt_id": attempt_id }),
            Self::PermissionSet {
                fingerprint,
                phone,
                app,
                computer,
            } => {
                let mut params = json!({ "app": app, "fingerprint": fingerprint, "phone": phone });
                if let Some(computer) = computer {
                    params["computer"] = json!(computer);
                }
                params
            }
            Self::VaultHoldClear { fingerprint } => vault_hold_params(fingerprint, Some(true)),
        }
    }

    fn options(&self) -> CallOptions {
        match self {
            // These calls can wait for an answer to the computer's own prompt.
            Self::Confirm {
                decision: Decision::Confirm,
                ..
            }
            | Self::PermissionSet { phone: true, .. }
            | Self::PermissionSet { app: true, .. }
            | Self::PermissionSet {
                computer: Some(true),
                ..
            }
            | Self::VaultHoldClear { .. } => CallOptions {
                timeout: CONFIRM_TIMEOUT,
                ..Default::default()
            },
            _ => call_options(),
        }
    }
}

fn vault_hold_params(fingerprint: &str, clear: Option<bool>) -> Value {
    match clear {
        Some(clear) => json!({ "clear": clear, "fingerprint": fingerprint }),
        None => json!({ "fingerprint": fingerprint }),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    NotAuthorized,
    TargetUnavailable,
    PairingExpired,
    NotExposed,
    /// `fed_not_exposed` with `detail.reason` `"vault_hold"`: the computer
    /// holds this device's access to its vault until a person there allows it.
    VaultHeld,
    NotPaired,
    NotAllowed,
    BadRequest,
    ConfirmationRefused,
    ConfirmationBackoff {
        retry_after_ms: Option<u64>,
    },
    /// The person didn't confirm it on this computer, or couldn't be asked:
    /// Callosum's own sentence saying why.
    Unconfirmed(String),
    PairingBusy,
    PairingNotPending,
    Other(String),
    WriteRefused,
    WriteBusy,
}

impl Refusal {
    fn of(refusal: &ErrorBody) -> Self {
        match operator_confirmation::sentence(refusal) {
            Some(sentence) => Self::Unconfirmed(sentence),
            None => Self::decode(&refusal.code, refusal.detail.as_ref()),
        }
    }

    fn decode(code: &str, detail: Option<&Value>) -> Self {
        match code {
            "fed_not_authorized" => Self::NotAuthorized,
            "fed_target_unavailable" => Self::TargetUnavailable,
            "fed_pairing_expired" => Self::PairingExpired,
            "fed_not_exposed" if super::vault_hold_refusal(code, detail) => Self::VaultHeld,
            "fed_not_exposed" => Self::NotExposed,
            "fed_not_paired" => Self::NotPaired,
            "fed_not_allowed" => Self::NotAllowed,
            "fed_bad_request" | "fed_bad_call" => Self::BadRequest,
            "fed_operator_confirmation_refused" => Self::ConfirmationRefused,
            "fed_operator_confirmation_backoff" => Self::ConfirmationBackoff {
                retry_after_ms: detail
                    .and_then(|value| value.get("retry_after_ms"))
                    .and_then(Value::as_u64),
            },
            "fed_pairing_busy" => Self::PairingBusy,
            "fed_pairing_not_pending" => Self::PairingNotPending,
            other => Self::Other(other.into()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    Refused(Refusal),
    Unavailable,
    Unreadable,
    OutcomeUnknown,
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

pub fn write_failure(op: Op, error: &CallError) -> Failure {
    if let CallError::Module(refusal) = error {
        super::log_write_refusal("callosum", op.name(), refusal);
        if let Refusal::Other(_) = Refusal::of(refusal) {
            let refused = if super::transient_refusal(refusal.detail.as_ref()) {
                Refusal::WriteBusy
            } else {
                Refusal::WriteRefused
            };
            return Failure::Refused(refused);
        }
    }
    failure(error, true)
}

fn candidates_reply(bytes: &[u8]) -> Result<Vec<Candidate>, Failure> {
    let Candidates { devices } = serde_json::from_slice(bytes).map_err(|_| Failure::Unreadable)?;
    Ok(devices)
}

fn write_reply(op: Op, bytes: &[u8]) -> Result<WriteReply, Failure> {
    // A bad answer can't tell us whether a write took effect.
    if op == Op::CallosumRemotePairingOpen {
        serde_json::from_slice(bytes)
            .map(WriteReply::Opened)
            .map_err(|_| Failure::OutcomeUnknown)
    } else {
        match serde_json::from_slice::<Value>(bytes) {
            Ok(Value::Object(fields)) if fields.is_empty() => Ok(WriteReply::Acknowledged),
            _ => Err(Failure::OutcomeUnknown),
        }
    }
}

fn empty_params() -> Value {
    json!({})
}

pub async fn read_candidates(consumer: &SubcConsumer) -> Result<Vec<Candidate>, Failure> {
    read_candidates_using(|op, params| async move {
        let (target, identity, body) = request(op, &params);
        super::call(consumer, target, identity, body, call_options()).await
    })
    .await
}

/// Runs the device chooser's request and decoder with a supplied sender.
pub async fn read_candidates_using(
    call: impl AsyncFnOnce(Op, Value) -> Result<Vec<u8>, CallError>,
) -> Result<Vec<Candidate>, Failure> {
    let bytes = call(Op::CallosumRemotePairingCandidatesRead, empty_params())
        .await
        .map_err(|error| failure(&error, false))?;
    candidates_reply(&bytes)
}

/// Sends a write through the shared call path. If the answer is lost after
/// the request may have arrived, the app reports uncertainty rather than resending it.
pub async fn send(consumer: &SubcConsumer, write: &Write) -> Result<WriteReply, Failure> {
    send_using(write, |op, params, options| async move {
        let (target, identity, body) = request(op, &params);
        super::call(consumer, target, identity, body, options).await
    })
    .await
}

/// Runs the same pairing request and decoder with a supplied sender,
/// including the longer deadline for a request that may open a system prompt.
pub async fn send_using(
    write: &Write,
    call: impl AsyncFnOnce(Op, Value, CallOptions) -> Result<Vec<u8>, CallError>,
) -> Result<WriteReply, Failure> {
    let op = write.op();
    let bytes = call(op, write.params(), write.options())
        .await
        .map_err(|error| write_failure(op, &error))?;
    write_reply(op, &bytes)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Idle,
    Open,
    Connecting,
    Code {
        code: String,
        confirm_by_ms: u64,
    },
    Cancelling,
    Granted,
    Declined,
    Expired,
    Failed,
    /// The confirming computer stopped hearing from the target before the
    /// target reported, so whether the device was added there isn't known.
    /// Never a failure: the person checks again.
    ResultUnknown,
    Other(String),
}

impl State {
    pub fn terminal(&self) -> bool {
        matches!(
            self,
            Self::Granted | Self::Declined | Self::Expired | Self::Failed | Self::ResultUnknown
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub state: State,
    pub attempt_id: Option<String>,
    pub reason: Option<String>,
    pub retry_after_s: Option<u64>,
}

#[derive(Deserialize)]
struct WireNotice {
    state: String,
    attempt_id: Option<String>,
    code: Option<Value>,
    confirm_by_ms: Option<Value>,
    reason: Option<String>,
    retry_after_s: Option<u64>,
}

fn watch_notice(bytes: &[u8]) -> Result<Notice, Failure> {
    let wire: WireNotice = serde_json::from_slice(bytes).map_err(|_| Failure::Unreadable)?;
    let state = match wire.state.as_str() {
        "idle" => State::Idle,
        "open" => State::Open,
        "connecting" => State::Connecting,
        "code" => State::Code {
            code: wire
                .code
                .as_ref()
                .and_then(Value::as_str)
                .filter(|code| {
                    let bytes = code.as_bytes();
                    bytes.len() == 7
                        && bytes[3] == b' '
                        && bytes[..3].iter().chain(&bytes[4..]).all(u8::is_ascii_digit)
                })
                .ok_or(Failure::Unreadable)?
                .to_owned(),
            confirm_by_ms: wire
                .confirm_by_ms
                .as_ref()
                .and_then(Value::as_u64)
                .ok_or(Failure::Unreadable)?,
        },
        "cancelling" => State::Cancelling,
        "granted" => State::Granted,
        "declined" => State::Declined,
        "expired" => State::Expired,
        "failed" => State::Failed,
        "result_unknown" => State::ResultUnknown,
        _ => State::Other(wire.state),
    };
    if !matches!(state, State::Idle | State::Other(_)) && wire.attempt_id.is_none() {
        return Err(Failure::Unreadable);
    }
    Ok(Notice {
        state,
        attempt_id: wire.attempt_id,
        reason: wire.reason,
        retry_after_s: wire.retry_after_s,
    })
}

fn watch_end(closed: Result<(), CallError>, terminal: bool) -> Result<(), Failure> {
    closed.map_err(|error| failure(&error, false))?;
    if terminal {
        Ok(())
    } else {
        Err(Failure::WatchEnded)
    }
}

/// Streams one watch through the ending of the current attempt. The wire
/// closes after a terminal notice, but a successful subscribe can also close
/// with a module refusal before sending a notice.
pub async fn watch(
    consumer: &SubcConsumer,
    tx: mpsc::UnboundedSender<Notice>,
) -> Result<(), Failure> {
    watch_using(
        tx,
        |op, params| async move {
            let (target, identity, body) = request(op, &params);
            consumer
                .subscribe(target, identity, body, SubscribeOptions::default())
                .await
        },
        receive_notice,
        ended,
    )
    .await
}

async fn receive_notice(watch: &mut Subscription) -> Option<Vec<u8>> {
    watch.events().recv().await
}

/// Opens the same watch and decodes its notices with a supplied subscription.
/// The receiver supplies bytes until the watch ends; the last callback
/// distinguishes a clean ending from a refusal.
pub async fn watch_using<S, B: AsRef<[u8]>, F: Future<Output = Result<S, CallError>>>(
    tx: mpsc::UnboundedSender<Notice>,
    mut subscribe: impl FnMut(Op, Value) -> F,
    mut receive: impl AsyncFnMut(&mut S) -> Option<B>,
    mut end: impl AsyncFnMut(&mut S) -> Result<(), CallError>,
) -> Result<(), Failure> {
    let mut pause = super::REOPEN_AFTER;
    let mut terminal = false;
    loop {
        let closed = match subscribe(Op::CallosumRemotePairingWatch, empty_params()).await {
            Ok(mut watch) => loop {
                tokio::select! {
                    _ = tx.closed() => return Ok(()),
                    bytes = receive(&mut watch) => {
                        let Some(bytes) = bytes else { break end(&mut watch).await; };
                        let notice = watch_notice(bytes.as_ref())?;
                        pause = super::REOPEN_AFTER;
                        terminal |= notice.state.terminal();
                        if tx.send(notice).is_err() {
                            return Ok(());
                        }
                    }
                }
            },
            Err(error) => Err(error),
        };
        if !matches!(&closed, Err(error) if super::watch_route_dead("callosum", error)) {
            return watch_end(closed, terminal);
        }
        tokio::select! {
            _ = tx.closed() => return Ok(()),
            () = tokio::time::sleep(pause) => {}
        }
        pause = (pause * 2).min(Duration::from_secs(60));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use subc_protocol::RouteTarget;

    const VECTORS: &str = include_str!("../../../../fixtures/remote-pairing-ops-v2/ops.json");
    const OLDER_VECTORS: &str = include_str!("../../../../fixtures/remote-pairing-ops-v1/ops.json");
    const APPROVER_HELD: &str =
        include_str!("../../../../fixtures/callosum-desktop-approver-v2.6/cases.json");
    const APPROVER_OLDER: &str =
        include_str!("../../../../fixtures/callosum-desktop-approver-v2.1/cases.json");
    const ATTEMPT: &str = "abababababababababababababababab";
    const COMPUTER: &str = "cdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcd";
    const PHONE: &str = "eedd883da0a9451593dc0a38e583fb77";

    fn module_error(value: &Value) -> CallError {
        CallError::Module(serde_json::from_value::<ErrorBody>(value.clone()).unwrap())
    }

    #[tokio::test(start_paused = true)]
    async fn route_dead_watch_reopens_with_growing_pause_before_reporting_failure() {
        let started = tokio::time::Instant::now();
        let (tx, mut rx) = mpsc::unbounded_channel();
        let mut opened = Vec::new();
        let finished = watch_using(
            tx,
            |op, _| {
                assert_eq!(op, Op::CallosumRemotePairingWatch);
                opened.push(started.elapsed());
                std::future::ready(if opened.len() <= 2 {
                    Ok(())
                } else {
                    Err(CallError::Module(ErrorBody::new(
                        "no_pairing",
                        "no pairing is active",
                    )))
                })
            },
            async |_| None::<Vec<u8>>,
            async |_| Err(super::super::route_dead_for_test()),
        )
        .await;
        assert_eq!(
            opened,
            [
                Duration::ZERO,
                Duration::from_secs(1),
                Duration::from_secs(3)
            ],
            "a dead route must reopen with growing pauses, not end cleanly"
        );
        assert!(matches!(finished, Err(Failure::Refused(_))));
        assert!(
            rx.try_recv().is_err(),
            "nothing was published during reopen"
        );
    }

    #[test]
    fn pinned_requests_and_outcomes() {
        let vectors: Value = serde_json::from_str(VECTORS).unwrap();
        let open = Write::Open {
            target: COMPUTER.into(),
            device: PHONE.into(),
            class: Class::Phone,
        };
        let confirm = Write::Confirm {
            attempt_id: ATTEMPT.into(),
            decision: Decision::Confirm,
        };
        let cancel = Write::Cancel {
            attempt_id: ATTEMPT.into(),
        };
        let permission = Write::PermissionSet {
            computer: None,
            fingerprint: COMPUTER.into(),
            phone: true,
            app: false,
        };
        let clear = Write::VaultHoldClear {
            fingerprint: COMPUTER.into(),
        };
        let expected = [
            Some(Refusal::NotAuthorized),
            Some(Refusal::TargetUnavailable),
            None,
            Some(Refusal::NotAuthorized),
            Some(Refusal::PairingExpired),
            Some(Refusal::NotAuthorized),
            Some(Refusal::PairingExpired),
            Some(Refusal::NotAuthorized),
            Some(Refusal::NotPaired),
            Some(Refusal::NotAuthorized),
            Some(Refusal::NotAllowed),
            Some(Refusal::NotAuthorized),
            Some(Refusal::BadRequest),
            Some(Refusal::NotAuthorized),
            None,
            Some(Refusal::NotAuthorized),
            None,
        ];
        // The first cases are v1.0's, unchanged in v1.1; the rest have ids
        // and are read by `tagged_states_acknowledgments_and_devices`.
        let cases = &vectors["cases"].as_array().unwrap()[..expected.len()];
        assert!(cases.iter().all(|case| case.get("id").is_none()));
        for (index, (case, refusal)) in cases.iter().zip(expected).enumerate() {
            let (op, params) = match index {
                0..=2 => (open.op(), open.params()),
                3..=4 => (confirm.op(), confirm.params()),
                5..=6 => (cancel.op(), cancel.params()),
                7..=8 => (permission.op(), permission.params()),
                9..=10 => (clear.op(), clear.params()),
                11..=12 => (clear.op(), vault_hold_params(COMPUTER, None)),
                13..=14 => (Op::CallosumRemotePairingCandidatesRead, empty_params()),
                15..=16 => (Op::CallosumRemotePairingWatch, empty_params()),
                _ => unreachable!(),
            };
            let (target, _, body) = request(op, &params);
            assert!(
                matches!(target, RouteTarget::ManagementSurface { module_id } if module_id == "callosum")
            );
            assert_eq!(
                body,
                serde_json::to_vec(&case["request"]).unwrap(),
                "request at case {index}"
            );
            let outcome = &case["outcome"];
            if let Some(refusal) = refusal {
                let error = module_error(&outcome["error"]);
                if op == Op::CallosumRemotePairingWatch {
                    assert_eq!(watch_end(Err(error), false), Err(Failure::Refused(refusal)));
                } else {
                    let write = op != Op::CallosumRemotePairingCandidatesRead;
                    assert_eq!(
                        failure(&error, write),
                        Failure::Refused(refusal),
                        "refusal at case {index}"
                    );
                }
            } else if op == open.op() {
                assert_eq!(
                    write_reply(op, &serde_json::to_vec(&outcome["reply"]).unwrap()),
                    Ok(WriteReply::Opened(OpenReply {
                        attempt_id: ATTEMPT.into()
                    }))
                );
            } else if op == Op::CallosumRemotePairingCandidatesRead {
                assert_eq!(
                    candidates_reply(&serde_json::to_vec(&outcome["reply"]).unwrap()),
                    Ok(Vec::new())
                );
            } else {
                let notices = case["notices"].as_array().unwrap();
                assert_eq!(notices.len(), 1);
                assert_eq!(
                    watch_notice(&serde_json::to_vec(&notices[0]).unwrap()),
                    Ok(Notice {
                        state: State::Idle,
                        attempt_id: None,
                        reason: None,
                        retry_after_s: None,
                    })
                );
            }
        }
    }

    /// The case of Callosum's samples with `id`.
    fn case(id: &str) -> Value {
        let vectors: Value = serde_json::from_str(VECTORS).unwrap();
        vectors["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|case| case["id"] == id)
            .unwrap_or_else(|| panic!("no case {id}"))
            .clone()
    }

    /// Callosum's tagged cases from its real handlers: candidates, every
    /// watch state the screens draw (the hourly limit arrives on the watch as
    /// a failed attempt, not as a refusal of `open`), the four writes' bare
    /// acknowledgments, and a held phone's vault refusal.
    #[test]
    fn tagged_states_acknowledgments_and_devices() {
        let reply = |id: &str| serde_json::to_vec(&case(id)["outcome"]["reply"]).unwrap();
        let devices = candidates_reply(&reply("candidates-phone-and-app")).unwrap();
        let classes: Vec<_> = devices.iter().map(|d| (d.name.as_str(), d.class)).collect();
        assert_eq!(
            classes,
            [
                ("Example Desktop", Class::App),
                ("Example Phone", Class::Phone)
            ]
        );
        assert_eq!(devices[1].short_fingerprint, "80b46baa");
        let notice = |id: &str| {
            let notices = case(id)["notices"].as_array().unwrap().clone();
            assert_eq!(notices.len(), 1, "{id}");
            watch_notice(&serde_json::to_vec(&notices[0]).unwrap()).unwrap()
        };
        for (id, state) in [
            ("watch-open", State::Open),
            ("watch-connecting", State::Connecting),
            ("watch-cancelling", State::Cancelling),
            ("watch-granted", State::Granted),
            ("watch-expired", State::Expired),
            ("watch-declined", State::Declined),
            ("watch-failed", State::Failed),
        ] {
            let notice = notice(id);
            assert_eq!(notice.state, state, "{id}");
            assert!(notice.attempt_id.is_some(), "{id}");
        }
        assert_eq!(
            notice("watch-code").state,
            State::Code {
                code: "118 219".into(),
                confirm_by_ms: 1_800_000_120_000
            }
        );
        assert_eq!(
            notice("watch-failed").reason.as_deref(),
            Some("fed_not_allowed")
        );
        let limited = notice("watch-open-hourly-limit");
        assert_eq!(limited.state, State::Failed);
        assert_eq!(limited.reason.as_deref(), Some("fed_pairing_busy"));
        assert_eq!(limited.retry_after_s, Some(1800));
        for (id, op) in [
            ("confirm-ack", Op::CallosumRemotePairingConfirm),
            ("cancel-ack", Op::CallosumRemotePairingCancel),
            ("permission-set-ack", Op::CallosumRemotePairingPermissionSet),
            ("vault-hold-clear-ack", Op::CallosumVaultHoldClear),
        ] {
            assert_eq!(
                write_reply(op, &reply(id)),
                Ok(WriteReply::Acknowledged),
                "{id}"
            );
        }
        let refused = module_error(&case("vault-hold-dispatch-refused")["outcome"]["error"]);
        assert_eq!(
            failure(&refused, true),
            Failure::Refused(Refusal::VaultHeld)
        );
        assert_eq!(
            write_failure(Op::CallosumRemotePairingOpen, &refused),
            Failure::Refused(Refusal::VaultHeld)
        );
    }

    /// Both recorded refusals with `detail.reason` `"vault_hold"` read as
    /// `VaultHeld` here, never as `Other` (which writes turn into `WriteRefused`).
    #[test]
    fn both_recorded_vault_hold_refusals_read_as_vault_held() {
        let approver: Value = serde_json::from_str(APPROVER_HELD).unwrap();
        let from_approver: Value =
            serde_json::from_str(approver["vault_hold"]["held"]["reply"].as_str().unwrap())
                .unwrap();
        for value in [
            case("vault-hold-dispatch-refused")["outcome"]["error"].clone(),
            from_approver,
        ] {
            let refusal = module_error(&value);
            let CallError::Module(body) = &refusal else {
                panic!("expected a module refusal");
            };
            assert_eq!(Refusal::of(body), Refusal::VaultHeld);
            assert_eq!(
                failure(&refusal, false),
                Failure::Refused(Refusal::VaultHeld)
            );
            assert_eq!(
                failure(&refusal, true),
                Failure::Refused(Refusal::VaultHeld)
            );
            assert_eq!(
                write_failure(Op::CallosumRemotePairingOpen, &refusal),
                Failure::Refused(Refusal::VaultHeld)
            );
        }
    }

    /// An older computer's `fed_not_exposed` without `detail.reason` stays
    /// `NotExposed`, including through a write's refusal mapping.
    #[test]
    fn a_refusal_without_the_hold_reason_stays_not_exposed() {
        let older_ops: Value = serde_json::from_str(OLDER_VECTORS).unwrap();
        let from_ops = older_ops["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|case| case["id"] == "vault-hold-dispatch-refused")
            .unwrap()["outcome"]["error"]
            .clone();
        let older_approver: Value = serde_json::from_str(APPROVER_OLDER).unwrap();
        let from_approver: Value = serde_json::from_str(
            older_approver["vault_hold"]["held"]["reply"]
                .as_str()
                .unwrap(),
        )
        .unwrap();
        for value in [
            from_ops,
            from_approver,
            json!({"code": "fed_not_exposed", "message": "not exposed"}),
        ] {
            let refusal = module_error(&value);
            let CallError::Module(body) = &refusal else {
                panic!("expected a module refusal");
            };
            assert_eq!(Refusal::of(body), Refusal::NotExposed);
            assert_eq!(
                failure(&refusal, true),
                Failure::Refused(Refusal::NotExposed)
            );
            assert_eq!(
                write_failure(Op::CallosumRemotePairingOpen, &refusal),
                Failure::Refused(Refusal::NotExposed)
            );
        }
    }

    #[test]
    fn documented_candidate_and_acknowledgments_are_bare() {
        let devices = candidates_reply(br#"{"devices":[{"fingerprint":"eedd883da0a9451593dc0a38e583fb77","short_fingerprint":"eedd883d","name":"Phone","platform":"ios","class":"phone"}]}"#).unwrap();
        assert_eq!(
            devices,
            vec![Candidate {
                fingerprint: PHONE.into(),
                short_fingerprint: "eedd883d".into(),
                name: "Phone".into(),
                platform: "ios".into(),
                class: Class::Phone
            }]
        );
        assert_eq!(
            candidates_reply(br#"{"result":{"devices":[]}}"#),
            Err(Failure::Unreadable)
        );
        assert_eq!(
            write_reply(
                Op::CallosumRemotePairingOpen,
                br#"{"result":{"attempt_id":"abababababababababababababababab"}}"#
            ),
            Err(Failure::OutcomeUnknown)
        );
        for op in [
            Op::CallosumRemotePairingConfirm,
            Op::CallosumRemotePairingCancel,
            Op::CallosumRemotePairingPermissionSet,
            Op::CallosumVaultHoldClear,
        ] {
            assert_eq!(write_reply(op, b"{}"), Ok(WriteReply::Acknowledged));
            assert_eq!(
                write_reply(op, br#"{"result":{}}"#),
                Err(Failure::OutcomeUnknown)
            );
        }
    }

    #[test]
    fn documented_watch_states_and_an_unknown_state() {
        for (word, state, terminal) in [
            ("open", State::Open, false),
            ("connecting", State::Connecting, false),
            ("cancelling", State::Cancelling, false),
            ("granted", State::Granted, true),
            ("declined", State::Declined, true),
            ("expired", State::Expired, true),
            ("failed", State::Failed, true),
            ("result_unknown", State::ResultUnknown, true),
            ("new_state", State::Other("new_state".into()), false),
        ] {
            let notice = watch_notice(
                &serde_json::to_vec(&json!({"state": word, "attempt_id": ATTEMPT})).unwrap(),
            )
            .unwrap();
            assert_eq!(notice.state, state);
            assert_eq!(notice.state.terminal(), terminal, "{word}");
            assert_eq!(notice.attempt_id.as_deref(), Some(ATTEMPT));
            assert_eq!(notice.reason, None);
            assert_eq!(notice.retry_after_s, None);
        }
        let code = watch_notice(br#"{"state":"code","attempt_id":"abababababababababababababababab","code":"012 345","confirm_by_ms":1790000000000}"#).unwrap();
        assert_eq!(code.attempt_id.as_deref(), Some(ATTEMPT));
        assert_eq!(
            code.state,
            State::Code {
                code: "012 345".into(),
                confirm_by_ms: 1790000000000
            }
        );
        assert!(!code.state.terminal());
        let limited = watch_notice(br#"{"state":"failed","attempt_id":"abababababababababababababababab","reason":"busy","retry_after_s":47}"#).unwrap();
        assert_eq!(limited.state, State::Failed);
        assert_eq!(limited.reason.as_deref(), Some("busy"));
        assert_eq!(limited.retry_after_s, Some(47));
        let future = watch_notice(br#"{"state":"different_code","attempt_id":"abababababababababababababababab","code":{"new":"format"}}"#).unwrap();
        assert_eq!(future.state, State::Other("different_code".into()));
    }

    #[test]
    fn known_watch_states_require_their_fields() {
        for bytes in [
            br#"{"state":"open"}"#.as_slice(),
            br#"{"state":"code","attempt_id":"abababababababababababababababab","code":"012 345"}"#,
            br#"{"state":"code","attempt_id":"abababababababababababababababab","code":"012345","confirm_by_ms":1790000000000}"#,
        ] {
            assert_eq!(watch_notice(bytes), Err(Failure::Unreadable));
        }
    }

    #[test]
    fn a_refused_watch_is_not_a_clean_end() {
        let denied = json!({"code": "fed_not_authorized", "message": "direct callers only"});
        assert_eq!(
            watch_end(Err(module_error(&denied)), true),
            Err(Failure::Refused(Refusal::NotAuthorized))
        );
        assert_eq!(watch_end(Ok(()), true), Ok(()));
        assert_eq!(watch_end(Ok(()), false), Err(Failure::WatchEnded));
    }

    #[test]
    fn a_lost_write_reply_is_not_a_refusal_or_a_success() {
        let lost = CallError::OutcomeUnknown("connection lost".into());
        assert_eq!(failure(&lost, true), Failure::OutcomeUnknown);
        assert_eq!(failure(&lost, false), Failure::Unavailable);
        let ambiguous = CallError::NotSent("no application reply".into());
        assert_eq!(failure(&ambiguous, true), Failure::OutcomeUnknown);
    }

    /// Why the person's confirmation is missing keeps Callosum's own
    /// sentence, whatever the code; an older Callosum's refusal reads as it
    /// did.
    #[test]
    fn a_missing_confirmation_keeps_callosums_sentence() {
        use operator_confirmation::samples::{older, refusals};
        let op = Op::CallosumRemotePairingPermissionSet;
        let read = |refusal| write_failure(op, &CallError::Module(refusal));
        let refusals = refusals("No change was made.");
        for refusal in &refusals {
            assert_eq!(
                read(refusal.clone()),
                Failure::Refused(Refusal::Unconfirmed(refusal.message.clone()))
            );
        }
        for (at, expected) in [
            (0, Refusal::ConfirmationRefused),
            (
                4,
                Refusal::ConfirmationBackoff {
                    retry_after_ms: Some(5000),
                },
            ),
            (
                5,
                Refusal::ConfirmationBackoff {
                    retry_after_ms: None,
                },
            ),
        ] {
            assert_eq!(read(older(&refusals[at])), Failure::Refused(expected));
        }
    }

    #[test]
    fn exposure_and_prompt_refusals_do_not_need_daemon_words() {
        for (value, expected) in [
            (
                json!({"code": "fed_not_exposed", "message": "not exposed"}),
                Refusal::NotExposed,
            ),
            (
                json!({"code": "fed_operator_confirmation_refused", "message": "prompt did not approve"}),
                Refusal::ConfirmationRefused,
            ),
            (
                json!({"code": "fed_operator_confirmation_backoff", "message": "wait", "detail": {"retry_after_ms": 2000}}),
                Refusal::ConfirmationBackoff {
                    retry_after_ms: Some(2000),
                },
            ),
            (
                json!({"code": "future_refusal", "message": "new refusal"}),
                Refusal::Other("future_refusal".into()),
            ),
        ] {
            assert_eq!(
                failure(&module_error(&value), true),
                Failure::Refused(expected)
            );
        }
    }
}
