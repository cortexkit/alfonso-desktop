//! The sign-in button of a card about a service whose saved sign-in lacks a
//! permission (`signIn`, in the contract's "Sign-in button"): what the
//! button says, and which saved sign-in the vault opens again, for which
//! permissions. Pressing it is no answer to the card.
//!
//! There are two forms. A server's sign-in (`provider: "mcp"`) names the
//! server's address. Google Workspace's and Slack's name none. A button that
//! isn't exactly one of these is left out, said once in the log, and the card
//! keeps its answers.

use std::collections::BTreeSet;

use serde_json::Value;

use crate::wire::login::{create::GOOGLE_WORKSPACE, server};

const SLACK: &str = "slack";
const MOST_LABEL: usize = 64;
const MOST_ID: usize = 200;
const MOST_ADDRESS: usize = 2048;
/// The most permissions one button asks for, as Approvals takes them: for a
/// server, and for Google Workspace or Slack.
const MOST_SERVER_SCOPES: usize = 512;
const MOST_SCOPES: usize = 64;

/// The sign-in one card's button opens, exactly as the card gives it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignIn {
    /// The button's words, such as "Add access…".
    pub label: String,
    /// The vault's name for the kind of sign-in.
    pub provider: String,
    /// The vault's id of the saved sign-in.
    pub id: String,
    /// The server's exact address; none for Google Workspace and Slack.
    pub resource: Option<String>,
    /// Every permission the sign-in asks for, in the card's order.
    pub scopes: Vec<String>,
}

/// The button of the card `value`; none for a card without one. With `report`,
/// an unusable one is logged with what is wrong with it, and none of its
/// values.
pub(super) fn read(value: &Value, card: &str, report: bool) -> Option<SignIn> {
    match decode(value.get("signIn")?) {
        Ok(sign_in) => Some(sign_in),
        Err(wrong) => {
            if report {
                crate::log_line!("approval card {card}: no sign-in button: {wrong}");
            }
            None
        }
    }
}

fn decode(value: &Value) -> Result<SignIn, &'static str> {
    let text = |key| value.get(key).and_then(Value::as_str);
    let label = text("label")
        .filter(|label| {
            !label.trim().is_empty()
                && label.chars().count() <= MOST_LABEL
                && !label.chars().any(char::is_control)
        })
        .ok_or("its words can't be shown")?;
    let id = text("id")
        .filter(|id| {
            (1..=MOST_ID).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_graphic())
        })
        .ok_or("it names no saved sign-in")?;
    let provider = text("provider").ok_or("it names no provider")?;
    let mut most = MOST_SCOPES;
    let resource = match (provider, value.get("resource")) {
        (server::PROVIDER, Some(address)) => {
            most = MOST_SERVER_SCOPES;
            let address = address.as_str().filter(|address| usable(address));
            Some(address.ok_or("its address can't be used")?)
        }
        (server::PROVIDER, None) => return Err("it names no address"),
        (GOOGLE_WORKSPACE | SLACK, None) => None,
        (GOOGLE_WORKSPACE | SLACK, Some(_)) => return Err("it names an address it can't have"),
        _ => return Err("its provider is unknown"),
    };
    if !is_of(id, provider) {
        return Err("its saved sign-in is another provider's");
    }
    Ok(SignIn {
        label: label.into(),
        provider: provider.into(),
        id: id.into(),
        resource: resource.map(str::to_owned),
        scopes: scopes(value, most).ok_or("its permissions can't be read")?,
    })
}

/// Whether `id` is a saved sign-in of `provider`: `oauth:<provider>`, or that
/// with a label after a colon. A server's always has one.
fn is_of(id: &str, provider: &str) -> bool {
    let label = id
        .strip_prefix("oauth:")
        .and_then(|rest| rest.strip_prefix(provider));
    match label {
        Some("") => provider != server::PROVIDER,
        Some(label) => label
            .strip_prefix(':')
            .is_some_and(|label| !label.is_empty()),
        None => false,
    }
}

/// Whether `address` is an https page with a host, as Approvals takes one.
fn usable(address: &str) -> bool {
    address.len() <= MOST_ADDRESS
        && address
            .bytes()
            .all(|byte| byte.is_ascii_graphic() && byte != b'\\')
        && !address.contains('#')
        && url::Url::parse(address).is_ok_and(|url| {
            url.scheme() == "https"
                && url.has_host()
                && url.username().is_empty()
                && url.password().is_none()
        })
}

fn scopes(value: &Value, most: usize) -> Option<Vec<String>> {
    let listed = value.get("scopes")?.as_array()?;
    let mut seen = BTreeSet::new();
    let scopes: Option<Vec<String>> = listed
        .iter()
        .map(|scope| {
            scope
                .as_str()
                .filter(|scope| {
                    !scope.is_empty()
                        && scope
                            .bytes()
                            .all(|byte| byte.is_ascii_graphic() && !matches!(byte, b'"' | b'\\'))
                        && seen.insert(*scope)
                })
                .map(str::to_owned)
        })
        .collect();
    scopes.filter(|scopes| (1..=most).contains(&scopes.len()))
}

#[cfg(test)]
mod tests;
