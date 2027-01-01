//! Lines from the programs that add this computer to an account. No raw
//! line or decode error escapes these readers: a line can hold a live code.

use std::borrow::Cow;

use serde::Deserialize;
pub use zeroize::{Zeroize, Zeroizing};

use crate::account_login::{Secret, Wait};

const JOIN_SCHEMA: &str = "ck.setup.join/v1";

#[cfg(test)]
mod tests;

#[derive(Debug, PartialEq, Eq)]
pub enum Line<T> {
    Event(T),
    Unknown,
    Unreadable,
}

#[derive(Deserialize)]
struct Envelope<'a> {
    #[serde(borrow)]
    event: Cow<'a, str>,
}

#[derive(Deserialize)]
struct Version<'a> {
    schema: &'a str,
}

fn read<T>(bytes: &[u8], schema: Option<&str>, decode: impl FnOnce(&str) -> Line<T>) -> Line<T> {
    let Ok(line) = serde_json::from_slice::<Envelope<'_>>(bytes) else {
        return Line::Unreadable;
    };
    if let Some(schema) = schema {
        match serde_json::from_slice::<Version<'_>>(bytes) {
            Ok(version) if version.schema == schema => {}
            Ok(_) => return Line::Unknown,
            Err(_) => return Line::Unreadable,
        }
    }
    decode(&line.event)
}

fn fields<R: serde::de::DeserializeOwned, T>(bytes: &[u8], event: impl FnOnce(R) -> T) -> Line<T> {
    serde_json::from_slice(bytes).map_or(Line::Unreadable, |raw| Line::Event(event(raw)))
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct Code {
    pub digits: Secret,
    pub qr: Secret,
    pub expires_at_ms: u64,
    #[serde(default)]
    pub connect_only: bool,
    sensitive: bool,
}

impl Code {
    fn is_valid(&self) -> bool {
        let digits = self.digits.expose().as_bytes();
        self.sensitive
            && digits.len() == 12
            && digits.iter().all(u8::is_ascii_digit)
            && !self.qr.expose().is_empty()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Account {
    pub account: String,
    pub account_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Computer {
    pub name: String,
    pub connected: bool,
    #[serde(default, deserialize_with = "fingerprint")]
    pub fingerprint: Option<String>,
}

fn fingerprint<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(value
        .as_str()
        .filter(|id| id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(str::to_ascii_lowercase))
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Membership {
    #[serde(flatten)]
    pub account: Account,
    pub works_with: Vec<Computer>,
    pub waits_until_ms: Option<u64>,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct Added {
    #[serde(flatten)]
    pub membership: Membership,
    pub by: String,
    #[serde(default, deserialize_with = "fingerprint")]
    pub by_fingerprint: Option<String>,
    pub accepted: bool,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct Refusal {
    pub code: String,
    pub message: String,
    pub retry_after_s: Option<u64>,
    pub account: Option<String>,
    pub account_name: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Add {
    Code(Code),
    Confirm,
    Taken,
    Waiting {
        by: String,
        by_fingerprint: Option<String>,
    },
    Resumed,
    Added(Added),
    Done(Added),
    Refused(Refusal),
}

#[derive(Deserialize)]
struct Waiting {
    #[serde(rename = "for")]
    kind: String,
    by: Option<String>,
    #[serde(default, deserialize_with = "fingerprint")]
    by_fingerprint: Option<String>,
}

pub fn add_line(bytes: &[u8]) -> Line<Add> {
    read(bytes, None, |name| match name {
        "add" => match serde_json::from_slice::<Code>(bytes) {
            Ok(code) if code.is_valid() => Line::Event(Add::Code(code)),
            _ => Line::Unreadable,
        },
        "confirm" => Line::Event(Add::Confirm),
        "taken" => Line::Event(Add::Taken),
        "waiting" => match serde_json::from_slice::<Waiting>(bytes) {
            Ok(raw) if raw.kind == "device" => raw.by.map_or(Line::Unreadable, |by| {
                Line::Event(Add::Waiting {
                    by,
                    by_fingerprint: raw.by_fingerprint,
                })
            }),
            Ok(_) => Line::Unknown,
            Err(_) => Line::Unreadable,
        },
        "resumed" => Line::Event(Add::Resumed),
        "added" => fields(bytes, Add::Added),
        "done" => fields(bytes, Add::Done),
        "refused" => fields(bytes, Add::Refused),
        _ => Line::Unknown,
    })
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct OpenLink {
    open: Secret,
    pub comparison_phrase: Secret,
}

impl OpenLink {
    /// Only the one-use loopback address may reach the browser. The real
    /// sign-in address is deliberately not read from the line.
    pub fn browser_page(&self) -> Option<&str> {
        let open = self.open.expose();
        let page = url::Url::parse(open).ok()?;
        (page.scheme() == "http"
            && page.host_str() == Some("127.0.0.1")
            && page.port().is_some()
            && page.username().is_empty()
            && page.password().is_none())
        .then_some(open)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum SignIn {
    Link(OpenLink),
    Waiting(Wait),
    SignedIn(SignedIn),
    Code(Secret),
    Done(Account),
    Refused(Refusal),
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct SignedIn {
    #[serde(flatten)]
    pub account: Account,
    pub method: String,
}

pub fn sign_in_line(bytes: &[u8]) -> Line<SignIn> {
    #[derive(Deserialize)]
    struct PairCode {
        code: Secret,
    }

    read(bytes, None, |name| match name {
        "link" => match serde_json::from_slice::<OpenLink>(bytes) {
            Ok(link) if link.browser_page().is_some() => Line::Event(SignIn::Link(link)),
            _ => Line::Unreadable,
        },
        "waiting" => match serde_json::from_slice::<Waiting>(bytes) {
            Ok(waiting) => match waiting.kind.as_str() {
                "sign_in" => Line::Event(SignIn::Waiting(Wait::SignIn)),
                "approval" => Line::Event(SignIn::Waiting(Wait::Approval)),
                _ => Line::Unknown,
            },
            Err(_) => Line::Unreadable,
        },
        "signed_in" => fields(bytes, SignIn::SignedIn),
        "code" => fields(bytes, |raw: PairCode| SignIn::Code(raw.code)),
        "done" => fields(bytes, SignIn::Done),
        "refused" => fields(bytes, SignIn::Refused),
        _ => Line::Unknown,
    })
}

#[derive(Debug, PartialEq, Eq)]
pub enum Accept {
    Accepted {
        asks: bool,
    },
    ConfirmEarlierWork,
    Done {
        membership: Membership,
        work_stays_apart: bool,
    },
    Refused(Refusal),
}

#[derive(Deserialize)]
struct Acceptance {
    #[serde(default, deserialize_with = "only_true")]
    asks: bool,
}

fn only_true<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<bool, D::Error> {
    Ok(serde_json::Value::deserialize(deserializer)?.as_bool() == Some(true))
}

fn earlier_work_confirmation(bytes: &[u8]) -> bool {
    #[derive(Deserialize)]
    struct Confirmation {
        #[serde(rename = "for", default)]
        purpose: serde_json::Value,
    }
    serde_json::from_slice::<Confirmation>(bytes)
        .is_ok_and(|confirm| confirm.purpose.as_str() == Some("earlier_work"))
}

pub fn accept_line(bytes: &[u8]) -> Line<Accept> {
    #[derive(Deserialize)]
    struct Accepted {
        #[serde(flatten)]
        membership: Membership,
        accepted: bool,
        #[serde(default, deserialize_with = "only_true")]
        work_stays_apart: bool,
    }

    read(bytes, None, |name| match name {
        "accepted" => fields(bytes, |raw: Acceptance| Accept::Accepted { asks: raw.asks }),
        "confirm" if earlier_work_confirmation(bytes) => Line::Event(Accept::ConfirmEarlierWork),
        "done" => match serde_json::from_slice::<Accepted>(bytes) {
            Ok(done) if done.accepted => Line::Event(Accept::Done {
                membership: done.membership,
                work_stays_apart: done.work_stays_apart,
            }),
            _ => Line::Unreadable,
        },
        "refused" => fields(bytes, Accept::Refused),
        _ => Line::Unknown,
    })
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct VerifyLeave {
    #[serde(default)]
    pub last_approver: bool,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct Left {
    pub left: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Leave {
    Confirm(VerifyLeave),
    Done(Left),
    Refused(Refusal),
}

pub fn leave_line(bytes: &[u8]) -> Line<Leave> {
    read(bytes, None, |name| match name {
        "confirm" => fields(bytes, Leave::Confirm),
        "done" => fields(bytes, Leave::Done),
        "refused" => fields(bytes, Leave::Refused),
        _ => Line::Unknown,
    })
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HubState {
    ThisComputer,
    Shared,
    Later,
    Question,
    Failed,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct HubChoice {
    pub to: String,
    pub name: String,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct Hub {
    pub state: HubState,
    pub sentence: Option<String>,
    #[serde(default)]
    pub choices: Vec<HubChoice>,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct Joined {
    #[serde(flatten)]
    pub membership: Membership,
    pub hub: Hub,
    #[serde(default, deserialize_with = "only_true")]
    pub work_stays_apart: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Join {
    Accepted { asks: bool },
    ConfirmEarlierWork,
    Working(String),
    Done(Joined),
    Refused(Refusal),
}

pub fn join_line(bytes: &[u8]) -> Line<Join> {
    #[derive(Deserialize)]
    struct Working {
        sentence: String,
    }

    read(bytes, Some(JOIN_SCHEMA), |name| match name {
        "accepted" => fields(bytes, |raw: Acceptance| Join::Accepted { asks: raw.asks }),
        "confirm" if earlier_work_confirmation(bytes) => Line::Event(Join::ConfirmEarlierWork),
        "working" => fields(bytes, |work: Working| Join::Working(work.sentence)),
        "done" => match serde_json::from_slice::<Joined>(bytes) {
            Ok(done) if done.hub.state != HubState::Question || !done.hub.choices.is_empty() => {
                Line::Event(Join::Done(done))
            }
            _ => Line::Unreadable,
        },
        "refused" => fields(bytes, Join::Refused),
        _ => Line::Unknown,
    })
}
