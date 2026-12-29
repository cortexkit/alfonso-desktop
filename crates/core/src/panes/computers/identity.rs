//! The card about two computers with one identity: the account service keeps
//! closing this computer's connection, because another one signs in with the
//! same key. Each of the two shows it, and neither knows which one the person
//! wants to keep, so the card never says "this is the old one".

use crate::wire::computers::Computers;

pub const TITLE: &str = "Another computer uses this computer\u{2019}s identity";
/// Above the command.
pub const WORDS: &str = "That happens when the home folder was copied to a new computer and both \
                         are on. They push each other off the connection. On the computer that \
                         you want to stop using, run this in a terminal:";
pub const COMMAND: &str = "ck setup --uninstall";
/// Below it.
pub const KEEPS: &str = "It keeps your settings and your data.";

/// Whether the card shows, as Connected Devices last told this app of this
/// computer.
pub fn shows(held: &Computers) -> bool {
    let inventory = held.inventory.as_ref();
    inventory.is_some_and(|inventory| inventory.identity_in_use_elsewhere)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::computers::{DeviceEvent, inventory};

    #[test]
    fn the_card_comes_and_goes_with_what_the_service_says() {
        let cases: serde_json::Value =
            serde_json::from_str(fixture!("devices-identity-in-use-v1-pretag/cases.json")).unwrap();
        let mut reply = cases["cases"][0]["reply"].clone();
        let read = |reply: &serde_json::Value| {
            DeviceEvent::Snapshot(inventory(&serde_json::to_vec(reply).unwrap()).unwrap().0)
        };
        let mut held = Computers::default();
        assert!(!shows(&held), "nothing was read yet");
        held.apply_devices(read(&reply));
        assert!(shows(&held));
        let this = reply["self"].as_object_mut().unwrap();
        this.remove("identity_in_use_elsewhere");
        held.apply_devices(read(&reply));
        assert!(!shows(&held), "an hour later, or with an older service");
    }
}
