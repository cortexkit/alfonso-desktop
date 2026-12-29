//! How a map keyed by models shows its saved entries: each model by its
//! name with its provider beside it, as the model catalog names it, and
//! by its exact key wherever the name is unknown or two keys would read
//! alike. The exact key is always what a screen reader and the pointer
//! resting on the row give. Nothing here changes a saved key.

use std::collections::HashMap;

use alfonso_core::analytics::provider_name;
use alfonso_core::panes::settings::Page;
use alfonso_core::panes::settings::editing::{self, model_keys};
use alfonso_core::panes::settings::rows;
use alfonso_core::wire::model_names::{self, Names};
use rune::{El, row};

use super::super::{key_for, views};
use crate::dialog::model::say;
use crate::palette::Palette;
use crate::state::{App, WindowId};
use crate::ui::scale::{BODY, HEADING, S10, TEXT, TITLE};

/// The heading over a map's entries for single models, beside the button
/// that adds one.
pub(in crate::panes::settings) const OVERRIDES: &str = "Model overrides";
/// The title of the entry that covers every model without its own.
pub(in crate::panes::settings) const DEFAULT: &str = "Default";
/// What that entry says beside its title: on the page of percentages a
/// model's own threshold overrides, and on any other.
const DEFAULT_THRESHOLD: &str = "For models without their own threshold";
const DEFAULT_SETTING: &str = "For models without their own setting";

/// What the Default entry says beside its title.
pub(in crate::panes::settings) fn default_caption(percent: bool) -> &'static str {
    if percent {
        DEFAULT_THRESHOLD
    } else {
        DEFAULT_SETTING
    }
}

/// How one saved key reads: the model's name and its provider's, when
/// the catalog names the model and no other key of the map reads alike.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::panes::settings) struct Label {
    pub(in crate::panes::settings) name: String,
    pub(in crate::panes::settings) provider: String,
    /// The provider's id, whose mark the row shows.
    pub(in crate::panes::settings) provider_id: String,
}

/// The catalog id the names of the model a saved key stands for are read
/// under: its provider, the first part of the key, and its model, the
/// rest. A key with no provider part has none.
fn name_id(key: &str) -> Option<String> {
    let (provider, model) = key.split_once('/')?;
    (!provider.is_empty() && !model.is_empty()).then(|| model_names::id(model, Some(provider)))
}

/// How each of `keys` reads, in their order: None for a key whose name
/// the catalog hasn't given, and for keys that would read alike, so each
/// of those shows its exact key.
pub(in crate::panes::settings) fn labels(names: &Names, keys: &[String]) -> Vec<Option<Label>> {
    let labels: Vec<Option<Label>> = keys
        .iter()
        .map(|key| {
            let (provider, _) = key.split_once('/')?;
            let name = names.get(&name_id(key)?)?.as_ref()?;
            Some(Label {
                name: name.name.clone(),
                provider: provider_name(provider),
                provider_id: provider.to_owned(),
            })
        })
        .collect();
    let mut alike: HashMap<(String, String), usize> = HashMap::new();
    for label in labels.iter().flatten() {
        *alike
            .entry((label.name.to_lowercase(), label.provider.to_lowercase()))
            .or_default() += 1;
    }
    labels
        .into_iter()
        .map(|label| {
            label.filter(|label| {
                alike[&(label.name.to_lowercase(), label.provider.to_lowercase())] == 1
            })
        })
        .collect()
}

/// The start of a saved entry's row: the provider's mark, the model's
/// name and its provider, or the exact key where the name is unknown or
/// ambiguous.
pub(in crate::panes::settings) fn entry_title(p: &Palette, key: &str, label: Option<&Label>) -> El {
    let provider = label.map_or_else(
        || key.split_once('/').map_or("", |(provider, _)| provider),
        |label| label.provider_id.as_str(),
    );
    let name = label.map_or(key, |label| label.name.as_str());
    row()
        .min_w(0.)
        .grow(1.)
        .shrink()
        .gap(S10)
        .center_y()
        .help(key)
        .child(crate::dialog::model::mark(provider, p.ink_2).shrink_by(0.))
        .child(say(name, BODY, p.ink).min_w(0.).shrink().truncate())
        .children(label.map(|label| {
            say(label.provider.as_str(), TEXT, p.ink_3)
                .min_w(0.)
                .shrink()
                .truncate()
        }))
}

/// The title of the entry that covers every model without its own.
pub(in crate::panes::settings) fn default_title(p: &Palette) -> El {
    say(DEFAULT, TITLE, p.ink)
}

/// The heading over a map's entries for single models.
pub(in crate::panes::settings) fn heading(p: &Palette) -> El {
    say(OVERRIDES, HEADING, p.ink)
        .role("heading")
        .min_w(0.)
        .shrink()
        .truncate()
}

/// The catalog ids of the models the map keyed by models on window
/// `window`'s page holds, whose names its rows show.
pub(super) fn named_ids(s: &App, window: WindowId) -> Vec<String> {
    let Page::Values(module, path) = &views(s, window).page else {
        return Vec::new();
    };
    let Some(key) = key_for(s, window) else {
        return Vec::new();
    };
    let Some(Ok(schema)) = s.data.settings.schemas.get(module) else {
        return Vec::new();
    };
    let Some(columns) = editing::known_field(schema, path)
        .filter(|field| {
            matches!(
                alfonso_core::panes::settings::forms::form(
                    field,
                    alfonso_core::panes::settings::forms::Position::Row
                ),
                alfonso_core::panes::settings::forms::Form::Map(map) if map.model_keys
            )
        })
        .map(|_| model_keys::model_columns(schema, &key.level, path))
    else {
        return Vec::new();
    };
    let paths: Vec<String> = match columns {
        Some(columns) => columns.into_iter().map(|column| column.path).collect(),
        None => vec![path.clone()],
    };
    let Some(shown) =
        crate::source::settings_reads::Driver::level_reads(&s.data).shown(&s.data.settings, &key)
    else {
        return Vec::new();
    };
    let mut ids = Vec::new();
    for path in paths {
        if let Some(serde_json::Value::Object(entries)) = shown.effective.pointer(&path) {
            ids.extend(
                entries
                    .keys()
                    .filter(|key| key.as_str() != rows::EVERY_OTHER)
                    .filter_map(|key| name_id(key)),
            );
        }
    }
    ids.sort();
    ids.dedup();
    ids
}
