//! Which models the model dialog offers for a setting and how the setting
//! stores the one chosen, from what the setting has to do with models
//! ([`Models`]). A setting that has nothing to do with them, or whose own
//! list isn't one of models, keeps the plain control its schema asks for.

use std::collections::BTreeSet;

use serde_json::Value;

use super::super::editing::known_field;
use super::{Offer, usable};
use crate::wire::head_model::Billing;
use crate::wire::model_names;
use crate::wire::settings::{Field, Models, Schema};

/// The model Voice and Media holds a call with, by its module and its path.
const CALL_MODEL: (&str, &str) = ("colliculus", "/call_model");
pub const SPEECH_MODEL: (&str, &str) = ("colliculus", "/voice_message_model");

/// The models one setting takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Any model AI Model Routing lists on this computer.
    Any,
    /// Only the models the setting's own schema lists, in its order and by
    /// its titles.
    Closed(Vec<Offer>),
    /// The models Routing lists for this one provider.
    Of(String),
    /// Any model Routing lists, whichever provider has it.
    Id,
}

impl Kind {
    /// The kind of the setting at `path`, which may be an item of a list or
    /// stand inside a map's entry. None for a setting that isn't one for a
    /// model.
    pub fn at(schema: &Schema, path: &str) -> Option<Self> {
        Self::of(path, known_field(schema, path)?)
    }

    /// The kind of the items of the list at `path`.
    pub fn of_items(schema: &Schema, path: &str) -> Option<Self> {
        Self::of(path, known_field(schema, path)?.items.as_deref()?)
    }

    /// The kind of `field`, which stands at `path` or is what the list there
    /// holds.
    pub fn of(path: &str, field: &Field) -> Option<Self> {
        match field.models()? {
            Models::Any { .. } => Some(Self::Any),
            Models::Listed => closed(field, path == SPEECH_MODEL.1).map(Self::Closed),
            Models::OfProvider => provider_of(path).map(Self::Of),
            Models::Id => Some(Self::Id),
            Models::Keys { .. } => None,
        }
    }

    /// What the setting stores for `offer`, byte for byte: the model's id
    /// alone where the setting names no provider or stands in one's own
    /// settings, else the provider, a slash and the id.
    pub fn written(&self, offer: &Offer) -> String {
        match self {
            Self::Of(_) | Self::Id => offer.model.clone(),
            Self::Closed(_) if offer.provider.is_empty() => offer.model.clone(),
            Self::Any | Self::Closed(_) => offer.value(),
        }
    }

    /// The model the setting holds as `text`, by the catalog id its name is
    /// looked up under. None for text whose provider nothing says.
    pub fn name_id(&self, text: &str) -> Option<String> {
        match self {
            Self::Of(provider) => (!text.is_empty()).then(|| model_names::id(text, Some(provider))),
            Self::Any | Self::Closed(_) => key_name_id(text),
            Self::Id => None,
        }
    }
}

/// Whether `field`, a setting for a model or a map keyed by them, also takes
/// one thinking level of a model.
pub fn takes_level(field: &Field) -> bool {
    matches!(
        field.models(),
        Some(Models::Any { levels: true } | Models::Keys { levels: true })
    )
}

/// The task's name in a model order or a project pin. Paths are JSON
/// pointers, but Routing needs the original consumer id.
pub fn task(module: &str, path: &str) -> Option<String> {
    if module != "striatum" {
        return None;
    }
    let mut parts = path.strip_prefix("/consumers/")?.split('/');
    let consumer = parts.next().filter(|s| !s.is_empty())?;
    match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some("ladder"), None, None, None) | (Some("projects"), Some(_), Some("pin"), None) => {
            Some(consumer.replace("~1", "/").replace("~0", "~"))
        }
        _ => None,
    }
}

/// The catalog id for the name of the model that `key`, a
/// `provider/model` text, stands for: only its first slash separates.
pub fn key_name_id(key: &str) -> Option<String> {
    let (provider, model) = key.split_once('/')?;
    (!provider.is_empty() && !model.is_empty()).then(|| model_names::id(model, Some(provider)))
}

/// A malformed or repeated value keeps the ordinary menu rather than
/// silently dropping one of the choices. Automatic names no provider.
fn closed(field: &Field, speech: bool) -> Option<Vec<Offer>> {
    let offers = field
        .choices
        .iter()
        .zip(&field.choice_titles)
        .map(|(value, title)| {
            let value = value.as_str()?;
            if speech && value == "automatic" {
                return Some(Offer {
                    provider: String::new(),
                    model: value.into(),
                    billing: Billing::Unknown,
                    title: title.clone(),
                });
            }
            let (provider, model) = value.split_once('/')?;
            usable(provider, model).then(|| Offer {
                provider: provider.to_owned(),
                model: model.to_owned(),
                billing: Billing::Unknown,
                title: title.clone(),
            })
        })
        .collect::<Option<Vec<_>>>()?;
    let once: BTreeSet<&str> = field.choices.iter().filter_map(Value::as_str).collect();
    (once.len() == offers.len()).then_some(offers)
}

/// The provider in whose own settings `path` stands, as the person wrote it:
/// the key of the outermost map, which holds each provider's settings.
fn provider_of(path: &str) -> Option<String> {
    let provider = path.split('/').nth(2)?;
    let provider = provider.replace("~1", "/").replace("~0", "~");
    (!provider.is_empty()).then_some(provider)
}

/// The catalog alone does not distinguish a missing key from a model
/// that is still loading. The person can still choose it for later.
pub fn availability_note(
    (module, path): (&str, &str),
    offer: &Offer,
    now: Option<&BTreeSet<String>>,
) -> Option<String> {
    if !matches!((module, path), CALL_MODEL | SPEECH_MODEL)
        || offer.provider.is_empty()
        || now?.contains(&offer.value())
    {
        return None;
    }
    Some("Unavailable right now".to_owned())
}

/// The setting's schema supplies model names. The readiness reply may name
/// newer models, but cannot add a choice the setting would refuse.
pub fn speech_note(
    engines: &crate::wire::voice::engines::Engines,
    offer: &Offer,
    offers: &[Offer],
) -> Option<String> {
    use crate::wire::voice::engines::State;
    if offer.provider.is_empty() {
        let value = engines.automatic()?;
        let row = offers.iter().find(|row| row.value() == value)?;
        let name = row.title.as_deref().unwrap_or(&row.model);
        return Some(format!("Now: {name}"));
    }
    Some(
        match engines.state(&offer.value())? {
            State::Ready => return None,
            State::NeedsKey => "Needs a key",
            State::SignInAgain => "Sign in again",
            State::NotInstalled | State::Downloadable => "Not installed",
            State::Unavailable => "Unavailable right now",
        }
        .to_owned(),
    )
}

/// Said in the list's place when Routing lists none of the provider's
/// models.
pub fn none_of(provider: &str) -> String {
    let provider = crate::analytics::provider_name(provider);
    format!("No {provider} models available on this computer.")
}

#[cfg(test)]
mod tests;
