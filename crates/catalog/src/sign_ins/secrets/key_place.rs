//! What a person may type as the place a new API key is used on.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use crate::wire::secret_rule::{Port, plain_address};

use super::NO_PORTS;

const HOST: &str = "The host must be a plain lowercase host name, such as api.example.com.";
const HOST_OR_ADDRESS: &str =
    "The host must be a plain lowercase host name, such as api.example.com, or an IP address.";
const ADDRESS: &str = "Write an IP address in its short form, an IPv6 address in brackets, such as 192.0.2.10 or [2001:db8::1].";
const PORT: &str = "A port must be a number from 1 to 65535.";
const TOO_LONG: &str = "The host is too long.";

/// Where a typed address sends a key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyPlace<'a> {
    pub host: String,
    pub port: Option<Port>,
    /// What was typed after the host and the port, from its first `/`; empty
    /// when nothing was. The form checks it as it checks its own path field.
    pub path: &'a str,
}

/// The place in `typed`: a host name, `*.` and a domain, an IPv4 address or an
/// IPv6 address in brackets, each with an optional `:port` and a path. A typed
/// `:443` is left out, since a key with no port goes there anyway.
///
/// `takes_ports` is whether the vault takes ports and IP addresses now. One
/// that doesn't would refuse them only after the person confirmed.
pub fn key_place(typed: &str, takes_ports: bool) -> Result<KeyPlace<'_>, &'static str> {
    let typed = typed.trim();
    let (address, path) = typed.split_at(typed.find('/').unwrap_or(typed.len()));
    let place = host_and_port(address).map(|(host, port)| KeyPlace {
        host,
        port,
        path: if path == "/" { "" } else { path },
    });
    if takes_ports {
        return place;
    }
    match place {
        Ok(place) if place.port.is_some() || place.host.parse::<IpAddr>().is_ok() => Err(NO_PORTS),
        // Told how to write an address, the person would only be refused next.
        Err(ADDRESS) => Err(NO_PORTS),
        Err(HOST_OR_ADDRESS) => Err(HOST),
        other => other,
    }
}

pub fn key_path(prefix: &str) -> Result<Option<String>, &'static str> {
    if prefix.len() > 1024 {
        return Err("The path prefix is too long.");
    }
    if !prefix.is_empty()
        && (!prefix.starts_with('/')
            || prefix.ends_with('/')
            || prefix.contains("//")
            || prefix.split('/').any(|part| matches!(part, "." | "..")))
    {
        return Err(
            "A path prefix must start with /, must not end with /, and can’t contain . or .. segments.",
        );
    }
    Ok((!prefix.is_empty()).then(|| prefix.into()))
}

fn host_and_port(typed: &str) -> Result<(String, Option<Port>), &'static str> {
    let (host, port, bracketed) = if let Some(rest) = typed.strip_prefix('[') {
        let (host, after) = rest.split_once(']').ok_or(ADDRESS)?;
        let port = match after {
            "" => None,
            _ => Some(after.strip_prefix(':').ok_or(ADDRESS)?),
        };
        (host, port, true)
    } else {
        match typed.split_once(':') {
            // Without brackets nobody can tell an IPv6 address's last group
            // from a port.
            Some((_, rest)) if rest.contains(':') => return Err(ADDRESS),
            Some((host, port)) => (host, Some(port), false),
            None => (typed, None, false),
        }
    };
    let port = port.map(port_number).transpose()?.flatten();

    let plain = host.strip_prefix("*.").unwrap_or(host);
    let is_address = if bracketed {
        if host.parse::<Ipv6Addr>().is_err() || !plain_address(host) {
            return Err(ADDRESS);
        }
        true
    } else {
        host.parse::<Ipv4Addr>().is_ok()
    };
    if !is_address {
        let label = |label: &str| {
            !label.is_empty()
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        };
        if !plain.split('.').all(label) {
            return Err(HOST_OR_ADDRESS);
        }
        // Names don't end in a number: this is an IPv4 address with a part
        // missing, too large or written with a leading zero, or a wildcard
        // over one.
        if !plain_address(plain) || plain.parse::<Ipv4Addr>().is_ok() {
            return Err(ADDRESS);
        }
        if host.len() > 253 {
            return Err(TOO_LONG);
        }
    }
    Ok((host.to_owned(), port))
}

/// The port in what was typed after the colon, none for 443.
fn port_number(typed: &str) -> Result<Option<Port>, &'static str> {
    let digits = !typed.starts_with('0') && typed.bytes().all(|b| b.is_ascii_digit());
    let number = typed.parse().ok().filter(|_| digits).ok_or(PORT)?;
    if number == 443 {
        return Ok(None);
    }
    Port::new(number).map(Some).ok_or(PORT)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(typed: &str) -> Result<(String, Option<u16>), &'static str> {
        key_place(typed, true).map(|place| {
            assert_eq!(place.path, "", "{typed}");
            (place.host, place.port.map(Port::number))
        })
    }

    #[test]
    fn a_place_is_a_host_with_an_optional_port() {
        for (typed, host, port) in [
            ("api.example.com", "api.example.com", None),
            (" nas.home.example:8443 ", "nas.home.example", Some(8443)),
            ("nas.home.example:80", "nas.home.example", Some(80)),
            ("nas.home.example:443", "nas.home.example", None),
            ("*.example.com", "*.example.com", None),
            ("*.example.com:8443", "*.example.com", Some(8443)),
            ("192.0.2.10", "192.0.2.10", None),
            ("192.0.2.10:1", "192.0.2.10", Some(1)),
            ("[2001:db8::1]", "2001:db8::1", None),
            ("[2001:db8::1]:65535", "2001:db8::1", Some(65535)),
            ("[2001:db8::1]:443", "2001:db8::1", None),
        ] {
            assert_eq!(read(typed), Ok((host.into(), port)), "{typed}");
        }
    }

    #[test]
    fn what_the_vault_would_refuse_is_refused_here_with_its_reason() {
        for typed in [
            "a.test:0",
            "a.test:65536",
            "a.test:",
            "a.test:+80",
            "a.test:080",
            "a.test:https",
            "[2001:db8::1]:",
        ] {
            assert_eq!(read(typed), Err(PORT), "{typed}");
        }
        for typed in [
            "2001:db8::1",
            "2001:db8::1:8443",
            "[2001:db8:0:0:0:0:0:1]",
            "[2001:DB8::1]",
            "[::ffff:192.0.2.10]",
            "[fe80::1%en0]",
            "[2001:db8::1",
            "[2001:db8::1]8443",
            "[192.0.2.10]",
            "[nas.home.example]:8443",
            "192.0.2.010",
            "192.0.2",
            "192.0.2.256",
            "*.192.0.2.10",
        ] {
            assert_eq!(read(typed), Err(ADDRESS), "{typed}");
        }
        for typed in ["", "API.example.com", "-a.test", "a..test", "/v1"] {
            assert_eq!(read(typed), Err(HOST_OR_ADDRESS), "{typed}");
        }
        let long = format!("{}a.test", "a.".repeat(130));
        assert_eq!(read(&long), Err(TOO_LONG));
    }

    #[test]
    fn a_path_may_be_typed_with_the_place() {
        for (typed, host, port, path) in [
            (
                "nas.home.example:8443/v1",
                "nas.home.example",
                Some(8443),
                "/v1",
            ),
            ("[2001:db8::1]:8443/v1/", "2001:db8::1", Some(8443), "/v1/"),
            ("192.0.2.10/a/b", "192.0.2.10", None, "/a/b"),
            ("a.test/", "a.test", None, ""),
        ] {
            let place = key_place(typed, true).unwrap();
            assert_eq!(place.host, host);
            assert_eq!(place.port.map(Port::number), port);
            assert_eq!(place.path, path);
        }
        let older = key_place("a.test/v1", false).unwrap();
        assert_eq!((&*older.host, older.path), ("a.test", "/v1"));
    }

    /// A vault that wouldn't take a port or an IP address is never asked for
    /// one, however it is written.
    #[test]
    fn a_port_and_an_address_wait_for_a_vault_that_takes_them() {
        let older = |typed| key_place(typed, false).map(|place| place.host);
        for typed in [
            "nas.home.example:8443",
            "nas.home.example:8443/v1",
            "192.0.2.10",
            "192.0.2.10/v1",
            "192.0.2.10:8443",
            "[2001:db8::1]",
            "[2001:db8::1]:8443",
            "2001:db8::1",
            "192.0.2",
        ] {
            assert_eq!(older(typed), Err(NO_PORTS), "{typed}");
        }
        assert_eq!(older("a.test:443"), Ok("a.test".into()));
        assert_eq!(older("a.test"), Ok("a.test".into()));
        assert_eq!(older("A.test"), Err(HOST));
    }
}
