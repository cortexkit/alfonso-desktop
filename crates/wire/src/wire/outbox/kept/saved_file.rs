//! The files of a message on its way, or of one that isn't sent yet, as the
//! drafts file keeps them: each by
//! its name, its type and the SHA-256 of its bytes. The bytes stand once in a
//! file of their own beside the drafts file, so saving a word typed anywhere
//! doesn't write them again. Files from before that hold the bytes in the
//! drafts file itself, as base64, and are read as they are.

use std::sync::Arc;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

use crate::attachments::Staged;

/// One file of a message on its way or not sent yet.
#[derive(Clone, Debug)]
pub struct SavedFile {
    name: String,
    mime: String,
    bytes: Arc<[u8]>,
    /// The SHA-256 of its bytes, in lowercase hex, by which the file of its
    /// own is called. None until it has one: the bytes then stand in the
    /// drafts file.
    sha256: Option<String>,
    /// Its bytes aren't here: the file of its own wasn't read, isn't there
    /// anymore or holds something else.
    missing: bool,
}

/// Where the bytes stand says nothing about the message.
impl PartialEq for SavedFile {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
            && self.mime == other.mime
            && self.missing == other.missing
            && (Arc::ptr_eq(&self.bytes, &other.bytes) || self.bytes == other.bytes)
    }
}

impl SavedFile {
    pub fn of(file: &Staged) -> Self {
        Self {
            name: file.name.clone(),
            mime: file.mime.clone(),
            bytes: file.bytes.clone(),
            sha256: None,
            missing: false,
        }
    }

    /// A file whose bytes were gone when the app started. It keeps its name
    /// by content, so what is left of it stays until its message goes.
    pub(super) fn missing(file: &Staged, sha256: &str) -> Self {
        Self {
            sha256: Some(sha256.to_owned()),
            missing: true,
            ..Self::of(file)
        }
    }

    pub fn staged(&self) -> Staged {
        Staged {
            name: self.name.clone(),
            mime: self.mime.clone(),
            bytes: self.bytes.clone(),
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn bytes(&self) -> &Arc<[u8]> {
        &self.bytes
    }

    /// The name of the file of its own, once it has one.
    pub fn sha256(&self) -> Option<&str> {
        self.sha256.as_deref()
    }

    pub fn is_missing(&self) -> bool {
        self.missing
    }

    /// Has its bytes stand in the file called `sha256` from now on.
    pub fn stands_in(&mut self, sha256: String) {
        self.sha256 = Some(sha256);
    }

    /// Takes the bytes read from the file of its own.
    pub fn found(&mut self, bytes: Arc<[u8]>) {
        self.bytes = bytes;
        self.missing = false;
    }
}

/// Whether `name` is a SHA-256 as this module writes one. A drafts file from
/// anywhere else must not name a path.
pub fn is_sha256(name: &str) -> bool {
    name.len() == 64
        && name
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

#[derive(Serialize, Deserialize)]
struct Written<N> {
    name: N,
    mime: N,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sha256: Option<N>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    bytes: Option<String>,
}

impl Serialize for SavedFile {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        let sha256 = self.sha256.as_deref();
        Written {
            name: self.name.as_str(),
            mime: &self.mime,
            sha256,
            bytes: sha256.is_none().then(|| STANDARD.encode(&self.bytes)),
        }
        .serialize(to)
    }
}

impl<'de> Deserialize<'de> for SavedFile {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let Written {
            name,
            mime,
            sha256,
            bytes,
        } = Written::<String>::deserialize(from)?;
        let (sha256, bytes) = match (sha256, bytes) {
            (Some(sha256), _) if is_sha256(&sha256) => (Some(sha256), Vec::new()),
            (_, Some(bytes)) => (None, STANDARD.decode(bytes).map_err(de::Error::custom)?),
            _ => {
                return Err(de::Error::custom(
                    "a file with neither bytes nor their name",
                ));
            }
        };
        Ok(Self {
            name,
            mime,
            missing: sha256.is_some(),
            sha256,
            bytes: bytes.into(),
        })
    }
}
