//! What Prefrontal's private persona calls (`persona.list`, `persona.read`,
//! `persona.save`, `persona.delete`, `persona.preview` and
//! `persona.publish_prepare`) share: the names
//! that identify a kept version, the declarations a persona's body is made
//! of, the exact package versions it requires, the problems a prompt's
//! template can have, and how a refusal is told apart from a reply that
//! can't be read.
//!
//! A private persona is the person's own, kept on one computer, one version
//! per save. Every object read from a reply is decoded from a JSON map only
//! and with every member checked, so a positional array or a repeated member
//! never stands in for one. A declaration this editor can't represent exactly
//! is refused when it is read or made, so no request is ever built that would
//! send it back changed or without a member it had. A body's own further
//! members, such as when an installed persona applies, are kept as they came
//! and go back with it ([`Unshown`]).

use std::{borrow::Cow, collections::BTreeMap, fmt, marker::PhantomData};

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use serde_json::Value;
use subc_client_rs::CallError;
use subc_protocol::ErrorBody;

use super::Op;

pub mod preview;
pub mod private;
pub mod publish;

// --- Decoding objects ---------------------------------------------------

/// An object decoded from a JSON map only.
///
/// Derived structs also accept a positional array, so an array of the right
/// length could stand in for a reply or a row. This wrapper reads only a map
/// and leaves its members to `T`, which still rejects a repeated member. A
/// map whose keys are data rather than field names, such as the package pins
/// in [`Packages`], rejects a repeated key itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Object<T>(pub T);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Object<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Read<T>(PhantomData<T>);

        impl<'de, T: Deserialize<'de>> de::Visitor<'de> for Read<T> {
            type Value = Object<T>;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("an object")
            }

            fn visit_map<M: de::MapAccess<'de>>(self, map: M) -> Result<Self::Value, M::Error> {
                T::deserialize(de::value::MapAccessDeserializer::new(map)).map(Object)
            }
        }

        deserializer.deserialize_map(Read(PhantomData))
    }
}

/// For a member that may be left out but is never `null`: absent reads as
/// `None`, and `null` is refused instead of being taken for absent. Use with
/// `#[serde(default)]`.
pub(crate) fn present<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

/// For a member that must be there but may be `null`: absent is refused
/// instead of being taken for `null`. Use without `#[serde(default)]`.
pub(crate) fn nullable<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer)
}

// --- Names --------------------------------------------------------------

/// What every private persona's name starts with; its slug follows.
pub const LOCAL_PREFIX: &str = "local:persona-";

/// The longest slug the service takes, in bytes.
pub const SLUG_MAX: usize = 114;

/// The person's choice of name for a private persona: 1 to 114 ASCII bytes
/// of lowercase letters and digits, in words joined by single hyphens
/// (`triage`, `release-notes-2`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Slug(String);

impl Slug {
    pub fn parse(slug: &str) -> Option<Self> {
        let valid = (1..=SLUG_MAX).contains(&slug.len())
            && slug.split('-').all(|word| {
                !word.is_empty()
                    && word
                        .bytes()
                        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
            });
        valid.then(|| Self(slug.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The persona's full name, `local:persona-<slug>`.
    pub fn local_name(&self) -> String {
        format!("{LOCAL_PREFIX}{}", self.0)
    }

    /// The unscoped name shown before preparing the release and checked
    /// again when its manifest arrives.
    pub fn package_name(&self) -> String {
        format!("persona-{}", self.0)
    }

    /// The slug of a private persona's full name, if it is one.
    pub fn of_local_name(name: &str) -> Option<Self> {
        Self::parse(name.strip_prefix(LOCAL_PREFIX)?)
    }
}

/// A kept version's content digest: 64 lowercase hexadecimal characters. It
/// is what identifies one version; ids, names and titles are shared by many.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Digest(String);

impl Digest {
    pub fn parse(digest: &str) -> Option<Self> {
        lower_hex(digest, 64).then(|| Self(digest.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Serialize for Digest {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for Digest {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let digest = String::deserialize(deserializer)?;
        Self::parse(&digest).ok_or_else(|| de::Error::custom("not a persona digest"))
    }
}

/// The reference a session slot or an Alfonso uses for one kept version:
/// `local:persona-<slug>@<digest>`. It names the version, not its title or
/// its integer version.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SlotReference {
    pub slug: Slug,
    pub digest: Digest,
}

impl SlotReference {
    pub fn parse(slot: &str) -> Option<Self> {
        let (name, digest) = slot.rsplit_once('@')?;
        Some(Self {
            slug: Slug::of_local_name(name)?,
            digest: Digest::parse(digest)?,
        })
    }
}

impl fmt::Display for SlotReference {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{LOCAL_PREFIX}{}@{}",
            self.slug.as_str(),
            self.digest.as_str()
        )
    }
}

/// A Catalog package's full name, `@<scope>/<name>`: the scope in lowercase
/// letters, digits and hyphens as a publisher's scope is spelled, the name
/// in lowercase letters, digits, `-`, `.` and `_`. A private persona's
/// `local:` name is never one.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PackageName(String);

impl PackageName {
    pub fn parse(name: &str) -> Option<Self> {
        let (scope, rest) = name.strip_prefix('@')?.split_once('/')?;
        let scope_ok = !scope.is_empty()
            && scope
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-');
        let name_ok = !rest.is_empty()
            && rest.bytes().all(|byte| {
                byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"-._".contains(&byte)
            });
        (scope_ok && name_ok).then(|| Self(name.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Serialize for PackageName {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for PackageName {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let name = String::deserialize(deserializer)?;
        Self::parse(&name).ok_or_else(|| de::Error::custom("not a Catalog package name"))
    }
}

/// One exact package version as Catalog installs it, bare (`1.2.0`, or with
/// a pre-release or build part as semantic versioning spells them). A range
/// such as `^1.2.0` or `>=1.0.0` is never one.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ExactVersion(String);

impl ExactVersion {
    pub fn parse(version: &str) -> Option<Self> {
        let (rest, build) = match version.split_once('+') {
            Some((rest, build)) => (rest, Some(build)),
            None => (version, None),
        };
        let (core, pre) = match rest.split_once('-') {
            Some((core, pre)) => (core, Some(pre)),
            None => (rest, None),
        };
        let mut numbers = core.split('.');
        let core_ok = (0..3).all(|_| numbers.next().is_some_and(numeric_identifier))
            && numbers.next().is_none();
        let pre_ok = pre.is_none_or(|pre| {
            pre.split('.').all(|part| {
                alphanumeric_identifier(part)
                    && (!part.bytes().all(|byte| byte.is_ascii_digit()) || numeric_identifier(part))
            })
        });
        let build_ok = build.is_none_or(|build| build.split('.').all(alphanumeric_identifier));
        (core_ok && pre_ok && build_ok).then(|| Self(version.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn numeric_identifier(part: &str) -> bool {
    !part.is_empty()
        && part.bytes().all(|byte| byte.is_ascii_digit())
        && (part == "0" || !part.starts_with('0'))
}

fn alphanumeric_identifier(part: &str) -> bool {
    !part.is_empty()
        && part
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

impl Serialize for ExactVersion {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for ExactVersion {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let version = String::deserialize(deserializer)?;
        Self::parse(&version).ok_or_else(|| de::Error::custom("not an exact package version"))
    }
}

fn lower_hex(text: &str, length: usize) -> bool {
    text.len() == length
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// A list row's or a version's `{package, version}`. For a private persona
/// the package is its `local:persona-<slug>` name and the version its
/// digest; the reader of each reply checks they agree with the rest of it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(from = "Object<SelectorFields>")]
pub struct Selector {
    pub package: String,
    pub version: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SelectorFields {
    package: String,
    version: String,
}

impl From<Object<SelectorFields>> for Selector {
    fn from(Object(fields): Object<SelectorFields>) -> Self {
        Self {
            package: fields.package,
            version: fields.version,
        }
    }
}

// --- Declarations ---------------------------------------------------------

/// How much a persona needs a capability, skill or flow it declares.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Need {
    Mandatory,
    Recommended,
    Optional,
}

/// How a capability the persona recommends or offers reaches it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Delivery {
    Direct,
    Pinned,
    Search,
}

/// How a skill the persona recommends or offers reaches it. A skill is never
/// delivered directly.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SkillDelivery {
    Pinned,
    Search,
}

/// A capability's or a skill's need with its delivery. A mandatory one
/// names no delivery; a recommended or optional one must name one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Want<D> {
    Mandatory,
    Recommended(D),
    Optional(D),
}

impl<D: Copy> Want<D> {
    fn from_parts(need: Need, delivery: Option<D>) -> Result<Self, String> {
        match (need, delivery) {
            (Need::Mandatory, None) => Ok(Self::Mandatory),
            (Need::Recommended, Some(delivery)) => Ok(Self::Recommended(delivery)),
            (Need::Optional, Some(delivery)) => Ok(Self::Optional(delivery)),
            (Need::Mandatory, Some(_)) => Err("a mandatory entry names no delivery".into()),
            (_, None) => Err("a recommended or optional entry names its delivery".into()),
        }
    }

    pub fn need(&self) -> Need {
        match self {
            Self::Mandatory => Need::Mandatory,
            Self::Recommended(_) => Need::Recommended,
            Self::Optional(_) => Need::Optional,
        }
    }

    /// The delivery as the entry names it: none for a mandatory one.
    pub fn delivery(&self) -> Option<D> {
        match self {
            Self::Mandatory => None,
            Self::Recommended(delivery) | Self::Optional(delivery) => Some(*delivery),
        }
    }
}

/// A capability the persona declares, such as `prefrontal:work/v1`.
/// Declaring one grants no access and installs nothing.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(try_from = "Object<CapabilityFields>", into = "CapabilityFields")]
pub struct Capability {
    capability: String,
    want: Want<Delivery>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct CapabilityFields {
    capability: String,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    delivery: Option<Delivery>,
    need: Need,
}

impl Capability {
    pub fn new(capability: &str, want: Want<Delivery>) -> Result<Self, String> {
        if capability.is_empty() {
            return Err("a capability has a name".into());
        }
        Ok(Self {
            capability: capability.to_owned(),
            want,
        })
    }

    pub fn capability(&self) -> &str {
        &self.capability
    }

    pub fn want(&self) -> Want<Delivery> {
        self.want
    }

    /// The delivery to show: a mandatory capability is delivered directly.
    pub fn shown_delivery(&self) -> Delivery {
        self.want.delivery().unwrap_or(Delivery::Direct)
    }
}

impl TryFrom<Object<CapabilityFields>> for Capability {
    type Error = String;

    fn try_from(Object(fields): Object<CapabilityFields>) -> Result<Self, String> {
        Self::new(
            &fields.capability,
            Want::from_parts(fields.need, fields.delivery)?,
        )
    }
}

impl From<Capability> for CapabilityFields {
    fn from(entry: Capability) -> Self {
        Self {
            capability: entry.capability,
            delivery: entry.want.delivery(),
            need: entry.want.need(),
        }
    }
}

/// A skill the persona declares: a Catalog package, a GitHub skill at one
/// commit, or a folder on this computer. Declaring one installs nothing.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(try_from = "Object<SkillFields>", into = "SkillFields")]
pub struct Skill {
    source: SkillSource,
    want: Want<SkillDelivery>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SkillSource {
    Package(PackageName),
    Github(GithubSkill),
    Folder(FolderSkill),
}

/// The bare name of a skill folder, not a package, repository or path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderSkill(String);

impl FolderSkill {
    pub fn parse(name: &str) -> Option<Self> {
        (!name.is_empty()
            && !matches!(name, "." | "..")
            && name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-._".contains(&byte)))
        .then(|| Self(name.to_owned()))
    }
}

/// A skill named `github:<owner>/<repo>#<skill>`, held with the commit it was
/// taken at and the digest of its content. Both pins are kept exactly as
/// they were read or given: this editor never makes one up or looks one up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GithubSkill {
    reference: String,
    commit: String,
    content_sha256: String,
}

/// What every GitHub skill's name starts with.
const GITHUB_PREFIX: &str = "github:";

impl GithubSkill {
    pub fn new(reference: &str, commit: &str, content_sha256: &str) -> Result<Self, String> {
        if !github_reference(reference) {
            return Err("not a GitHub skill reference".into());
        }
        if !lower_hex(commit, 40) {
            return Err("a GitHub skill’s commit is 40 lowercase hexadecimal characters".into());
        }
        if !lower_hex(content_sha256, 64) {
            return Err(
                "a GitHub skill’s content digest is 64 lowercase hexadecimal characters".into(),
            );
        }
        Ok(Self {
            reference: reference.to_owned(),
            commit: commit.to_owned(),
            content_sha256: content_sha256.to_owned(),
        })
    }

    /// The full name, `github:<owner>/<repo>#<skill>`.
    pub fn reference(&self) -> &str {
        &self.reference
    }

    pub fn commit(&self) -> &str {
        &self.commit
    }

    pub fn content_sha256(&self) -> &str {
        &self.content_sha256
    }
}

/// The repository and the skill a GitHub skill's full name spells, such as
/// `cortexkit/skills` and `board-usage`; None for any other name.
pub fn github_skill(reference: &str) -> Option<(&str, &str)> {
    github_reference(reference)
        .then(|| reference.strip_prefix(GITHUB_PREFIX)?.split_once('#'))
        .flatten()
}

/// Whether a name spells a GitHub skill in full and in lowercase. The owner
/// is 1 to 39 letters, digits or hyphens, starting and ending with a letter
/// or digit, with no two hyphens together; the repository 1 to 100 letters,
/// digits, `.`, `_` or `-`, and neither `.` nor `..`; the skill 1 to 64
/// letters, digits or hyphens, starting and ending with a letter or digit.
fn github_reference(reference: &str) -> bool {
    let Some(rest) = reference.strip_prefix(GITHUB_PREFIX) else {
        return false;
    };
    let Some((owner, rest)) = rest.split_once('/') else {
        return false;
    };
    let Some((repository, skill)) = rest.split_once('#') else {
        return false;
    };
    let word = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
    let ends = |part: &str| {
        part.bytes().next().is_some_and(word) && part.bytes().next_back().is_some_and(word)
    };
    let owner_ok = (1..=39).contains(&owner.len())
        && owner.bytes().all(|byte| word(byte) || byte == b'-')
        && ends(owner)
        && !owner.contains("--");
    let repository_ok = (1..=100).contains(&repository.len())
        && repository
            .bytes()
            .all(|byte| word(byte) || b"._-".contains(&byte))
        && repository != "."
        && repository != "..";
    let skill_ok = (1..=64).contains(&skill.len())
        && skill.bytes().all(|byte| word(byte) || byte == b'-')
        && ends(skill);
    owner_ok && repository_ok && skill_ok
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct SkillFields {
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    commit: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    content_sha256: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    delivery: Option<SkillDelivery>,
    need: Need,
    skill: String,
}

impl Skill {
    pub fn new(source: SkillSource, want: Want<SkillDelivery>) -> Self {
        Self { source, want }
    }

    pub fn source(&self) -> &SkillSource {
        &self.source
    }

    pub fn want(&self) -> Want<SkillDelivery> {
        self.want
    }

    /// The skill's full name as the persona declares it.
    pub fn name(&self) -> &str {
        match &self.source {
            SkillSource::Package(package) => package.as_str(),
            SkillSource::Github(github) => github.reference(),
            SkillSource::Folder(folder) => &folder.0,
        }
    }

    /// The delivery to show: a mandatory skill is pinned.
    pub fn shown_delivery(&self) -> SkillDelivery {
        self.want.delivery().unwrap_or(SkillDelivery::Pinned)
    }
}

impl TryFrom<Object<SkillFields>> for Skill {
    type Error = String;

    fn try_from(Object(fields): Object<SkillFields>) -> Result<Self, String> {
        let want = Want::from_parts(fields.need, fields.delivery)?;
        // Any spelling of the GitHub prefix is read as one, so a misspelt
        // GitHub skill is refused rather than taken for a package.
        let github = fields
            .skill
            .get(..GITHUB_PREFIX.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(GITHUB_PREFIX));
        let source = match (github, fields.commit, fields.content_sha256) {
            (true, Some(commit), Some(content_sha256)) => {
                SkillSource::Github(GithubSkill::new(&fields.skill, &commit, &content_sha256)?)
            }
            (true, _, _) => {
                return Err("a GitHub skill names both its commit and its content digest".into());
            }
            (false, None, None) => PackageName::parse(&fields.skill)
                .map(SkillSource::Package)
                .or_else(|| FolderSkill::parse(&fields.skill).map(SkillSource::Folder))
                .ok_or("not a Catalog package or skill folder name")?,
            (false, _, _) => {
                return Err("only a GitHub skill names a commit or a content digest".into());
            }
        };
        Ok(Self { source, want })
    }
}

impl From<Skill> for SkillFields {
    fn from(entry: Skill) -> Self {
        let delivery = entry.want.delivery();
        let need = entry.want.need();
        match entry.source {
            SkillSource::Package(package) => Self {
                commit: None,
                content_sha256: None,
                delivery,
                need,
                skill: package.0,
            },
            SkillSource::Github(github) => Self {
                commit: Some(github.commit),
                content_sha256: Some(github.content_sha256),
                delivery,
                need,
                skill: github.reference,
            },
            SkillSource::Folder(folder) => Self {
                commit: None,
                content_sha256: None,
                delivery,
                need,
                skill: folder.0,
            },
        }
    }
}

/// A Catalog flow the persona declares. A flow names no delivery, whatever
/// its need. Declaring one grants no access and installs nothing.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(from = "Object<FlowFields>", into = "FlowFields")]
pub struct Flow {
    pub flow: PackageName,
    pub need: Need,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct FlowFields {
    flow: PackageName,
    need: Need,
}

impl From<Object<FlowFields>> for Flow {
    fn from(Object(fields): Object<FlowFields>) -> Self {
        Self {
            flow: fields.flow,
            need: fields.need,
        }
    }
}

impl From<Flow> for FlowFields {
    fn from(entry: Flow) -> Self {
        Self {
            flow: entry.flow,
            need: entry.need,
        }
    }
}

/// What a persona builds on: the built-in `base` persona, or a Catalog
/// persona by its exact package name. The version it builds on is pinned in
/// `requires.packages`, never here. A private persona is never a base.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Base {
    Builtin,
    Catalog(PackageName),
}

/// The built-in base's name.
const BUILTIN_BASE: &str = "base";

impl Base {
    pub fn parse(base: &str) -> Option<Self> {
        if base == BUILTIN_BASE {
            return Some(Self::Builtin);
        }
        PackageName::parse(base).map(Self::Catalog)
    }

    pub fn as_str(&self) -> &str {
        match self {
            Self::Builtin => BUILTIN_BASE,
            Self::Catalog(package) => package.as_str(),
        }
    }
}

impl Serialize for Base {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for Base {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let base = String::deserialize(deserializer)?;
        Self::parse(&base).ok_or_else(|| de::Error::custom("not a persona base"))
    }
}

/// One option a persona declares: the choices it offers in order, and the
/// one taken when nothing is chosen.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(from = "Object<OptionFields>", into = "OptionFields")]
pub struct OptionDef {
    pub default: String,
    pub id: String,
    pub title: String,
    pub values: Vec<Choice>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct OptionFields {
    default: String,
    id: String,
    title: String,
    values: Vec<Choice>,
}

impl From<Object<OptionFields>> for OptionDef {
    fn from(Object(fields): Object<OptionFields>) -> Self {
        Self {
            default: fields.default,
            id: fields.id,
            title: fields.title,
            values: fields.values,
        }
    }
}

impl From<OptionDef> for OptionFields {
    fn from(option: OptionDef) -> Self {
        Self {
            default: option.default,
            id: option.id,
            title: option.title,
            values: option.values,
        }
    }
}

/// One choice of an option. `message_tool`, when there, names the tool the
/// persona replies with while this choice holds; it is the service's to set
/// and is kept exactly as read.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(from = "Object<ChoiceFields>", into = "ChoiceFields")]
pub struct Choice {
    pub id: String,
    pub message_tool: Option<String>,
    pub title: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ChoiceFields {
    id: String,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    message_tool: Option<String>,
    title: String,
}

impl From<Object<ChoiceFields>> for Choice {
    fn from(Object(fields): Object<ChoiceFields>) -> Self {
        Self {
            id: fields.id,
            message_tool: fields.message_tool,
            title: fields.title,
        }
    }
}

impl From<Choice> for ChoiceFields {
    fn from(choice: Choice) -> Self {
        Self {
            id: choice.id,
            message_tool: choice.message_tool,
            title: choice.title,
        }
    }
}

/// A kept persona's manifest body, as `persona.read` gives it and an edit
/// sends it back. `prompt` is the name of the file the prompt is kept in
/// (`prompt.md`); the prompt's text travels beside the body.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(from = "Object<BodyFields>", into = "BodyFields")]
pub struct Body {
    pub capabilities: Vec<Capability>,
    pub extends: Option<Base>,
    pub flows: Vec<Flow>,
    pub options: Vec<OptionDef>,
    pub prompt: String,
    pub skills: Vec<Skill>,
    pub unshown: Unshown,
}

/// What a body holds that the editor doesn't show: an installed persona's
/// `activation`, `implements` and `routing`, and whatever a newer service
/// adds. An edit and a copy send it back exactly as it was read. A persona
/// written from nothing has none.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Unshown {
    members: Members,
    /// The body came without `options`, which isn't the same request as an
    /// empty list. It goes back without them while there are none.
    no_options: bool,
}

/// A body's further members by name, none given twice.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
struct Members(serde_json::Map<String, Value>);

impl<'de> Deserialize<'de> for Members {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Read;

        impl<'de> de::Visitor<'de> for Read {
            type Value = Members;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("members by name")
            }

            fn visit_map<M: de::MapAccess<'de>>(self, mut map: M) -> Result<Members, M::Error> {
                let mut members = serde_json::Map::new();
                while let Some(name) = map.next_key::<String>()? {
                    let value = map.next_value::<Value>()?;
                    if members.insert(name, value).is_some() {
                        return Err(de::Error::custom("a member is given twice"));
                    }
                }
                Ok(Members(members))
            }
        }

        deserializer.deserialize_map(Read)
    }
}

#[derive(Deserialize, Serialize)]
struct BodyFields {
    capabilities: Vec<Capability>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    extends: Option<Base>,
    flows: Vec<Flow>,
    /// Left out by most installed personas, which have none.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    options: Option<Vec<OptionDef>>,
    prompt: String,
    skills: Vec<Skill>,
    #[serde(flatten)]
    members: Members,
}

impl From<Object<BodyFields>> for Body {
    fn from(Object(fields): Object<BodyFields>) -> Self {
        Self {
            capabilities: fields.capabilities,
            extends: fields.extends,
            flows: fields.flows,
            unshown: Unshown {
                members: fields.members,
                no_options: fields.options.is_none(),
            },
            options: fields.options.unwrap_or_default(),
            prompt: fields.prompt,
            skills: fields.skills,
        }
    }
}

impl From<Body> for BodyFields {
    fn from(body: Body) -> Self {
        Self {
            capabilities: body.capabilities,
            extends: body.extends,
            flows: body.flows,
            options: (!(body.unshown.no_options && body.options.is_empty()))
                .then_some(body.options),
            prompt: body.prompt,
            skills: body.skills,
            members: body.unshown.members,
        }
    }
}

// --- Dependencies -------------------------------------------------------

/// The exact package versions a kept persona requires: `{"packages": {..}}`.
/// An edit sends it with every pin a bare exact version; when no pin is
/// left it sends `{"packages": {}}`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(from = "Object<RequiresFields>", into = "RequiresFields")]
pub struct Requires {
    pub packages: Packages,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct RequiresFields {
    packages: Packages,
}

impl From<Object<RequiresFields>> for Requires {
    fn from(Object(fields): Object<RequiresFields>) -> Self {
        Self {
            packages: fields.packages,
        }
    }
}

impl From<Requires> for RequiresFields {
    fn from(requires: Requires) -> Self {
        Self {
            packages: requires.packages,
        }
    }
}

/// Package pins by name, one exact version each. Its keys are data, so a
/// name given twice is refused here rather than one pin silently replacing
/// the other: a persona read with two versions of one package can't be
/// decoded, so it is neither edited nor sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Packages(pub BTreeMap<PackageName, ExactVersion>);

impl Serialize for Packages {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Packages {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Read;

        impl<'de> de::Visitor<'de> for Read {
            type Value = Packages;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("package pins by name")
            }

            fn visit_map<M: de::MapAccess<'de>>(self, mut map: M) -> Result<Packages, M::Error> {
                let mut pins = BTreeMap::new();
                while let Some(name) = map.next_key::<PackageName>()? {
                    let version = map.next_value::<ExactVersion>()?;
                    if pins.insert(name, version).is_some() {
                        return Err(de::Error::custom("a package is pinned twice"));
                    }
                }
                Ok(Packages(pins))
            }
        }

        deserializer.deserialize_map(Read)
    }
}

// --- Template diagnostics -------------------------------------------------

/// One problem the service found in a prompt's template, as both a
/// `persona_template_invalid` refusal and a preview report it. `line` and
/// `column` are `null` when the problem has no place in the prompt (one
/// found while rendering, say); they are never left out.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(from = "Object<DiagnosticFields>")]
pub struct Diagnostic {
    pub code: String,
    pub column: Option<u32>,
    pub kind: String,
    pub line: Option<u32>,
    pub message: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DiagnosticFields {
    code: String,
    #[serde(deserialize_with = "nullable")]
    column: Option<u32>,
    kind: String,
    #[serde(deserialize_with = "nullable")]
    line: Option<u32>,
    message: String,
}

impl From<Object<DiagnosticFields>> for Diagnostic {
    fn from(Object(fields): Object<DiagnosticFields>) -> Self {
        Self {
            code: fields.code,
            column: fields.column,
            kind: fields.kind,
            line: fields.line,
            message: fields.message,
        }
    }
}

// --- Replies and refusals -------------------------------------------------

/// Why a private persona call gave no usable answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The service answered with a refusal.
    Refused(Refusal),
    /// No answer came. `maybe_sent` is [`super::maybe_sent`]'s word on
    /// whether the request may have reached the service; a write that may
    /// have is unresolved, never sent again by itself.
    Unanswered { maybe_sent: bool },
    /// An answer came that isn't a success of the expected shape. For a
    /// write it proves nothing either way, so the write stays unresolved.
    Malformed,
}

impl Failure {
    pub fn from_call(op: Op, error: &CallError) -> Self {
        if let CallError::Module(refusal) = error {
            // The code only: a refusal's message and detail can echo what
            // the person wrote.
            crate::log_line!("prefrontal {}: {}", op.name(), refusal.code);
            return Self::Refused(Refusal::from_module(refusal));
        }
        crate::log_line!("prefrontal {}: no reply", op.name());
        Self::Unanswered {
            maybe_sent: super::maybe_sent(error),
        }
    }
}

/// The reply inside a success body, read only when the body is a JSON object
/// whose `result` is an object and which carries no `code` or `error`
/// beside it: a sequence, a bare reply or a success mixed with a refusal is
/// malformed. [`super::decode`] reads the result itself; on its own it would
/// take a positional array for the body and pass over a `code` beside the
/// result.
pub fn success<T: de::DeserializeOwned>(op: Op, bytes: &[u8]) -> Result<T, Failure> {
    let read = serde_json::from_slice::<Envelope>(bytes)
        .and_then(|Envelope| super::decode::<Object<T>>(bytes));
    match read {
        Ok(Object(result)) => Ok(result),
        Err(_) => {
            // Not the error's text: it can quote the reply, and the reply
            // can hold the prompt.
            crate::log_line!("prefrontal {}: unreadable reply", op.name());
            Err(Failure::Malformed)
        }
    }
}

/// The shape a success body must have, checked before its result is read.
struct Envelope;

impl<'de> Deserialize<'de> for Envelope {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Read;

        impl<'de> de::Visitor<'de> for Read {
            type Value = Envelope;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a success body")
            }

            fn visit_map<M: de::MapAccess<'de>>(self, mut map: M) -> Result<Envelope, M::Error> {
                let mut result = false;
                while let Some(key) = map.next_key::<String>()? {
                    match key.as_str() {
                        "result" if result => return Err(de::Error::duplicate_field("result")),
                        "result" => {
                            map.next_value::<Object<de::IgnoredAny>>()?;
                            result = true;
                        }
                        "code" | "error" => {
                            return Err(de::Error::custom("a refusal beside a result"));
                        }
                        _ => {
                            map.next_value::<de::IgnoredAny>()?;
                        }
                    }
                }
                if !result {
                    return Err(de::Error::missing_field("result"));
                }
                Ok(Envelope)
            }
        }

        deserializer.deserialize_map(Read)
    }
}

/// A refusal from the private persona calls, by its code, with its detail
/// read into typed members. Values the detail echoes (a digest, a package, a
/// name) are kept as the service sent them, checked for nothing, and never
/// feed a request or a choice. The refusal's message is service prose and is
/// not kept: nothing is decided from it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// `invalid_params` naming the field it refused.
    InvalidField { field: String },
    /// `invalid_params` with only prose, which names no field. The prose is
    /// kept to show, never read for a decision.
    InvalidUnclassified { message: String },
    /// `persona_name_taken`: another private persona has this name.
    NameTaken { name: String },
    /// `persona_edit_stale`: the version edited isn't the latest; the latest
    /// is the one named. Not the same as a request key used for other details.
    EditStale {
        digest: String,
        latest_digest: String,
        latest_version: u64,
    },
    /// `persona_dependency_missing`: a package the persona needs isn't
    /// installed. `version` is `null` when the service named no version.
    DependencyMissing {
        package: String,
        version: Option<String>,
    },
    /// `persona_base_unsupported`: a private persona can't build on this one.
    BaseUnsupported { package: String },
    /// `persona_chain_too_deep`: the persona builds on too many layers.
    ChainTooDeep { depth: u64 },
    /// `private_persona_missing`: no such version on this computer. The
    /// digest is whatever the service echoed, not necessarily a digest.
    PrivateMissing { digest: String },
    /// `persona_in_use`: Alfonsos and quick-session slots, by their zero-based
    /// index, still use the version.
    InUse {
        agents: Vec<String>,
        slots: Vec<usize>,
    },
    /// `persona_in_move`: Alfonsos using the persona are moving between
    /// computers.
    InMove { agents: Vec<String> },
    /// `persona_slot_ineligible`: quick-session slots, by their zero-based
    /// index, that the edited version would no longer fit.
    SlotIneligible { slots: Vec<usize> },
    /// `persona_version_exists`: the version saved is already kept, under
    /// this digest and integer version.
    VersionExists { digest: String, version: u64 },
    /// `persona_option_changed`: an option conflicts with the base's option
    /// of the same id.
    OptionChanged { option: String },
    /// `persona_template_invalid`: the prompt's template has these problems.
    TemplateInvalid { errors: Vec<Diagnostic> },
    /// `persona_message_tool_option`: a private persona can't change the
    /// option that picks its message tool.
    MessageToolOption,
    /// `request_key_conflict`: the request key was used before with
    /// different details.
    RequestKeyConflict,
    /// `caller_not_admitted`: only the person's own apps may make or change
    /// personas.
    CallerNotAdmitted,
    /// `agent_not_head`: the Alfonso named for a preview isn't a head,
    /// so it has no persona of its own.
    AgentNotHead,
    /// A code read above whose detail isn't the shape recorded for it: it
    /// is not taken for that refusal.
    Malformed { code: String },
    /// A code not read above (`store_busy` and `store_error` among them),
    /// with its detail as sent: absent stays absent.
    Other { code: String, detail: Option<Value> },
}

/// A list of causes explains a refusal; it is not part of the operation’s
/// result. Keep checking every other field, including the distinction between
/// an absent detail and an explicitly empty object.
fn operation_detail(refusal: &ErrorBody) -> Option<Cow<'_, Value>> {
    let value = refusal.detail.as_ref()?;
    let Some(fields) = value
        .as_object()
        .filter(|fields| fields.contains_key("causes"))
    else {
        return Some(Cow::Borrowed(value));
    };
    if fields.len() == 1 {
        return None;
    }
    let kept = fields
        .iter()
        .filter(|(key, _)| *key != "causes")
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    Some(Cow::Owned(Value::Object(kept)))
}

impl Refusal {
    pub fn from_module(refusal: &ErrorBody) -> Self {
        let fields = operation_detail(refusal);
        let detail = fields.as_deref();
        let code = refusal.code.as_str();
        let typed = match code {
            "invalid_params" => invalid_params(detail),
            "persona_name_taken" => {
                read::<NameDetail>(detail).map(|d| Self::NameTaken { name: d.name })
            }
            "persona_edit_stale" => read::<StaleDetail>(detail).map(|d| Self::EditStale {
                digest: d.digest,
                latest_digest: d.latest_digest,
                latest_version: d.latest_version,
            }),
            "persona_dependency_missing" => {
                read::<DependencyDetail>(detail).map(|d| Self::DependencyMissing {
                    package: d.package,
                    version: d.version,
                })
            }
            "persona_base_unsupported" => {
                read::<PackageDetail>(detail).map(|d| Self::BaseUnsupported { package: d.package })
            }
            "persona_chain_too_deep" => {
                read::<DepthDetail>(detail).map(|d| Self::ChainTooDeep { depth: d.depth })
            }
            "private_persona_missing" => {
                read::<DigestDetail>(detail).map(|d| Self::PrivateMissing { digest: d.digest })
            }
            "persona_in_use" => read::<InUseDetail>(detail).map(|d| Self::InUse {
                agents: d.agents,
                slots: d.slots,
            }),
            "persona_in_move" => {
                read::<AgentsDetail>(detail).map(|d| Self::InMove { agents: d.agents })
            }
            "persona_slot_ineligible" => {
                read::<SlotsDetail>(detail).map(|d| Self::SlotIneligible { slots: d.slots })
            }
            "persona_version_exists" => {
                read::<VersionDetail>(detail).map(|d| Self::VersionExists {
                    digest: d.digest,
                    version: d.version,
                })
            }
            "persona_option_changed" => {
                read::<OptionDetail>(detail).map(|d| Self::OptionChanged { option: d.option })
            }
            "persona_template_invalid" => read::<ErrorsDetail>(detail)
                .filter(|d| !d.errors.is_empty())
                .map(|d| Self::TemplateInvalid { errors: d.errors }),
            "persona_message_tool_option" => detail.is_none().then_some(Self::MessageToolOption),
            "request_key_conflict" => detail.is_none().then_some(Self::RequestKeyConflict),
            "caller_not_admitted" => detail.is_none().then_some(Self::CallerNotAdmitted),
            "agent_not_head" => detail.is_none().then_some(Self::AgentNotHead),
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

/// `invalid_params` names a field, or gives only prose; any other detail,
/// or none, isn't one of the two.
fn invalid_params(detail: Option<&Value>) -> Option<Refusal> {
    read::<FieldDetail>(detail)
        .map(|d| Refusal::InvalidField { field: d.field })
        .or_else(|| {
            read::<MessageDetail>(detail)
                .map(|d| Refusal::InvalidUnclassified { message: d.message })
        })
}

/// A refusal's detail as `T`, from a JSON object only. The detail arrives
/// already decoded, so a member the service repeated can't be seen here.
fn read<T: de::DeserializeOwned>(detail: Option<&Value>) -> Option<T> {
    Object::<T>::deserialize(detail?)
        .ok()
        .map(|Object(detail)| detail)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FieldDetail {
    field: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MessageDetail {
    message: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NameDetail {
    name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StaleDetail {
    digest: String,
    latest_digest: String,
    latest_version: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DependencyDetail {
    package: String,
    #[serde(deserialize_with = "nullable")]
    version: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PackageDetail {
    package: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DepthDetail {
    depth: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DigestDetail {
    digest: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InUseDetail {
    agents: Vec<String>,
    slots: Vec<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AgentsDetail {
    agents: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SlotsDetail {
    slots: Vec<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VersionDetail {
    digest: String,
    version: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OptionDetail {
    option: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ErrorsDetail {
    errors: Vec<Diagnostic>,
}

#[cfg(test)]
mod tests;
