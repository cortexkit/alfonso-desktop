//! What the app keeps of each website's icon, in its cache folder: the
//! picture, and a small record of when it was fetched and how that ended.
//! A found icon is fetched again after 30 days, a miss after 7.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const DAY_MS: i64 = 24 * 60 * 60 * 1000;
/// How long a found icon is kept before it is fetched again.
pub const FOUND_FOR_MS: i64 = 30 * DAY_MS;
/// How long a website with no icon, or one that couldn't be read, waits
/// before it is asked again.
pub const MISSED_FOR_MS: i64 = 7 * DAY_MS;

/// The largest record file read; a longer one is not a record.
pub const RECORD_LIMIT: u64 = 1024;
/// The largest saved picture read. A picture this app saved is a PNG of
/// [`PIXELS`](super::PIXELS) a side, a few kilobytes; a larger file is not
/// one of them.
pub const SAVED_LIMIT: u64 = 64 * 1024;

/// How a fetch ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// The icon was found and its picture saved.
    Found,
    /// The website answered, and has no icon this app can show.
    None,
    /// The website couldn't be read, or may not be asked.
    Failed,
}

/// One website's record.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    /// When the fetch ended, in milliseconds since the Unix epoch.
    pub fetched_at_ms: i64,
    pub outcome: Outcome,
}

impl Record {
    /// Whether the website is due to be asked again at `now_ms`. A record
    /// from the future (the clock was moved back) is due too, so a wrong
    /// clock can't keep an icon forever.
    pub fn due(&self, now_ms: i64) -> bool {
        let keep = match self.outcome {
            Outcome::Found => FOUND_FOR_MS,
            Outcome::None | Outcome::Failed => MISSED_FOR_MS,
        };
        now_ms < self.fetched_at_ms || now_ms - self.fetched_at_ms >= keep
    }

    pub fn encode(&self) -> Vec<u8> {
        serde_json::to_vec(self).unwrap_or_default()
    }

    /// The record `bytes` hold; none when they aren't one.
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        serde_json::from_slice(bytes).ok()
    }
}

/// The names of `host`'s picture and record in the cache folder, for a
/// name [`super::host::allowed_name`] takes: the SHA-256 digest of the
/// name in lowercase, in hex, with `.png` and `.json`. A digest is the same
/// length for every name and never a name a file system reserves (`CON`,
/// `aux.json` on Windows), and the same website always gets the same
/// files.
pub fn file_names(host: &str) -> Option<(String, String)> {
    super::host::allowed_name(host).then(|| {
        let host = host.trim_end_matches('.').to_ascii_lowercase();
        let digest = hex::encode(Sha256::digest(host.as_bytes()));
        (format!("{digest}.png"), format!("{digest}.json"))
    })
}
