//! `persona.publish_prepare`: one kept private version, named by its exact
//! digest, written as a release folder for the Catalog under the publisher
//! the person chose, at the version the person gave or the one the service
//! picks. A release with notes adds `CHANGELOG.md` to the manifest and prompt. The reply
//! names the folder's path and gives the manifest written to its
//! `ck.json`, version included, which the person reads before the
//! Catalog's own final review of the folder.
//!
//! Preparing publishes nothing. The service works out the release's
//! version when none is given; the app never does. When nothing changed
//! since the persona's last release, the service writes no folder and says
//! so with `release_unchanged`, which reads here as
//! [`Prepared::Unchanged`], an outcome of its own rather than a failure.
//!
//! The reply is read as strictly as the other private persona replies: a
//! member the recordings (persona-authoring-v1.1 `publish.json`) don't
//! show, or a manifest for another publisher or version than the one asked
//! for, makes it malformed.

use std::{collections::BTreeMap, fmt, sync::Arc};

use serde::{Deserialize, Deserializer, de};
use serde_json::{Value, json};
use subc_client_rs::CallError;
use subc_protocol::ErrorBody;

use super::private::RequestKey;
use super::{
    Body, DependencyDetail, DigestDetail, ExactVersion, Failure, FieldDetail, NameDetail, Object,
    PackageName, lower_hex, present, read, success,
};
use super::{Digest, Op, SlotReference};
use crate::wire::consent::UniqueJson;
use crate::wire::projects::publishers::Publisher;

mod changes;
#[cfg(test)]
mod tests;
pub use changes::{ChangeProblem, Notes};

/// The prompt, which the manifest's body names.
pub const PROMPT_FILE: &str = "PROMPT.md";
const NOTES_FILE: &str = "CHANGELOG.md";

/// The kind and schema every persona release manifest is recorded with.
const KIND: &str = "persona";
const SCHEMA: &str = "ck-package/v1";

// --- The request ------------------------------------------------------------

/// The request to prepare one release, ready to send once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrepareRelease {
    digest: Digest,
    /// The publisher's scope without its `@`, as this call takes it: the
    /// recordings send `fixture` for a release named `@fixture/...`.
    scope: String,
    version: Option<ExactVersion>,
    license: String,
    source: String,
    key: RequestKey,
    changes: Option<Notes>,
}

impl PrepareRelease {
    /// The release of the kept version `digest` under `publisher`, which
    /// must be a choice from the service's verified publisher list; a
    /// publisher is never typed. `version` is the version the person gave,
    /// or `None` to let the service pick the next one. A publisher whose
    /// scope isn't spelled `@<name>` builds no request.
    pub fn new(
        digest: Digest,
        publisher: &Publisher,
        version: Option<ExactVersion>,
        license: String,
        source: String,
        key: RequestKey,
    ) -> Option<Self> {
        let scope = publisher.scope.strip_prefix('@')?;
        if scope.is_empty() || scope.contains('/') {
            return None;
        }
        Some(Self {
            digest,
            scope: scope.to_owned(),
            version,
            license,
            source,
            key,
            changes: None,
        })
    }

    pub fn with_changes(mut self, notes: Notes) -> Self {
        self.changes = Some(notes);
        self
    }

    pub fn op(&self) -> Op {
        Op::CorePersonaPublishPrepare
    }

    pub fn key(&self) -> &RequestKey {
        &self.key
    }

    pub fn digest(&self) -> &Digest {
        &self.digest
    }

    pub fn version(&self) -> Option<&ExactVersion> {
        self.version.as_ref()
    }

    /// The request's parameters, members in name order as the service's
    /// recordings have them. No version sends no `version` member, which
    /// asks the service for the next one.
    pub fn params(&self) -> Value {
        let mut params = json!({
            "digest": self.digest.as_str(),
            "license": self.license,
            "request_key": self.key.as_str(),
            "scope": self.scope,
            "source": self.source,
        });
        if let Some(version) = &self.version {
            params["version"] = json!(version.as_str());
        }
        if let Some(notes) = &self.changes {
            params["changes"] = json!(notes.lines());
        }
        params.sort_all_objects();
        params
    }

    /// The request body as it goes out.
    pub fn body(&self) -> Vec<u8> {
        crate::wire::request(self.op(), &self.params()).2
    }

    /// The beginning every package name of this publisher has: `@<scope>/`.
    fn name_prefix(&self) -> String {
        format!("@{}/", self.scope)
    }
}

// --- The reply --------------------------------------------------------------

/// How a prepare that the service answered ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Prepared {
    /// The folder is written: where it is and what its `ck.json` says. A
    /// repeat of the same request key answers with the same folder.
    Release(Box<PreparedRelease>),
    /// `release_unchanged`: nothing changed since this persona's last
    /// release, so no folder was written. Not a failure.
    Unchanged,
}

/// A written release folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedRelease {
    path: String,
    manifest: Manifest,
    files: PreparedFiles,
    changes: Option<Notes>,
}

impl PreparedRelease {
    /// The folder's path on the computer that keeps the persona, as the
    /// service gave it. The Catalog's preview and publication of the
    /// release name this path, on that same computer.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// The manifest written to the folder's `ck.json`.
    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    /// Only this version's notes. Older sections are covered by the same file digest.
    pub fn changes(&self) -> Option<&Notes> {
        self.changes.as_ref()
    }

    pub(in crate::wire) fn files(&self) -> &PreparedFiles {
        &self.files
    }
}

/// The exact file expectation for one prepare request. Keep the original
/// JSON: rebuilding it from the typed manifest could change absent members.
#[derive(Clone, PartialEq, Eq)]
pub(in crate::wire) struct PreparedFiles {
    preparation: RequestKey,
    preview: Arc<Value>,
    prompt_sha256: String,
    notes_sha256: Option<String>,
}

impl PreparedFiles {
    pub(in crate::wire) fn expectation(&self) -> Value {
        let mut files = vec![
            json!({"path": "ck.json", "json": self.preview.as_ref()}),
            json!({"path": PROMPT_FILE, "sha256": self.prompt_sha256}),
        ];
        if let Some(digest) = &self.notes_sha256 {
            files.push(json!({"path": NOTES_FILE, "sha256": digest}));
        }
        json!({"files": files})
    }
}

impl fmt::Debug for PreparedFiles {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PreparedFiles")
            .finish_non_exhaustive()
    }
}

/// A persona release's `ck.json`, every member as the service wrote it. Its
/// kind is always `persona` and its schema always `ck-package/v1`; a
/// manifest of another kind or schema is not read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub body: Body,
    /// The manifest lists the prompt and any release notes, but not itself.
    pub files: Vec<ReleaseFile>,
    /// The Catalog persona this one was copied from, at the version copied.
    pub forked_from: Option<ForkedFrom>,
    pub license: String,
    pub name: PackageName,
    pub requires: ManifestRequires,
    pub source: String,
    pub summary: String,
    pub title: String,
    /// The release's version, which the service picked or was given.
    pub version: ExactVersion,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ManifestFields {
    body: Body,
    files: Vec<ReleaseFile>,
    /// Present only on a release copied from a Catalog persona: the
    /// recordings give it for the edited fork and leave it out of every
    /// release written from nothing. `null` is never sent for it.
    #[serde(default, deserialize_with = "present")]
    forked_from: Option<ForkedFrom>,
    /// Checked when read and not kept: it is always `persona`.
    #[serde(rename = "kind")]
    _kind: Fixed<Kind>,
    license: String,
    name: PackageName,
    requires: ManifestRequires,
    /// Checked when read and not kept: it is always `ck-package/v1`.
    #[serde(rename = "schema")]
    _schema: Fixed<Schema>,
    source: String,
    summary: String,
    title: String,
    version: ExactVersion,
}

/// One file a release folder holds, by its path in the folder, its size in
/// bytes and the lowercase SHA-256 of its content.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "Object<FileFields>")]
pub struct ReleaseFile {
    pub bytes: u64,
    pub path: String,
    pub sha256: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileFields {
    bytes: u64,
    path: String,
    sha256: String,
}

impl TryFrom<Object<FileFields>> for ReleaseFile {
    type Error = String;

    fn try_from(Object(fields): Object<FileFields>) -> Result<Self, String> {
        if !lower_hex(&fields.sha256, 64) {
            return Err("a file’s digest isn’t a lowercase SHA-256".into());
        }
        Ok(Self {
            bytes: fields.bytes,
            path: fields.path,
            sha256: fields.sha256,
        })
    }
}

/// The Catalog persona a release was copied from.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(from = "Object<ForkedFields>")]
pub struct ForkedFrom {
    pub name: PackageName,
    pub version: ExactVersion,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ForkedFields {
    name: PackageName,
    version: ExactVersion,
}

impl From<Object<ForkedFields>> for ForkedFrom {
    fn from(Object(fields): Object<ForkedFields>) -> Self {
        Self {
            name: fields.name,
            version: fields.version,
        }
    }
}

/// What a release requires to be installed beside it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(from = "Object<RequiresFields>")]
pub struct ManifestRequires {
    /// Every recording lists none, so the shape of an entry isn't recorded:
    /// each is kept as the service wrote it, to show, and never read for a
    /// decision.
    pub capabilities: Vec<Value>,
    pub packages: Requirements,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RequiresFields {
    capabilities: Vec<Value>,
    packages: Requirements,
}

impl From<Object<RequiresFields>> for ManifestRequires {
    fn from(Object(fields): Object<RequiresFields>) -> Self {
        Self {
            capabilities: fields.capabilities,
            packages: fields.packages,
        }
    }
}

/// The packages a release requires, by name, each with its requirement as
/// the manifest writes it (the recordings pin each with `=` and an exact
/// version, such as `=1.2.3`). The requirement is shown as written and
/// never read for a decision. A name given twice is refused rather than one
/// requirement silently replacing the other.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Requirements(pub BTreeMap<PackageName, String>);

impl<'de> Deserialize<'de> for Requirements {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Read;

        impl<'de> de::Visitor<'de> for Read {
            type Value = Requirements;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("package requirements by name")
            }

            fn visit_map<M: de::MapAccess<'de>>(
                self,
                mut map: M,
            ) -> Result<Requirements, M::Error> {
                let mut requirements = BTreeMap::new();
                while let Some(name) = map.next_key::<PackageName>()? {
                    let requirement = map.next_value::<String>()?;
                    if requirements.insert(name, requirement).is_some() {
                        return Err(de::Error::custom("a package is required twice"));
                    }
                }
                Ok(Requirements(requirements))
            }
        }

        deserializer.deserialize_map(Read)
    }
}

/// A member whose value is always the same text, read only when it is.
struct Fixed<T>(std::marker::PhantomData<T>);

trait Constant {
    const VALUE: &'static str;
}

struct Kind;
impl Constant for Kind {
    const VALUE: &'static str = KIND;
}

struct Schema;
impl Constant for Schema {
    const VALUE: &'static str = SCHEMA;
}

impl<'de, T: Constant> Deserialize<'de> for Fixed<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        if value != T::VALUE {
            return Err(de::Error::invalid_value(
                de::Unexpected::Str(&value),
                &T::VALUE,
            ));
        }
        Ok(Self(std::marker::PhantomData))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PreparedFields {
    path: String,
    preview: Object<UniqueJson>,
    /// Releases prepared without notes have no changelog, not a null one.
    #[serde(default, deserialize_with = "present")]
    changelog: Option<Vec<Object<changes::Entry>>>,
}

/// Why a prepare gave no usable answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PrepareFailure {
    /// The service answered with a refusal.
    Refused(PrepareRefusal),
    /// No answer came. `maybe_sent` is [`crate::wire::maybe_sent`]'s word
    /// on whether the request may have reached the service; a prepare
    /// that may have is unresolved, never sent again by itself.
    Unanswered { maybe_sent: bool },
    /// An answer came that isn't a release of the shape recorded, or is a
    /// release for another publisher or version than the one asked for.
    Malformed,
}

/// A refusal of a prepare, by its code, with its detail read into typed
/// members. Values the detail echoes (a name, a version, a package) are
/// kept as the service sent them and never feed a request. The refusal's
/// message is service prose and is not kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PrepareRefusal {
    /// `release_invalid`: the member named, or the persona's body, can't be
    /// released as it is.
    Invalid {
        field: String,
    },
    Changes(ChangeProblem),
    /// `release_builtin_base`: the persona builds on a built-in persona,
    /// which can't be released.
    BuiltinBase,
    /// `release_local_skills`: this persona names folders on this computer.
    LocalSkills {
        skills: Vec<String>,
    },
    /// `release_version_exists`: this persona is already released at this
    /// version.
    VersionExists {
        name: String,
        version: String,
    },
    /// `release_in_progress`: another release of this persona is being
    /// prepared.
    InProgress {
        name: String,
    },
    /// `release_io_error`: the folder couldn't be written.
    WriteFailed,
    /// `persona_dependency_missing`: a package the persona needs isn't
    /// installed. `version` is `null` when the service named no version.
    DependencyMissing {
        package: String,
        version: Option<String>,
    },
    /// `private_persona_missing`: no such version on this computer.
    PrivateMissing {
        digest: String,
    },
    /// `request_key_conflict`: the request key was used before with other
    /// details.
    RequestKeyConflict,
    /// `caller_not_admitted`: only the person's own apps may release a
    /// persona.
    CallerNotAdmitted,
    /// A code read above whose detail isn't the shape recorded for it.
    Malformed {
        code: String,
    },
    /// A code not read above, with its detail as sent.
    Other {
        code: String,
        detail: Option<Value>,
    },
}

const UNCHANGED: &str = "release_unchanged";

impl PrepareRefusal {
    fn from_module(refusal: &ErrorBody) -> Self {
        let fields = super::operation_detail(refusal);
        let detail = fields.as_deref();
        let code = refusal.code.as_str();
        let typed = match code {
            "release_invalid" => read::<FieldDetail>(detail)
                .map(|d| Self::Invalid { field: d.field })
                .or_else(|| changes::refusal(detail).map(Self::Changes)),
            "release_builtin_base" => detail.is_none().then_some(Self::BuiltinBase),
            "release_local_skills" => Some(Self::LocalSkills {
                skills: read::<LocalSkillsDetail>(detail).map_or_else(Vec::new, |d| d.skills),
            }),
            "release_version_exists" => {
                read::<ReleaseVersionDetail>(detail).map(|d| Self::VersionExists {
                    name: d.name,
                    version: d.version,
                })
            }
            "release_in_progress" => {
                read::<NameDetail>(detail).map(|d| Self::InProgress { name: d.name })
            }
            "release_io_error" => detail.is_none().then_some(Self::WriteFailed),
            "persona_dependency_missing" => {
                read::<DependencyDetail>(detail).map(|d| Self::DependencyMissing {
                    package: d.package,
                    version: d.version,
                })
            }
            "private_persona_missing" => {
                read::<DigestDetail>(detail).map(|d| Self::PrivateMissing { digest: d.digest })
            }
            "request_key_conflict" => detail.is_none().then_some(Self::RequestKeyConflict),
            "caller_not_admitted" => detail.is_none().then_some(Self::CallerNotAdmitted),
            _ => {
                return Self::Other {
                    code: code.to_owned(),
                    detail: refusal.detail.clone(),
                };
            }
        };
        typed.unwrap_or_else(|| Self::Malformed {
            code: code.to_owned(),
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LocalSkillsDetail {
    skills: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReleaseVersionDetail {
    name: String,
    version: String,
}

/// Prepare sends the digest, not a package name. Only the original slot
/// tells us which private name the person saw beside that digest.
pub fn prepared_for(
    slot: &SlotReference,
    request: &PrepareRelease,
    reply: Result<&[u8], &CallError>,
) -> Result<Prepared, PrepareFailure> {
    if slot.digest != request.digest {
        return Err(PrepareFailure::Malformed);
    }
    let prepared = prepare_reply(request, reply)?;
    if let Prepared::Release(release) = &prepared
        && release.manifest.name.as_str()
            != format!("{}{}", request.name_prefix(), slot.slug.package_name())
    {
        return Err(PrepareFailure::Malformed);
    }
    Ok(prepared)
}

/// Check the reply against the fields that crossed the wire. The app must
/// also check the selected private version through `prepared_for`.
pub fn prepare_reply(
    request: &PrepareRelease,
    reply: Result<&[u8], &CallError>,
) -> Result<Prepared, PrepareFailure> {
    let op = request.op();
    let bytes = match reply {
        Ok(bytes) => bytes,
        Err(CallError::Module(refusal)) => {
            // The code only: a refusal's message and detail can echo what
            // the person wrote.
            crate::log_line!("prefrontal {}: {}", op.name(), refusal.code);
            if refusal.code == UNCHANGED {
                // Nothing changed only when there is no operation detail.
                return match super::operation_detail(refusal) {
                    None => Ok(Prepared::Unchanged),
                    Some(_) => Err(PrepareFailure::Refused(PrepareRefusal::Malformed {
                        code: refusal.code.clone(),
                    })),
                };
            }
            return Err(PrepareFailure::Refused(PrepareRefusal::from_module(
                refusal,
            )));
        }
        Err(error) => {
            return Err(match Failure::from_call(op, error) {
                Failure::Unanswered { maybe_sent } => PrepareFailure::Unanswered { maybe_sent },
                _ => PrepareFailure::Malformed,
            });
        }
    };
    let fields: PreparedFields = success(op, bytes).map_err(|_| PrepareFailure::Malformed)?;
    let mismatch = |what: &str| {
        crate::log_line!("prefrontal {}: {what}", op.name());
        PrepareFailure::Malformed
    };
    let Object(UniqueJson(preview)) = fields.preview;
    let Object(manifest) = Object::<ManifestFields>::deserialize(&preview)
        .map_err(|_| mismatch("unreadable manifest"))?;
    if fields.path.is_empty() {
        return Err(mismatch("no folder"));
    }
    let (prompt, notes_sha256) = match (
        manifest.files.as_slice(),
        &request.changes,
        fields.changelog.as_deref(),
    ) {
        ([prompt], None, None) => (prompt, None),
        ([file, prompt], Some(notes), Some(entries))
            if file.path == NOTES_FILE
                && changes::matches(notes, &manifest.version, entries, file) =>
        {
            (prompt, Some(file.sha256.clone()))
        }
        _ => return Err(mismatch("unexpected files or release notes")),
    };
    if manifest.body.prompt != PROMPT_FILE || prompt.path != PROMPT_FILE {
        return Err(mismatch("a folder of other files"));
    }
    if !manifest.name.as_str().starts_with(&request.name_prefix()) {
        return Err(mismatch("a release for another publisher"));
    }
    if manifest.source != request.source || manifest.license != request.license {
        return Err(mismatch("a release with a different source or license"));
    }
    if request
        .version
        .as_ref()
        .is_some_and(|v| *v != manifest.version)
    {
        return Err(mismatch("a release at another version"));
    }
    Ok(Prepared::Release(Box::new(PreparedRelease {
        path: fields.path,
        changes: request.changes.clone(),
        files: PreparedFiles {
            preparation: request.key.clone(),
            preview: Arc::new(preview),
            prompt_sha256: prompt.sha256.clone(),
            notes_sha256,
        },
        manifest: Manifest {
            body: manifest.body,
            files: manifest.files,
            forked_from: manifest.forked_from,
            license: manifest.license,
            name: manifest.name,
            requires: manifest.requires,
            source: manifest.source,
            summary: manifest.summary,
            title: manifest.title,
            version: manifest.version,
        },
    })))
}
