//! This computer's Connected Devices account-removal route. The browser
//! address belongs to the reply alone, not to the state drawn or saved.

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};
use subc_client_rs::{CallError, CatalogList, SubcConsumer};

use crate::account_login::Secret;

use super::{Op, Request, call_options, provider_of, request, result_or_bare, served::serves};

pub mod copies;

pub const CAPABILITY: &str = "device-removal-other/v1";

const OPS: [Op; 4] = [
    Op::CallosumDeviceRemovalOtherStart,
    Op::CallosumDeviceRemovalOtherState,
    Op::CallosumDeviceRemovalOtherConfirm,
    Op::CallosumDeviceRemovalOtherCancel,
];

/// Gates a new removal, not reads or cancellation of a claimed operation.
pub fn offered(catalog: &CatalogList) -> bool {
    provider_of(catalog, CAPABILITY).is_ok_and(|id| id == OPS[0].module())
        && OPS.into_iter().all(|op| serves(catalog, op))
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Computer,
    Phone,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Method {
    GitHub,
    Passkey,
    Apple,
    Email,
    Google,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Start {
    pub id: String,
    pub target_fingerprint: String,
    pub kind: Kind,
    pub method: Method,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Call {
    Start(Start),
    State { id: String },
    Confirm { id: String, review: String },
    Cancel { id: String },
}

impl Call {
    pub fn request(&self) -> Request {
        match self {
            Self::Start(input) => request(Op::CallosumDeviceRemovalOtherStart, input),
            Self::State { id } => request(Op::CallosumDeviceRemovalOtherState, &json!({"id": id})),
            Self::Confirm { id, review } => request(
                Op::CallosumDeviceRemovalOtherConfirm,
                &json!({"id": id, "review": review}),
            ),
            Self::Cancel { id } => {
                request(Op::CallosumDeviceRemovalOtherCancel, &json!({"id": id}))
            }
        }
    }

    pub async fn send(&self, consumer: &SubcConsumer, epoch: u64) -> Result<Reply, Failure> {
        match send_once(consumer, epoch, self.request()).await {
            Ok(bytes) => decode(&bytes),
            Err(CallError::Module(error)) => Err(refusal(&error.code, error.detail)),
            Err(_) => Err(Failure::Unanswered),
        }
    }
}

async fn send_once(
    consumer: &SubcConsumer,
    epoch: u64,
    (target, identity, body): Request,
) -> Result<Vec<u8>, CallError> {
    let replaced = || super::withheld("the connection that served the device removal was replaced");
    if consumer.current_epoch() != epoch {
        return Err(replaced());
    }
    let options = call_options();
    let route = consumer
        .open_route(target, identity, options.clone())
        .await?;
    if consumer.current_epoch() != epoch {
        return Err(replaced());
    }
    // Unlike call(), a request on this route cannot be resent on a new link.
    let answer = consumer.request(&route, body, options).await;
    if consumer.current_epoch() != epoch {
        return Err(replaced());
    }
    answer
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    Account,
    Entry,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Roster {
    Rendezvous,
    Machine,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum EntryKind {
    Computer,
    Phone,
    Connection,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct Entry {
    pub roster: Roster,
    pub device_id: String,
    pub kind: EntryKind,
    // A linked entry without a display-safe name is still part of the review.
    #[serde(default, deserialize_with = "omitted")]
    pub name: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct Entries {
    pub scope: Scope,
    pub entries: Vec<Entry>,
    // The service sends this only when it needs to warn about the last approver.
    #[serde(default)]
    pub last_approver_warning: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Review {
    pub value: String,
    pub reviewed: Entries,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Phase {
    Starting,
    Browser {
        expires_at_ms: i64,
        browser: Browser,
        preview: Entries,
    },
    Review {
        expires_at_ms: i64,
        review: Option<Review>,
    },
    Confirming {
        expires_at_ms: i64,
        reviewed: Entries,
    },
    Removing(Entries),
    Retiring {
        reviewed: Entries,
        removal_id: String,
        target_absent: bool,
    },
    Removed {
        reviewed: Entries,
        removal_id: String,
    },
    Unconfirmed {
        reviewed: Entries,
        target_absent: bool,
    },
    Expired,
    Cancelled,
    Refused {
        reason: RefusedReason,
        retry_after_ms: Option<u64>,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Browser {
    Waiting { comparison_phrase: Secret },
    Checking,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct State {
    pub id: String,
    pub target_fingerprint: String,
    pub kind: Kind,
    pub phase: Phase,
    pub update_required: bool,
}

#[derive(Debug)]
pub struct Reply {
    pub state: State,
    pub approval_url: Option<Secret>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum RefusedReason {
    RestartRequired,
    TargetChanged,
    AccountChanged,
    RateLimited,
    ServiceRefused,
    #[serde(other)]
    Other,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    Unavailable,
    NotEnrolled,
    IdConflict,
    UnsupportedMethod,
    AccountListUnavailable,
    TargetIsSelf,
    NotInAccount,
    TargetUncertain,
    RemovalInProgress,
    NotFound,
    ReviewChanged,
    #[serde(other)]
    Other,
}

#[derive(Debug, Eq, PartialEq)]
pub enum Failure {
    Unanswered,
    Unreadable,
    NotAuthorized,
    BadRequest,
    Refused(Refusal),
}

#[derive(Debug, Deserialize, Eq, PartialEq)]
pub struct Refusal {
    pub reason: Reason,
    // Only removal_in_progress names an operation that can already be read.
    #[serde(default, deserialize_with = "omitted")]
    pub id: Option<String>,
    // Unavailable can say that the account service requires an update.
    #[serde(default)]
    pub update_required: bool,
    // Only unavailable can say how many milliseconds remain until a retry.
    #[serde(default, deserialize_with = "omitted")]
    pub retry_after_ms: Option<u64>,
}

fn refusal(code: &str, detail: Option<Value>) -> Failure {
    match code {
        "fed_not_authorized" => Failure::NotAuthorized,
        "fed_bad_request" => Failure::BadRequest,
        "fed_operation_failed" => {
            match detail.and_then(|v| serde_json::from_value::<Refusal>(v).ok()) {
                Some(refusal)
                    if refusal.reason != Reason::RemovalInProgress
                        || refusal.id.as_deref().is_some_and(canonical_id) =>
                {
                    Failure::Refused(refusal)
                }
                _ => Failure::Unreadable,
            }
        }
        _ => Failure::Unanswered,
    }
}

pub fn canonical_id(value: &str) -> bool {
    value.len() == 32
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

// Optional means absent, not null, except for the vault's explicit empty check_id.
fn omitted<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

#[derive(Deserialize)]
struct Report {
    id: String,
    target_fingerprint: String,
    kind: Kind,
    // The service only names an update while it holds up an unfinished operation.
    #[serde(default)]
    update_required: bool,
    #[serde(flatten)]
    phase: Reported,
}

#[derive(Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
enum Reported {
    Starting,
    Browser {
        expires_at_ms: i64,
        // The listener's address is absent when there is no page the app can open.
        #[serde(default, deserialize_with = "omitted")]
        approval_url: Option<Secret>,
        // Only a browser waiting for a callback has comparison words.
        #[serde(default, deserialize_with = "omitted")]
        comparison_phrase: Option<Secret>,
        // Omitted before the callback is accepted.
        #[serde(default)]
        callback_received: bool,
        #[serde(flatten)]
        preview: Entries,
    },
    Review {
        expires_at_ms: i64,
        // The service may be preparing a new review; there is no yes until then.
        #[serde(default, deserialize_with = "omitted")]
        review: Option<String>,
        // No scope or entries until the challenge is current.
        #[serde(default, deserialize_with = "omitted")]
        scope: Option<Scope>,
        #[serde(default, deserialize_with = "omitted")]
        entries: Option<Vec<Entry>>,
        // Only sent when the current challenge has a last-approver warning.
        #[serde(default)]
        last_approver_warning: bool,
    },
    Confirming {
        expires_at_ms: i64,
        #[serde(flatten)]
        reviewed: Entries,
    },
    Removing {
        #[serde(flatten)]
        reviewed: Entries,
    },
    Retiring {
        #[serde(flatten)]
        reviewed: Entries,
        removal_id: String,
        // Absence from the roster can be reported separately from the result.
        #[serde(default)]
        target_absent: bool,
    },
    Removed {
        #[serde(flatten)]
        reviewed: Entries,
        removal_id: String,
    },
    Unconfirmed {
        #[serde(flatten)]
        reviewed: Entries,
        // Absence from the roster is not evidence that the operation succeeded.
        #[serde(default)]
        target_absent: bool,
    },
    Expired,
    Cancelled,
    Refused {
        reason: RefusedReason,
        // Only a rate limit whose wait was given has a retry time.
        #[serde(default, deserialize_with = "omitted")]
        retry_after_ms: Option<u64>,
    },
}

/// A refused route may deliver the error separately; reply vectors carry it
/// next to the success bodies. Neither path retains arbitrary error text.
pub fn decode(bytes: &[u8]) -> Result<Reply, Failure> {
    let mut body = result_or_bare(bytes).map_err(|_| Failure::Unreadable)?;
    if let Some(error) = body.get_mut("error") {
        let detail = error.get_mut("detail").map(Value::take);
        let code = error
            .get("code")
            .and_then(Value::as_str)
            .ok_or(Failure::Unreadable)?;
        return Err(refusal(code, detail));
    }
    let report: Report = serde_json::from_value(body).map_err(|_| Failure::Unreadable)?;
    report.into_reply()
}

impl Report {
    fn into_reply(self) -> Result<Reply, Failure> {
        if !canonical_id(&self.id) || !canonical_id(&self.target_fingerprint) {
            return Err(Failure::Unreadable);
        }
        let mut url = None;
        let phase = match self.phase {
            Reported::Starting => Phase::Starting,
            Reported::Browser {
                expires_at_ms,
                approval_url,
                comparison_phrase,
                callback_received,
                preview,
            } => {
                let browser = match (callback_received, comparison_phrase, approval_url) {
                    (true, None, None) => Browser::Checking,
                    (false, Some(comparison_phrase), approval_url) => {
                        url = approval_url;
                        Browser::Waiting { comparison_phrase }
                    }
                    _ => return Err(Failure::Unreadable),
                };
                Phase::Browser {
                    expires_at_ms,
                    browser,
                    preview,
                }
            }
            Reported::Review {
                expires_at_ms,
                review,
                scope,
                entries,
                last_approver_warning,
            } => {
                let review = match (review, scope, entries, last_approver_warning) {
                    (None, None, None, false) => None,
                    (Some(value), Some(scope), Some(entries), last_approver_warning) => {
                        Some(Review {
                            value,
                            reviewed: Entries {
                                scope,
                                entries,
                                last_approver_warning,
                            },
                        })
                    }
                    _ => return Err(Failure::Unreadable),
                };
                Phase::Review {
                    expires_at_ms,
                    review,
                }
            }
            Reported::Confirming {
                expires_at_ms,
                reviewed,
            } => Phase::Confirming {
                expires_at_ms,
                reviewed,
            },
            Reported::Removing { reviewed } => Phase::Removing(reviewed),
            Reported::Retiring {
                reviewed,
                removal_id,
                target_absent,
            } => Phase::Retiring {
                reviewed,
                removal_id,
                target_absent,
            },
            Reported::Removed {
                reviewed,
                removal_id,
            } => Phase::Removed {
                reviewed,
                removal_id,
            },
            Reported::Unconfirmed {
                reviewed,
                target_absent,
            } => Phase::Unconfirmed {
                reviewed,
                target_absent,
            },
            Reported::Expired => Phase::Expired,
            Reported::Cancelled => Phase::Cancelled,
            Reported::Refused {
                reason,
                retry_after_ms,
            } => Phase::Refused {
                reason,
                retry_after_ms,
            },
        };
        let state = State {
            id: self.id,
            target_fingerprint: self.target_fingerprint,
            kind: self.kind,
            phase,
            update_required: self.update_required,
        };
        Ok(Reply {
            state,
            approval_url: url,
        })
    }
}

#[cfg(test)]
mod tests;
