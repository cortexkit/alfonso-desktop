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

/// The ways to sign in that a computer accepts. An emailed code is none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    GitHub,
    Google,
    Apple,
    Passkey,
}

impl Method {
    /// The value `ck` takes for `--method`.
    pub fn argument(self) -> &'static str {
        match self {
            Self::GitHub => "github",
            Self::Google => "google",
            Self::Apple => "apple",
            Self::Passkey => "passkey",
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
/// With an emailed code there is none, because no such page takes one.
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

/// The exit code of a `ck` that doesn't know the arguments it was given.
pub const UNKNOWN_ARGUMENTS: i32 = 2;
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
            Event::Refused(Refusal {
                code: code.expose().to_owned(),
                message,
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

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct JoinRequest {
    pub state: JoinState,
    pub account_id: String,
    pub by_itself_at_ms: Option<i64>,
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
    error: Option<serde::de::IgnoredAny>,
    // Keep an unreadable request from making the outer status unreadable.
    #[serde(borrow, default, deserialize_with = "joining_field")]
    joining: Option<&'a serde_json::value::RawValue>,
}

fn joining_field<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<&'de serde_json::value::RawValue>, D::Error> {
    Deserialize::deserialize(deserializer).map(Some)
}

fn joining(raw: &serde_json::value::RawValue) -> Standing {
    match serde_json::from_str::<JoinRequest>(raw.get()) {
        Ok(request) if !request.account_id.is_empty() => Standing::Joining(request),
        _ => {
            crate::log_line!("account status: skipped an unreadable joining request");
            Standing::NotIn
        }
    }
}

#[derive(Deserialize)]
struct RawComputer {
    revoked: bool,
}

/// Reads what `ck account status --json` printed and how it ended. None
/// means that it isn't known, which must never read as "in no account".
///
/// A computer that was removed from its account counts as unknown: `ck`
/// answers with an error, and the app has nothing to offer there.
pub fn status(exit: Option<i32>, stdout: &[u8]) -> Option<Standing> {
    let status: RawStatus<'_> = serde_json::from_slice(stdout).ok()?;
    if exit == Some(ACCOUNT_DELETED) {
        return (!status.signed_in).then_some(Standing::AccountDeleted);
    }
    if exit != Some(0)
        || status.error.is_some()
        || status.computer.is_some_and(|computer| computer.revoked)
    {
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

#[cfg(test)]
mod tests;
