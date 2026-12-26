//! Which websites an icon may be asked of, and which addresses a request
//! may connect to.
//!
//! A name is refused before any request when it can only mean this
//! computer or its own network: an IP address written out, `localhost`,
//! names under `.localhost`, `.local`, `.internal`, `.lan` or `.home.arpa`,
//! and a name of one label (`printer`). A name that passes is then looked
//! up, and every address it gives must be public; one address on this
//! computer or its network refuses the name, so a request can't be steered
//! there.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use url::Url;

/// Endings that name this computer or its own network.
const LOCAL_ENDINGS: [&str; 5] = [".localhost", ".local", ".internal", ".lan", ".home.arpa"];

/// The website `raw` names, in lowercase ASCII, when its icon may be asked
/// for: `raw` is a bare host (`app.example.com`) or an `https` address
/// (`https://www.example.org/login`). An address of any other scheme, a
/// name refused by [`allowed_name`], or one that isn't a name at all, gives
/// none.
pub fn website(raw: &str) -> Option<String> {
    let raw = raw.trim();
    let url = if raw.contains("://") {
        Url::parse(raw).ok()?
    } else {
        Url::parse(&format!("https://{raw}/")).ok()?
    };
    checked_url(&url)
}

/// The host of `url` when a request may go to it: `https`, on its default
/// port, with no user name or password, and a name [`allowed_name`] takes.
pub fn checked_url(url: &Url) -> Option<String> {
    if url.scheme() != "https"
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    // The URL parser has already turned every written form of an IP address
    // (`0x7f.1`, `[::1]`) into an address rather than a domain.
    let url::Host::Domain(name) = url.host()? else {
        return None;
    };
    let name = name.trim_end_matches('.');
    allowed_name(name).then(|| name.to_ascii_lowercase())
}

/// Whether an icon may be asked of `name` at all, before it is looked up.
pub fn allowed_name(name: &str) -> bool {
    let name = name.trim_end_matches('.').to_ascii_lowercase();
    if name.is_empty() || name.parse::<IpAddr>().is_ok() {
        return false;
    }
    if name.starts_with('[') || !name.contains('.') {
        return false;
    }
    // The URL parser reads some names as IP addresses (`0x7f.1`, `127.1`);
    // a request would go to that address, so they are refused too.
    if !Url::parse(&format!("https://{name}/"))
        .is_ok_and(|url| matches!(url.host(), Some(url::Host::Domain(_))))
    {
        return false;
    }
    if name == "localhost" || LOCAL_ENDINGS.iter().any(|end| name.ends_with(end)) {
        return false;
    }
    name.split('.').all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && label
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
    }) && name.len() <= 253
}

/// Whether a request may connect to `address`: never to this computer
/// (loopback), its private or shared networks, a link-local or unique-local
/// address, the unspecified address, or a broadcast or multicast one.
pub fn allowed_address(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(v4) => allowed_v4(v4),
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => allowed_v4(v4),
            None => allowed_v6(v6),
        },
    }
}

fn allowed_v4(address: Ipv4Addr) -> bool {
    let [a, b, ..] = address.octets();
    !(address.is_loopback()
        || address.is_private()
        || address.is_link_local()
        || address.is_unspecified()
        || address.is_broadcast()
        || address.is_multicast()
        // 0.0.0.0/8 is "this network".
        || a == 0
        // 100.64.0.0/10, the shared space carriers and private overlay
        // networks number their machines in.
        || (a == 100 && (64..128).contains(&b)))
}

fn allowed_v6(address: Ipv6Addr) -> bool {
    let first = address.segments()[0];
    !(address.is_loopback()
        || address.is_unspecified()
        || address.is_multicast()
        // fe80::/10, link-local.
        || (first & 0xffc0) == 0xfe80
        // fc00::/7, unique-local.
        || (first & 0xfe00) == 0xfc00)
}

/// Every address a name gave, when all of them may be connected to; none
/// when the name gave none, or any one of them is refused.
pub fn checked_addresses<A: Copy>(
    addresses: impl IntoIterator<Item = A>,
    ip: impl Fn(A) -> IpAddr,
) -> Result<Vec<A>, Refusal> {
    let addresses: Vec<A> = addresses.into_iter().collect();
    if addresses.is_empty() {
        return Err(Refusal::NoAddress);
    }
    if addresses
        .iter()
        .any(|&address| !allowed_address(ip(address)))
    {
        return Err(Refusal::PrivateAddress);
    }
    Ok(addresses)
}

/// Why a looked-up name may not be connected to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    NoAddress,
    PrivateAddress,
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::NoAddress => "the name has no address",
            Self::PrivateAddress => "the name points into this computer or its own network",
        })
    }
}

/// The registrable domain `name` belongs to, by the Public Suffix List:
/// `example.com` for `api.example.com`. None for a name that is itself
/// a public suffix (`co.uk`, `github.io`).
pub fn registrable(name: &str) -> Option<String> {
    let name = name.trim_end_matches('.').to_ascii_lowercase();
    psl::domain_str(&name).map(str::to_owned)
}

/// Whether `name` ends as a site's can: with an ending of the Public Suffix
/// List, not one that only looks like it (`order.amount`).
pub fn known_name(name: &str) -> bool {
    let name = name.trim_end_matches('.').to_ascii_lowercase();
    psl::suffix(name.as_bytes()).is_some_and(|suffix| suffix.is_known())
}

/// Whether two names belong to the same registrable domain, as a redirect
/// must stay within. A name that is a public suffix itself matches only
/// itself.
pub fn same_site(a: &str, b: &str) -> bool {
    let (a, b) = (
        a.trim_end_matches('.').to_ascii_lowercase(),
        b.trim_end_matches('.').to_ascii_lowercase(),
    );
    match (registrable(&a), registrable(&b)) {
        (Some(a), Some(b)) => a == b,
        _ => a == b,
    }
}

/// Whether a request that began at `from` may follow a redirect to `to`:
/// `to` passes [`checked_url`] and stays on `from`'s registrable domain.
pub fn redirect_allowed(from: &Url, to: &Url) -> bool {
    match (from.host_str(), checked_url(to)) {
        (Some(from), Some(to)) => same_site(from, &to),
        _ => false,
    }
}
