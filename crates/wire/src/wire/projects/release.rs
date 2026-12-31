//! Entorhinal's publication of a prepared release folder to the Catalog
//! (`catalog.preview_release` and `catalog.publish_release`).
//!
//! A preview checks the folder without changing anything and names what a
//! publication would upload: each package at its version with its
//! archive's digest, and one digest for the whole release. A publication
//! quotes that digest, so it uploads only what the person reviewed; the
//! app never works out a digest or a version itself, and a publish request
//! can only be built from a preview the service answered. Both name the
//! publisher the person chose from the service's verified list
//! ([`super::publishers`]), never a typed one, and are sent to the
//! computer that holds the folder.
//!
//! Replies are read strictly: a member the recordings
//! (catalog-release-v1) don't show makes a reply malformed.

use serde::{Deserialize, Deserializer, de};
use serde_json::json;
use subc_client_rs::CallError;
use subc_protocol::ErrorBody;

use super::publishers::Publisher;
use super::{Op, Request};
use crate::wire::persona_authoring::publish::{PreparedFiles, PreparedRelease};
use crate::wire::persona_authoring::{ExactVersion, Object, PackageName};

#[cfg(test)]
mod tests;

/// A lowercase SHA-256, as the service gives a release's and an archive's
/// digest. It is the service's own; the app compares it with nothing it
/// worked out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sha256(String);

impl Sha256 {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<'de> Deserialize<'de> for Sha256 {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let digest = String::deserialize(deserializer)?;
        let lower_hex = digest.len() == 64
            && digest
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte));
        if !lower_hex {
            return Err(de::Error::custom("not a lowercase SHA-256"));
        }
        Ok(Self(digest))
    }
}

// --- Preview ----------------------------------------------------------------

/// A prepared release folder and the publisher it is to be published under.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseFolder {
    release_dir: String,
    publisher: Publisher,
    prepared_files: Option<PreparedFiles>,
}

impl ReleaseFolder {
    /// The folder at `release_dir`, the path the service that wrote it gave
    /// on the computer that holds it, to publish under `publisher`, a choice
    /// from the service's verified list.
    pub fn new(release_dir: &str, publisher: &Publisher) -> Self {
        Self {
            release_dir: release_dir.to_owned(),
            publisher: publisher.clone(),
            prepared_files: None,
        }
    }

    /// The persona editor must ask Catalog to check the files the preparation
    /// wrote, not just identify a package at the prepared path.
    pub fn from_prepared(prepared: &PreparedRelease, publisher: &Publisher) -> Self {
        Self {
            prepared_files: Some(prepared.files().clone()),
            ..Self::new(prepared.path(), publisher)
        }
    }

    pub fn release_dir(&self) -> &str {
        &self.release_dir
    }

    pub fn publisher(&self) -> &Publisher {
        &self.publisher
    }

    /// Asks the service to check the folder. Nothing is changed.
    pub fn preview(&self) -> Request {
        let mut params = json!({"release_dir": self.release_dir, "scope": self.publisher.scope});
        if let Some(files) = &self.prepared_files {
            params["expect"] = files.expectation();
        }
        Request::new(Op::CatalogPreviewRelease, params)
    }

    /// How the preview of this folder ended.
    pub fn preview_reply(&self, result: Result<Vec<u8>, CallError>) -> Reply<ReleaseReview> {
        let private = self.prepared_files.is_some();
        reply(Op::CatalogPreviewRelease, result, private, |bytes| {
            let (packages, digest) = if private {
                let fields: CheckedPreviewFields = result_of(bytes)?;
                if !fields.expect_matched {
                    return Err("the prepared files weren’t confirmed".into());
                }
                (fields.packages, fields.release_digest)
            } else {
                let fields: PreviewFields = result_of(bytes)?;
                (fields.packages, fields.release_digest)
            };
            let packages: Vec<ReleasePackage> = packages
                .into_iter()
                .map(|Object(package)| package)
                .collect();
            if packages.is_empty() {
                return Err("a release of nothing".into());
            }
            // The service lists a release's packages in name order, one
            // entry per package; two entries for one name can't both be
            // what is published.
            if packages.windows(2).any(|pair| pair[0].name >= pair[1].name) {
                return Err("packages out of name order".into());
            }
            Ok(ReleaseReview {
                folder: self.clone(),
                packages,
                digest,
            })
        })
    }
}

/// One package a release holds, as its preview names it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReleasePackage {
    /// The digest of the archive that would be uploaded.
    pub archive_sha256: Sha256,
    /// The package's kind as the service names it (`persona`, `skill`, …).
    pub kind: String,
    pub name: PackageName,
    pub version: ExactVersion,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PreviewFields {
    packages: Vec<Object<ReleasePackage>>,
    release_digest: Sha256,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CheckedPreviewFields {
    expect_matched: bool,
    packages: Vec<Object<ReleasePackage>>,
    release_digest: Sha256,
}

/// A release folder as the service checked it: what the final review
/// shows, and all a publication of it may send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseReview {
    folder: ReleaseFolder,
    packages: Vec<ReleasePackage>,
    digest: Sha256,
}

impl ReleaseReview {
    pub fn folder(&self) -> &ReleaseFolder {
        &self.folder
    }

    /// The packages a publication would upload, in name order.
    pub fn packages(&self) -> &[ReleasePackage] {
        &self.packages
    }

    /// The digest of the whole release, as the service gave it.
    pub fn digest(&self) -> &Sha256 {
        &self.digest
    }

    /// Publishes exactly this review: its folder, under its publisher's
    /// scope and registry, quoting the digest the preview gave.
    /// `request_key` belongs to this one press; the service answers a
    /// repeat of the same key with the same outcome.
    pub fn publish(&self, request_key: &str) -> Request {
        Request::new(
            Op::CatalogPublishRelease,
            json!({
                "registry": self.folder.publisher.registry,
                "release_digest": self.digest.as_str(),
                "release_dir": self.folder.release_dir,
                "request_key": request_key,
                "scope": self.folder.publisher.scope,
            }),
        )
    }

    /// How the publication of this review ended. An answer about other
    /// packages than the review named, or in another order, is malformed:
    /// it is not an answer about this release.
    pub fn publish_reply(&self, result: Result<Vec<u8>, CallError>) -> Reply<Published> {
        reply(Op::CatalogPublishRelease, result, false, |bytes| {
            let fields: PublishedFields = result_of(bytes)?;
            let packages: Vec<PackageOutcome> = fields
                .packages
                .into_iter()
                .map(|Object(row)| row.into())
                .collect();
            let same = packages.len() == self.packages.len()
                && packages
                    .iter()
                    .zip(&self.packages)
                    .all(|(outcome, package)| {
                        outcome.name == package.name && outcome.version == package.version
                    });
            if !same {
                return Err("an outcome for other packages".into());
            }
            Ok(Published { packages })
        })
    }
}

// --- Publication ------------------------------------------------------------

/// What a publication did with each package of the release, in the
/// review's order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Published {
    pub packages: Vec<PackageOutcome>,
}

/// What a publication did with one package.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageOutcome {
    pub name: PackageName,
    pub version: ExactVersion,
    pub status: PackageStatus,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PackageStatus {
    /// Uploaded now.
    Published,
    /// The registry already held this exact version.
    AlreadyPublished,
    /// There is no registry decision for this package. The upload could
    /// have reached it even when the publishing computer reported an error.
    Unconfirmed,
    /// The registry refused it. `code` and `field` are the service's names;
    /// `message` is its prose, kept as sent and never read for a decision.
    /// The other packages' outcomes stand.
    Refused {
        code: String,
        field: Option<String>,
        message: String,
    },
}

/// One row of a publication's answer. Refusals alone can include a
/// field or additional diagnostics.
#[derive(Deserialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
enum Row {
    Published {
        name: PackageName,
        version: ExactVersion,
    },
    AlreadyPublished {
        name: PackageName,
        version: ExactVersion,
    },
    Refused {
        code: String,
        /// Only refusals about a particular field name one.
        #[serde(default)]
        field: Option<String>,
        /// Extra registry diagnostics vary by code. They are never used
        /// to identify a package or decide whether it was published.
        #[serde(default, rename = "detail")]
        _detail: Option<de::IgnoredAny>,
        message: String,
        name: PackageName,
        version: ExactVersion,
    },
}

impl From<Row> for PackageOutcome {
    fn from(row: Row) -> Self {
        let (name, version, status) = match row {
            Row::Published { name, version } => (name, version, PackageStatus::Published),
            Row::AlreadyPublished { name, version } => {
                (name, version, PackageStatus::AlreadyPublished)
            }
            Row::Refused {
                code,
                field,
                message,
                name,
                version,
                ..
            } => {
                // The publishing computer reserves these codes for its
                // delivery errors. It passes other registry codes through,
                // including new ones Desktop has not seen before.
                let status = match code.as_str() {
                    "registry_timeout"
                    | "registry_transport"
                    | "registry_http_error"
                    | "invalid_reply"
                    | "json_too_large"
                    | "registry_redirect_invalid"
                    | "registry_redirect_limit"
                    | "registry_not_allowlisted" => PackageStatus::Unconfirmed,
                    _ if code.is_empty()
                        || code.len() > 64
                        || !code
                            .bytes()
                            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_') =>
                    {
                        PackageStatus::Unconfirmed
                    }
                    _ => PackageStatus::Refused {
                        code,
                        field,
                        message,
                    },
                };
                (name, version, status)
            }
        };
        Self {
            name,
            version,
            status,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PublishedFields {
    packages: Vec<Object<Row>>,
}

// --- Replies ----------------------------------------------------------------

/// How one release request ended.
#[derive(Debug)]
pub enum Reply<T> {
    /// The service's answer, read in full.
    Read(T),
    /// The service answered with a refusal.
    Refused(Refusal),
    /// The service answered, but the answer can't be used; the text says
    /// what was wrong, for the log only. For a publication it proves
    /// neither that anything was uploaded nor that nothing was.
    Unreadable(String),
    /// No answer came: the call never left, failed on its way, or its
    /// answer was lost. The error is kept whole, because whether a
    /// publication may have arrived depends on which.
    NoAnswer(CallError),
}

/// A refusal of a release request, by its code. The recorded refusals
/// carry no detail; the message is service prose and is not kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// `publisher_key_missing`: the computer holds no signing key for the
    /// publisher. Nothing was signed or uploaded.
    PublisherKeyMissing,
    /// `operator_declined`: the person declined the computer's
    /// confirmation. Nothing was signed or uploaded.
    OperatorDeclined,
    /// `write_not_permitted`: only the computer's own operator, or a
    /// paired Desktop or phone, may preview or publish a release.
    WriteNotPermitted,
    /// `caller_forbidden`: the route carries an agent's or a flow's claim.
    CallerForbidden,
    /// A code the recordings don't show, kept for the log.
    Other(String),
}

impl Refusal {
    fn read(refused: &ErrorBody) -> Self {
        match refused.code.as_str() {
            "publisher_key_missing" => Self::PublisherKeyMissing,
            "operator_declined" => Self::OperatorDeclined,
            "write_not_permitted" => Self::WriteNotPermitted,
            "caller_forbidden" => Self::CallerForbidden,
            code => Self::Other(code.to_owned()),
        }
    }
}

/// Reads one request's result: an answer with `read`, a module's refusal by
/// its code, and anything else as no answer.
fn reply<T>(
    op: Op,
    result: Result<Vec<u8>, CallError>,
    private: bool,
    read: impl FnOnce(&[u8]) -> Result<T, String>,
) -> Reply<T> {
    match result {
        Ok(bytes) => match read(&bytes) {
            Ok(answer) => Reply::Read(answer),
            Err(failure) => {
                let failure = if private {
                    "unusable preview reply".into()
                } else {
                    failure
                };
                log_line!("catalog: {} reply: {failure}", op.name());
                Reply::Unreadable(failure)
            }
        },
        Err(CallError::Module(refused)) => {
            // A checked preview can echo material from the private manifest.
            if private {
                log_line!("catalog: {} refused: {}", op.name(), refused.code);
            } else {
                super::super::log_write_refusal("entorhinal", op.name(), &refused);
            }
            Reply::Refused(Refusal::read(&refused))
        }
        Err(error) => {
            if private {
                log_line!("catalog: {}: no answer", op.name());
            } else {
                log_line!("catalog: {}: {error}", op.name());
            }
            Reply::NoAnswer(error)
        }
    }
}

/// A success body: a JSON object holding `result`, an object, and nothing
/// else, so neither a refusal's `code` beside the result nor a positional
/// array is taken for an answer.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope<T> {
    result: Object<T>,
}

fn result_of<T: de::DeserializeOwned>(bytes: &[u8]) -> Result<T, String> {
    serde_json::from_slice::<Object<Envelope<T>>>(bytes)
        .map(|Object(envelope)| envelope.result.0)
        .map_err(|error| error.to_string())
}
