//! The typed requests that save, save and assign, or delete private personas.

use serde::Serialize;
use serde_json::{Map, Value, json};

use super::super::super::{Op, agent_details::Apply};
use super::super::{
    Base, Body, Capability, Digest, ExactVersion, Flow, OptionDef, PackageName, Requires, Skill,
    SlotReference, Slug,
};
use super::{Blocked, InstalledSelection, PackageKind, base_selection, edit_pins, pins};

/// The key for one write, as the caller supplies it.
/// The service keeps it with the write it made, so the same key never goes
/// out with different details; this module never makes one up.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RequestKey(String);

impl RequestKey {
    pub fn new(key: &str) -> Option<Self> {
        (!key.is_empty()).then(|| Self(key.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A new persona as the person writes it from nothing: its slug, words,
/// prompt and declarations, and optionally the persona it builds on. A
/// Catalog base is named without a version; the service resolves the
/// installed one when the save arrives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlatDraft {
    pub capabilities: Vec<Capability>,
    pub extends: Option<Base>,
    pub flows: Vec<Flow>,
    pub options: Vec<OptionDef>,
    /// The prompt's text, exactly as written.
    pub prompt: String,
    pub skills: Vec<Skill>,
    pub slug: Slug,
    pub summary: String,
    pub title: String,
}

impl FlatDraft {
    /// The draft's members as a request sends them. There is never a
    /// `requires`: the service pins what a new persona's skills and flows
    /// need itself.
    pub fn params(&self) -> Map<String, Value> {
        let mut params = Map::new();
        params.insert("capabilities".into(), wire(&self.capabilities));
        if let Some(base) = &self.extends {
            params.insert("extends".into(), wire(base));
        }
        params.insert("flows".into(), wire(&self.flows));
        params.insert("options".into(), wire(&self.options));
        params.insert("prompt".into(), json!(self.prompt));
        params.insert("skills".into(), wire(&self.skills));
        params.insert("slug".into(), json!(self.slug.as_str()));
        params.insert("summary".into(), json!(self.summary));
        params.insert("title".into(), json!(self.title));
        params
    }
}

/// A new persona made from a flat draft.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Create {
    draft: FlatDraft,
    key: RequestKey,
    selection_revision: Option<u64>,
}

impl Create {
    /// A Catalog base must be installed at one exact version in
    /// `selection`; no base or the built-in one needs no selection.
    pub fn new(
        draft: FlatDraft,
        selection: Option<&InstalledSelection>,
        key: RequestKey,
    ) -> Result<Self, Blocked> {
        let selection_revision = base_selection(draft.extends.as_ref(), selection)?;
        Ok(Self {
            draft,
            key,
            selection_revision,
        })
    }

    pub fn draft(&self) -> &FlatDraft {
        &self.draft
    }
}

/// What a persona is made of, whoever keeps it: a private version as
/// `persona.read` gave it, or an installed Catalog persona a copy is made
/// from. Only the decoder of a read, which checks the reply first, makes one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Content {
    pub(in crate::wire::persona_authoring::private) body: Body,
    /// The prompt's text; the body's `prompt` is the name of its file.
    pub(in crate::wire::persona_authoring::private) prompt: String,
    pub(in crate::wire::persona_authoring::private) requires: Requires,
    pub(in crate::wire::persona_authoring::private) summary: String,
    pub(in crate::wire::persona_authoring::private) title: String,
}

impl Content {
    pub fn body(&self) -> &Body {
        &self.body
    }

    pub fn prompt(&self) -> &str {
        &self.prompt
    }

    pub fn requires(&self) -> &Requires {
        &self.requires
    }

    pub fn summary(&self) -> &str {
        &self.summary
    }

    pub fn title(&self) -> &str {
        &self.title
    }
}

/// One kept private version as `persona.read` gave it: what an edit is
/// drafted against and sends back. The integer version is the service's
/// and is kept only to check the reply an edit gets; an edit never sends
/// it. Only the read reply's decoder, which checks the reply first, makes
/// one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadedBase {
    pub(in crate::wire::persona_authoring::private) slug: Slug,
    pub(in crate::wire::persona_authoring::private) digest: Digest,
    pub(in crate::wire::persona_authoring::private) version: u64,
    pub(in crate::wire::persona_authoring::private) content: Content,
}

impl LoadedBase {
    pub fn slot(&self) -> SlotReference {
        SlotReference {
            slug: self.slug.clone(),
            digest: self.digest.clone(),
        }
    }

    pub fn slug(&self) -> &Slug {
        &self.slug
    }

    pub fn digest(&self) -> &Digest {
        &self.digest
    }

    pub fn version(&self) -> u64 {
        self.version
    }
}

/// A kept version is its content and which version it is, so it is read,
/// drafted and pinned as its content is.
impl std::ops::Deref for LoadedBase {
    type Target = Content;

    fn deref(&self) -> &Content {
        &self.content
    }
}

/// What the person may change when editing a kept version, or in a copy
/// before it is saved. The prompt's file name and the pins are not here: the
/// save keeps the file name that was read, and its pins follow from its
/// declarations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditDraft {
    pub capabilities: Vec<Capability>,
    /// The base the draft builds on. An edit can't change it; a draft whose
    /// base differs from the version it edits builds no request. A copy may
    /// build on another base than its source, or on none.
    pub extends: Option<Base>,
    /// The version of its Catalog base an edit moves to. None keeps the one
    /// the edited version is pinned to. A copy never sets it.
    pub base_version: Option<ExactVersion>,
    pub flows: Vec<Flow>,
    pub options: Vec<OptionDef>,
    /// The prompt's text, exactly as written.
    pub prompt: String,
    pub skills: Vec<Skill>,
    pub summary: String,
    pub title: String,
}

impl EditDraft {
    /// A draft with nothing changed from `base`.
    pub fn of(base: &Content) -> Self {
        Self {
            capabilities: base.body.capabilities.clone(),
            extends: base.body.extends.clone(),
            base_version: None,
            flows: base.body.flows.clone(),
            options: base.body.options.clone(),
            prompt: base.prompt.clone(),
            skills: base.body.skills.clone(),
            summary: base.summary.clone(),
            title: base.title.clone(),
        }
    }

    /// The body the draft saves: its declarations, with the prompt's file
    /// name and everything the editor doesn't show of what was read.
    pub fn body(&self, base: &Content) -> Body {
        Body {
            capabilities: self.capabilities.clone(),
            extends: self.extends.clone(),
            flows: self.flows.clone(),
            options: self.options.clone(),
            prompt: base.body.prompt.clone(),
            skills: self.skills.clone(),
            unshown: base.body.unshown.clone(),
        }
    }
}

/// An edit of one kept version, saved as that persona's next version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    slug: Slug,
    digest: Digest,
    version: u64,
    body: Body,
    prompt: String,
    requires: Requires,
    summary: String,
    title: String,
    key: RequestKey,
    selection_revision: Option<u64>,
    unchanged: bool,
}

impl Edit {
    /// The edit of `base` to `draft`. Its pins follow [`edit_pins`]; a draft
    /// that changes the base, or whose pins can't be settled, builds none.
    pub fn new(
        base: &LoadedBase,
        draft: &EditDraft,
        selection: Option<&InstalledSelection>,
        key: RequestKey,
    ) -> Result<Self, Blocked> {
        let body = draft.body(base);
        let pins = edit_pins(base, &body, draft.base_version.as_ref(), selection)?;
        let unchanged = body == base.body
            && draft.prompt == base.prompt
            && pins.requires == base.requires
            && draft.summary == base.summary
            && draft.title == base.title;
        Ok(Self {
            slug: base.slug.clone(),
            digest: base.digest.clone(),
            version: base.version,
            body,
            prompt: draft.prompt.clone(),
            requires: pins.requires,
            summary: draft.summary.clone(),
            title: draft.title.clone(),
            key,
            selection_revision: pins.selection_revision,
            unchanged,
        })
    }

    /// The version edited, by its slot.
    pub fn base_slot(&self) -> SlotReference {
        SlotReference {
            slug: self.slug.clone(),
            digest: self.digest.clone(),
        }
    }

    /// The service's integer version of the version edited. It is never
    /// sent.
    pub fn base_version(&self) -> u64 {
        self.version
    }

    /// Whether everything the edit saves is what the edited version already
    /// had: body, prompt text, pins, summary and title. The service then
    /// answers with the edited version itself.
    pub fn is_unchanged(&self) -> bool {
        self.unchanged
    }
}

/// Where a fork is copied from: an installed Catalog persona at one exact
/// version, or one kept private version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ForkSource {
    Catalog {
        name: PackageName,
        version: ExactVersion,
    },
    Private(Digest),
}

/// What a copy has instead of what its source has. The service takes these
/// together with the title, or none of them.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ForkChanges {
    body: Body,
    prompt: String,
    requires: Requires,
    summary: String,
}

/// A new private persona copied from another. It sends its source, its slug
/// and, when the person gave one, a title. A copy the person changed also
/// sends its whole content; one left as it was sends none, and the service
/// copies the source itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fork {
    slug: Slug,
    source: ForkSource,
    /// Absent sends no title, which is not the same request as sending the
    /// source's own title.
    title: Option<String>,
    changes: Option<ForkChanges>,
    key: RequestKey,
    selection_revision: Option<u64>,
}

impl Fork {
    /// A fork of the kept private version `digest`.
    pub fn private(slug: Slug, digest: Digest, title: Option<String>, key: RequestKey) -> Self {
        Self {
            slug,
            source: ForkSource::Private(digest),
            title,
            changes: None,
            key,
            selection_revision: None,
        }
    }

    /// A fork of the Catalog persona `name` at `version`, which `selection`
    /// must list as the one installed. Another installed version is never
    /// forked in its place.
    pub fn catalog(
        slug: Slug,
        name: PackageName,
        version: ExactVersion,
        selection: &InstalledSelection,
        title: Option<String>,
        key: RequestKey,
    ) -> Result<Self, Blocked> {
        if selection.pin(&name, PackageKind::Persona)? != version {
            return Err(Blocked::OtherVersion { name });
        }
        Ok(Self {
            slug,
            source: ForkSource::Catalog { name, version },
            title,
            changes: None,
            key,
            selection_revision: Some(selection.revision),
        })
    }

    /// The same copy with the person's changes to `read`, what the source
    /// was read as. A draft that changes nothing but the title leaves the
    /// copy as it is. What the draft newly refers to, a new base included,
    /// needs its installed version in `selection` ([`pins`]).
    pub fn changed(
        mut self,
        read: &Content,
        draft: &EditDraft,
        selection: Option<&InstalledSelection>,
    ) -> Result<Self, Blocked> {
        let body = draft.body(read);
        let pins = pins(read, &body, selection)?;
        let unchanged = body == read.body
            && draft.prompt == read.prompt
            && pins.requires == read.requires
            && draft.summary == read.summary;
        if unchanged {
            return Ok(self);
        }
        self.title = Some(draft.title.clone());
        self.changes = Some(ForkChanges {
            body,
            prompt: draft.prompt.clone(),
            requires: pins.requires,
            summary: draft.summary.clone(),
        });
        self.selection_revision = self.selection_revision.or(pins.selection_revision);
        Ok(self)
    }

    pub fn source(&self) -> &ForkSource {
        &self.source
    }

    pub fn slug(&self) -> &Slug {
        &self.slug
    }
}

/// The deletion of one kept version by its digest. The persona's other
/// versions stay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Delete {
    digest: Digest,
    key: RequestKey,
}

impl Delete {
    pub fn new(digest: Digest, key: RequestKey) -> Self {
        Self { digest, key }
    }

    pub fn digest(&self) -> &Digest {
        &self.digest
    }
}

/// One write to the private personas, ready to send once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Write {
    Create(Create),
    Edit(Edit),
    Fork(Fork),
    Delete(Delete),
}

impl Write {
    pub fn op(&self) -> Op {
        match self {
            Self::Create(_) | Self::Edit(_) | Self::Fork(_) => Op::CorePersonaSave,
            Self::Delete(_) => Op::CorePersonaDelete,
        }
    }

    pub fn key(&self) -> &RequestKey {
        match self {
            Self::Create(create) => &create.key,
            Self::Edit(edit) => &edit.key,
            Self::Fork(fork) => &fork.key,
            Self::Delete(delete) => &delete.key,
        }
    }

    /// The installed selection's revision the write was built from, if it
    /// used one. A newer selection doesn't make an older write current.
    pub fn selection_revision(&self) -> Option<u64> {
        match self {
            Self::Create(create) => create.selection_revision,
            Self::Edit(edit) => edit.selection_revision,
            Self::Fork(fork) => fork.selection_revision,
            Self::Delete(_) => None,
        }
    }

    /// The request's parameters, members in name order as the service's
    /// recordings have them.
    pub fn params(&self) -> Value {
        let mut params = match self {
            Self::Create(create) => {
                let mut params = create.draft.params();
                params.insert("request_key".into(), json!(create.key.as_str()));
                Value::Object(params)
            }
            Self::Edit(edit) => json!({
                "body": wire(&edit.body),
                "digest": edit.digest.as_str(),
                "prompt": edit.prompt,
                "request_key": edit.key.as_str(),
                "requires": wire(&edit.requires),
                "summary": edit.summary,
                "title": edit.title,
            }),
            Self::Fork(fork) => {
                let from = match &fork.source {
                    ForkSource::Catalog { name, version } => {
                        json!({"name": name.as_str(), "version": version.as_str()})
                    }
                    ForkSource::Private(digest) => json!({"digest": digest.as_str()}),
                };
                let mut params = json!({
                    "from": from,
                    "request_key": fork.key.as_str(),
                    "slug": fork.slug.as_str(),
                });
                if let Some(title) = &fork.title {
                    params["title"] = json!(title);
                }
                if let Some(changes) = &fork.changes {
                    params["body"] = wire(&changes.body);
                    params["prompt"] = json!(changes.prompt);
                    params["requires"] = wire(&changes.requires);
                    params["summary"] = json!(changes.summary);
                }
                params
            }
            Self::Delete(delete) => json!({
                "digest": delete.digest.as_str(),
                "request_key": delete.key.as_str(),
            }),
        };
        params.sort_all_objects();
        params
    }

    /// The request body as it goes out.
    pub fn body(&self) -> Vec<u8> {
        crate::wire::request(self.op(), &self.params()).2
    }
}

/// A save that also gives the saved version to one Fonso. A deletion cannot
/// be used as its save.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveForAgent {
    save: Write,
    agent: String,
    apply: Option<Apply>,
}

impl SaveForAgent {
    pub fn new(save: Write, agent: &str, apply: Option<Apply>) -> Option<Self> {
        (!matches!(save, Write::Delete(_)) && !agent.is_empty()).then(|| Self {
            save,
            agent: agent.into(),
            apply,
        })
    }

    pub fn save(&self) -> &Write {
        &self.save
    }

    pub fn agent(&self) -> &str {
        &self.agent
    }

    pub fn params(&self) -> Value {
        let mut params = self.save.params();
        params["agent_id"] = json!(self.agent);
        if let Some(apply) = self.apply {
            params["apply"] = json!(apply.wire());
        }
        params.sort_all_objects();
        params
    }

    /// The receipt belongs to these exact parameters, including the Fonso,
    /// apply choice and the original key.
    pub fn status_params(&self) -> Value {
        json!({"operation": Op::CorePersonaSaveForAgent.name(), "params": self.params()})
    }
}

/// A typed member as JSON. Every type written here serializes to a value.
fn wire(value: &impl Serialize) -> Value {
    serde_json::to_value(value).expect("a persona member encodes")
}
