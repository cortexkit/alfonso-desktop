//! Provider facts for a review, not a grant or a read of assigned mail.

use serde::Deserialize;

use super::{Addresses, Provider, decode};
use crate::wire::{plugin_access, result_or_bare};

pub const GMAIL: &str = "@cortexkit/plugin-google-gmail";
pub const APPLE_MAIL: &str = "@cortexkit/ability-mail";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    Granted,
    None,
    #[default]
    #[serde(other)]
    Unknown,
}

pub fn apple_mail_permission(body: &[u8]) -> Permission {
    #[derive(Deserialize)]
    struct Listed {
        // Older providers do not report the combined permission. Individual
        // abilities do not say whether wider Apple Mail access survives.
        #[serde(default)]
        apple_mail_access: Permission,
    }
    decode::<Listed>(body)
        .map(|listed| listed.apple_mail_access)
        .unwrap_or_default()
}

pub fn gmail_permission(body: &[u8]) -> Permission {
    #[derive(Deserialize)]
    struct Listed {
        plugins: Vec<Row>,
    }
    #[derive(Deserialize)]
    struct Row {
        package: String,
        #[serde(default)]
        state: plugin_access::State,
        limited: Option<bool>,
    }
    let Ok(result) = result_or_bare(body) else {
        return Permission::Unknown;
    };
    if plugin_access::body_refusal(&result).is_some() {
        return Permission::Unknown;
    }
    let Ok(listed) = serde_json::from_value::<Listed>(result) else {
        return Permission::Unknown;
    };
    let mut gmail = listed
        .plugins
        .into_iter()
        .filter(|row| row.package == GMAIL);
    match (gmail.next(), gmail.next()) {
        (None, _) => Permission::None,
        (Some(row), None) if row.limited == Some(true) => match row.state {
            plugin_access::State::Granted => Permission::Granted,
            plugin_access::State::None => Permission::None,
            plugin_access::State::Other => Permission::Unknown,
        },
        _ => Permission::Unknown,
    }
}

pub fn gmail_account(listed: Addresses) -> Option<String> {
    if listed.source != Provider::Gmail {
        return None;
    }
    let mut addresses = listed.addresses.into_iter().map(|row| row.address);
    let address = addresses.next()?;
    (!address.is_empty() && addresses.all(|other| other == address)).then_some(address)
}
