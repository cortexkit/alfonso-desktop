//! One range of a review's script, as `catalog.review_source` answers it.
//!
//! The range's bytes come base64-encoded. Before anything is kept, the
//! reply, the encoded text and the decoded bytes are each checked against
//! the app's own limits, which follow from the fixed length every read asks
//! for. These are limits of this app, not claims about the service; a reply
//! past one is [`Failure::TooLarge`]. The reply is read strictly, as a
//! review is: a member the service's recorded replies
//! (`fixtures/catalog-review-v2/`) don't show makes it malformed.
//! Whether the range is the one asked for, and whether the script is whole
//! and matches its review, is for the caller, which knows both.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::Deserialize;

use super::super::decode;
use super::body::ServiceExpiry;
use super::{Failure, SOURCE_LENGTH};

/// The most decoded bytes one range may hold: the length every read asks
/// for.
pub const CHUNK_MAX: usize = SOURCE_LENGTH as usize;

/// The most base64 text one range may hold before it is decoded: four
/// characters for every three bytes of [`CHUNK_MAX`], rounded up. 21,848.
pub const ENCODED_CHUNK_MAX: usize = 4 * CHUNK_MAX.div_ceil(3);

/// The largest reply to a source read the app parses. A range's encoded
/// text and the few short members beside it fit with room to spare, even
/// with every `/` of the text escaped; a larger reply can't be a range the
/// app asked for.
pub const SOURCE_REPLY_MAX: usize = 64 * 1024;

/// One range of a script, decoded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chunk {
    /// Where the range starts in the script, as the service says.
    pub offset: u64,
    /// The script's whole length, as the service says.
    pub total: u64,
    /// The digest of the whole script, as the service says.
    pub sha256: String,
    pub language: String,
    /// The range's bytes: at most [`CHUNK_MAX`], not yet checked as text.
    pub bytes: Vec<u8>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawChunk {
    offset: u64,
    total: u64,
    sha256: String,
    language: String,
    bytes: String,
    /// Required, but not kept: the service, not the app's clock, decides
    /// when a review's reads expire.
    #[serde(rename = "expires_at_ms")]
    _expires_at_ms: ServiceExpiry,
}

/// A range from a source read's answer, within the app's limits.
pub(super) fn chunk(body: &[u8]) -> Result<Chunk, Failure> {
    if body.len() > SOURCE_REPLY_MAX {
        return Err(Failure::TooLarge);
    }
    let raw: RawChunk = decode(body).map_err(Failure::malformed)?;
    if raw.bytes.len() > ENCODED_CHUNK_MAX {
        return Err(Failure::TooLarge);
    }
    let bytes = STANDARD
        .decode(raw.bytes.as_bytes())
        .map_err(|error| Failure::Malformed(format!("a range’s base64: {error}")))?;
    if bytes.len() > CHUNK_MAX {
        return Err(Failure::TooLarge);
    }
    Ok(Chunk {
        offset: raw.offset,
        total: raw.total,
        sha256: raw.sha256,
        language: raw.language,
        bytes,
    })
}
