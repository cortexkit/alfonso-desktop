//! Adding a computer by its code, through this computer's Connected Devices.
//!
//! The service owns the addition after the associated window closes. Its read
//! and watch give the same snapshot. The handler recordings are pinned in
//! `fixtures/computer-add-ops-v1`.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use subc_client_rs::{CallError, SubcConsumer};
use subc_protocol::ErrorBody;
use zeroize::Zeroizing;

use super::{Op, result_or_bare};

pub const CAPABILITY: &str = "computer-add/v1";
/// Watching the additions costs the account service nothing. Before it, Connected
/// Devices asked there every 15 seconds for as long as anybody watched.
pub const QUIET_WATCH: &str = "computer-add-quiet-watch/v1";

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    Asking,
    Deciding,
    Approving,
    Added,
    TakingBack,
    TakenBack,
    Failed,
    #[default]
    #[serde(other)]
    InProgress,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Approver {
    pub name: String,
    pub this_computer: bool,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct Network {
    pub kind: Option<String>,
    pub city: Option<String>,
    pub country: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Computer {
    pub fingerprint: String,
    pub name: String,
    #[serde(default)]
    pub connected: bool,
    pub introduction: Option<String>,
    pub link: Option<String>,
    pub reason: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Replaces {
    pub fingerprint: String,
    pub name: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Row {
    pub request: String,
    #[serde(default)]
    pub step: Step,
    pub name: String,
    /// The new computer, when the service names its fingerprint. Its name can't identify it.
    pub fingerprint: Option<String>,
    pub platform: Option<String>,
    #[serde(default, deserialize_with = "is_in_account")]
    pub in_account: bool,
    pub approved_by: Option<Approver>,
    pub network: Option<Network>,
    pub ends_at_ms: Option<i64>,
    pub works_at_ms: Option<i64>,
    pub approved_at_ms: Option<i64>,
    #[serde(default)]
    pub can_take_back: bool,
    #[serde(default)]
    pub waiting_there: bool,
    #[serde(default)]
    pub computers: Vec<Computer>,
    pub replaces: Option<Replaces>,
    pub reason: Option<String>,
    pub message: Option<String>,
}

fn is_in_account<'de, D: serde::Deserializer<'de>>(value: D) -> Result<bool, D::Error> {
    Ok(Value::deserialize(value)?.as_bool() == Some(true))
}

/// A point-in-time read, or one update from the watch, newest addition first.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Adds {
    pub offered: bool,
    pub adds: Vec<Row>,
}

pub fn row(bytes: &[u8]) -> Option<Row> {
    serde_json::from_value(result_or_bare(bytes).ok()?).ok()
}

pub fn adds(bytes: &[u8]) -> Option<Adds> {
    serde_json::from_value(result_or_bare(bytes).ok()?).ok()
}

/// The service's answer to declining is an empty object, not another row.
pub fn declined(bytes: &[u8]) -> bool {
    result_or_bare(bytes).is_ok_and(|value| value.as_object().is_some_and(|body| body.is_empty()))
}

/// Only what the person saw goes to the service; connection statuses and
/// names aren't how it identifies members of the question.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Confirm {
    pub request: String,
    pub network: AnsweredNetwork,
    pub computers: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replaces: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AnsweredNetwork {
    Same,
    Other,
}

impl Row {
    pub fn confirmation(&self) -> Confirm {
        Confirm {
            request: self.request.clone(),
            network: match self
                .network
                .as_ref()
                .and_then(|network| network.kind.as_deref())
            {
                Some("same") => AnsweredNetwork::Same,
                _ => AnsweredNetwork::Other,
            },
            computers: self
                .computers
                .iter()
                .map(|computer| computer.fingerprint.clone())
                .collect(),
            replaces: self
                .replaces
                .as_ref()
                .map(|earlier| earlier.fingerprint.clone()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RequestId<'a> {
    pub request: &'a str,
}

/// The reason and the retry delay carry more meaning than the envelope's code.
/// `changed` includes the replacement question, not just a sentence.
#[derive(PartialEq, Eq)]
pub struct Refusal {
    pub kind: RefusalKind,
    pub reason: Option<String>,
    pub message: Option<String>,
    pub retry_after_s: Option<u64>,
    pub add: Option<Box<Row>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefusalKind {
    /// There was no route for the request, so nothing left this computer.
    NotSent,
    Add,
    Cancelled,
    AppOnly,
    Refused,
    Unanswered,
}

impl std::fmt::Debug for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // A service error can quote the submitted text.
        f.debug_struct("Refusal")
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

impl Refusal {
    pub fn unanswered() -> Self {
        Self {
            kind: RefusalKind::Unanswered,
            reason: None,
            message: None,
            retry_after_s: None,
            add: None,
        }
    }

    pub fn not_sent() -> Self {
        Self {
            kind: RefusalKind::NotSent,
            ..Self::unanswered()
        }
    }

    pub fn of(error: &CallError) -> Self {
        match error {
            CallError::Module(error) => Self::read(error, |_| true, true),
            _ => Self::unanswered(),
        }
    }

    fn read(error: &ErrorBody, keep: impl Fn(&str) -> bool, keep_row: bool) -> Self {
        let detail = |key| error.detail.as_ref()?.get(key);
        let reason = detail("reason").and_then(Value::as_str);
        Self {
            kind: match error.code.as_str() {
                "fed_computer_add_refused" => RefusalKind::Add,
                "fed_operator_confirmation_refused" => RefusalKind::Cancelled,
                "fed_operator_app_only" => RefusalKind::AppOnly,
                _ => RefusalKind::Refused,
            },
            reason: reason.filter(|reason| keep(reason)).map(str::to_owned),
            message: (!error.message.trim().is_empty() && keep(&error.message))
                .then(|| error.message.clone()),
            retry_after_s: detail("retry_after_s").and_then(Value::as_u64),
            add: (keep_row && reason == Some("changed"))
                .then(|| {
                    serde_json::from_value(detail("add")?.clone())
                        .ok()
                        .map(Box::new)
                })
                .flatten(),
        }
    }
}

/// A code belongs only to its one open request. It isn't a string that a
/// caller can accidentally format or leave in a JSON value.
pub struct Code(Zeroizing<String>);

impl Code {
    pub fn new(code: Zeroizing<String>) -> Self {
        Self(code)
    }

    fn quoted_in(&self, text: &str) -> bool {
        if self.0.is_empty() {
            return false;
        }
        if text.contains(self.0.as_str()) {
            return true;
        }
        // A refusal could quote the digits with different spacing.
        let digits = |text: &str| {
            let mut digits = Zeroizing::new(String::with_capacity(text.len()));
            digits.extend(text.chars().filter(char::is_ascii_digit));
            digits
        };
        let code = digits(&self.0);
        code.len() == 12
            && text
                .split(|c: char| !c.is_ascii_digit() && !c.is_whitespace() && c != '-')
                .any(|piece| digits(piece).contains(code.as_str()))
    }
}

impl std::fmt::Debug for Code {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Code")
    }
}

/// A change to this computer only. The caller gets the input gate's permission
/// for the exact change before handing it to [`Write::send`].
#[derive(Debug)]
pub enum Write {
    Open(Code),
    Confirm(Confirm),
    Decline(String),
    TakeBack(String),
}

#[derive(Debug, PartialEq, Eq)]
pub enum Reply {
    Row(Box<Row>),
    Declined,
}

impl Write {
    pub fn op(&self) -> Op {
        match self {
            Self::Open(_) => Op::CallosumComputerAddOpen,
            Self::Confirm(_) => Op::CallosumComputerAddConfirm,
            Self::Decline(_) => Op::CallosumComputerAddDecline,
            Self::TakeBack(_) => Op::CallosumComputerAddTakeBack,
        }
    }

    fn body(&self) -> Zeroizing<Vec<u8>> {
        #[derive(Serialize)]
        struct Envelope<P> {
            method: &'static str,
            params: P,
        }

        #[derive(Serialize)]
        struct Open<'a> {
            code: &'a str,
        }

        fn encode<P: Serialize>(
            method: &'static str,
            params: P,
            room: usize,
        ) -> Zeroizing<Vec<u8>> {
            let mut body = Zeroizing::new(Vec::with_capacity(room));
            serde_json::to_writer(&mut *body, &Envelope { method, params })
                .expect("addition parameters encode");
            body
        }

        let method = self.op().name();
        match self {
            // Reserve enough for the code even if JSON escapes each byte.
            Self::Open(code) => encode(
                method,
                Open {
                    code: code.0.as_str(),
                },
                128 + code.0.len() * 6,
            ),
            Self::Confirm(confirm) => encode(method, confirm, 0),
            Self::Decline(request) | Self::TakeBack(request) => {
                encode(method, RequestId { request }, 0)
            }
        }
    }

    fn answer(&self, answer: Result<Vec<u8>, CallError>) -> Result<Reply, Refusal> {
        let bytes = match answer {
            Ok(bytes) => Zeroizing::new(bytes),
            Err(error) => {
                return Err(match (self, &error) {
                    (Self::Open(code), CallError::Module(error)) => {
                        Refusal::read(error, |text| !code.quoted_in(text), false)
                    }
                    _ => Refusal::of(&error),
                });
            }
        };
        if let Self::Open(code) = self
            && std::str::from_utf8(&bytes).is_ok_and(|text| code.quoted_in(text))
        {
            return Err(Refusal::unanswered());
        }
        match self {
            Self::Decline(_) => declined(&bytes).then_some(Reply::Declined),
            _ => row(&bytes).map(|row| Reply::Row(Box::new(row))),
        }
        .ok_or_else(Refusal::unanswered)
    }

    /// Do not follow the daemon to another connection, or retry a busy
    /// refusal. Opening the route sends no code and grants no approval.
    pub async fn send(self, consumer: &SubcConsumer, epoch: u64) -> Result<Reply, Refusal> {
        if consumer.current_epoch() != epoch {
            return Err(Refusal::not_sent());
        }
        let (target, identity) = super::request_route(self.op());
        let options = write_options(self.op());
        let route = consumer
            .open_route(target, identity, options.clone())
            .await
            .map_err(|_| Refusal::not_sent())?;
        if consumer.current_epoch() != epoch {
            return Err(Refusal::not_sent());
        }
        // The transport takes ownership of the one encoded body.
        let mut body = self.body();
        let (_cancel, reply) = consumer.request_cancellable_with_reply(
            &route,
            std::mem::take(&mut *body),
            false,
            options,
        );
        self.answer(reply.await.map(subc_client_rs::CallReply::into_body))
    }
}

fn write_options(op: Op) -> super::CallOptions {
    let mut options = super::operation_options(op, super::call_options(), None);
    if op == Op::CallosumComputerAddOpen {
        options.timeout = std::time::Duration::from_secs(45);
    }
    options
}

#[cfg(test)]
mod tests;
