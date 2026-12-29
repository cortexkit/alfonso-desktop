//! What a setting has to do with models: whether it holds one, how it stores
//! it, or that a map's keys are models. A module says so with a mark in its
//! schema. A setting whose module can't mark it, or marks less than there is
//! to say, is known here by its module and its path ([`KNOWN`]). Both come
//! out as one [`Models`], so nothing that shows or changes a setting can
//! tell which of the two named it.

use super::{Field, FieldKind};

/// What a setting, or the keys of a map, have to do with models.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Models {
    /// Any model, stored as `provider/model`. With `levels` it also takes
    /// one thinking level of a model, written after it, which no list of
    /// models offers.
    Any { levels: bool },
    /// One of the models the schema lists as the constants of a `oneOf`.
    Listed,
    /// A model of the provider whose settings this stands in, stored by its
    /// id alone.
    OfProvider,
    /// A model by its id alone, which counts for every provider that has it.
    Id,
    /// The map's keys are models, each as `provider/model`, `levels` as for
    /// [`Self::Any`].
    Keys { levels: bool },
}

/// The settings known by their place, each by its module and its path. A `*`
/// in a path stands for any key of a map or any item of a list. A path the
/// module's schema doesn't have, or has with another shape, changes nothing.
///
/// Voice and Media's schema can't mark its call model: the library it is
/// built with takes only the marks it knows, and none of them is for a
/// setting that lists its own models. AI Model Routing marks a consumer's
/// pin and the keys of its limits by model. The rest of its settings for
/// models have no mark, or none that says what they store.
const KNOWN: &[(&str, &str, Models)] = &[
    ("colliculus", "/call_model", Models::Listed),
    ("colliculus", "/voice_message_model", Models::Listed),
    (
        "striatum",
        "/consumers/*/pin/model",
        Models::Any { levels: false },
    ),
    (
        "striatum",
        "/consumers/*/projects/*/pin",
        Models::Any { levels: true },
    ),
    (
        "striatum",
        "/consumers/*/ladder/*",
        Models::Any { levels: true },
    ),
    (
        "striatum",
        "/concurrency/models",
        Models::Keys { levels: false },
    ),
    ("striatum", "/models", Models::Keys { levels: true }),
    ("striatum", "/providers/*/models/*", Models::OfProvider),
    (
        "striatum",
        "/providers/*/accounts/floors/*/model",
        Models::OfProvider,
    ),
    ("striatum", "/accounts/floors/*/model", Models::Id),
];

/// The mark of a setting that holds a model, and of a map keyed by models.
const MARK: &str = "model_ref";

impl Field {
    /// What this setting has to do with models: as known by its place, else
    /// as its module marks it. None for any other setting, for a mark this
    /// app doesn't know and for one on a shape it can't stand for.
    pub fn models(&self) -> Option<Models> {
        self.known_models
            .or_else(|| self.marked_models())
            .filter(|models| self.can_be(*models))
    }

    fn marked_models(&self) -> Option<Models> {
        if self.kind == FieldKind::Object {
            let keys = self.annotations.get("x-ck-key-kind")?.as_str()?;
            return (keys == MARK).then_some(Models::Keys { levels: false });
        }
        if self.ck_kind.as_deref() != Some(MARK) {
            return None;
        }
        Some(if self.names_its_choices() {
            Models::Listed
        } else {
            Models::Any { levels: false }
        })
    }

    /// Whether the values are the constants of a `oneOf`, which can give each
    /// a title. An `enum` can't.
    fn names_its_choices(&self) -> bool {
        !self.choices.is_empty() && self.choice_titles.len() == self.choices.len()
    }

    fn can_be(&self, models: Models) -> bool {
        match models {
            Models::Keys { .. } => self.kind == FieldKind::Object,
            Models::Listed => self.kind == FieldKind::String && self.names_its_choices(),
            Models::Any { .. } => self.kind == FieldKind::String,
            Models::OfProvider | Models::Id => {
                self.kind == FieldKind::String && self.choices.is_empty()
            }
        }
    }
}

/// Notes on `fields`, the settings of `module`, which of them [`KNOWN`]
/// names.
pub(super) fn note_known(module: &str, fields: &mut [Field]) {
    for (_, path, models) in KNOWN.iter().filter(|(of, ..)| *of == module) {
        let names: Vec<&str> = path.split('/').skip(1).collect();
        note(fields, "", &names, *models);
    }
}

/// Notes `models` on what stands at `names` under `fields`, the members of
/// the object whose own pointer is `under`.
fn note(fields: &mut [Field], under: &str, names: &[&str], models: Models) {
    let Some((name, rest)) = names.split_first() else {
        return;
    };
    let pointer = format!("{under}/{name}");
    if let Some(field) = fields.iter_mut().find(|field| field.pointer == pointer) {
        note_at(field, rest, models);
    }
}

fn note_at(field: &mut Field, names: &[&str], models: Models) {
    match names.split_first() {
        None => field.known_models = Some(models),
        Some((&"*", rest)) => {
            let entries = field.pattern_properties.values_mut();
            let shared = [&mut field.items, &mut field.additional_properties];
            let shared = shared.into_iter().flatten().map(|field| &mut **field);
            for template in shared.chain(entries) {
                note_at(template, rest, models);
            }
        }
        Some(_) => {
            let under = field.pointer.clone();
            note(&mut field.children, &under, names, models);
        }
    }
}

#[cfg(test)]
mod tests;
