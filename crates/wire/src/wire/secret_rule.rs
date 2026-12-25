//! One rule of a saved API key: a host, perhaps a port, and the beginning of
//! the paths the key may be sent to. Every page and card that names such an
//! address for a person writes it with [`address`] or [`text`], so that the
//! port, which is part of what the person allows, is never left out in one
//! place and shown in another.

use std::net::{Ipv4Addr, Ipv6Addr};

use cingulate_grant::secret_use::{StatementRule, flat_api_key};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use super::vault_cards::UNREADABLE;

/// What a reader of approval cards declares to say that it shows the port and
/// the IP address of a key's rule. The Credential Vault saves a key for either
/// only while every app seen lately has said so, since one that left the port
/// out would have the person allow something it didn't show.
pub(crate) const FEATURE: &str = "secret-rule-port";

/// The port a key is sent to when its rule names none.
const HTTPS: u16 = 443;

/// A port a rule names. It is never 0, and never 443, which a rule says by
/// naming no port.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
pub struct Port(u16);

impl Port {
    pub fn new(number: u64) -> Option<Self> {
        let number = u16::try_from(number).ok()?;
        (number != 0 && number != HTTPS).then_some(Self(number))
    }

    pub fn number(self) -> u16 {
        self.0
    }

    /// Reads a `port` member that is there. Only the number itself is
    /// taken: `null` or a text is not the same as no port.
    pub(crate) fn member<'de, D: Deserializer<'de>>(input: D) -> Result<Option<Self>, D::Error> {
        u64::deserialize(input).and_then(|number| {
            Self::new(number)
                .map(Some)
                .ok_or_else(|| serde::de::Error::custom("not a port a rule names"))
        })
    }
}

/// Where a rule sends a key, as a sentence names it: `<host>[:<port>]`, an
/// IPv6 address in brackets.
pub fn address(host: &str, port: Option<Port>) -> String {
    let host = if host.contains(':') {
        format!("[{host}]")
    } else {
        host.to_owned()
    };
    match port {
        Some(port) => format!("{host}:{}", port.0),
        None => host,
    }
}

/// A whole rule in one run: `<host>[:<port>]<path_prefix>`, letter for letter
/// what Approvals writes in a permission card's destination.
pub fn text(host: &str, port: Option<Port>, path_prefix: &str) -> String {
    address(host, port) + path_prefix
}

/// The sentence that says where a key is used, with the paths in words.
pub fn used_on(host: &str, port: Option<Port>, path_prefix: &str) -> String {
    let address = address(host, port);
    if path_prefix.is_empty() {
        format!("Used on {address}, every path")
    } else {
        format!("Used on {address}, under {path_prefix}")
    }
}

/// The line that says where a key is used, with every rule of it as [`text`]
/// writes one; empty for a key without rules.
pub fn used_on_every(rules: &[String]) -> String {
    if rules.is_empty() {
        return String::new();
    }
    format!("Used on {}", rules.join(" \u{b7} "))
}

/// Whether `host` is written the one way a rule writes it, as far as it is an
/// IP address: an IPv4 address as four plain numbers, an IPv6 address in its
/// short form with no brackets. Two spellings of one address would otherwise
/// look like two places. A host that is a name always passes.
pub fn plain_address(host: &str) -> bool {
    if host.contains([':', '[', ']', '%']) {
        return host
            .parse::<Ipv6Addr>()
            .is_ok_and(|ip| ip.to_ipv4_mapped().is_none() && ip.to_string() == host);
    }
    // No name ends in a number, so a host that does is meant as an address.
    let last = host.rsplit('.').next().unwrap_or(host);
    last.is_empty() || !last.bytes().all(|b| b.is_ascii_digit()) || host.parse::<Ipv4Addr>().is_ok()
}

/// A rule as a card's signed bytes hold it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    pub host: String,
    pub path_prefix: String,
    pub port: Option<Port>,
}

impl Rule {
    /// The rule in `value`'s members `host`, `path_prefix` and `port`, or
    /// none when one of them can't be read. Other members are the caller's
    /// to check.
    pub(crate) fn read(value: &Value) -> Option<Self> {
        let host = value["host"].as_str().filter(|host| plain_address(host))?;
        Some(Self {
            host: host.into(),
            path_prefix: value["path_prefix"].as_str()?.into(),
            port: match value.get("port") {
                None => None,
                Some(port) => Some(Port::new(port.as_u64()?)?),
            },
        })
    }

    #[cfg(test)]
    pub(crate) fn of(host: &str, path_prefix: &str) -> Self {
        Self {
            host: host.into(),
            path_prefix: path_prefix.into(),
            port: None,
        }
    }

    /// What the rules of one key are sorted by. A rule with no port stands
    /// among those of the same host and paths where 443 would.
    pub(crate) fn order(&self) -> (&str, &str, u16) {
        let port = self.port.map_or(HTTPS, Port::number);
        (&self.host, &self.path_prefix, port)
    }

    pub fn address(&self) -> String {
        address(&self.host, self.port)
    }

    pub fn text(&self) -> String {
        text(&self.host, self.port, &self.path_prefix)
    }

    pub fn used_on(&self) -> String {
        used_on(&self.host, self.port, &self.path_prefix)
    }

    /// Checks the rule with the library that knows what the services accept
    /// in signed bytes. This is the only place that hands it a rule.
    pub(crate) fn check_signed(&self, location: &str) -> Result<(), &'static str> {
        let rule = StatementRule {
            host: self.host.clone(),
            path_prefix: self.path_prefix.clone(),
            port: self.port.map(Port::number),
        };
        flat_api_key(&rule, location).map_err(|_| UNREADABLE)
    }
}

#[cfg(test)]
mod tests;
