//! The replies of the private persona calls: the list of kept versions, one
//! kept version read for editing, and the answer to a save or a delete.
//!
//! Each reply is read from its body only after the body is a success of the
//! expected shape ([`success`]), and then checked against what was asked:
//! a list row must name one version consistently in every member that
//! names it, a read must be of the digest requested, and a save's receipt
//! must be the identity the write could have made. A reply that fails a
//! check proves nothing. A list keeps the rows that pass and stops
//! authorizing changes; a read or a write reply that fails is malformed,
//! and a write with a malformed reply stays unresolved.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Deserializer, de};
use serde_json::{Map, Number, Value, json};
use subc_client_rs::CallError;

use super::super::super::Op;
use super::super::{
    Base, Body, Digest, ExactVersion, Failure, Object, PackageName, Requires, Selector,
    SlotReference, Slug, nullable, present, success,
};
use super::used_by::line_of;
use super::{Content, LoadedBase, SaveForAgent, UsedBy, Write};

// --- Requests that change nothing -----------------------------------------

/// The parameters of `persona.list`, which takes none.
pub fn list_params() -> Value {
    json!({})
}

/// The parameters of `persona.read` for the kept version `digest`.
pub fn read_params(digest: &Digest) -> Value {
    json!({"digest": digest.as_str()})
}

/// The parameters of `persona.read` for the installed Catalog persona
/// `name` at exactly `version`.
pub fn read_original_params(name: &PackageName, version: &ExactVersion) -> Value {
    json!({"name": name.as_str(), "version": version.as_str()})
}

/// A receipt lookup must use the exact operation, parameters and key sent
/// by the original write, not values rebuilt from the current draft.
pub fn request_status_params(write: &Write) -> Value {
    json!({"operation": write.op().name(), "params": write.params()})
}

// --- The list ---------------------------------------------------------------

/// The kept private versions as one `persona.list` reply gave them.
///
/// A row whose members don't agree on the version it names is left out,
/// and the list is then incomplete: it still shows what it could read, but
/// no change may be made on its word. A list that couldn't be read at all
/// is a [`Failure`], never an empty list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonaList {
    rows: Vec<ListRow>,
    complete: bool,
}

impl PersonaList {
    /// The rows that could be read, in the order the service gave them.
    /// Versions of one persona stay apart; none stands in for another.
    pub fn rows(&self) -> &[ListRow] {
        &self.rows
    }

    /// Whether every row the service sent could be read.
    pub fn is_complete(&self) -> bool {
        self.complete
    }

    /// The row of exactly `slot`, when this list can authorize a change
    /// from it: the list is complete and the row selectable. Another
    /// version of the same persona is never returned in its place.
    pub fn selectable(&self, slot: &SlotReference) -> Option<&ListRow> {
        if !self.complete {
            return None;
        }
        self.rows
            .iter()
            .find(|row| row.slot == *slot && row.is_selectable())
    }

    /// The latest version of the persona `row` is of, when the service made
    /// every version after `row` by itself. None when `row` is the latest, or
    /// when a person saved a later one. A number missing in between counts as
    /// a person's: that version was deleted, and nothing says who made it.
    pub fn renewed_since(&self, row: &ListRow) -> Option<&ListRow> {
        let lineage = row.lineage()?;
        let mut later: Vec<&ListRow> = self
            .rows
            .iter()
            .filter(|other| other.slot.slug == row.slot.slug && other.version > row.version)
            .collect();
        later.sort_by_key(|other| other.version);
        let mut before = row.version;
        let unbroken = later.iter().all(|other| {
            let next = other.version - before == 1;
            before = other.version;
            next && other.renewed && other.lineage() == Some(lineage)
        });
        let latest = later.pop().filter(|latest| latest.latest)?;
        (self.complete && unbroken).then_some(latest)
    }
}

/// One kept version in the list. Its identity is its slot reference, which
/// holds its digest; its title and integer version are shared by others.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListRow {
    slot: SlotReference,
    lineage: Option<String>,
    version: u64,
    latest: bool,
    /// The service's word on whether the version may be chosen.
    selectable: bool,
    /// Whether another row of the same list contradicts this one: the same
    /// digest twice, two digests at one name and version, or two latest
    /// versions of one name. Which of them is right can't be told, so
    /// neither may be chosen.
    conflicted: bool,
    title: String,
    description: String,
    /// Who uses the persona, or `None` when the service didn't say.
    used_by: Option<UsedBy>,
    /// The base the version builds on: `Some(None)` for none, `None` when
    /// the row didn't say. Shown only, never sent.
    extends: Option<Option<Base>>,
    /// The Catalog release the version was copied from: `Some(None)` for
    /// none, `None` when the row didn't say. Shown only, never sent.
    forked_from: Option<Option<ForkedFrom>>,
    renewed: bool,
    update: Option<BaseUpdate>,
}

/// An update of the persona a private one builds on, which waits until the
/// person edits that private persona. The service takes over every other
/// update by itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BaseUpdate {
    /// The Catalog persona it is an update of.
    pub package: PackageName,
    /// The version the private persona is on.
    pub from: ExactVersion,
    /// The version installed now, which an edit can take.
    pub to: ExactVersion,
    pub reason: WaitsBecause,
}

/// Why an update of a base waits for the person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WaitsBecause {
    MajorVersion,
    /// Saving the persona unchanged on the new version is refused with this
    /// code, or the service gives a reason this app doesn't know. Never shown.
    Other(String),
}

/// The exact Catalog release a private persona was copied from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForkedFrom {
    pub name: PackageName,
    pub version: ExactVersion,
}

impl ListRow {
    pub fn slot(&self) -> &SlotReference {
        &self.slot
    }

    /// The service's integer version of this kept version.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// Opaque identity shared by versions. A name can be taken again once
    /// its last version is deleted. Contradictory rows prove no succession.
    pub fn lineage(&self) -> Option<&str> {
        self.lineage
            .as_deref()
            .filter(|id| !self.conflicted && !id.trim().is_empty())
    }

    /// Whether the service lists this as the persona's latest version.
    pub fn is_latest(&self) -> bool {
        self.latest
    }

    /// Whether the version may be chosen: the service says so and no other
    /// row of the list contradicts it.
    pub fn is_selectable(&self) -> bool {
        self.selectable && !self.conflicted
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn description(&self) -> &str {
        &self.description
    }

    /// Who uses the persona, any of its versions, or `None` when the
    /// service didn't say. `None` is unknown, never "nobody".
    pub fn used_by(&self) -> Option<&UsedBy> {
        self.used_by.as_ref()
    }

    /// The words the persona card shows under USED BY for this row, as
    /// [`UsedBy::line`] makes them, or `None` when the service didn't say
    /// who uses the persona.
    pub fn used_by_line(&self) -> Option<String> {
        line_of(self.used_by.as_ref(), self.version)
    }

    /// What the version builds on, when the row said: no base, or one.
    pub fn extends(&self) -> Option<Option<&Base>> {
        self.extends.as_ref().map(Option::as_ref)
    }

    /// The Catalog release the version was copied from, when the row said:
    /// none, or one.
    pub fn forked_from(&self) -> Option<Option<&ForkedFrom>> {
        self.forked_from.as_ref().map(Option::as_ref)
    }

    /// Whether the service made this version by itself, for an update of
    /// what the persona builds on.
    pub fn is_renewed(&self) -> bool {
        self.renewed
    }

    /// The update of its base the row says waits for an edit, on whichever
    /// version the row is of.
    pub fn update(&self) -> Option<&BaseUpdate> {
        self.update.as_ref()
    }
}

/// The list in a `persona.list` reply. Members the service adds besides
/// `personas` are not read.
#[derive(Deserialize)]
struct ListFields {
    personas: Vec<Entry>,
}

/// The members of a list row this editor reads. The row's other members
/// (such as its times) are not read, so a member the service adds
/// later changes nothing and is never sent back. What it builds on and what
/// it was copied from are read to be shown, and never sent.
#[derive(Deserialize)]
struct RowFields {
    description: String,
    digest: String,
    id: String,
    latest: bool,
    /// Older rows may lack a lineage. They cannot establish which version
    /// would become current after deleting the latest one.
    #[serde(default, deserialize_with = "present")]
    lineage: Option<String>,
    name: String,
    selectable: bool,
    selector: Selector,
    slot: String,
    source: Object<SourceFields>,
    title: String,
    /// Absent, from a service older than the member, reads as `None`: who
    /// uses the persona is unknown. See [`UsedBy`] for its members' rules.
    #[serde(default, deserialize_with = "present")]
    used_by: Option<UsedBy>,
    version: u64,
    /// Read only to be shown. A row that leaves it out, or gives a value
    /// that names no base, is kept with its base unknown: the member
    /// authorizes nothing, so it never costs the row its place.
    #[serde(default, deserialize_with = "present")]
    extends: Option<Value>,
    /// Read only to be shown, as `extends` is: left out or unreadable, the
    /// row is kept and where it came from is unknown.
    #[serde(default, deserialize_with = "present")]
    forked_from: Option<Value>,
    /// Given only on a version the service made by itself. Left out, by an
    /// older service too, the version counts as one a person saved: the
    /// member only adds words, so its absence must claim nothing.
    #[serde(default, deserialize_with = "present")]
    renewed: Option<Value>,
    /// Given only while an update waits for an edit. Left out, there is
    /// nothing to say. One that can't be read costs only its own line, never
    /// the row, whose version it says nothing about.
    #[serde(default, deserialize_with = "present")]
    update: Option<Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SourceFields {
    digest: String,
    kind: String,
}

/// What a private row's `source.kind` is.
const LOCAL_SOURCE: &str = "local";

impl RowFields {
    /// The row, when every member naming the version names the same one:
    /// `id`, `name` and the selector's package are the persona's local
    /// name; `digest`, the selector's version and the source's digest are
    /// the same digest; the source is local; the slot is the name and the
    /// digest; and the integer version is positive.
    fn checked(self) -> Option<ListRow> {
        let slot = SlotReference {
            slug: Slug::of_local_name(&self.name)?,
            digest: Digest::parse(&self.digest)?,
        };
        let Object(source) = &self.source;
        let agrees = self.id == self.name
            && self.selector.package == self.name
            && self.selector.version == self.digest
            && source.digest == self.digest
            && source.kind == LOCAL_SOURCE
            && self.slot == slot.to_string()
            && self.version > 0;
        agrees.then_some(ListRow {
            slot,
            lineage: self.lineage,
            version: self.version,
            latest: self.latest,
            selectable: self.selectable,
            conflicted: false,
            title: self.title,
            description: self.description,
            used_by: self.used_by,
            extends: self.extends.and_then(|value| match value {
                Value::Null => Some(None),
                Value::String(base) => Base::parse(&base).map(Some),
                _ => None,
            }),
            forked_from: self.forked_from.and_then(|value| match value {
                Value::Null => Some(None),
                value => forked_from(&value).map(Some),
            }),
            renewed: renewed(Op::CorePersonaList, self.renewed.as_ref()),
            update: self.update.and_then(|value| {
                let update = base_update(&value);
                if update.is_none() {
                    crate::log_line!(
                        "prefrontal {}: a waiting update can't be read",
                        Op::CorePersonaList.name()
                    );
                }
                update
            }),
        })
    }
}

/// A row's `forked_from` object, `{name, version}` naming one exact Catalog
/// release, or nothing when it is anything else.
fn forked_from(value: &Value) -> Option<ForkedFrom> {
    let members = value.as_object()?;
    if members.len() != 2 {
        return None;
    }
    Some(ForkedFrom {
        name: PackageName::parse(members.get("name")?.as_str()?)?,
        version: ExactVersion::parse(members.get("version")?.as_str()?)?,
    })
}

/// What `renewed` says, where `value` is the member as it was sent. Only
/// `true` makes the claim; anything unreadable is logged and claims nothing.
fn renewed(op: Op, value: Option<&Value>) -> bool {
    match value {
        None => false,
        Some(Value::Bool(renewed)) => *renewed,
        Some(_) => {
            crate::log_line!("prefrontal {}: renewed can't be read", op.name());
            false
        }
    }
}

/// A row's `update` object, or nothing when one of its four members is
/// missing or can't be read. Members added later are not read.
fn base_update(value: &Value) -> Option<BaseUpdate> {
    let member = |name: &str| value.get(name)?.as_str();
    Some(BaseUpdate {
        package: PackageName::parse(member("package")?)?,
        from: ExactVersion::parse(member("from")?)?,
        to: ExactVersion::parse(member("to")?)?,
        reason: match member("reason")? {
            "major_version" => WaitsBecause::MajorVersion,
            other => WaitsBecause::Other(other.to_owned()),
        },
    })
}

/// One entry of the list: its row, or nothing when it isn't one. Reading an
/// entry never fails the list: an entry that is no object, repeats a member
/// at any depth, lacks a member, names its version inconsistently or has a
/// `used_by` that can't be read is only left out.
struct Entry(Option<ListRow>);

impl<'de> Deserialize<'de> for Entry {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let Checked { value, repeated } = Checked::deserialize(deserializer)?;
        let row = match value {
            Value::Object(members) if !repeated => {
                Object::<RowFields>::deserialize(Value::Object(members))
                    .ok()
                    .and_then(|Object(fields)| fields.checked())
            }
            _ => None,
        };
        Ok(Self(row))
    }
}

/// Any JSON value, with whether some object in it gave one member twice.
/// A value read the ordinary way keeps only the last of two, so the
/// repeat would pass unseen.
struct Checked {
    value: Value,
    repeated: bool,
}

impl Checked {
    fn plain(value: Value) -> Self {
        Self {
            value,
            repeated: false,
        }
    }
}

impl<'de> Deserialize<'de> for Checked {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Read;

        impl<'de> de::Visitor<'de> for Read {
            type Value = Checked;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a JSON value")
            }

            fn visit_bool<E: de::Error>(self, value: bool) -> Result<Checked, E> {
                Ok(Checked::plain(Value::Bool(value)))
            }

            fn visit_i64<E: de::Error>(self, value: i64) -> Result<Checked, E> {
                Ok(Checked::plain(Value::from(value)))
            }

            fn visit_u64<E: de::Error>(self, value: u64) -> Result<Checked, E> {
                Ok(Checked::plain(Value::from(value)))
            }

            fn visit_f64<E: de::Error>(self, value: f64) -> Result<Checked, E> {
                Number::from_f64(value)
                    .map(|number| Checked::plain(Value::Number(number)))
                    .ok_or_else(|| E::custom("not a JSON number"))
            }

            fn visit_str<E: de::Error>(self, value: &str) -> Result<Checked, E> {
                Ok(Checked::plain(Value::String(value.to_owned())))
            }

            fn visit_string<E: de::Error>(self, value: String) -> Result<Checked, E> {
                Ok(Checked::plain(Value::String(value)))
            }

            fn visit_unit<E: de::Error>(self) -> Result<Checked, E> {
                Ok(Checked::plain(Value::Null))
            }

            fn visit_none<E: de::Error>(self) -> Result<Checked, E> {
                Ok(Checked::plain(Value::Null))
            }

            fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Checked, A::Error> {
                let mut items = Vec::new();
                let mut repeated = false;
                while let Some(item) = seq.next_element::<Checked>()? {
                    repeated |= item.repeated;
                    items.push(item.value);
                }
                Ok(Checked {
                    value: Value::Array(items),
                    repeated,
                })
            }

            fn visit_map<M: de::MapAccess<'de>>(self, mut map: M) -> Result<Checked, M::Error> {
                let mut members = Map::new();
                let mut repeated = false;
                while let Some(key) = map.next_key::<String>()? {
                    let member = map.next_value::<Checked>()?;
                    repeated |= member.repeated;
                    repeated |= members.insert(key, member.value).is_some();
                }
                Ok(Checked {
                    value: Value::Object(members),
                    repeated,
                })
            }
        }

        deserializer.deserialize_any(Read)
    }
}

/// The `persona.list` reply, or why there is none.
pub fn list_reply(reply: Result<&[u8], &CallError>) -> Result<PersonaList, Failure> {
    let op = Op::CorePersonaList;
    let ListFields { personas } = success::<ListFields>(op, answered(op, reply)?)?;
    let sent = personas.len();
    let mut rows: Vec<ListRow> = personas.into_iter().filter_map(|Entry(row)| row).collect();
    let complete = rows.len() == sent;
    if !complete {
        crate::log_line!(
            "prefrontal {}: {} of {sent} rows unreadable",
            op.name(),
            sent - rows.len()
        );
    }
    mark_conflicts(&mut rows);
    Ok(PersonaList { rows, complete })
}

/// The whole list a `persona.list_watch` snapshot carries, read by `persona.list`'s
/// own reader. `read_snapshot` wraps the frame's bare `body` in the success
/// envelope `list_reply` expects. In an incomplete list the rows that read are
/// kept and `PersonaList::is_complete` says false, as for a direct read.
pub fn decode_list_snapshot(bytes: &[u8]) -> Result<(PersonaList, Vec<String>), String> {
    list_reply(Ok(bytes))
        .map(|list| (list, Vec::new()))
        .map_err(|failure| format!("persona.list_watch snapshot unreadable: {failure:?}"))
}

/// Marks every row that another row contradicts, whatever their order.
fn mark_conflicts(rows: &mut [ListRow]) {
    let mut digests: BTreeMap<Digest, usize> = BTreeMap::new();
    let mut versions: BTreeMap<(Slug, u64), BTreeSet<Digest>> = BTreeMap::new();
    let mut latest: BTreeMap<Slug, usize> = BTreeMap::new();
    for row in rows.iter() {
        *digests.entry(row.slot.digest.clone()).or_default() += 1;
        versions
            .entry((row.slot.slug.clone(), row.version))
            .or_default()
            .insert(row.slot.digest.clone());
        if row.latest {
            *latest.entry(row.slot.slug.clone()).or_default() += 1;
        }
    }
    for row in rows.iter_mut() {
        let same_version = &versions[&(row.slot.slug.clone(), row.version)];
        row.conflicted = digests[&row.slot.digest] > 1
            || same_version.len() > 1
            || (row.latest && latest[&row.slot.slug] > 1);
    }
}

// --- One kept version ---------------------------------------------------------

/// One kept version as `persona.read` gave it: what an edit is drafted
/// against, and the service's word on whether it is still the latest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptVersion {
    base: LoadedBase,
    latest: bool,
    edited_from: Option<String>,
    /// Who uses the persona, or `None` when the service didn't say.
    used_by: Option<UsedBy>,
    renewed: bool,
}

impl KeptVersion {
    pub fn base(&self) -> &LoadedBase {
        &self.base
    }

    pub fn into_base(self) -> LoadedBase {
        self.base
    }

    /// Whether the service read this as the persona's latest version. Only
    /// a latest version may be edited.
    pub fn is_latest(&self) -> bool {
        self.latest
    }

    /// The digest of the version this one was edited from, as the service
    /// sent it. It is `None` for a first version, and also once that
    /// earlier version has been deleted. It is shown, never sent.
    pub fn edited_from(&self) -> Option<&str> {
        self.edited_from.as_deref()
    }

    /// Who uses the persona, any of its versions, or `None` when the
    /// service didn't say. `None` is unknown, never "nobody".
    pub fn used_by(&self) -> Option<&UsedBy> {
        self.used_by.as_ref()
    }

    /// The Catalog persona this version was made for an update of, at the
    /// version it took over. None when a person saved it. It is the pin of
    /// the version's own `requires`, never the version installed now.
    pub fn renewed_with(&self) -> Option<(&PackageName, &ExactVersion)> {
        let Some(Base::Catalog(name)) = self.base.body().extends.as_ref() else {
            return None;
        };
        let version = self.base.requires().packages.0.get(name)?;
        self.renewed.then_some((name, version))
    }

    /// The words the persona card shows under USED BY for this version, as
    /// [`UsedBy::line`] makes them, or `None` when the service didn't say
    /// who uses the persona.
    pub fn used_by_line(&self) -> Option<String> {
        line_of(self.used_by.as_ref(), self.base.version)
    }
}

/// The members of a `persona.read` reply this editor reads. Members no
/// save sends (its lineage, its times, what it forked from, the message
/// tools the service worked out) are not read, so they are never sent.
#[derive(Deserialize)]
struct ReadFields {
    body: Body,
    digest: Digest,
    #[serde(deserialize_with = "nullable")]
    edited_from: Option<String>,
    /// The base again, beside the body's: `null` for none.
    #[serde(deserialize_with = "nullable")]
    extends: Option<Base>,
    latest: bool,
    name: String,
    prompt: String,
    requires: Requires,
    summary: String,
    title: String,
    /// Absent, from a service older than the member, reads as `None`: who
    /// uses the persona is unknown. A `used_by` that can't be read makes the
    /// whole reply malformed. See [`UsedBy`] for its members' rules.
    #[serde(default, deserialize_with = "present")]
    used_by: Option<UsedBy>,
    /// Given only on a version the service made by itself, as in a list row.
    /// It only adds words, so left out or unreadable it claims nothing and
    /// never costs the reply.
    #[serde(default, deserialize_with = "present")]
    renewed: Option<Value>,
    version: u64,
}

/// The `persona.read` reply for `requested`, or why there is none. A reply
/// for another digest, or whose base beside the body disagrees with the
/// body's own, is malformed: which of the two is right can't be told.
pub fn read_reply(
    requested: &Digest,
    reply: Result<&[u8], &CallError>,
) -> Result<KeptVersion, Failure> {
    let op = Op::CorePersonaRead;
    let fields: ReadFields = success(op, answered(op, reply)?)?;
    if fields.digest != *requested {
        return Err(mismatch(op, "another version read"));
    }
    if fields.extends != fields.body.extends {
        return Err(mismatch(op, "two bases"));
    }
    let Some(slug) = Slug::of_local_name(&fields.name).filter(|_| fields.version > 0) else {
        return Err(mismatch(op, "no private persona’s identity"));
    };
    Ok(KeptVersion {
        base: LoadedBase {
            slug,
            digest: fields.digest,
            version: fields.version,
            content: Content {
                body: fields.body,
                prompt: fields.prompt,
                requires: fields.requires,
                summary: fields.summary,
                title: fields.title,
            },
        },
        latest: fields.latest,
        edited_from: fields.edited_from,
        used_by: fields.used_by,
        renewed: renewed(op, fields.renewed.as_ref()),
    })
}

// --- An installed Catalog persona ------------------------------------------------

/// The members of a `persona.read` reply about an installed Catalog persona
/// that a copy starts from. What only a private version has (its digest, its
/// place among the versions, who uses it) isn't read.
#[derive(Deserialize)]
struct OriginalFields {
    body: Body,
    name: String,
    prompt: String,
    requires: Requires,
    summary: String,
    title: String,
    version: String,
}

/// The `persona.read` reply for the installed Catalog persona `name` at
/// `version`, or why there is none. A reply about another persona or another
/// version is malformed.
pub fn read_original_reply(
    name: &PackageName,
    version: &ExactVersion,
    reply: Result<&[u8], &CallError>,
) -> Result<Content, Failure> {
    let op = Op::CorePersonaRead;
    let fields: OriginalFields = success(op, answered(op, reply)?)?;
    if fields.name != name.as_str() || fields.version != version.as_str() {
        return Err(mismatch(op, "another persona read"));
    }
    Ok(Content {
        body: fields.body,
        prompt: fields.prompt,
        requires: fields.requires,
        summary: fields.summary,
        title: fields.title,
    })
}

// --- Writes -------------------------------------------------------------------

/// What the service says a save made: the kept version's identity and
/// its integer version. It confirms a save only as [`Receipt::confirms`]
/// says, and even then doesn't prove that version is still the latest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub(in crate::wire::persona_authoring::private) slot: SlotReference,
    pub(in crate::wire::persona_authoring::private) version: u64,
}

impl Receipt {
    pub fn slot(&self) -> &SlotReference {
        &self.slot
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    /// Whether this receipt is one `write` could have been answered with.
    ///
    /// A new persona, made or forked, is its slug's first version. An edit
    /// is of the persona it edits and either leaves the edited version
    /// itself, which only an edit that changes nothing can, or makes a
    /// version with another digest above the edited one; an edit back to
    /// an earlier text makes that text's digest again at a new version.
    /// No digest is worked out here.
    pub fn confirms(&self, write: &Write) -> bool {
        match write {
            Write::Create(create) => self.slot.slug == create.draft().slug && self.version == 1,
            Write::Fork(fork) => self.slot.slug == *fork.slug() && self.version == 1,
            Write::Edit(edit) => {
                let base = edit.base_slot();
                self.slot.slug == base.slug
                    && if self.slot.digest == base.digest {
                        self.version == edit.base_version() && edit.is_unchanged()
                    } else {
                        self.version > edit.base_version()
                    }
            }
            Write::Delete(_) => false,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReceiptFields {
    digest: Digest,
    name: String,
    version: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DeletedFields {
    digest: Digest,
}

/// A write the service confirmed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Confirmed {
    /// A save, with what it made.
    Saved(Receipt),
    /// A delete of the one version it named. The persona's other versions
    /// stay.
    Deleted(Digest),
}

/// The answer to `write`: a confirmation, or why there is none. A refusal
/// keeps its code and typed detail. Anything else that came back but isn't
/// a confirmation of this write (a body of another shape, a receipt for
/// another identity, a delete of another digest) is malformed: it proves
/// neither that the write was made nor that it wasn't, so the write stays
/// unresolved.
pub fn write_reply(write: &Write, reply: Result<&[u8], &CallError>) -> Result<Confirmed, Failure> {
    let op = write.op();
    confirm(write, op, WriteResult::Direct(answered(op, reply)?))
}

/// What the service keeps of one write, looked up by its request key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Recorded {
    /// The write was made, with what it made.
    Made(Confirmed),
    /// No receipt when it looked. A request still on its way can be made
    /// afterwards, so this alone settles nothing.
    Nothing,
}

/// The answer to the receipt lookup of `write`. A receipt for another write,
/// or any other shape, proves nothing.
pub fn request_status_reply(
    write: &Write,
    reply: Result<&[u8], &CallError>,
) -> Result<Recorded, Failure> {
    let op = Op::CorePersonaRequestStatus;
    let bytes = answered(op, reply)?;
    if not_recorded(bytes) {
        return Ok(Recorded::Nothing);
    }
    confirm(write, op, WriteResult::Status(bytes)).map(Recorded::Made)
}

fn not_recorded(bytes: &[u8]) -> bool {
    serde_json::from_slice::<Object<AbsentEnvelope>>(bytes)
        .is_ok_and(|Object(envelope)| envelope.result.0.state == "not_recorded")
}

/// The persona was saved and assigned even if the chat could not take the
/// update immediately. The service applies it later in that case.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssignedSave {
    pub receipt: Receipt,
    pub plan_sent: bool,
    pub chat_notice: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AssignedFields {
    digest: Digest,
    name: String,
    version: u64,
    agent: Object<AssignedAgent>,
    // Omitted when there was no delay updating the chat.
    #[serde(default)]
    chat: Option<Object<ChatNotice>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AssignedAgent {
    agent_id: String,
    persona: Selector,
    plan_sent: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChatNotice {
    code: String,
}

pub fn save_for_agent_reply(
    write: &SaveForAgent,
    reply: Result<&[u8], &CallError>,
) -> Result<AssignedSave, Failure> {
    let op = Op::CorePersonaSaveForAgent;
    confirm_assignment(write, op, WriteResult::Direct(answered(op, reply)?))
}

/// None means no receipt was visible yet, not that the save failed.
pub fn save_for_agent_status_reply(
    write: &SaveForAgent,
    reply: Result<&[u8], &CallError>,
) -> Result<Option<AssignedSave>, Failure> {
    let op = Op::CorePersonaRequestStatus;
    let bytes = answered(op, reply)?;
    if not_recorded(bytes) {
        return Ok(None);
    }
    confirm_assignment(write, op, WriteResult::Status(bytes)).map(Some)
}

fn confirm_assignment(
    write: &SaveForAgent,
    op: Op,
    result: WriteResult<'_>,
) -> Result<AssignedSave, Failure> {
    let AssignedFields {
        digest,
        name,
        version,
        agent: Object(agent),
        chat,
    } = result.read(op)?;
    if agent.agent_id != write.agent()
        || agent.persona.package != name
        || agent.persona.version != digest.as_str()
    {
        return Err(mismatch(op, "assignment disagrees with the save"));
    }
    let receipt = checked_receipt(
        write.save(),
        op,
        ReceiptFields {
            digest,
            name,
            version,
        },
    )?;
    Ok(AssignedSave {
        receipt,
        plan_sent: agent.plan_sent,
        chat_notice: chat.map(|Object(chat)| chat.code),
    })
}

enum WriteResult<'a> {
    Direct(&'a [u8]),
    Status(&'a [u8]),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StatusEnvelope<T> {
    result: Object<Done<T>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Done<T> {
    state: String,
    reply: Object<T>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AbsentEnvelope {
    result: Object<Absent>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Absent {
    state: String,
}

impl WriteResult<'_> {
    fn read<T: de::DeserializeOwned>(self, op: Op) -> Result<T, Failure> {
        match self {
            Self::Direct(bytes) => success(op, bytes),
            Self::Status(bytes) => {
                let Object(envelope) = serde_json::from_slice::<Object<StatusEnvelope<T>>>(bytes)
                    .map_err(|_| Failure::Malformed)?;
                let Done {
                    state,
                    reply: Object(reply),
                } = envelope.result.0;
                if state == "done" {
                    Ok(reply)
                } else {
                    Err(Failure::Malformed)
                }
            }
        }
    }
}

fn confirm(write: &Write, op: Op, result: WriteResult<'_>) -> Result<Confirmed, Failure> {
    if let Write::Delete(delete) = write {
        let DeletedFields { digest } = result.read(op)?;
        if digest != *delete.digest() {
            return Err(mismatch(op, "another version deleted"));
        }
        return Ok(Confirmed::Deleted(digest));
    }
    checked_receipt(write, op, result.read(op)?).map(Confirmed::Saved)
}

fn checked_receipt(write: &Write, op: Op, fields: ReceiptFields) -> Result<Receipt, Failure> {
    let Some(slug) = Slug::of_local_name(&fields.name).filter(|_| fields.version > 0) else {
        return Err(mismatch(op, "no private persona’s identity"));
    };
    let receipt = Receipt {
        slot: SlotReference {
            slug,
            digest: fields.digest,
        },
        version: fields.version,
    };
    if !receipt.confirms(write) {
        return Err(mismatch(op, "a receipt for another identity"));
    }
    Ok(receipt)
}

// --- Shared -------------------------------------------------------------------

/// The success body of a call that answered, or why it didn't.
fn answered<'a>(op: Op, reply: Result<&'a [u8], &CallError>) -> Result<&'a [u8], Failure> {
    reply.map_err(|error| Failure::from_call(op, error))
}

/// A success body that disagrees with what was asked. Only what kind of
/// disagreement is logged: the reply can hold the prompt.
fn mismatch(op: Op, what: &str) -> Failure {
    crate::log_line!("prefrontal {}: {what}", op.name());
    Failure::Malformed
}
