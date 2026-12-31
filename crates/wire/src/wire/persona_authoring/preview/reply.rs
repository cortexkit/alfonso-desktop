//! The reply of `persona.preview`, read and checked against the request.
//!
//! A reply is one of two things. Rendered instructions come with no
//! diagnostics and with the ids of the options the prompt used and didn't
//! use. Diagnostics come with no instructions, and with those ids only when
//! the service could work them out (`null` when the template didn't parse).
//! Any other combination, a member left out, or a reply that echoes another
//! target or source than the request's is malformed, and is neither. A
//! refusal is neither too: it is a [`Failure::Refused`]. Empty instructions
//! are instructions; nothing is concluded from their text.
//!
//! Everything the reply says about the template's vocabulary and the
//! context it rendered against is kept as sent. A vocabulary that is a
//! reference into somewhere else (`{"$ref": ..}`) is not a vocabulary and
//! makes the reply malformed. The compiled persona's options are read when
//! the reply lists them and checked as [`super::CompiledOptions`] says; a
//! reply without them leaves them unknown. Other members a later service
//! adds beside these are passed over.

use std::collections::BTreeMap;
use std::fmt;
use std::marker::PhantomData;

use serde::{Deserialize, Deserializer, de};
use subc_client_rs::CallError;

use super::super::super::Op;
use super::super::{Diagnostic, Failure, Object, nullable, present, success};
use super::{CompiledOptions, PreviewRequest, SampleContext, Source, Target};

// --- What the reply holds -------------------------------------------------------

/// A JSON object whose keys are data, such as context key names, in key
/// order. A key given twice is refused rather than one value silently
/// replacing the other.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Members<V>(pub BTreeMap<String, V>);

impl<'de, V: Deserialize<'de>> Deserialize<'de> for Members<V> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Read<V>(PhantomData<V>);

        impl<'de, V: Deserialize<'de>> de::Visitor<'de> for Read<V> {
            type Value = Members<V>;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("an object")
            }

            fn visit_map<M: de::MapAccess<'de>>(self, mut map: M) -> Result<Members<V>, M::Error> {
                let mut members = BTreeMap::new();
                while let Some(key) = map.next_key::<String>()? {
                    let value = map.next_value::<V>()?;
                    if members.insert(key, value).is_some() {
                        return Err(de::Error::custom("a key given twice"));
                    }
                }
                Ok(Members(members))
            }
        }

        deserializer.deserialize_map(Read(PhantomData))
    }
}

/// The context keys the preview rendered against, by group (`tools`,
/// `mcp`, `harness.capabilities`, ..): each key's value type as the service
/// names it (`boolean`, `map`, ..).
pub type ContextKeys = Members<Members<String>>;

/// What a prompt's template may refer to for the preview's target, and the
/// rules for writing those references.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(from = "Object<VocabularyFields>")]
pub struct Vocabulary {
    pub entries: Vec<VocabularyEntry>,
    /// The rules for writing keys, by rule name, as the service words them.
    pub key_rules: Members<String>,
    /// How a reference to a value that isn't there reads, in the service's
    /// words.
    pub undefined_rule: String,
    /// The groups the entries fall in, in the order to show them, listing
    /// only groups with entries for the served template kind. `None` from
    /// a service that doesn't name its groups yet.
    pub categories: Option<Vec<Category>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VocabularyFields {
    // Left out by a service from before the groups were named; never null.
    #[serde(default, deserialize_with = "present")]
    categories: Option<Vec<Category>>,
    entries: Vec<VocabularyEntry>,
    key_rules: Members<String>,
    undefined_rule: String,
}

impl From<Object<VocabularyFields>> for Vocabulary {
    fn from(Object(fields): Object<VocabularyFields>) -> Self {
        Self {
            entries: fields.entries,
            key_rules: fields.key_rules,
            undefined_rule: fields.undefined_rule,
            categories: fields.categories,
        }
    }
}

/// One group of the vocabulary as the service names it: the id entries
/// refer to it by, its title and a sentence on what it holds.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(from = "Object<CategoryFields>")]
pub struct Category {
    pub id: String,
    pub title: String,
    pub summary: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CategoryFields {
    id: String,
    summary: String,
    title: String,
}

impl From<Object<CategoryFields>> for Category {
    fn from(Object(fields): Object<CategoryFields>) -> Self {
        Self {
            id: fields.id,
            title: fields.title,
            summary: fields.summary,
        }
    }
}

/// One thing a template may refer to: its path pattern
/// (`options.<option_id>`), its value type, the kinds of agent that have
/// it, whether it may be `null` or not there at all, and, when the service
/// gives one, a note on when it is there, its title and the id of the
/// group it falls in.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(from = "Object<EntryFields>")]
pub struct VocabularyEntry {
    pub availability: Option<String>,
    pub can_be_undefined: bool,
    pub kinds: Vec<String>,
    pub nullable: bool,
    pub pattern: String,
    /// The member `type`.
    pub value_type: String,
    /// What the entry is called, as the service words it; `None` from a
    /// service that doesn't title its entries yet.
    pub title: Option<String>,
    /// The id of the group in [`Vocabulary::categories`] the entry falls
    /// in; `None` from a service that doesn't group its entries yet.
    pub category: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EntryFields {
    #[serde(default, deserialize_with = "present")]
    availability: Option<String>,
    can_be_undefined: bool,
    // Left out by a service from before the groups were named; never null.
    #[serde(default, deserialize_with = "present")]
    category: Option<String>,
    kinds: Vec<String>,
    nullable: bool,
    pattern: String,
    // Left out by a service from before entries were titled; never null.
    #[serde(default, deserialize_with = "present")]
    title: Option<String>,
    #[serde(rename = "type")]
    value_type: String,
}

impl From<Object<EntryFields>> for VocabularyEntry {
    fn from(Object(fields): Object<EntryFields>) -> Self {
        Self {
            availability: fields.availability,
            can_be_undefined: fields.can_be_undefined,
            kinds: fields.kinds,
            nullable: fields.nullable,
            pattern: fields.pattern,
            value_type: fields.value_type,
            title: fields.title,
            category: fields.category,
        }
    }
}

/// Where the context a preview rendered against came from, as the service
/// echoes it: the service default, the request's sample or a Fonso's own.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "Object<ContextSourceFields>")]
pub enum ContextSource {
    Default,
    Sample,
    Agent { agent_id: String },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ContextSourceFields {
    #[serde(default, deserialize_with = "present")]
    agent_id: Option<String>,
    kind: String,
}

impl TryFrom<Object<ContextSourceFields>> for ContextSource {
    type Error = String;

    fn try_from(Object(fields): Object<ContextSourceFields>) -> Result<Self, String> {
        match (fields.kind.as_str(), fields.agent_id) {
            ("default", None) => Ok(Self::Default),
            ("sample", None) => Ok(Self::Sample),
            ("agent", Some(agent_id)) => Ok(Self::Agent { agent_id }),
            _ => Err("not a preview’s context source".into()),
        }
    }
}

/// What the template came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The instructions the persona would get, possibly empty, with the
    /// ids of the options the prompt used and of those it didn't.
    Rendered {
        instructions: String,
        referenced: Vec<String>,
        unreferenced: Vec<String>,
    },
    /// The problems that kept the template from rendering, at least one.
    /// The option ids are `None` when the service couldn't work them out,
    /// as when the template didn't parse.
    Diagnosed {
        errors: Vec<Diagnostic>,
        referenced: Option<Vec<String>>,
        unreferenced: Option<Vec<String>>,
    },
}

/// One preview the service answered for the request it was read against.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preview {
    target: Target,
    context_source: ContextSource,
    default_context: Option<SampleContext>,
    context_keys: ContextKeys,
    vocabulary: Vocabulary,
    outcome: Outcome,
    options: Option<CompiledOptions>,
}

impl Preview {
    pub fn target(&self) -> Target {
        self.target
    }

    pub fn context_source(&self) -> &ContextSource {
        &self.context_source
    }

    /// Only the default for a head is a reusable sample. A quick session
    /// reports a reduced view and a named Fonso's own setup stays private.
    pub fn default_context(&self) -> Option<&SampleContext> {
        self.default_context.as_ref()
    }

    pub fn context_keys(&self) -> &ContextKeys {
        &self.context_keys
    }

    pub fn vocabulary(&self) -> &Vocabulary {
        &self.vocabulary
    }

    pub fn outcome(&self) -> &Outcome {
        &self.outcome
    }

    /// The compiled persona's options in compiled order, or `None` when
    /// the reply didn't list them (a service from before they were added):
    /// unknown, which is not the same as none.
    pub fn options(&self) -> Option<&CompiledOptions> {
        self.options.as_ref()
    }

    /// The rendered instructions, or `None` when the template had problems.
    pub fn instructions(&self) -> Option<&str> {
        match &self.outcome {
            Outcome::Rendered { instructions, .. } => Some(instructions),
            Outcome::Diagnosed { .. } => None,
        }
    }

    /// The template's problems; none when it rendered.
    pub fn diagnostics(&self) -> &[Diagnostic] {
        match &self.outcome {
            Outcome::Rendered { .. } => &[],
            Outcome::Diagnosed { errors, .. } => errors,
        }
    }
}

// --- Reading it ---------------------------------------------------------------------

/// `instructions` and the option ids may be `null`, not absent. Earlier
/// services omit `options` or `context`; neither may be `null`.
#[derive(Deserialize)]
struct PreviewFields {
    #[serde(default, deserialize_with = "present")]
    context: Option<Members<serde_json::Value>>,
    context_keys: ContextKeys,
    context_source: ContextSource,
    errors: Vec<Diagnostic>,
    #[serde(deserialize_with = "nullable")]
    instructions: Option<String>,
    #[serde(default, deserialize_with = "present")]
    options: Option<CompiledOptions>,
    #[serde(deserialize_with = "nullable")]
    referenced: Option<Vec<String>>,
    target: Target,
    #[serde(deserialize_with = "nullable")]
    unreferenced: Option<Vec<String>>,
    vocabulary: Vocabulary,
}

/// The reply to `request`, or why there is none. A refusal keeps its code
/// and typed detail; a body that isn't one preview of what was asked is
/// malformed.
pub fn preview_reply(
    request: &PreviewRequest,
    reply: Result<&[u8], &CallError>,
) -> Result<Preview, Failure> {
    let op = request.op();
    let bytes = reply.map_err(|error| Failure::from_call(op, error))?;
    let PreviewFields {
        context,
        context_keys,
        context_source,
        errors,
        instructions,
        options,
        referenced,
        target,
        unreferenced,
        vocabulary,
    } = success(op, bytes)?;
    if target != request.source().target() {
        return Err(mismatch(op, "another target"));
    }
    let same_source = match request.source() {
        Source::Default(_) => context_source == ContextSource::Default,
        Source::Sample { .. } => context_source == ContextSource::Sample,
        Source::Agent(agent) => {
            matches!(&context_source, ContextSource::Agent { agent_id } if agent_id == agent.as_str())
        }
    };
    if !same_source {
        return Err(mismatch(op, "another context source"));
    }
    let default_context = if context_source == ContextSource::Default {
        let Members(members) = context.ok_or_else(|| mismatch(op, "missing default context"))?;
        if members.contains_key("options") {
            return Err(mismatch(op, "option values inside the default context"));
        }
        match target {
            Target::Head => {
                SampleContext::new(serde_json::Value::Object(members.into_iter().collect()))
            }
            Target::QuickSession => None,
        }
    } else {
        None
    };
    if options
        .as_ref()
        .is_some_and(|options| !options.fits(request.draft()))
    {
        return Err(mismatch(op, "options local to another persona"));
    }
    let outcome = match (errors.is_empty(), instructions, referenced, unreferenced) {
        (true, Some(instructions), Some(referenced), Some(unreferenced)) => Outcome::Rendered {
            instructions,
            referenced,
            unreferenced,
        },
        (false, None, referenced, unreferenced) => Outcome::Diagnosed {
            errors,
            referenced,
            unreferenced,
        },
        _ => return Err(mismatch(op, "neither instructions nor diagnostics")),
    };
    Ok(Preview {
        target,
        context_source,
        default_context,
        context_keys,
        vocabulary,
        outcome,
        options,
    })
}

/// A success body that disagrees with what was asked. Only what kind of
/// disagreement is logged: the reply holds the instructions, and the
/// request the prompt and the sample context.
fn mismatch(op: Op, what: &str) -> Failure {
    crate::log_line!("prefrontal {}: {what}", op.name());
    Failure::Malformed
}
