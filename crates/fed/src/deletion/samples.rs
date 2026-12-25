//! The service's recorded account-deletion replies, played back as the
//! outcome fed-client's client gives for each, so tests can drive the app
//! through every reply without a network. The files are pinned in
//! `fixtures/account-deletion-vectors-v1/`.
//!
//! fed-client sends the calls and reads their replies itself, so these
//! outcomes are made here by the same rules it states for each route: a
//! `200` body decodes into its reply type and must hold a valid view in the
//! state the route allows, and a refusal maps to the `DeletionError` its
//! status and `error` code name.

use std::collections::BTreeMap;
use std::time::Instant;

use serde::Deserialize;

use super::{
    AppleRevocation, DeletionError, DeletionReadReply, DeletionRequestReply, DeletionRequestStatus,
    DeletionSignIn, DeletionState, DeletionView, TerminalReason,
};

pub const ACCOUNT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/account-deletion-vectors-v1/account.json"
));
pub const RENDEZVOUS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/account-deletion-vectors-v1/rendezvous.json"
));
pub const CATALOG: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/account-deletion-vectors-v1/catalog.json"
));
pub const RUNNERS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/account-deletion-vectors-v1/runners.json"
));

#[derive(Deserialize)]
pub struct File {
    pub cases: Vec<Case>,
}

/// One recorded exchange: an HTTP request and its reply, or a WebSocket
/// message (`body` with no request).
#[derive(Deserialize)]
pub struct Case {
    pub name: String,
    pub request: Option<Request>,
    pub reply: Option<Reply>,
    /// A WebSocket message's exact text.
    pub body: Option<String>,
}

#[derive(Deserialize)]
pub struct Request {
    pub method: String,
    pub path: String,
    pub headers: BTreeMap<String, String>,
    pub body: Option<String>,
}

#[derive(Deserialize)]
pub struct Reply {
    pub status: u16,
    pub headers: BTreeMap<String, String>,
    pub body: String,
}

pub fn file(text: &str) -> File {
    serde_json::from_str(text).expect("a pinned sample file decodes")
}

/// The case named `name` in `account.json` or `rendezvous.json`.
pub fn case(name: &str) -> Case {
    [ACCOUNT, RENDEZVOUS]
        .into_iter()
        .flat_map(|text| file(text).cases)
        .find(|case| case.name == name)
        .unwrap_or_else(|| panic!("no sample named {name}"))
}

/// The deletion routes, which differ in what a `200` may hold and in what a
/// bare `404` means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    Request,
    Read,
    Cancel,
    DeviceRead,
    DeviceCancel,
}

impl Route {
    /// The route a recorded request went to.
    pub fn of(request: &Request) -> Option<Self> {
        Some(match (request.method.as_str(), request.path.as_str()) {
            ("POST", "/v1/account/deletion") => Self::Request,
            ("GET", "/v1/account/deletion") => Self::Read,
            ("POST", "/v1/account/deletion/cancel") => Self::Cancel,
            ("GET", "/v1/device/deletion") => Self::DeviceRead,
            ("POST", "/v1/device/deletion/cancel") => Self::DeviceCancel,
            _ => return None,
        })
    }
}

fn reply(name: &str, route: Route) -> Reply {
    let case = case(name);
    let request = case.request.expect("an HTTP sample");
    assert_eq!(
        Route::of(&request),
        Some(route),
        "{name} is a {route:?} reply"
    );
    case.reply.expect("an HTTP sample has a reply")
}

/// What fed-client makes of a refusal on `route`.
pub fn refusal(route: Route, reply: &Reply) -> DeletionError {
    let value: serde_json::Value = serde_json::from_str(&reply.body).unwrap_or_default();
    let retry_after = reply
        .headers
        .get("retry-after")
        .and_then(|value| value.parse().ok());
    match (reply.status, value["error"].as_str()) {
        (403, Some("account_deleted")) => DeletionError::Terminal(TerminalReason::AccountDeleted),
        (403, Some("step_up_required")) => DeletionError::StepUpRequired,
        (409, Some("org_admin_required")) => serde_json::from_value(value["orgs"].clone())
            .map_or(DeletionError::InvalidReply, |orgs| {
                DeletionError::OrgAdminRequired { orgs }
            }),
        (404, Some("deletion_not_found")) => DeletionError::DeletionNotFound,
        (503, Some("approval_unavailable")) => value["retry_after_s"]
            .as_u64()
            .map_or(DeletionError::InvalidReply, |retry_after_s| {
                DeletionError::ApprovalUnavailable { retry_after_s }
            }),
        (429, Some("rate_limited")) => retry_after
            .map_or(DeletionError::InvalidReply, |retry_after_s| {
                DeletionError::RateLimited { retry_after_s }
            }),
        (404, _) if route == Route::Request => DeletionError::Unavailable,
        (status, _) => DeletionError::Refused { status },
    }
}

fn view(view: DeletionView) -> Result<DeletionView, DeletionError> {
    view.validate().map_err(|_| DeletionError::InvalidReply)?;
    Ok(view)
}

/// A request reply, as the request route's rules read it.
pub fn request_reply(reply: &Reply) -> Result<DeletionRequestReply, DeletionError> {
    if reply.status != 200 {
        return Err(refusal(Route::Request, reply));
    }
    let decoded: DeletionRequestReply =
        serde_json::from_str(&reply.body).map_err(|_| DeletionError::InvalidReply)?;
    view(decoded.deletion.clone())?;
    let consistent = matches!(
        (decoded.status, decoded.deletion.state),
        (DeletionRequestStatus::Pending, DeletionState::Pending)
            | (DeletionRequestStatus::Erasing, DeletionState::Erasing)
    ) && (decoded.status != DeletionRequestStatus::Erasing
        || decoded.apple_revocation == AppleRevocation::None);
    consistent
        .then_some(decoded)
        .ok_or(DeletionError::InvalidReply)
}

/// The request sample `name` (or the Apple step's repeat of it).
pub fn request(name: &str) -> Result<DeletionRequestReply, DeletionError> {
    request_reply(&reply(name, Route::Request))
}

/// The person's read route's reply `name`.
pub fn read(name: &str) -> Result<DeletionReadReply, DeletionError> {
    let reply = reply(name, Route::Read);
    if reply.status != 200 {
        return Err(refusal(Route::Read, &reply));
    }
    let decoded: DeletionReadReply =
        serde_json::from_str(&reply.body).map_err(|_| DeletionError::InvalidReply)?;
    if let Some(deletion) = &decoded.deletion {
        view(deletion.clone())?;
    }
    let pending = decoded
        .deletion
        .as_ref()
        .is_some_and(|view| view.state == DeletionState::Pending);
    if decoded.apple_revocation != AppleRevocation::None && !pending {
        return Err(DeletionError::InvalidReply);
    }
    Ok(decoded)
}

/// A cancel reply `name`, on the person's route or this desktop's.
pub fn cancel(name: &str) -> Result<DeletionView, DeletionError> {
    let case = case(name);
    let route = Route::of(case.request.as_ref().expect("an HTTP sample"))
        .filter(|route| matches!(route, Route::Cancel | Route::DeviceCancel))
        .unwrap_or_else(|| panic!("{name} is a cancel reply"));
    let reply = case.reply.expect("an HTTP sample has a reply");
    if reply.status != 200 {
        return Err(refusal(route, &reply));
    }
    #[derive(Deserialize)]
    struct Cancelled {
        deletion: DeletionView,
    }
    let decoded: Cancelled =
        serde_json::from_str(&reply.body).map_err(|_| DeletionError::InvalidReply)?;
    let deletion = view(decoded.deletion)?;
    (deletion.state == DeletionState::Cancelled)
        .then_some(deletion)
        .ok_or(DeletionError::InvalidReply)
}

/// This desktop's read route's reply `name`. The route shows only a waiting
/// or a cancelled deletion: after erasure starts, the credential is refused.
pub fn device_read(name: &str) -> Result<Option<DeletionView>, DeletionError> {
    let reply = reply(name, Route::DeviceRead);
    if reply.status != 200 {
        return Err(refusal(Route::DeviceRead, &reply));
    }
    #[derive(Deserialize)]
    struct Read {
        #[serde(deserialize_with = "nullable")]
        deletion: Option<DeletionView>,
    }
    let decoded: Read =
        serde_json::from_str(&reply.body).map_err(|_| DeletionError::InvalidReply)?;
    match decoded.deletion {
        Some(deletion) => {
            let deletion = view(deletion)?;
            matches!(
                deletion.state,
                DeletionState::Pending | DeletionState::Cancelled
            )
            .then_some(Some(deletion))
            .ok_or(DeletionError::InvalidReply)
        }
        None => Ok(None),
    }
}

fn nullable<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::deserialize(deserializer)
}

/// The completed deletion sign-in `name` (`completed-poll` or
/// `completed-verify`), received now.
pub fn sign_in(name: &str) -> DeletionSignIn {
    let reply = case(name).reply.expect("a sign-in sample has a reply");
    DeletionSignIn::parse(reply.body.as_bytes(), Instant::now()).expect("a completed sign-in")
}

/// A refusal the pinned set has no sample of: the request route while the
/// service has deletion switched off. The contract gives only its status,
/// `404`, so this reply is made up and carries no body.
pub fn made_up_switched_off() -> Result<DeletionRequestReply, DeletionError> {
    request_reply(&Reply {
        status: 404,
        headers: BTreeMap::new(),
        body: String::new(),
    })
}
