//! That the person turned approvals off on this computer themselves. A
//! request then offers "Set up approvals" as a step of its own again: if its
//! Allow set them up, turning them off would mean nothing. It is saved,
//! because it holds until they set approvals up again.
//!
//! The same file keeps which approval keys were replaced on this computer,
//! while shared settings that they signed may still wait to be confirmed with
//! the new one ([`super::shared_settings`]).

use std::{collections::BTreeSet, io, path::Path};

pub const FILE: &str = "approvals-here.json";

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Choice {
    #[serde(default)]
    pub turned_off: bool,
    /// The fingerprints of the replaced keys; none in a file from before a
    /// key could be replaced, or once their settings are confirmed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub replaced_keys: Vec<String>,
    /// The shared settings of those keys that the person took out of a
    /// confirmation, by the name their records go by, so that the ones that
    /// still wait are offered without them.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub left_alone: BTreeSet<String>,
}

impl Choice {
    /// Keeps the key `fingerprint`, which is being replaced. An earlier one
    /// stays beside it: its settings may still wait, too.
    pub fn replace_key(&mut self, fingerprint: &str) {
        if !self.replaced_keys.iter().any(|key| key == fingerprint) {
            self.replaced_keys.push(fingerprint.to_owned());
        }
    }

    /// Nothing waits any more that a replaced key signed.
    pub fn settings_confirmed(&mut self) {
        self.replaced_keys.clear();
        self.left_alone.clear();
    }

    /// The saved choice; none saved means that nothing was turned off.
    pub fn load(dir: &Path) -> io::Result<Self> {
        match std::fs::read(dir.join(FILE)) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            result => Ok(serde_json::from_slice(&result?)?),
        }
    }

    pub fn write(&self, dir: &Path) -> io::Result<()> {
        crate::snapshot::write(dir, FILE, |out| Ok(serde_json::to_writer(out, self)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file from before a key could be replaced still reads, and every
    /// replaced key stays until its settings are confirmed.
    #[test]
    fn every_replaced_key_is_kept_until_the_settings_are_confirmed() {
        let mut choice: Choice = serde_json::from_str(r#"{"turned_off":true}"#).unwrap();
        assert!(choice.turned_off && choice.replaced_keys.is_empty());
        for key in ["one", "two", "one"] {
            choice.replace_key(key);
        }
        choice.left_alone.insert("subject".into());
        let saved = serde_json::to_string(&choice).unwrap();
        choice = serde_json::from_str(&saved).unwrap();
        assert_eq!(choice.replaced_keys, ["one", "two"]);
        choice.settings_confirmed();
        assert_eq!(
            serde_json::to_string(&choice).unwrap(),
            r#"{"turned_off":true}"#
        );
    }
}
