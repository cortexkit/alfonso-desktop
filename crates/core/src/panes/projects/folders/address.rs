//! The address of a public repository to clone into a new project folder.
//! Only `https://host[:port]/path` is taken, exactly as typed: nothing is
//! added, taken off or rewritten, and an address these rules refuse is
//! never sent. An address is kept in memory only, for the form and the
//! job's progress; it is never saved and never written to a log, so its
//! `Debug` hides it.

use std::fmt;

/// An address that passed [`check`], spelled exactly as it was typed.
#[derive(Clone, PartialEq, Eq)]
pub struct Address(String);

impl Address {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The last part of the path that isn't empty. [`check`] makes sure
    /// there is one.
    pub fn last_segment(&self) -> &str {
        let path = self.0["https://".len()..]
            .split_once('/')
            .map_or("", |(_, path)| path);
        path.rsplit('/')
            .find(|segment| !segment.is_empty())
            .unwrap_or_default()
    }
}

impl fmt::Debug for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Address(\u{2026})")
    }
}

/// Why an address isn't taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddressRule {
    Empty,
    /// It holds a space or another blank character.
    Whitespace,
    /// It holds a control character.
    Control,
    /// It doesn't start with `https://`.
    NotHttps,
    /// It names a user or a password before the host (`user@host`).
    UserInfo,
    /// It has a query (`?…`).
    Query,
    /// It has a fragment (`#…`).
    Fragment,
    /// It has a backslash, which some readers take for a slash.
    Backslash,
    /// No host, or one that isn't a host name.
    Host,
    /// A port that isn't a number from 1 to 65535.
    Port,
    /// No path after the host.
    Path,
}

/// The address `text` as it may be sent, or the first rule it breaks.
pub fn check(text: &str) -> Result<Address, AddressRule> {
    use AddressRule::*;
    if text.is_empty() {
        return Err(Empty);
    }
    if text.chars().any(char::is_whitespace) {
        return Err(Whitespace);
    }
    if text.chars().any(char::is_control) {
        return Err(Control);
    }
    let rest = text.strip_prefix("https://").ok_or(NotHttps)?;
    if text.contains('?') {
        return Err(Query);
    }
    if text.contains('#') {
        return Err(Fragment);
    }
    if text.contains('\\') {
        return Err(Backslash);
    }
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    if authority.contains('@') {
        return Err(UserInfo);
    }
    let (host, port) = match authority.strip_prefix('[') {
        Some(inner) => {
            let (_, after) = inner.split_once(']').ok_or(Host)?;
            let host = &authority[..authority.len() - after.len()];
            (host, port_of(after).ok_or(Port)?)
        }
        None => match authority.split_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (authority, None),
        },
    };
    if host.is_empty()
        || (!host.starts_with('[')
            && !host
                .chars()
                .all(|ch| ch.is_alphanumeric() || matches!(ch, '-' | '.' | '_')))
    {
        return Err(Host);
    }
    if let Some(port) = port
        && !port_allowed(port)
    {
        return Err(Port);
    }
    if !path.split('/').any(|segment| !segment.is_empty()) {
        return Err(Path);
    }
    // A last check by the standard reader, for hosts the rules above let
    // through, such as an IPv6 address. Its own spelling is never used.
    match url::Url::parse(text) {
        Ok(url) if url.host_str().is_some_and(|host| !host.is_empty()) => {}
        _ => return Err(Host),
    }
    Ok(Address(text.to_owned()))
}

/// The port after a bracketed host: none, or `:port`.
fn port_of(after: &str) -> Option<Option<&str>> {
    if after.is_empty() {
        Some(None)
    } else {
        after.strip_prefix(':').map(Some)
    }
}

fn port_allowed(port: &str) -> bool {
    !port.is_empty()
        && port.len() <= 5
        && port.bytes().all(|byte| byte.is_ascii_digit())
        && port.parse::<u16>().is_ok_and(|port| port > 0)
}

#[cfg(test)]
mod tests;
