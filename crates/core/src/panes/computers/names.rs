use std::net::IpAddr;

use crate::wire::computers::Computers;

/// The shortest useful spelling of an account computer's name. Keep the
/// original for identity checks, editing, copying and the open row's details.
pub fn shown<'a>(held: &Computers, name: &'a str) -> &'a str {
    let listed = held.read.as_ref().and_then(|read| read.as_ref().ok());
    let candidates = listed.into_iter().flat_map(|list| &list.devices);
    let inventory = held.inventory.as_ref();
    let local = inventory.and_then(|inventory| inventory.name.as_deref());
    let paired = inventory
        .into_iter()
        .flat_map(|inventory| &inventory.devices)
        .filter(|device| {
            device.class == "computer"
                && !candidates
                    .clone()
                    .any(|row| row.fingerprint == device.fingerprint)
        })
        .filter_map(|device| device.name.as_deref());
    short(
        name,
        local
            .into_iter()
            .chain(candidates.clone().map(|row| row.name.as_str()))
            .chain(paired),
    )
}

// The account doesn't distinguish host names from names a person chose. Only
// DNS-shaped names with three or more parts, or a familiar local suffix on a
// two-part name, are distinctive enough to shorten without mangling names
// like "studio.v2". A network address is already a useful name in full.
fn host_name(name: &str) -> bool {
    if name.parse::<IpAddr>().is_ok() {
        return false;
    }
    let mut count = 0;
    let mut last = "";
    for part in name.split('.') {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            return false;
        }
        count += 1;
        last = part;
    }
    count >= 3
        || (count == 2
            && ["local", "lan", "home", "internal", "localdomain"]
                .iter()
                .any(|suffix| last.eq_ignore_ascii_case(suffix)))
}

fn short<'a, 'b>(name: &'a str, others: impl Iterator<Item = &'b str> + Clone) -> &'a str {
    if !host_name(name) {
        return name;
    }
    for (end, _) in name.match_indices('.') {
        let prefix = &name[..end];
        let clashes = others.clone().any(|other| {
            // Equal full names still use the row's pairing id to tell them apart.
            other != name
                && (other.eq_ignore_ascii_case(prefix)
                    || (other.as_bytes().get(end) == Some(&b'.')
                        && other
                            .get(..end)
                            .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
                        && host_name(other)))
        });
        if !clashes {
            return prefix;
        }
    }
    name
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_hostname_shaped_names_shorten() {
        for (name, expected) in [
            ("build-gate.zone-a.example.internal", "build-gate"),
            ("example.LAN", "example"),
            ("studio.v2", "studio.v2"),
            ("node.js box", "node.js box"),
            ("Studio's Mac", "Studio's Mac"),
            ("192.0.2.1", "192.0.2.1"),
            ("2001:db8::1", "2001:db8::1"),
        ] {
            assert_eq!(short(name, std::iter::empty()), expected);
        }
    }

    #[test]
    fn matching_short_names_keep_just_enough_parts_to_differ() {
        let names = [
            "box.west.a.internal",
            "box.west.b.internal",
            "box.east.a.internal",
            "box",
            "box.west.a.internal",
        ];
        assert_eq!(
            names.map(|name| short(name, names.into_iter())),
            ["box.west.a", "box.west.b", "box.east", "box", "box.west.a"]
        );
        let names = ["tool.home", "tool.home.example.internal"];
        assert_eq!(
            names.map(|name| short(name, names.into_iter())),
            ["tool.home", "tool.home.example"]
        );
    }
}
