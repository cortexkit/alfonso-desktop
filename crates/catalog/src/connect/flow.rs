//! What the vault says about a key an automation waits for: whether the
//! person can add it here, and with which form. The provider's description
//! (`connect.describe`) says it is connected with a key rather than a
//! sign-in, and its key entry in the vault's catalog (`login.providers`)
//! gives the form. Both count only as read on the current connection.
//!
//! The descriptions here are kept apart from the ones an open install card
//! asks for ([`super::Describe`]): they are asked for only while Flows shows
//! a missing key, and a read that fails leaves the last good one standing.

use std::collections::{BTreeMap, BTreeSet};

use crate::wire::connect::{Answer, Described, Field, MOST_PROVIDERS};
use crate::wire::login::{Provider, ProviderMode};

/// The form a missing key is added with, as the vault's catalog gives it. A
/// form opened on one definition sends nothing once the catalog gives
/// another.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyDefinition {
    /// The id of the catalog's key entry, which the key is saved under.
    pub entry_id: String,
    /// The values the key is made of; empty for a single key.
    pub fields: Vec<Field>,
    /// Whether the vault asks if the new key also serves voice and media.
    pub media: bool,
}

impl KeyDefinition {
    /// Whether the key is several values, saved by one `key.create`, rather
    /// than one typed into the vault's own key step.
    pub fn several_values(&self) -> bool {
        !self.fields.is_empty()
    }
}

/// The form for a key of `provider`: none unless the vault described the
/// provider as one it knows and connects with a key, and `catalog` has a
/// key entry for it that has an id. A provider that signs in by default
/// gets none, even where the catalog lists a key entry too. Whether some key
/// already connects the provider doesn't matter: it may be another
/// automation's. The entry alone gives the fields, never the description.
pub fn key_definition(
    provider: &str,
    described: Option<&Described>,
    catalog: &[Provider],
) -> Option<KeyDefinition> {
    match described? {
        Described::Known(service) if service.mode == ProviderMode::Key => {}
        _ => return None,
    }
    let mut keys = catalog.iter().filter(|entry| {
        entry.provider == provider && entry.mode == ProviderMode::Key && !entry.id.trim().is_empty()
    });
    // An install card picks the same entry: the one with fields, if any.
    let entry = keys
        .clone()
        .find(|entry| !entry.fields.is_empty())
        .or_else(|| keys.next())?;
    Some(KeyDefinition {
        entry_id: entry.id.clone(),
        fields: entry.fields.clone(),
        media: entry.media_choice,
    })
}

/// The vault's last good description of each provider whose missing key is
/// shown, on the current connection.
#[derive(Default)]
pub struct Services {
    wanted: BTreeSet<String>,
    asked: BTreeSet<String>,
    /// Each with the number of the read that gave it, so an older read that
    /// answers late doesn't replace a newer answer.
    known: BTreeMap<String, (u64, Described)>,
}

impl Services {
    /// The providers whose missing keys are shown now. One that was shown,
    /// went and came back is asked about again.
    pub fn want<'a>(&mut self, providers: impl IntoIterator<Item = &'a str>) {
        self.wanted = providers
            .into_iter()
            .filter(|provider| !provider.trim().is_empty())
            .map(str::to_owned)
            .collect();
        self.asked.retain(|provider| self.wanted.contains(provider));
    }

    /// The wanted providers not asked about yet, each returned once and no
    /// more at a time than one `connect.describe` names. None once all are.
    pub fn next_read(&mut self) -> Option<Vec<String>> {
        let due: Vec<String> = self
            .wanted
            .difference(&self.asked)
            .take(MOST_PROVIDERS)
            .cloned()
            .collect();
        self.asked.extend(due.iter().cloned());
        (!due.is_empty()).then_some(due)
    }

    /// The good answer to read number `read`, which asked about `asked`. A
    /// provider the answer leaves out keeps what was known of it.
    pub fn answered(&mut self, read: u64, asked: &[String], mut answer: Answer) {
        for provider in asked {
            if self
                .known
                .get(provider)
                .is_some_and(|(newer, _)| *newer > read)
            {
                continue;
            }
            if let Some(described) = answer.providers.remove(provider) {
                self.known.insert(provider.clone(), (read, described));
            }
        }
    }

    pub fn described(&self, provider: &str) -> Option<&Described> {
        self.known.get(provider).map(|(_, described)| described)
    }

    /// The vault's own name for `provider`; none before it described the
    /// provider, or when the name is blank.
    pub fn display_name(&self, provider: &str) -> Option<&str> {
        let name = match self.described(provider)? {
            Described::Known(service) => &service.display_name,
            Described::PerAddress(metadata) => &metadata.display_name,
            Described::Unknown => return None,
        };
        Some(name.trim()).filter(|name| !name.is_empty())
    }

    /// The connection went or was replaced: nothing known or asked on it
    /// stands, and every wanted provider is asked about again.
    pub fn link_changed(&mut self) {
        self.asked.clear();
        self.known.clear();
    }
}

#[cfg(test)]
mod tests;
