//! What the installed `ck` says of the computer's own place in a CortexKit
//! account: the lines of `ck account login --pair --json`, which puts this
//! computer into an account, and the one object `ck account status --json`
//! prints.
//!
//! The app itself is another member of the account, with a key of its own.
//! It may be in an account while the computer it runs on is not.
//!
//! Nothing here starts a process. The link, the phrase and the code let
//! whoever reads them finish the sign-in, so [`Secret`] keeps them out of
//! every debug print, and the log takes only [`Event::name`].

use std::fmt;

use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::doctor::inputs::{InputError, StdinLine, encode_line};

/// The one host whose pages the sign-in may open.
const ACCOUNT_HOST: &str = "account.cortexkit.io";

/// The ways to sign in that a computer can accept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    GitHub,
    Google,
    Apple,
    Passkey,
    Email,
}

impl Method {
    /// The value `ck` takes for `--method`.
    pub fn argument(self) -> &'static str {
        match self {
            Self::GitHub => "github",
            Self::Google => "google",
            Self::Apple => "apple",
            Self::Passkey => "passkey",
            Self::Email => "email",
        }
    }
}

/// The arguments that put this computer into the account `account`.
pub fn login_args(method: Method, account: &str) -> Vec<String> {
    [
        "account",
        "login",
        "--pair",
        "--json",
        "--method",
        method.argument(),
        "--account",
        account,
    ]
    .map(str::to_owned)
    .into()
}

/// Goes on with a saved request without starting a new one or signing in again.
pub fn resume_args(account: &str) -> Vec<String> {
    [
        "account",
        "login",
        "--pair",
        "--json",
        "--resume",
        "--account",
        account,
    ]
    .map(str::to_owned)
    .into()
}

/// The arguments that put this computer into the account a person has just
/// signed in to in the app. Which account and the sign-in itself go to the
/// program's input, as [`signed_in_line`]: other programs can read arguments.
///
/// `method` is the way of that sign-in. An account that has had a computer
/// before asks for a page in the browser, which then signs in the same way.
/// An older `ck` does not accept a fallback method for an emailed code.
pub fn signed_in_args(method: Option<Method>) -> Vec<String> {
    let method = method.map(|method| ["--method", method.argument()]);
    ["account", "login", "--pair", "--json", "--signed-in"]
        .into_iter()
        .chain(method.into_iter().flatten())
        .map(str::to_owned)
        .collect()
}

#[derive(Serialize)]
struct SignedIn<'a> {
    account: &'a str,
    account_jwt: &'a str,
    signin_context: &'a str,
}

/// The one line a program started with [`signed_in_args`] reads from its
/// input. It holds the sign-in, so it is wiped once it is dropped.
pub fn signed_in_line(
    account: &str,
    account_jwt: &str,
    signin_context: &str,
) -> Result<StdinLine, InputError> {
    encode_line(&SignedIn {
        account,
        account_jwt,
        signin_context,
    })
}

/// The arguments that read which account this computer is in.
pub fn status_args() -> Vec<String> {
    ["account", "status", "--json"].map(str::to_owned).into()
}

/// Asks the installed program offline which ways it offers for sign-in.
pub fn methods_args() -> Vec<String> {
    ["account", "login", "--methods"].map(str::to_owned).into()
}

/// Whether a successful methods probe lists email for a computer. `None`
/// means the program did not give an answer this reader understands.
pub fn email_offered(exit: Option<i32>, stdout: &[u8]) -> Option<bool> {
    #[derive(Deserialize)]
    struct Methods {
        v: u32,
        computer: Vec<String>,
    }

    if exit != Some(0) {
        return None;
    }
    let methods: Methods = serde_json::from_slice(stdout).ok()?;
    (methods.v == 1).then(|| {
        methods
            .computer
            .iter()
            .any(|name| name == Method::Email.argument())
    })
}

/// The exit code of a `ck` that doesn't know the arguments it was given.
pub const UNKNOWN_ARGUMENTS: i32 = 2;

pub mod devices_list;
/// The exit code of `ck account status` when the account was deleted.
const ACCOUNT_DELETED: i32 = 5;

/// Words that must reach the person's screen and nothing else. They are
/// wiped when dropped.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(Zeroizing<String>);

impl Secret {
    pub fn new(words: impl Into<String>) -> Self {
        Self(Zeroizing::new(words.into()))
    }

    /// The words themselves, to draw, copy or open. Never to log.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl<'de> Deserialize<'de> for Secret {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        String::deserialize(from).map(Self::new)
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(<hidden>)")
    }
}

/// What the program waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wait {
    /// The person confirming in the browser.
    SignIn,
    /// A device that is in the account already approving this computer.
    Approval,
}

/// One line of `ck account login --pair --json`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The page to open. It must show the phrase.
    Link {
        url: Secret,
        phrase: Secret,
    },
    /// The code to type on the device that approves.
    Code(Secret),
    Waiting(Wait),
    /// The program goes on with the request of an earlier run.
    Resumed,
    /// This computer is in the account with this id.
    Done {
        account: String,
    },
    Refused(Refusal),
}

/// Why the program ended without adding this computer. `message` is a
/// sentence for people.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub code: String,
    pub message: String,
    /// The program set a retry time. The app does not keep a sign-in for it.
    pub retry_after: bool,
    /// Seconds left before this computer can request to join with the same keys.
    pub cooldown_s: Option<u64>,
}

/// A refusal for which the same sign-in may be sent again after `ck` exits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Retry {
    Devices,
    Vault,
    Connection,
}

impl Refusal {
    pub fn retry(&self) -> Option<Retry> {
        if self.retry_after {
            return None;
        }
        match self.code.as_str() {
            "connected_devices_unavailable" => Some(Retry::Devices),
            "vault_error" => Some(Retry::Vault),
            "enrollment_busy"
            | "transport_error"
            | "pair_reply_lost"
            | "pair_reply_unconfirmed" => Some(Retry::Connection),
            _ => None,
        }
    }
}

impl Event {
    /// The event's name, which is all of it that may be logged.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Link { .. } => "link",
            Self::Code(_) => "code",
            Self::Waiting(_) => "waiting",
            Self::Resumed => "resumed",
            Self::Done { .. } => "done",
            Self::Refused(_) => "refused",
        }
    }
}

/// What one line of the program's output came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    Event(Event),
    /// An event this app doesn't know, by its name. A later `ck` may print
    /// more than this one, so it is passed over.
    Unknown(String),
    /// No event at all, or a known one without what it must carry. Nothing
    /// of the line is kept, because it may hold a link or a code.
    Unreadable,
}

/// Every field any event has. None is required here, because which ones are
/// depends on the event.
#[derive(Deserialize)]
struct Raw {
    event: String,
    url: Option<Secret>,
    comparison_phrase: Option<Secret>,
    code: Option<Secret>,
    #[serde(rename = "for")]
    waits_for: Option<String>,
    account: Option<String>,
    message: Option<String>,
    /// Present also when its value is null or of a kind the app doesn't know.
    #[serde(default, deserialize_with = "present")]
    retry_after_s: Option<serde_json::Value>,
    causes: Option<serde_json::Value>,
}

fn present<'de, D: serde::Deserializer<'de>>(
    field: D,
) -> Result<Option<serde_json::Value>, D::Error> {
    serde_json::Value::deserialize(field).map(Some)
}

/// Reads one line of `ck account login --pair --json`.
pub fn line(bytes: &[u8]) -> Line {
    let Ok(raw) = serde_json::from_slice::<Raw>(bytes) else {
        return Line::Unreadable;
    };
    let event = match raw.event.as_str() {
        "link" => raw
            .url
            .zip(raw.comparison_phrase)
            .map(|(url, phrase)| Event::Link { url, phrase }),
        "code" => raw.code.map(Event::Code),
        "waiting" => match raw.waits_for.as_deref() {
            Some("sign_in") => Some(Event::Waiting(Wait::SignIn)),
            Some("approval") => Some(Event::Waiting(Wait::Approval)),
            _ => None,
        },
        "resumed" => Some(Event::Resumed),
        "done" => raw.account.map(|account| Event::Done { account }),
        "refused" => raw.code.zip(raw.message).map(|(code, message)| {
            let retry_after = raw.retry_after_s.is_some();
            // Older versions can report a delay without saying why. Only
            // treat it as a cooldown if the refusal names that cause.
            let cooldown_s = raw
                .causes
                .as_ref()
                .and_then(serde_json::Value::as_array)
                .filter(|causes| {
                    causes.iter().any(|cause| {
                        cause.get("code").and_then(serde_json::Value::as_str)
                            == Some("enrollment_cooldown")
                    })
                })
                .and_then(|_| raw.retry_after_s.and_then(|retry| retry.as_u64()));
            Event::Refused(Refusal {
                code: code.expose().to_owned(),
                message,
                retry_after,
                cooldown_s,
            })
        }),
        other => {
            return Line::Unknown(name_for_log(other));
        }
    };
    event.map_or(Line::Unreadable, Line::Event)
}

/// A name from outside, short and plain enough for one log line.
pub fn name_for_log(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
        .take(48)
        .collect()
}

/// A refusal's code for the log. The program's own codes are small letters,
/// digits and underscores; anything else could be a person's words, such as an
/// address, so none of it is written.
pub fn refusal_for_log(code: &str) -> &str {
    let plain = |c: u8| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_';
    if !code.is_empty() && code.len() <= 48 && code.bytes().all(plain) {
        code
    } else {
        "with an unusual code"
    }
}

/// The address to open for a `link` event: an `https` page of the account
/// service, or none. Another address could take the person's sign-in
/// anywhere, so it is never opened.
pub fn account_page(url: &Secret) -> Option<&str> {
    let page = url::Url::parse(url.expose()).ok()?;
    (page.scheme() == "https"
        && page.host_str() == Some(ACCOUNT_HOST)
        && page.port().is_none()
        && page.username().is_empty()
        && page.password().is_none())
    .then(|| url.expose())
}

/// Which account this computer is in, as far as `ck` could tell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Standing {
    /// It is in none.
    NotIn,
    /// There is a saved request, but this computer isn't in the account yet.
    Joining(JoinRequest),
    /// It is in the account with this id.
    In(String),
    /// The service confirmed that this computer's saved key was revoked.
    Removed(String),
    /// The machine key still works, but Connected Devices is not enrolled.
    NeedsPairing(String),
    /// The machine key and Connected Devices name different accounts.
    DifferentAccounts,
    /// The account it was in was deleted, and it still holds that account's
    /// key.
    AccountDeleted,
}

impl Standing {
    /// Whether a new sign-in can offer to add this computer as well.
    pub fn can_join(&self) -> bool {
        matches!(
            self,
            Self::NotIn
                | Self::Joining(JoinRequest {
                    state: JoinState::Cancelled,
                    ..
                })
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JoinRequest {
    pub state: JoinState,
    pub account_id: String,
    pub by_itself_at_ms: Option<i64>,
    pub reason: Option<JoinReason>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JoinReason {
    pub code: String,
    pub message: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JoinState {
    Waiting,
    Approved,
    Cancelled,
    #[serde(other)]
    Unknown,
}

#[derive(Deserialize)]
struct RawStatus<'a> {
    signed_in: bool,
    account_id: Option<String>,
    computer: Option<RawComputer>,
    reachable: Option<bool>,
    error: Option<serde_json::Value>,
    // Keep an unreadable request from making the outer status unreadable.
    #[serde(borrow, default, deserialize_with = "joining_field")]
    joining: Option<&'a serde_json::value::RawValue>,
    #[serde(borrow)]
    added_not_used: Option<&'a serde_json::value::RawValue>,
}

impl RawStatus<'_> {
    fn succeeded(&self, exit: Option<i32>) -> bool {
        exit == Some(0)
            && self.error.is_none()
            && !self
                .computer
                .as_ref()
                .is_some_and(|computer| computer.revoked)
    }
}

/// A computer was added to the account but has not started connecting to the others.
#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct AddedNotUsed {
    pub by: Option<String>,
    pub by_fingerprint: Option<String>,
    pub at_ms: Option<i64>,
}

/// Reads the optional marker in the same status response as [`status`]. A
/// response without it, or a failed read, cannot tell Setup to resume enrollment.
pub fn added_not_used(exit: Option<i32>, stdout: &[u8]) -> Option<AddedNotUsed> {
    let status: RawStatus<'_> = serde_json::from_slice(stdout).ok()?;
    if !status.succeeded(exit) {
        return None;
    }
    let raw = status.added_not_used?;
    // The marker is an object, not just any value serde can read into a struct.
    if !raw.get().starts_with('{') {
        return None;
    }
    serde_json::from_str(raw.get()).ok()
}

fn joining_field<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<&'de serde_json::value::RawValue>, D::Error> {
    Deserialize::deserialize(deserializer).map(Some)
}

fn joining(raw: &serde_json::value::RawValue) -> Standing {
    #[derive(Deserialize)]
    struct Request {
        state: JoinState,
        account_id: String,
        by_itself_at_ms: Option<i64>,
    }

    match serde_json::from_str::<Request>(raw.get()) {
        Ok(request) if !request.account_id.is_empty() => Standing::Joining(JoinRequest {
            state: request.state,
            account_id: request.account_id,
            by_itself_at_ms: request.by_itself_at_ms,
            reason: join_reason(raw.get()),
        }),
        _ => {
            crate::log_line!("account status: skipped an unreadable joining request");
            Standing::NotIn
        }
    }
}

fn join_reason(raw: &str) -> Option<JoinReason> {
    #[derive(Deserialize)]
    struct Cause {
        code: String,
        group: String,
    }

    #[derive(Deserialize)]
    struct Reason {
        causes: [Cause; 1],
        message: String,
    }

    // Older versions omit the reason. A malformed reason must not hide the request.
    let Reason {
        causes: [cause],
        message,
    } = serde_json::from_str(raw).ok()?;
    (!cause.code.trim().is_empty() && !cause.group.trim().is_empty() && !message.trim().is_empty())
        .then_some(JoinReason {
            code: cause.code,
            message,
        })
}

#[derive(Deserialize)]
struct RawComputer {
    revoked: bool,
}

/// Reads what `ck account status --json` printed and how it ended. None
/// means that it isn't known, which must never read as "in no account".
///
/// A failed read is not proof of removal. Only the explicit revocation
/// response allows a person to replace the saved key from the app.
pub fn status(exit: Option<i32>, stdout: &[u8]) -> Option<Standing> {
    let status: RawStatus<'_> = serde_json::from_slice(stdout).ok()?;
    if exit == Some(ACCOUNT_DELETED) {
        return (!status.signed_in).then_some(Standing::AccountDeleted);
    }
    if exit == Some(1)
        && status.signed_in
        && status.reachable == Some(true)
        && status
            .computer
            .as_ref()
            .is_some_and(|computer| computer.revoked)
        && status
            .error
            .as_ref()
            .is_some_and(|error| error["code"] == "machine_revoked")
        && status.joining.is_none()
    {
        return status
            .account_id
            .filter(|id| !id.trim().is_empty())
            .map(Standing::Removed);
    }
    if !status.succeeded(exit) {
        return None;
    }
    if !status.signed_in {
        if let Some(raw) = status.joining {
            return Some(joining(raw));
        }
        return Some(Standing::NotIn);
    }
    status
        .account_id
        .filter(|account| !account.is_empty())
        .map(Standing::In)
}

/// A machine can have a working account key without being reachable through
/// Connected Devices. An empty list of other computers cannot tell us this.
pub fn connected(
    account: String,
    reply: Result<Vec<u8>, subc_client_rs::CallError>,
) -> Option<Standing> {
    use subc_client_rs::CallError;
    match reply {
        Ok(body) => {
            #[derive(Deserialize)]
            struct Membership {
                account_id: String,
            }
            let member: Membership = serde_json::from_slice(&body).ok()?;
            if member.account_id.trim().is_empty() {
                return None;
            }
            Some(if member.account_id == account {
                Standing::In(account)
            } else {
                Standing::DifferentAccounts
            })
        }
        Err(CallError::Module(error)) if error.code == "not_enrolled" => {
            Some(Standing::NeedsPairing(account))
        }
        Err(CallError::Module(error)) if error.code == "account_deleted" => {
            // Connected Devices can still name an older account. Its deletion
            // is not a reason to forget the current sign-in.
            let deleted = error.detail.as_ref()?.get("account_id")?.as_str()?;
            if deleted.trim().is_empty() {
                return None;
            }
            Some(if deleted == account {
                Standing::AccountDeleted
            } else {
                Standing::DifferentAccounts
            })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests;
