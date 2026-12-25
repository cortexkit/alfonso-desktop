//! The CortexKit catalog's public reads, made over HTTPS straight from the
//! app: the package list (`GET /v1/browse`), the open MCP directory (under
//! `/v1/connectors/`) and the directory's icons. They are public: the app
//! sends no credential. Entorhinal serves no list to browse, so the app
//! reads the catalog itself, from the host Entorhinal downloads packages
//! from.
//!
//! Core builds every request and reads every reply; the app's HTTP client
//! only runs a [`Get`] and hands back a [`Reply`]. So the rules here (which
//! address, the ETag sent back, how pages chain, what a reply means) are
//! tested from the catalog's recorded replies, with no network.

pub mod browse;
pub mod directory;
#[cfg(test)]
mod tests;

use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

/// The catalog's one host. Every request is built on it from a fixed path,
/// and nothing a reply says can name another address: a vendor's icon
/// address in a directory entry is never fetched.
pub const HOST: &str = "https://catalog.cortexkit.io";

/// The most a page of the list or of the directory may hold. A larger body
/// fails the read rather than being held whole in memory.
pub const PAGE_LIMIT: usize = 2 * 1024 * 1024;

/// The most an icon's body may hold.
pub const ICON_LIMIT: usize = 256 * 1024;

/// How long the catalog's web servers keep a copy of a reply. A read sooner
/// than this after the last one answers with the same bytes, so a visit
/// within it reads nothing.
pub const FRESH_FOR: Duration = Duration::from_secs(60);

/// One request to the catalog: a path on [`HOST`], the ETag to send back
/// in `If-None-Match`, and the most its body may hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Get {
    path: String,
    if_none_match: Option<String>,
    limit: usize,
}

impl Get {
    fn new(path: String, limit: usize) -> Self {
        Self {
            path,
            if_none_match: None,
            limit,
        }
    }

    fn with_etag(mut self, etag: Option<&str>) -> Self {
        self.if_none_match = etag.map(str::to_owned);
        self
    }

    pub fn url(&self) -> String {
        format!("{HOST}{}", self.path)
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn if_none_match(&self) -> Option<&str> {
        self.if_none_match.as_deref()
    }

    pub fn limit(&self) -> usize {
        self.limit
    }
}

/// What came back for a [`Get`]. The client has already turned a redirect,
/// a body past the limit and a lost connection into a failure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
    pub status: u16,
    pub etag: Option<String>,
    pub body: Vec<u8>,
}

/// Why a read failed, for the log. The place says only that the catalog
/// can't be reached.
pub type Failure = String;

/// Status 304: the ETag sent back still names the catalog's current bytes.
pub const NOT_MODIFIED: u16 = 304;

/// Whether a reply's status sends the app elsewhere. The catalog never
/// moves its reads, so the client follows no redirect and the read fails.
pub fn redirected(status: u16) -> bool {
    (300..400).contains(&status) && status != NOT_MODIFIED
}

/// A reply's body, read a piece at a time, that fails once it passes the
/// request's limit, so a reply larger than the catalog sends is never held
/// whole.
pub struct Body {
    limit: usize,
    bytes: Vec<u8>,
}

impl Body {
    /// A body for `get`; fails at once when the reply says beforehand that
    /// it holds more than the limit.
    pub fn new(get: &Get, length: Option<u64>) -> Result<Self, Failure> {
        if length.is_some_and(|length| length > get.limit as u64) {
            return Err(format!(
                "{} says it holds more than {} bytes",
                get.path, get.limit
            ));
        }
        Ok(Self {
            limit: get.limit,
            bytes: Vec::new(),
        })
    }

    pub fn push(&mut self, piece: &[u8]) -> Result<(), Failure> {
        if self.bytes.len() + piece.len() > self.limit {
            return Err(format!("a reply passed {} bytes", self.limit));
        }
        self.bytes.extend_from_slice(piece);
        Ok(())
    }

    pub fn bytes(self) -> Vec<u8> {
        self.bytes
    }
}

/// A cursor or other value inside a query, percent-encoded. Cursors are
/// opaque: the app copies them from one reply into the next request.
fn query_value(value: &str) -> String {
    url::form_urlencoded::byte_serialize(value.as_bytes()).collect()
}

/// The request for the icon named by `sha256`, the digest of its bytes. A
/// name that isn't 64 lowercase hex digits names no icon.
pub fn icon(sha256: &str) -> Option<Get> {
    valid_icon_digest(sha256)
        .then(|| Get::new(format!("/v1/connectors/icons/{sha256}"), ICON_LIMIT))
}

fn valid_icon_digest(sha256: &str) -> bool {
    sha256.len() == 64
        && sha256
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// Whether an icon's body is the one its name promises: its SHA-256 is the
/// name. An icon that isn't is never drawn.
pub fn icon_matches(sha256: &str, body: &[u8]) -> bool {
    hex::encode(Sha256::digest(body)) == sha256
}

/// When the list and the directory were last read whole, so a visit knows
/// whether to read them again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Freshness {
    answered: Option<Instant>,
}

impl Freshness {
    /// Records a read that answered at `now`. A failed read records nothing,
    /// so the next visit tries again.
    pub fn answered(&mut self, now: Instant) {
        self.answered = Some(now);
    }

    /// Whether a visit that starts at `now` reads again: the first visit,
    /// one after a failed read, and one once the web servers' copy has
    /// expired.
    /// The place never reads while it stays in sight.
    pub fn due(&self, now: Instant) -> bool {
        self.answered
            .is_none_or(|at| now.saturating_duration_since(at) >= FRESH_FOR)
    }
}
