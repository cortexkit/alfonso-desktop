//! The shared settings that another key of this person signed before, as
//! CortexKit prepares them to be signed with the key registered now
//! (`config.fleet_renew`).
//!
//! A computer keeps every shared setting it has taken in, also once the key
//! that signed it is gone. One that is added later refuses such a setting, so
//! the person signs these once more after they got a new key.
//!
//! The answer comes in pages and names only settings that apply on the
//! computer that was asked. Each call makes new record ids, so what is signed
//! has to come from one [`gather`]ing.

use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;

use subc_client_rs::CallError;
pub use subc_control::config::{ConfigFleetRenewal, ConfigFleetSubject};

/// One page: its settings, and where the next one starts.
pub type Page = (Vec<ConfigFleetRenewal>, Option<String>);

/// Why the settings couldn't be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unread {
    /// CortexKit here is older than the question.
    NotOffered,
    Failed,
}

impl Unread {
    pub fn of(error: &CallError) -> Self {
        match error {
            CallError::Module(refusal) if refusal.code == "unknown_control_op" => Self::NotOffered,
            _ => Self::Failed,
        }
    }
}

/// Every setting signed by one of the keys `signers`, page after page through
/// `call`, which takes a key's fingerprint and where the page starts. A page
/// that can't be read leaves nothing of the others either: half a list would
/// look like all of it.
pub async fn gather<C, F>(
    signers: &[String],
    mut call: C,
) -> Result<Vec<ConfigFleetRenewal>, Unread>
where
    C: FnMut(String, Option<String>) -> F,
    F: Future<Output = Result<Page, CallError>>,
{
    let mut all = Vec::new();
    for signer in signers {
        let mut after = None;
        let mut starts = BTreeSet::new();
        loop {
            let (page, next) = call(signer.clone(), after)
                .await
                .map_err(|error| Unread::of(&error))?;
            all.extend(page);
            let Some(next) = next else {
                break;
            };
            // Pages that lead back to one another would never end.
            if !starts.insert(next.clone()) {
                return Err(Unread::Failed);
            }
            after = Some(next);
        }
    }
    Ok(all)
}

/// The settings that several computers named, each once: a service that isn't
/// installed on one computer has its settings on another. Two computers can
/// hold different records of one setting, and the one with the highest
/// generation is the newest.
pub fn joined(
    answers: impl IntoIterator<Item = Vec<ConfigFleetRenewal>>,
) -> Vec<ConfigFleetRenewal> {
    let generation = |row: &ConfigFleetRenewal| row.plan.record["generation"].as_u64();
    let mut newest = BTreeMap::<String, ConfigFleetRenewal>::new();
    for row in answers.into_iter().flatten() {
        match newest.get(&row.plan.subject_key) {
            Some(held) if generation(held) >= generation(&row) => {}
            _ => {
                newest.insert(row.plan.subject_key.clone(), row);
            }
        }
    }
    let mut rows: Vec<_> = newest.into_values().collect();
    rows.sort_by(|a, b| (&a.module_id, &a.pointer).cmp(&(&b.module_id, &b.pointer)));
    rows
}
