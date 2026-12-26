//! Closing a shared prompt is local. It never declines on the other devices.

use super::{Phase, PresenceRequest, Rules};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, io, path::Path};

pub const FILE: &str = "closed-confirmations.json";

// Old digests carry no filing computer. Keep a day of them so a clock
// difference cannot make a confirmation reappear while it is still open.
const CLEANUP_GRACE_MS: u64 = 24 * 60 * 60 * 1000;

/// A request fingerprint and its expiry, never the action text or the name
/// of the computer. Changing a display name does not create another request.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct Dismissed(BTreeMap<String, u64>);

fn fingerprint(request: &PresenceRequest) -> String {
    let pairing = &request.pairing;
    let bytes = serde_json::to_vec(&(
        &pairing.computer,
        &pairing.device_fingerprint,
        &pairing.pairing_id,
        &request.request_id,
        &request.summary_sha256,
        request.expires_at_ms,
    ))
    .expect("a tuple of strings and an integer");
    hex::encode(Sha256::digest(bytes))
}

impl Dismissed {
    fn prune(&mut self, local_now_ms: u64) {
        self.0
            .retain(|_, expiry| expiry.saturating_add(CLEANUP_GRACE_MS) > local_now_ms);
    }

    pub fn write(&self, dir: &Path) -> io::Result<()> {
        crate::snapshot::write(dir, FILE, |out| Ok(serde_json::to_writer(out, self)?))
    }

    pub(super) fn contains(&self, request: &PresenceRequest) -> bool {
        !self.0.is_empty()
            && request.broadcast_name().is_some()
            && self.0.get(&fingerprint(request)) == Some(&request.expires_at_ms)
    }
}

impl Rules {
    pub fn load_dismissed(&mut self, dir: &Path, local_now_ms: u64) -> io::Result<()> {
        let bytes = match std::fs::read(dir.join(FILE)) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            result => result?,
        };
        let mut closed: Dismissed = serde_json::from_slice(&bytes)?;
        closed.prune(local_now_ms);
        self.dismissed = closed;
        Ok(())
    }

    /// Also invalidates a check still open in the system, so its late
    /// completion cannot send an answer after Close.
    pub fn dismiss_shared(
        &mut self,
        computer: &str,
        id: &str,
        their_now_ms: u64,
        local_now_ms: u64,
    ) -> Option<&Dismissed> {
        let entry = self.entry_mut(computer, id)?;
        entry.request.broadcast_name()?;
        let expiry = entry.request.expires_at_ms;
        if matches!(entry.phase, Phase::Ended) || their_now_ms >= expiry {
            return None;
        }
        entry.phase = Phase::Ended;
        let digest = fingerprint(&entry.request);
        self.dismissed.prune(local_now_ms);
        self.dismissed.0.insert(digest, expiry);
        Some(&self.dismissed)
    }
}
