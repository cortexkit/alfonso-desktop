//! Scenes of the Settings model choice: the dialog that adds a model to a
//! map keyed by models, and the page of such a map. Eight of them pair with
//! reference pictures, which aren't in the repository, by the reference
//! pictures' own names: `all`, `search`, `error`, `page`, `preset`,
//! `tokens`, `table` and `table-workspace`, drawn at 980×640 as those are
//! (the page's reference picture is 980×820). The rest stress what no
//! picture draws: models still being read, none on this computer, Routing
//! refusing, a list missing one runner's models, a search with no match,
//! long names, a list narrowed by the search or to one provider with the
//! pay-per-token switch on, saved entries this computer doesn't offer, and
//! each of the four value-row layouts beside the notice that some models
//! couldn't be checked.
//!
//! A scene reads and sends nothing: Routing's two answers and the models'
//! names are given here. The models, values and names are samples made up
//! for the scenes. The words of Magic Context's maps are its pinned
//! schema's own, but for the reasoning tokens' short title, which the
//! picture's synthetic declaration gives; the table is the pinned display
//! hints' own.

use std::io;

use alfonso_core::panes::settings::Page;
use alfonso_core::panes::settings::depth::Depth;
use alfonso_core::panes::settings::models::{Failure, Offer, RUNNERS, Settled, settle};
use alfonso_core::wire::head_model::{Billing, ChoicesError};
use alfonso_core::wire::model_names::{self, ModelName, Names};
use alfonso_core::wire::settings::{DraftKey, Level, Schema, Show, decode_schema};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::super::{models, sample};
use super::{capy, hints, set_keys};
use crate::source::settings_reads::{Driver, take_registry};
use crate::state::App;

const MC: &str = "magic-context";
pub(crate) const THRESHOLD: &str = "/execute_threshold_percentage";
pub(crate) const PRESETS: &str = "/prompt_surface/models";
pub(crate) const REASONING: &str = "/keep_reasoning_tokens";
pub(crate) const LIMITS: &str = "/output_limits";
pub(crate) const STREAMING: &str = "/streaming";
/// The two columns of the scene's own table with long words everywhere.
pub(crate) const LONG_LIMITS: &str = "/longest_output_limits";
#[cfg(test)]
pub(crate) const LONG_MODES: &str = "/longest_wording_modes";
/// The workspace the table's level picture is drawn at.
const WORKSPACE: &str = "w";

/// The map a scene adds to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Map {
    /// Magic Context's execute threshold: one percentage per model.
    Threshold,
    /// Magic Context's model prompt presets: one menu per model.
    Preset,
    /// Magic Context's kept reasoning tokens: one whole number per model.
    Tokens,
    /// The display hints' table: an output limit and a switch per model.
    Table,
    /// The same table at a workspace, which may set only the switch.
    TableWorkspace,
    /// A table of the scene's own with long words in every place a title,
    /// a note or a choice goes.
    Long,
}

impl Map {
    /// The map's pointer, which is also its page's.
    pub(crate) fn path(self) -> &'static str {
        match self {
            Self::Threshold => THRESHOLD,
            Self::Preset => PRESETS,
            Self::Tokens => REASONING,
            Self::Table | Self::TableWorkspace => LIMITS,
            Self::Long => LONG_LIMITS,
        }
    }

    /// The pointers of the map's columns, in the order the page declares
    /// them.
    #[cfg(test)]
    pub(crate) fn columns(self) -> &'static [&'static str] {
        match self {
            Self::Threshold => &[THRESHOLD],
            Self::Preset => &[PRESETS],
            Self::Tokens => &[REASONING],
            Self::Table | Self::TableWorkspace => &[LIMITS, STREAMING],
            Self::Long => &[LONG_LIMITS, LONG_MODES],
        }
    }
}

/// What a scene shows of the map.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum State {
    /// The map's page with no dialog over it.
    Page,
    /// The page with saved entries this computer's Routing doesn't list:
    /// an older spelling the catalog doesn't name, a model it names that
    /// isn't offered here, and two keys whose names read alike.
    Unavailable,
    /// The dialog over every model both runners list, one picked.
    All,
    /// A search for "claude opus" with the pay-per-token switch on.
    Search,
    /// One runner timed out and the other refused.
    Error,
    /// One runner refused beside one that lists nothing.
    Refused,
    /// Neither runner has answered yet.
    Loading,
    /// Both runners answered with no models.
    Empty,
    /// A search no model matches.
    NoMatch,
    /// One runner listed its models and the other timed out.
    Partial,
    /// A search that leaves a few models of several providers, with the
    /// pay-per-token switch on.
    NarrowSearch,
    /// The list narrowed to one provider charged by the token, with the
    /// pay-per-token switch on.
    NarrowProvider,
}

impl State {
    /// Whether the dialog shows over the page.
    pub(crate) fn dialog(self) -> bool {
        !matches!(self, Self::Page | Self::Unavailable)
    }

    /// Whether the dialog lists models.
    #[cfg(test)]
    pub(crate) fn listed(self) -> bool {
        matches!(
            self,
            Self::All
                | Self::Search
                | Self::NoMatch
                | Self::Partial
                | Self::NarrowSearch
                | Self::NarrowProvider
        )
    }
}

/// Every scene, by its name after `settings-model-`, with the map it adds
/// to and what it shows. `scenes.rs` registers each name.
pub(crate) const NAMED: &[(&str, Map, State)] = &[
    ("all", Map::Threshold, State::All),
    ("search", Map::Threshold, State::Search),
    ("error", Map::Threshold, State::Error),
    ("page", Map::Threshold, State::Page),
    ("preset", Map::Preset, State::All),
    ("tokens", Map::Tokens, State::All),
    ("table", Map::Table, State::All),
    ("table-workspace", Map::TableWorkspace, State::All),
    ("refused", Map::Threshold, State::Refused),
    ("loading", Map::Threshold, State::Loading),
    ("empty", Map::Threshold, State::Empty),
    ("no-match", Map::Threshold, State::NoMatch),
    ("partial", Map::Threshold, State::Partial),
    ("partial-preset", Map::Preset, State::Partial),
    ("partial-tokens", Map::Tokens, State::Partial),
    ("partial-table", Map::Table, State::Partial),
    (
        "partial-table-workspace",
        Map::TableWorkspace,
        State::Partial,
    ),
    ("long", Map::Long, State::All),
    ("narrow-search", Map::Long, State::NarrowSearch),
    ("narrow-provider", Map::Long, State::NarrowProvider),
    ("unavailable", Map::Threshold, State::Unavailable),
];

/// Draws the scene `name` of [`NAMED`].
pub(crate) fn named(s: &mut App, name: &str) {
    let Some((_, map, state)) = NAMED.iter().find(|(named, _, _)| *named == name) else {
        panic!("no model choice scene {name}");
    };
    show(s, *map, *state);
}

/// One model Routing lists: the runner listing it (0 for the first asked,
/// 1 for the second), its exact provider and model, whether it is charged
/// by the token, and the catalog's name for it, if the catalog has one.
type Listed = (
    usize,
    &'static str,
    &'static str,
    bool,
    Option<&'static str>,
);

/// The pictures' models.
const MODELS: &[Listed] = &[
    (
        0,
        "anthropic",
        "claude-fable-5-2",
        false,
        Some("Claude Fable 5.2"),
    ),
    (
        0,
        "anthropic",
        "claude-haiku-5-5",
        false,
        Some("Claude Haiku 5.5"),
    ),
    (
        0,
        "anthropic",
        "claude-opus-5-5",
        false,
        Some("Claude Opus 5.5"),
    ),
    (
        0,
        "anthropic",
        "claude-sonnet-5-5",
        false,
        Some("Claude Sonnet 5.5"),
    ),
    (
        0,
        "anthropic-api",
        "claude-opus-5-5",
        true,
        Some("Claude Opus 5.5"),
    ),
    (0, "openai", "gpt-6-luna", false, Some("GPT-6 Luna")),
    (0, "openai", "gpt-6.1-terra", false, Some("GPT-6.1 Terra")),
    (0, "openai", "gpt-6.2-sol", false, Some("GPT-6.2 Sol")),
    (0, "openai", "gpt-6.3-astra", false, Some("GPT-6.3 Astra")),
    (
        1,
        "google",
        "antigravity-claude-opus-5-5",
        false,
        Some("Claude Opus 5.5"),
    ),
    (
        1,
        "google",
        "antigravity-claude-sonnet-5-5",
        false,
        Some("Claude Sonnet 5.5"),
    ),
    (
        1,
        "google",
        "antigravity-gemini-4-carbon",
        false,
        Some("Gemini 4 Carbon"),
    ),
    (
        1,
        "google",
        "antigravity-gemini-4-hydrogen",
        false,
        Some("Gemini 4 Hydrogen"),
    ),
    (
        1,
        "google",
        "antigravity-gemini-4-neon",
        false,
        Some("Gemini 4 Neon"),
    ),
];

/// A provider whose name runs past the dialog's width, charged by the
/// token.
pub(crate) const LONG_PROVIDER: &str =
    "a-provider-whose-name-runs-on-and-on-far-past-the-width-of-any-settings-dialog";
/// A model the catalog has no name for, whose exact id is all a row can
/// show.
pub(crate) const LONG_UNNAMED: &str = "claude-opus-5-5-with-a-model-id-that-runs-far-past-the-edge-of-the-list-and-has-no-catalog-name";

/// The long names' models.
const LONG_MODELS: &[Listed] = &[
    (
        0,
        LONG_PROVIDER,
        "claude-opus-5-5-extended-thinking-preview",
        true,
        Some("Claude Opus 5.5 Extended Thinking Preview with an Unusually Long Catalog Name"),
    ),
    (
        0,
        LONG_PROVIDER,
        "gemini-4-carbon-experimental",
        true,
        Some("Gemini 4 Carbon Experimental Build for Very Long Context Windows"),
    ),
    (
        0,
        "anthropic",
        "claude-opus-5-5",
        false,
        Some("Claude Opus 5.5"),
    ),
    (0, "anthropic", LONG_UNNAMED, false, None),
    (
        1,
        "google",
        "antigravity-claude-opus-5-5-thinking-with-the-longest-budget",
        false,
        Some("Claude Opus 5.5 Thinking with the Longest Reasoning Budget Google Offers"),
    ),
    (
        1,
        "openrouter",
        "anthropic/claude-opus-5-5",
        true,
        Some("Claude Opus 5.5"),
    ),
];

/// The names of the saved entries the threshold's page shows, beside the
/// models Routing lists.
const SAVED: &[(&str, &str)] = &[
    ("openai/gpt-5.6-luna", "GPT-5.6 Luna"),
    ("openai/gpt-5.6-luna-fast", "GPT-5.6 Luna Fast"),
    ("openai/gpt-5.6-sol", "GPT-5.6 Sol"),
    ("openai/gpt-5.6-sol-fast", "GPT-5.6 Sol Fast"),
    ("openai/gpt-5.6-terra", "GPT-5.6 Terra"),
    ("openai/gpt-5.6-terra-fast", "GPT-5.6 Terra Fast"),
    ("openai/gpt-6-astra", "GPT-6 Astra"),
    // Saved entries Routing doesn't list on this computer: one the catalog
    // names, and one named as another saved key is, so both read by their
    // exact keys.
    ("anthropic/claude-opus-4-1", "Claude Opus 4.1"),
    ("openai/gpt-5.6-sol-max", "GPT-5.6 Sol"),
];

/// The model each list scene picks, as the pictures do.
const SONNET: (&str, &str) = ("anthropic", "claude-sonnet-5-5");
const GOOGLE_OPUS: (&str, &str) = ("google", "antigravity-claude-opus-5-5");

fn listed(map: Map) -> &'static [Listed] {
    if map == Map::Long {
        LONG_MODELS
    } else {
        MODELS
    }
}

/// Draws `map`'s page and, unless `state` is a page alone, the dialog over
/// it, with Routing's answers for `state` given and nothing read.
pub(crate) fn show(s: &mut App, map: Map, state: State) {
    let key = page(s, map, state);
    *s.data.model_names = names(map);
    if !state.dialog() {
        return;
    }
    let query = match state {
        State::Search => "claude opus",
        State::NoMatch => "llama",
        State::NarrowSearch => "opus",
        _ => "",
    };
    models::scene_picker(s, key, map.path(), query);
    let Some(answers) = answers(map, state) else {
        return;
    };
    match state {
        State::Search => {
            models::scene_answers(s, answers, Some(GOOGLE_OPUS));
            models::scene_filters(s, true, None, None);
            models::scene_value(s, THRESHOLD, json!(75));
        }
        State::NarrowSearch => {
            models::scene_answers(s, answers, None);
            models::scene_filters(
                s,
                true,
                None,
                Some((LONG_PROVIDER, "claude-opus-5-5-extended-thinking-preview")),
            );
        }
        State::NarrowProvider => {
            models::scene_answers(s, answers, None);
            models::scene_filters(
                s,
                true,
                Some(LONG_PROVIDER),
                Some((LONG_PROVIDER, "gemini-4-carbon-experimental")),
            );
        }
        State::All | State::Partial if map == Map::Long => {
            models::scene_answers(
                s,
                answers,
                Some((
                    "google",
                    "antigravity-claude-opus-5-5-thinking-with-the-longest-budget",
                )),
            );
        }
        State::All | State::Partial => models::scene_answers(s, answers, Some(SONNET)),
        _ => models::scene_answers(s, answers, None),
    }
}

/// Routing's two answers for `state`, in the order the runners are asked;
/// None while neither has answered.
fn answers(map: Map, state: State) -> Option<[Settled; 2]> {
    let runner = |at: usize| {
        Settled::Listed(
            listed(map)
                .iter()
                .filter(|(by, ..)| *by == at)
                .map(|(_, provider, model, paid, _)| Offer {
                    provider: (*provider).into(),
                    model: (*model).into(),
                    billing: if *paid {
                        Billing::PayPerToken
                    } else {
                        Billing::Subscription
                    },
                    title: None,
                })
                .collect(),
        )
    };
    // The words for a request that ran out of time are the app's own, as
    // the read gives them.
    let timed_out = |at: usize| {
        settle(
            RUNNERS[at],
            Err(ChoicesError::Unreached(CallError::OutcomeUnknown(
                Box::new(io::Error::other("deadline passed")),
            ))),
        )
    };
    Some(match state {
        State::Page | State::Unavailable | State::Loading => return None,
        State::Error => [timed_out(0), Settled::Failed(Failure::Refused)],
        State::Refused => [
            Settled::Failed(Failure::Refused),
            Settled::Listed(Vec::new()),
        ],
        State::Empty => [Settled::Listed(Vec::new()), Settled::Listed(Vec::new())],
        State::Partial => [runner(0), timed_out(1)],
        State::All
        | State::Search
        | State::NoMatch
        | State::NarrowSearch
        | State::NarrowProvider => [runner(0), runner(1)],
    })
}

/// The catalog's names for every model the scene's map lists, and for the
/// threshold's saved entries. The catalog answers that a model without a
/// name has none, so it reads by its exact id.
fn names(map: Map) -> Names {
    let mut names = Names::new();
    for (_, provider, model, _, name) in listed(map) {
        names.insert(
            model_names::id(model, Some(provider)),
            name.and_then(named_as),
        );
    }
    for (key, name) in SAVED {
        if let Some((provider, model)) = key.split_once('/') {
            names.insert(model_names::id(model, Some(provider)), named_as(name));
        }
    }
    names
}

fn named_as(name: &str) -> Option<ModelName> {
    Some(ModelName {
        name: name.into(),
        provider: None,
        variant: None,
    })
}

/// Opens `map`'s page with the person's own entries, and says which
/// level's draft the dialog adds to.
fn page(s: &mut App, map: Map, state: State) -> DraftKey {
    let user = |module: &str| DraftKey::new(module, Level::User);
    match map {
        Map::Threshold => {
            magic_context(s, THRESHOLD, |show| thresholds(show, state));
            user(MC)
        }
        Map::Preset => {
            magic_context(s, PRESETS, |show| {
                set_keys(show, PRESETS, json!({"anthropic/claude-opus-5-5": "light"}));
            });
            user(MC)
        }
        Map::Tokens => {
            magic_context(s, REASONING, |show| {
                set_keys(
                    show,
                    REASONING,
                    json!({"default": 10000, "anthropic/claude-opus-5-5": 20000}),
                );
            });
            user(MC)
        }
        Map::Table => {
            table(s);
            user(hints::MODULE)
        }
        Map::TableWorkspace => table_at_workspace(s),
        Map::Long => {
            long(s);
            user(sample::READER)
        }
    }
}

/// Magic Context's page of the map at `path`, the module's schema as the
/// daemon serves it, with the entries `entries` saves.
fn magic_context(s: &mut App, path: &str, entries: impl FnOnce(&mut Show)) {
    capy::open(
        s,
        Page::Values(MC.into(), path.into()),
        Depth::Expert,
        true,
        false,
    );
    let mut schema = capy::magic_context(false);
    if path == REASONING {
        short_tokens_titles(&mut schema);
    }
    let (schema, mut show) = sample::with_defaults(schema);
    entries(&mut show);
    sample::install(s, (schema, show));
}

/// The kept reasoning tokens' map and value, with the short title the
/// picture's synthetic declaration gives them in place of the pinned
/// schema's longer ones.
fn short_tokens_titles(schema: &mut Schema) {
    const TITLE: &str = "Reasoning tokens";
    if let Some(field) = schema.fields.iter_mut().find(|f| f.pointer == REASONING) {
        field.title = Some(TITLE.into());
        for value in field.pattern_properties.values_mut() {
            value.title = Some(TITLE.into());
        }
    }
}

/// The threshold's saved entries: the Default the picture shows, a model
/// of each provider, and, for [`State::Unavailable`], entries this
/// computer's Routing doesn't list.
fn thresholds(show: &mut Show, state: State) {
    let mut entries = serde_json::Map::new();
    entries.insert("default".into(), json!(65));
    entries.insert("anthropic/claude-opus-5-5".into(), json!(80));
    for (key, _) in &SAVED[..7] {
        let value = if *key == "openai/gpt-6-astra" { 60 } else { 90 };
        entries.insert((*key).into(), json!(value));
    }
    if state == State::Unavailable {
        // An older spelling the catalog doesn't name, kept as saved.
        entries.insert("openai/gpt-5.5-fast".into(), json!(85));
        for (key, _) in &SAVED[7..] {
            entries.insert((*key).into(), json!(70));
        }
    }
    set_keys(show, THRESHOLD, Value::Object(entries));
}

/// The display hints' table on its page, with a limit and a switch the
/// person set.
fn table(s: &mut App) -> Schema {
    hints::show(s, hints::Scene::Table);
    let schema = match s.data.settings.schemas.get(hints::MODULE) {
        Some(Ok(schema)) => schema.clone(),
        _ => panic!("the display hints scene installs its schema"),
    };
    let (schema, mut show) = sample::with_defaults(schema);
    set_keys(
        &mut show,
        LIMITS,
        json!({"anthropic/claude-opus-5-5": 8192, "openai/gpt-5-5": 4096}),
    );
    set_keys(
        &mut show,
        STREAMING,
        json!({"anthropic/claude-opus-5-5": true}),
    );
    sample::install(s, (schema.clone(), show));
    schema
}

/// The same table at a workspace, where only the switch may be set, with
/// the workspace's own switch for one model.
fn table_at_workspace(s: &mut App) -> DraftKey {
    let schema = table(s);
    take_registry(
        &mut s.data,
        Some(
            serde_json::from_value(json!({
                "workspaces": [{"workspaceId": WORKSPACE, "name": "Studio"}],
                "projects": [{"projectId": "p", "workspaceId": WORKSPACE, "name": "Notes"}]
            }))
            .expect("a registry listing"),
        ),
    );
    let generation = sample::with_defaults(schema).1.base_generation;
    let held = json!({"streaming": {"anthropic/claude-opus-5-5": false}});
    let read = |through: &str, effective: Value, layers: Value| -> Show {
        serde_json::from_value(json!({
            "module_id": hints::MODULE, "project_id": "p", "through": through,
            "base_generation": generation, "effective": effective,
            "sources": {"/streaming/anthropic~1claude-opus-5-5": "workspace"},
            "layers": layers, "stamped": true, "pending_plan": null
        }))
        .expect("a level's settings")
    };
    let shown = read(
        "workspace",
        held.clone(),
        json!([{"layer": "workspace", "workspace_id": WORKSPACE, "document": held}]),
    );
    let above = read("user", json!({}), json!([]));
    let key = DraftKey::new(hints::MODULE, Level::Workspace(WORKSPACE.into()));
    Driver::sample_shows(&mut s.data, &key, shown, above);
    s.windows.scene_mut().panes.settings.level = key.level.clone();
    key
}

/// The scene's own table, with long words wherever the dialog shows a
/// title, a note or a choice.
fn long(s: &mut App) {
    let column = |title: &str, description: &str, value: Value| {
        json!({"type": "object", "title": title, "description": description,
            "x-ck-key-kind": "model_ref",
            "x-ck-table": "longest_model_settings",
            "patternProperties": {"^\\S+$": value}})
    };
    let properties = json!({
        "longest_output_limits": column(
            "The longest output a single answer may run to before it is cut off",
            "Maximum output tokens for each answer, counted the way the model’s own provider counts them",
            json!({"type": "integer", "minimum": 0, "maximum": 2_000_000, "default": 1_500_000})
        ),
        "longest_wording_modes": column(
            "How much wording the prompt gives this model about its own surroundings",
            "The full wording explains every tool; the light wording names them only",
            json!({"type": "string", "default": "full", "oneOf": [
                {"const": "full", "title": "The full wording, with every tool explained at length"},
                {"const": "light", "title": "Light"}
            ]})
        ),
    });
    sample::setup(s, Page::Values(sample::READER.into(), LONG_LIMITS.into()));
    let schema = decode_schema(
        &serde_json::to_vec(&json!({
            "module_id": sample::READER, "schema_digest": "model-choice",
            "schema": {"type": "object", "properties": properties}
        }))
        .expect("a schema"),
    )
    .expect("the scene's schema");
    let (schema, mut show) = sample::with_defaults(schema);
    set_keys(
        &mut show,
        LONG_LIMITS,
        json!({"anthropic/claude-opus-5-5": 1_200_000}),
    );
    sample::install(s, (schema, show));
}

#[cfg(test)]
tests_in! { settings: mod tests; }
