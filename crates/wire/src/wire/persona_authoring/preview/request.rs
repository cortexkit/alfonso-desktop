//! The parameters of `persona.preview`.
//!
//! A request carries what to render ([`PreviewDraft`]), what to render it
//! against ([`Source`]) and, when the person picked any, option values. Each
//! member is sent only when the person gave it: a head target, no picked
//! values and a kept version's own members are all sent by leaving the
//! member out.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use super::super::super::Op;
use super::super::private::{
    Blocked, EditDraft, FlatDraft, InstalledSelection, LoadedBase, base_selection, edit_pins,
};
use super::super::{Body, Digest, Requires};
use super::Target;

// --- What is rendered ---------------------------------------------------------

/// A flat draft previewed as the new persona it would save. It sends the
/// draft's members as a save from nothing does, without a request key and
/// without `requires`: the service pins what the draft needs itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlatPreview {
    draft: FlatDraft,
    selection_revision: Option<u64>,
}

impl FlatPreview {
    /// A Catalog base must be installed at one exact version in
    /// `selection`, as for a save; the request still names it without a
    /// version. No base or the built-in one needs no selection.
    pub fn new(draft: FlatDraft, selection: Option<&InstalledSelection>) -> Result<Self, Blocked> {
        let selection_revision = base_selection(draft.extends.as_ref(), selection)?;
        Ok(Self {
            draft,
            selection_revision,
        })
    }

    pub fn draft(&self) -> &FlatDraft {
        &self.draft
    }
}

/// One kept version previewed by its digest, with any of its body, prompt
/// text, pins, summary and title replaced. A member not replaced is left
/// out of the request, and the service renders the kept version's own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredPreview {
    digest: Digest,
    body: Option<Body>,
    prompt: Option<String>,
    requires: Option<Requires>,
    summary: Option<String>,
    title: Option<String>,
    selection_revision: Option<u64>,
}

impl StoredPreview {
    /// The kept version `digest` as it is, with nothing replaced.
    pub fn of(digest: Digest) -> Self {
        Self {
            digest,
            body: None,
            prompt: None,
            requires: None,
            summary: None,
            title: None,
            selection_revision: None,
        }
    }

    /// `base` as the edit `draft` would save it: every member an edit sends
    /// (body, prompt text, pins, summary and title), replacing the kept
    /// version's own. The pins follow the same rules as the edit's save
    /// ([`edit_pins`]): a package the draft newly refers to needs its
    /// installed version in `selection`, and a draft that changes the base
    /// or whose pins can't be settled builds no preview.
    pub fn edit(
        base: &LoadedBase,
        draft: &EditDraft,
        selection: Option<&InstalledSelection>,
    ) -> Result<Self, Blocked> {
        let body = draft.body(base);
        let pins = edit_pins(base, &body, draft.base_version.as_ref(), selection)?;
        Ok(Self {
            digest: base.digest().clone(),
            body: Some(body),
            prompt: Some(draft.prompt.clone()),
            requires: Some(pins.requires),
            summary: Some(draft.summary.clone()),
            title: Some(draft.title.clone()),
            selection_revision: pins.selection_revision,
        })
    }

    /// `base` with only the members `sent` names taken from the edit
    /// `draft`; every other member is left out, and the service renders the
    /// kept version's own.
    ///
    /// When the body or the pins are sent, the dependencies the preview
    /// renders with are checked by the rules of the edit's save
    /// ([`edit_pins`]). A body left out counts as the kept version's body,
    /// never as the draft's unsent one, so sending only the pins sends the
    /// kept version's pins, with the newer version of its base when the edit
    /// took one. Pins left out are the kept version's pins as the
    /// service holds them, so a body whose dependencies need other pins
    /// builds no preview unless the pins are sent too: they are never added
    /// unasked. With neither sent, nothing about packages changes and no
    /// selection is needed.
    pub fn subset(
        base: &LoadedBase,
        draft: &EditDraft,
        selection: Option<&InstalledSelection>,
        sent: Overrides,
    ) -> Result<Self, SubsetBlocked> {
        let mut preview = Self::of(base.digest().clone());
        if sent.body || sent.requires {
            let body = if sent.body {
                draft.body(base)
            } else {
                base.body().clone()
            };
            let pins = edit_pins(base, &body, draft.base_version.as_ref(), selection)
                .map_err(SubsetBlocked::Pins)?;
            if !sent.requires && pins.requires != *base.requires() {
                return Err(SubsetBlocked::PinsNotSent);
            }
            preview.selection_revision = pins.selection_revision;
            preview.body = sent.body.then_some(body);
            preview.requires = sent.requires.then_some(pins.requires);
        }
        if sent.prompt {
            preview.prompt = Some(draft.prompt.clone());
        }
        if sent.summary {
            preview.summary = Some(draft.summary.clone());
        }
        if sent.title {
            preview.title = Some(draft.title.clone());
        }
        Ok(preview)
    }

    /// The same preview with the prompt's text replaced. Prompt text
    /// refers to no package, so it needs no installed selection.
    pub fn with_prompt(mut self, prompt: String) -> Self {
        self.prompt = Some(prompt);
        self
    }

    /// The same preview with the summary replaced.
    pub fn with_summary(mut self, summary: String) -> Self {
        self.summary = Some(summary);
        self
    }

    /// The same preview with the title replaced.
    pub fn with_title(mut self, title: String) -> Self {
        self.title = Some(title);
        self
    }

    pub fn digest(&self) -> &Digest {
        &self.digest
    }
}

/// Which of an edit's members a stored preview sends; each one not named
/// is left out of the request.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Overrides {
    pub body: bool,
    pub prompt: bool,
    pub requires: bool,
    pub summary: bool,
    pub title: bool,
}

/// Why a stored preview of part of an edit couldn't be built. Nothing is
/// sent in its place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SubsetBlocked {
    /// The dependencies it would render with break a rule of the edit's
    /// save.
    Pins(Blocked),
    /// The body sent needs other pins than the kept version's, and the
    /// pins aren't sent.
    PinsNotSent,
}

/// What a preview renders.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PreviewDraft {
    Flat(FlatPreview),
    Stored(StoredPreview),
}

impl PreviewDraft {
    /// The installed selection's revision the draft was built from, if it
    /// used one. A preview built from an older selection is not one of the
    /// draft under a newer selection.
    pub fn selection_revision(&self) -> Option<u64> {
        match self {
            Self::Flat(flat) => flat.selection_revision,
            Self::Stored(stored) => stored.selection_revision,
        }
    }

    fn params(&self) -> Map<String, Value> {
        match self {
            Self::Flat(flat) => flat.draft.params(),
            Self::Stored(stored) => {
                let mut params = Map::new();
                params.insert("digest".into(), json!(stored.digest.as_str()));
                if let Some(body) = &stored.body {
                    params.insert("body".into(), wire(body));
                }
                if let Some(prompt) = &stored.prompt {
                    params.insert("prompt".into(), json!(prompt));
                }
                if let Some(requires) = &stored.requires {
                    params.insert("requires".into(), wire(requires));
                }
                if let Some(summary) = &stored.summary {
                    params.insert("summary".into(), json!(summary));
                }
                if let Some(title) = &stored.title {
                    params.insert("title".into(), json!(title));
                }
                params
            }
        }
    }
}

// --- What it is rendered against ------------------------------------------------

/// A made-up context for the template to render against: the model, the
/// harness, the tools and the rest, as a JSON object. The service checks
/// its members; this module checks only that it is an object. It is the
/// person's own data and is never logged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SampleContext(Map<String, Value>);

impl SampleContext {
    /// A context from a JSON object; anything else is none.
    pub fn new(context: Value) -> Option<Self> {
        match context {
            Value::Object(members) => Some(Self(members)),
            _ => None,
        }
    }

    pub fn members(&self) -> &Map<String, Value> {
        &self.0
    }
}

/// A head Fonso, by its agent id, whose own live context a preview
/// renders against.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct AgentId(String);

impl AgentId {
    pub fn new(id: &str) -> Option<Self> {
        (!id.is_empty()).then(|| Self(id.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A default is requested explicitly, not inferred from a missing choice.
/// An empty sample would ask the service to render with no values instead.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Default(Target),
    Sample {
        context: SampleContext,
        target: Target,
    },
    Agent(AgentId),
}

/// Why no source could be chosen. No request is built.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceRejected {
    /// Neither a sample context nor a Fonso was given.
    Neither,
    /// Both a sample context and a Fonso were given; a preview renders
    /// against one.
    Both,
    /// A Fonso was named for a quick session. A named Fonso is a head,
    /// and its context is never a quick session's.
    AgentForQuickSession,
}

impl Source {
    /// The one explicit source among what the person gave, for `target`.
    pub fn choose(
        sample: Option<SampleContext>,
        agent: Option<AgentId>,
        target: Target,
    ) -> Result<Self, SourceRejected> {
        match (sample, agent) {
            (None, None) => Err(SourceRejected::Neither),
            (Some(_), Some(_)) => Err(SourceRejected::Both),
            (Some(context), None) => Ok(Self::Sample { context, target }),
            (None, Some(agent)) => match target {
                Target::Head => Ok(Self::Agent(agent)),
                Target::QuickSession => Err(SourceRejected::AgentForQuickSession),
            },
        }
    }

    /// The kind of agent the preview renders for.
    pub fn target(&self) -> Target {
        match self {
            Self::Default(target) | Self::Sample { target, .. } => *target,
            Self::Agent(_) => Target::Head,
        }
    }
}

// --- The request ------------------------------------------------------------------

/// One `persona.preview` request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewRequest {
    draft: PreviewDraft,
    source: Source,
    option_values: Option<BTreeMap<String, String>>,
}

impl PreviewRequest {
    /// `option_values` maps option ids to the value ids the person picked;
    /// `None` picks nothing and the service takes each option's default.
    /// A picked value is sent as given, even when it is the default, and
    /// option ids aren't checked against the draft's own options: a base
    /// the draft builds on declares options too.
    pub fn new(
        draft: PreviewDraft,
        source: Source,
        option_values: Option<BTreeMap<String, String>>,
    ) -> Self {
        Self {
            draft,
            source,
            option_values,
        }
    }

    pub fn op(&self) -> Op {
        Op::CorePersonaPreview
    }

    pub fn draft(&self) -> &PreviewDraft {
        &self.draft
    }

    pub fn source(&self) -> &Source {
        &self.source
    }

    pub fn option_values(&self) -> Option<&BTreeMap<String, String>> {
        self.option_values.as_ref()
    }

    /// The request's parameters, members in name order as the service's
    /// recordings have them.
    pub fn params(&self) -> Value {
        let mut params = self.draft.params();
        match &self.source {
            Source::Default(_) => {}
            Source::Sample { context, .. } => {
                params.insert("context".into(), Value::Object(context.0.clone()));
            }
            Source::Agent(agent) => {
                params.insert("agent_id".into(), json!(agent.as_str()));
            }
        }
        if self.source.target() == Target::QuickSession {
            params.insert("target".into(), json!(Target::QuickSession.as_str()));
        }
        if let Some(values) = &self.option_values {
            params.insert("option_values".into(), json!(values));
        }
        let mut params = Value::Object(params);
        params.sort_all_objects();
        params
    }

    /// The request body as it goes out.
    pub fn body(&self) -> Vec<u8> {
        crate::wire::request(self.op(), &self.params()).2
    }
}

/// A typed member as JSON. Every type written here serializes to a value.
fn wire(value: &impl serde::Serialize) -> Value {
    serde_json::to_value(value).expect("a persona member encodes")
}
