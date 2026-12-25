//! Sign-ins to a generic MCP server, which the vault keeps per exact server
//! address rather than per provider. The address is a package's own string:
//! letter case, a final slash and the path all make a different server, so
//! it is never trimmed, rewritten or compared in any other form.
//!
//! A new sign-in names its credential id itself, by the rule the vault's
//! owner set for it ([`new_id`]), so two addresses on one host never share
//! a stored sign-in.

use std::net::IpAddr;

use sha2::{Digest as _, Sha256};
use url::{Host, Url};

use super::super::connectors::{Connector, Kind};

/// The vault's provider for a sign-in to any MCP server, by its address.
pub const PROVIDER: &str = "mcp";
/// The start of every stored id of a generic MCP sign-in. Its records may
/// leave the provider out, so the id is what names them.
pub const ID_PREFIX: &str = "oauth:mcp:";
/// How much of the host a new id or key name keeps, in ASCII bytes.
const HOST_BYTES: usize = 55;

/// Whether `address` is a server address a sign-in may be started for, as
/// written: a whole `https://` address, or `http://` to this computer only,
/// with no fragment, no user or password in it, no space or control
/// character, and nothing that would make its text read differently from
/// what it is ([`displayable`]).
pub fn admissible(address: &str) -> bool {
    if !displayable(address) || address.chars().any(char::is_whitespace) {
        return false;
    }
    let secure = address.starts_with("https://");
    if !secure && !address.starts_with("http://") {
        return false;
    }
    let Ok(url) = Url::parse(address) else {
        return false;
    };
    if address.contains('#') || url.fragment().is_some() {
        return false;
    }
    if !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    match url.host() {
        None => false,
        Some(_) if secure => true,
        Some(host) => loopback(&host),
    }
}

fn loopback(host: &Host<&str>) -> bool {
    match host {
        Host::Ipv4(ip) => IpAddr::V4(*ip).is_loopback(),
        Host::Ipv6(ip) => IpAddr::V6(*ip).is_loopback(),
        Host::Domain(name) => *name == "localhost",
    }
}

/// Whether `address` can be shown to the person as it is: it holds no
/// control character, no character that turns the direction text reads
/// in, and no user or password before its host.
pub fn displayable(address: &str) -> bool {
    !address
        .chars()
        .any(|ch| ch.is_control() || turns_direction(ch))
        && !authority(address).contains('@')
}

/// The characters that make the text after them read in another direction,
/// so an address holding one could show a different server than it names.
fn turns_direction(ch: char) -> bool {
    matches!(ch, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// The part of `address` that names the server and any user: from after
/// `://` up to the path, the query or the fragment. All of it when there is
/// no `://`.
fn authority(address: &str) -> &str {
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    rest.split(['/', '?', '#']).next().unwrap_or(rest)
}

/// The credential id a new sign-in to the server at `address` is kept
/// under: `oauth:mcp:` and then the address's [`address_label`]. Two
/// addresses on one host differ by their digits. None for an address a
/// sign-in can't be started for.
pub fn new_id(address: &str) -> Option<String> {
    Some(format!("{ID_PREFIX}{}", address_label(address)?))
}

/// The part of a vault name that ties what the vault keeps to the server
/// at `address`: the host's first 55 ASCII bytes with anything but letters,
/// digits, `.`, `_` and `-` turned into `-`, then `-` and the first eight
/// lowercase hex digits of the SHA-256 of the whole address as written. A
/// new sign-in's id ([`new_id`]) and the name of a key kept for an added
/// server both end with it, so the vault's owner checks them by one rule.
/// None for an address a sign-in can't be started for.
pub fn address_label(address: &str) -> Option<String> {
    if !admissible(address) {
        return None;
    }
    let url = Url::parse(address).ok()?;
    let host = url.host_str()?;
    let mut label: String = host
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-') {
                ch
            } else {
                '-'
            }
        })
        .take(HOST_BYTES)
        .collect();
    label.push('-');
    label.push_str(&hex::encode(&Sha256::digest(address.as_bytes())[..4]));
    Some(label)
}

/// What a row of the vault's list is, for signing in again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stored<'a> {
    /// Any sign-in or key but a generic MCP server's: signed in again by its
    /// id alone, as before.
    Ordinary,
    /// A generic MCP server's sign-in with the address it was made for.
    Server { resource: &'a str },
    /// A generic MCP server's record that can't be signed in to again: it
    /// has no address, an address no sign-in may be started for, or facts
    /// that disagree about what it is.
    Unusable,
}

/// What `row` is. A row is a generic MCP server's when its id starts with
/// [`ID_PREFIX`] or its provider is [`PROVIDER`]; it must then be both,
/// apart from a missing provider, which such records may leave out.
pub fn stored(row: &Connector) -> Stored<'_> {
    let named = row.id.starts_with(ID_PREFIX);
    let provider = row.provider.as_deref();
    if !named && provider != Some(PROVIDER) {
        return Stored::Ordinary;
    }
    let agrees = named && provider.is_none_or(|provider| provider == PROVIDER);
    match row.resource.as_deref() {
        Some(resource) if agrees && row.kind == Kind::Account && admissible(resource) => {
            Stored::Server { resource }
        }
        _ => Stored::Unusable,
    }
}

#[cfg(test)]
mod tests;
