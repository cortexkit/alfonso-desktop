//! Eligibility and words for removing a computer or phone from the account.

use crate::wire::computers::Computers;

use super::desktop::Way;
use super::{LOCAL_ROW, details, device_name};

pub mod flow;

pub const REMOVE: &str = "Remove from your account…";
pub const SHOW: &str = "Show the removal…";
pub const KEY: &str = "t";
pub const CANCEL: &str = "Cancel";
pub const FROM_UNPAIR: (&str, &str) = (
    "It stays in your account. If you lost it,",
    "remove it from your account instead.",
);
pub const FROM_UNPAIR_SPOKEN: &str = "Remove it from your account instead";
pub const SIGN_IN: (&str, &str) = (
    "You sign in once more with",
    "in your browser, to show that it’s you.",
);
pub const WAY_MENU: &str = "How you sign in";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    Computer,
    Phone,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Device {
    pub fingerprint: String,
    pub name: String,
    pub kind: Kind,
    pub fonsos: Vec<String>,
}

/// Whether the readable backup rows establish that account removal also
/// removes this computer from the backup.
pub fn leaves_backup(device: &Device, computers: Option<&[crate::wire::backup::Computer]>) -> bool {
    if device.kind != Kind::Computer {
        return false;
    }
    let mut fingerprint = String::new();
    for c in device.fingerprint.chars() {
        if c.is_ascii_hexdigit() {
            fingerprint.push(c.to_ascii_lowercase());
        } else if !matches!(c, ':' | '-' | ' ') {
            return false;
        }
    }
    if fingerprint.len() != 32 {
        return false;
    }
    let mut found = false;
    for row in computers.into_iter().flatten().filter(|row| !row.removed) {
        if row
            .fingerprint
            .as_deref()
            .is_some_and(|key| key.eq_ignore_ascii_case(&fingerprint))
        {
            if row.leaves_with_account != Some(true) {
                return false;
            }
            found = true;
        }
    }
    found
}

/// A paired phone's account membership isn't in the local inventory. The
/// service checks membership before starting a removal.
pub fn device(held: &Computers, id: &str) -> Option<Device> {
    let own = held
        .inventory
        .as_ref()
        .and_then(|inventory| inventory.fingerprint.as_deref());
    if id == LOCAL_ROW || own == Some(id) {
        return None;
    }
    let listed = held.read.as_ref().and_then(|read| read.as_ref().ok());
    if let Some(row) =
        listed.and_then(|list| list.devices.iter().find(|device| device.fingerprint == id))
    {
        return (row.state != "unavailable").then(|| Device {
            fingerprint: id.to_owned(),
            name: super::called(held, id).to_owned(),
            kind: Kind::Computer,
            fonsos: Vec::new(),
        });
    }
    let phone = details(held.inventory.as_ref(), id)
        .filter(|device| device.class == "phone" && device.trust.as_deref() == Some("verified"))?;
    Some(Device {
        fingerprint: id.to_owned(),
        name: device_name(phone.name.as_deref(), id, &phone.class).spoken(),
        kind: Kind::Phone,
        fonsos: Vec::new(),
    })
}

pub fn ways(account: Option<&[Way]>, last: Option<Way>) -> Vec<Way> {
    const ALL: [Way; 5] = [
        Way::GitHub,
        Way::Google,
        Way::Apple,
        Way::Passkey,
        Way::Email,
    ];
    let account = account.filter(|ways| !ways.is_empty()).unwrap_or(&ALL);
    let mut ways: Vec<_> = ALL.into_iter().filter(|w| account.contains(w)).collect();
    ways.sort_by_key(|way| Some(*way) != last);
    ways
}

pub fn way_words(way: Way) -> &'static str {
    match way {
        Way::GitHub => "GitHub",
        Way::Google => "Google",
        Way::Apple => "Apple",
        Way::Passkey => "a passkey",
        Way::Email => "email",
    }
}

fn fonsos(names: &[String]) -> Option<String> {
    let who = match names {
        [] => return None,
        [one] => {
            return Some(format!(
                "{one}, who works on that computer and won’t show in this app any more."
            ));
        }
        [one, two] => format!("{one} and {two}"),
        [one, two, three] => format!("{one}, {two} and {three}"),
        [one, two, rest @ ..] => format!("{one}, {two} and {} more", rest.len()),
    };
    Some(format!(
        "{who}. They work on that computer and won’t show in this app any more."
    ))
}

#[cfg(test)]
mod backup_tests {
    use super::*;
    use crate::wire::backup::{self, Computer, Page};
    use serde_json::{Value, json};

    #[test]
    fn removal_backup_matching_and_words() {
        // The pinned project-files reply predates these two members; add what
        // engram 0.1.6 sends to its existing peer row.
        let samples: Value = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/engram-project-files-v1/replies.json"
        )))
        .unwrap();
        let mut reply = samples["samples"]["computers"]["reply"].clone();
        let key = "0123456789abcdef0123456789abcdef";
        reply["result"]["items"][1]["fingerprint"] = json!(key);
        reply["result"]["items"][1]["leavesWithAccount"] = json!(true);
        let page: Page<Computer> =
            backup::page(Ok(serde_json::to_vec(&reply).unwrap()), "computer").unwrap();
        let mut device = Device {
            fingerprint: "01:23:45:67:89:AB:CD:EF:01:23:45:67:89:AB:CD:EF".into(),
            name: "Studio".into(),
            kind: Kind::Computer,
            fonsos: vec![],
        };
        let rows = page.items;
        assert!(leaves_backup(&device, Some(&rows)));
        let yes = flow::words::question(&device, false, &[], true);
        assert_eq!(yes.loses.last(), Some(&"Its place in your cloud backup"));
        assert!(!yes.stays.iter().any(|line| line.contains("cloud backup")));
        let no = flow::words::question(&device, false, &[], false);
        assert_eq!(no.loses, flow::words::LOSES);
        assert!(no.stays.iter().any(|line| line
            == "If it used your cloud backup, it may still be able to read your backups."));
        assert!(!leaves_backup(&device, None));
        let mut peer = rows[1].clone();
        peer.leaves_with_account = Some(false);
        assert!(!leaves_backup(
            &device,
            Some(&[rows[1].clone(), peer.clone()])
        ));
        peer.leaves_with_account = None;
        assert!(!leaves_backup(&device, Some(&[peer.clone()])));
        peer.leaves_with_account = Some(true);
        peer.removed = true;
        assert!(!leaves_backup(&device, Some(&[peer])));
        device.fingerprint = "bad".into();
        assert!(!leaves_backup(&device, Some(&rows)));
        device.fingerprint = key.into();
        device.kind = Kind::Phone;
        assert!(!leaves_backup(&device, Some(&rows)));
    }
}
