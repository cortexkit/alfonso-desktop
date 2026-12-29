//! This desktop's statement naming the computer it runs on.

use std::time::Duration;

use reqwest::{Client, Response, StatusCode, Url, header::RETRY_AFTER};
use serde::{Deserialize, Serialize};

const ROUTE: &str = "https://rdv.cortexkit.io/v1/device/host";
pub(crate) const TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Stored,
    HostNotFound,
    NotSupported,
    HostAlreadySet,
    HostNotAllowed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    NoCredential,
    SelfHost,
    InvalidHost,
    Expired,
    Revoked,
    Transport,
    Server,
    RateLimited(Option<RetryAfter>),
    UnexpectedReply,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RetryAfter {
    Delay(Duration),
    /// An HTTP date, to be read against the app's wall clock.
    Date(String),
}

pub(crate) fn check_host(host: &str, own: &str) -> Result<(), Failure> {
    if host.len() != 64 || !host.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        Err(Failure::InvalidHost)
    } else if host == own {
        Err(Failure::SelfHost)
    } else {
        Ok(())
    }
}

#[derive(Serialize)]
struct Statement<'a> {
    host_device_id: &'a str,
}

#[derive(Deserialize)]
struct Refusal<'a> {
    error: &'a str,
}

fn client() -> Result<Client, Failure> {
    crate::tls::internet_http()
        .map_err(|_| Failure::Transport)?
        .timeout(TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .build()
        .map_err(|_| Failure::Transport)
}

pub(crate) async fn send(token: &str, host: &str) -> Result<Outcome, Failure> {
    let url = Url::parse(ROUTE).expect("the rendezvous host route is a URL");
    post(&client()?, url, token, host).await
}

async fn post(client: &Client, url: Url, token: &str, host: &str) -> Result<Outcome, Failure> {
    let response = client
        .post(url)
        .bearer_auth(token)
        .json(&Statement {
            host_device_id: host,
        })
        .send()
        .await
        .map_err(|_| Failure::Transport)?;
    response_outcome(response).await
}

async fn response_outcome(mut response: Response) -> Result<Outcome, Failure> {
    let status = response.status();
    match status {
        StatusCode::NO_CONTENT => return Ok(Outcome::Stored),
        StatusCode::TOO_MANY_REQUESTS => {
            let after = response
                .headers()
                .get(RETRY_AFTER)
                .and_then(|header| header.to_str().ok())
                .and_then(retry_after);
            return Err(Failure::RateLimited(after));
        }
        status if status.is_server_error() => return Err(Failure::Server),
        _ => {}
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| Failure::Transport)? {
        if body.len() + chunk.len() > 4096 {
            return Err(Failure::UnexpectedReply);
        }
        body.extend_from_slice(&chunk);
    }
    let error = serde_json::from_slice::<Refusal<'_>>(&body)
        .map_err(|_| Failure::UnexpectedReply)?
        .error;
    match (status, error) {
        (StatusCode::NOT_FOUND, "host_not_found") => Ok(Outcome::HostNotFound),
        (StatusCode::NOT_FOUND, "not_found") => Ok(Outcome::NotSupported),
        (StatusCode::CONFLICT, "host_already_set") => Ok(Outcome::HostAlreadySet),
        (StatusCode::FORBIDDEN, "host_not_allowed") => Ok(Outcome::HostNotAllowed),
        (StatusCode::UNAUTHORIZED, "device_token_expired") => Err(Failure::Expired),
        (StatusCode::UNAUTHORIZED, "revoked") => Err(Failure::Revoked),
        _ => Err(Failure::UnexpectedReply),
    }
}

fn retry_after(value: &str) -> Option<RetryAfter> {
    if let Ok(seconds) = value.parse::<u64>() {
        return Some(RetryAfter::Delay(Duration::from_secs(seconds)));
    }
    // Keep only the shape of an HTTP date, not arbitrary header text.
    (value.len() == 29 && value.get(3..5) == Some(", ") && value.ends_with(" GMT"))
        .then(|| RetryAfter::Date(value.to_owned()))
}

#[cfg(test)]
mod tests;
