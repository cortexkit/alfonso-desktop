//! Scenes for the reference pictures of the reworked Settings: one scene
//! for each reference state, and [`pictures`] pairing every reference
//! picture with its scene and the window size it was drawn at (980×640,
//! 1280×800 and 1728×1080; the open list of pages only at 980×640, the one
//! size where the list folds behind its button). Drawn side by side with
//! reference pictures, which aren't in the repository, the bar, the list of
//! pages, the title held over the rows, the rows, the foot and the review
//! dialog can be compared box by box.
//!
//! The values are sample values in the pictures' spirit, read from pinned
//! schemas: AI Model Routing's served schema
//! (`fixtures/route-settings-schema-v1.2/served.json`) with an account
//! order for Anthropic, twenty providers, three models with their own rules
//! and four tasks; and Context and Memory Manager's pinned schema under the
//! project Billing of the workspace Studio. Row counts, values and words
//! are the app's own. The installation is confirmed to have no release
//! stamp, as in every picture, so the bar shows its lock.

use alfonso_core::panes::settings::Page;
use alfonso_core::panes::settings::depth::Depth;
use alfonso_core::panes::settings::editing;
use alfonso_core::panes::settings::review::ApplyAnswer;
use alfonso_core::wire::catalog::ModelEntry;
use alfonso_core::wire::health::ModuleNames;
use alfonso_core::wire::settings::{DraftKey, EditAction, Level, Schema, Show};
use serde_json::{Value, json};
use subc_client_rs::CatalogList;

use super::super::sample;
use super::capy;
use crate::source::settings_reads::{Driver, take_registry};
use crate::state::App;

/// One state with a reference picture, named as its picture is:
/// `<state>-<width>.png`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum State {
    /// AI Model Routing's own page at Advanced.
    Routing,
    /// Its providers, each with a summary of its own rules.
    Providers,
    /// The providers with Anthropic's own rules open.
    Anthropic,
    /// The account selection setting with its choices open.
    Strategy,
    /// Anthropic's preferred account order on its own page.
    Order,
    /// The same order with Personal moved above Work, not reviewed yet.
    Edited,
    /// The review of that change, ready to apply.
    Review,
    /// The review after the saved order changed under it.
    Changed,
    /// The review with its exact setting shown.
    Technical,
    /// The models with rules of their own.
    Models,
    /// One model's list of allowed tasks.
    Allowed,
    /// The same list emptied, not reviewed yet.
    Empty,
    /// The tasks with routing preferences.
    Tasks,
    /// AI Model Routing's page at Simple.
    Simple,
    /// AI Model Routing's page at Expert.
    Expert,
    /// Context and Memory Manager under a project.
    Project,
    /// The same page with the scope picker open.
    Scope,
    /// The same page with a value out of range.
    Invalid,
    /// A search for a provider.
    Search,
    /// A search for an app preference.
    Mic,
    /// Settings' own Appearance & input page.
    Appearance,
    /// The explanation the bar's lock opens.
    Protection,
    /// AI Model Routing's page with a value the reply left out and one it
    /// gave in a form the setting doesn't take: neither has a control, only
    /// a reason and a fresh read.
    Unknown,
    /// The list of pages open under the Settings button.
    Menu,
    /// Not one of the pictures: a provider, its accounts and the module
    /// with names long enough to wrap or cut wherever a name goes, and a
    /// change held for review, to see that nothing is pushed out of sight.
    Long,
}

/// Every state, with the name its reference pictures start with, in their
/// listed order.
#[cfg(test)]
pub(crate) const STATES: [(&str, State); 24] = [
    ("routing", State::Routing),
    ("providers", State::Providers),
    ("anthropic", State::Anthropic),
    ("strategy", State::Strategy),
    ("order", State::Order),
    ("edited", State::Edited),
    ("review", State::Review),
    ("changed", State::Changed),
    ("technical", State::Technical),
    ("models", State::Models),
    ("allowed", State::Allowed),
    ("empty", State::Empty),
    ("tasks", State::Tasks),
    ("simple", State::Simple),
    ("expert", State::Expert),
    ("project", State::Project),
    ("scope", State::Scope),
    ("invalid", State::Invalid),
    ("search", State::Search),
    ("mic", State::Mic),
    ("appearance", State::Appearance),
    ("protection", State::Protection),
    ("unknown", State::Unknown),
    ("menu", State::Menu),
];

/// The reference window sizes.
#[cfg(test)]
pub(crate) const SIZES: [(f32, f32); 3] = [(980., 640.), (1280., 800.), (1728., 1080.)];

/// One reference picture: its file name, the scene that draws its state,
/// and the window size it was drawn at.
#[cfg(test)]
pub(crate) struct Picture {
    pub(crate) file: String,
    pub(crate) scene: String,
    pub(crate) state: State,
    pub(crate) size: (f32, f32),
}

/// Every reference picture, in its listed order. The open list of pages is
/// drawn only at the narrowest size: wider panes show the list itself.
#[cfg(test)]
pub(crate) fn pictures() -> Vec<Picture> {
    let mut found = Vec::new();
    for (name, state) in STATES {
        for size in SIZES {
            if state == State::Menu && size.0 > SIZES[0].0 {
                continue;
            }
            found.push(Picture {
                file: format!("{name}-{}.png", size.0),
                scene: scene_name(name),
                state,
                size,
            });
        }
    }
    found
}

/// The scene name of the state whose reference pictures start with `name`.
#[cfg(test)]
pub(crate) fn scene_name(name: &str) -> String {
    format!("settings-rework-{name}")
}

pub(super) const ROUTING: &str = "striatum";
const MEMORY: &str = "magic-context";
const PROVIDERS: &str = "/providers";
const ANTHROPIC: &str = "/providers/anthropic";
const ORDER: &str = "/providers/anthropic/accounts/order";
/// A provider whose name runs past any pane's width.
const LONG_PROVIDER: &str =
    "a-provider-whose-name-runs-on-and-on-far-past-the-width-of-any-settings-pane";
/// AI Model Routing's name in the scene with long names.
const LONG_NAME: &str =
    "AI Model Routing for every agent, every project and every account on this computer";
const OPUS: &str = "anthropic/claude-opus-5.5";
const STRATEGY: &str = "/accounts/strategy";
const MIN_CHARS: &str = "/caveman_text_compression/min_chars";
const BILLING: &str = "p-billing";

fn everywhere() -> DraftKey {
    DraftKey::new(ROUTING, Level::User)
}

/// The page of the model's allowed tasks: one segment for the model's
/// name, whatever it holds.
fn allowed() -> String {
    editing::join(&editing::join("/models", OPUS), "only_for")
}

/// The account order of the provider with the long name.
fn long_order() -> String {
    let provider = editing::join(PROVIDERS, LONG_PROVIDER);
    editing::join(&editing::join(&provider, "accounts"), "order")
}

pub(crate) fn show(s: &mut App, state: State) {
    use State::*;
    let depth = match state {
        Simple => Depth::Simple,
        Expert => Depth::Expert,
        _ => Depth::Advanced,
    };
    let page = match state {
        Routing | Simple | Expert | Menu | Protection | Strategy | Search | Mic | Unknown => {
            Page::Module(ROUTING.into())
        }
        Providers | Anthropic => Page::Values(ROUTING.into(), PROVIDERS.into()),
        Order | Edited | Review | Changed | Technical => Page::Values(ROUTING.into(), ORDER.into()),
        Models => Page::Values(ROUTING.into(), "/models".into()),
        Allowed | Empty => Page::Values(ROUTING.into(), allowed()),
        Tasks => Page::Values(ROUTING.into(), "/consumers".into()),
        Project | Scope | Invalid => Page::Module(MEMORY.into()),
        Appearance => Page::Appearance,
        Long => Page::Values(ROUTING.into(), long_order()),
    };
    capy::open(s, page, depth, false, true);
    routing(s, state == Unknown, state == Long);
    let key = everywhere();
    match state {
        Anthropic => {
            s.windows
                .scene_mut()
                .panes
                .settings
                .open_entries
                .insert((key, ANTHROPIC.into()));
        }
        Strategy => super::super::fields::scene_choice_menu(s, &key, STRATEGY),
        Menu => super::super::toolbar::scene_pages(s),
        Protection => super::file_changes_apply(s),
        Edited => stage(s, &key, ORDER, json!(["personal", "work"])),
        Empty => stage(s, &key, &allowed(), json!([])),
        Review | Changed => review(s, state == Changed),
        Technical => {
            review(s, false);
            crate::dialog::settings_review::scene_show_exact(s);
        }
        Project | Scope | Invalid => project(s, state),
        Search => s.windows.scene_mut().panes.settings.search = "Anthropic".into(),
        Mic => s.windows.scene_mut().panes.settings.search = "Microphone".into(),
        Long => {
            let mut names = long_accounts();
            names.rotate_left(1);
            stage(s, &key, &long_order(), json!(names));
        }
        Routing | Providers | Order | Models | Allowed | Tasks | Simple | Expert | Appearance
        | Unknown => {}
    }
}

fn stage(s: &mut App, key: &DraftKey, path: &str, value: Value) {
    s.data
        .settings
        .draft_forms(key)
        .expect("the draft opens")
        .stage(path, EditAction::Set(value));
}

/// The schema AI Model Routing serves now.
pub(super) fn served() -> Schema {
    capy::decode(
        ROUTING,
        serde_json::from_slice(include_bytes!(
            "../../../../fixtures/route-settings-schema-v1.2/served.json"
        ))
        .expect("the served schema"),
    )
}

/// The catalog's modules with AI Model Routing as the one running,
/// verified provider of routing, so its page is Routing's overview; its
/// served schema with the person's own rules read under Everywhere; and the
/// models the catalog lists. With `unreadable`, the reply leaves out
/// whether paid credits are allowed and gives the account order as a word,
/// not a list. With `long`, the module and one provider have names that run
/// past any pane's width.
fn routing(s: &mut App, unreadable: bool, long: bool) {
    provide_routing(s, long);
    let mut user = rules();
    if long {
        user["providers"][LONG_PROVIDER] = json!({"accounts": {"order": long_accounts()}});
    }
    let (schema, mut show) = saved(served(), &user);
    if unreadable {
        if let Some(accounts) = show.effective["accounts"].as_object_mut() {
            accounts.remove("paid_credits");
        }
        show.sources.remove("/accounts/paid_credits");
        show.effective["accounts"]["order"] = json!("work");
        show.sources.insert("/accounts/order".into(), "user".into());
    }
    sample::install(s, (schema, show));
    Driver::sample_models(&mut s.data, models());
}

/// The catalog's modules with AI Model Routing as the one running,
/// verified provider of routing, so its pages are Routing's own. With
/// `long`, the module's name runs past any pane's width.
pub(super) fn provide_routing(s: &mut App, long: bool) {
    let catalog: CatalogList = serde_json::from_value(json!({
        "generation": 1,
        "modules": capy::ROSTER.map(|(id, name, icon, own)| {
            let name = if long && id == ROUTING { LONG_NAME } else { name };
            let mut entry = json!({
                "module_id": id, "display_name": name, "icon": icon, "roles": [], "control_ops": []
            });
            if let Some(own) = own {
                entry["module_name"] = json!(own);
            }
            if id == ROUTING {
                entry["ready"] = json!(true);
                entry["nonce_verified"] = json!(true);
                entry["capabilities"] = json!({
                    "provides": ["routing/v1"], "requires": [], "must_never_reach": []
                });
            }
            entry
        })
    }))
    .expect("a catalog listing");
    s.data
        .apply_module_names(ModuleNames::from_catalog(&catalog));
}

/// Accounts whose names run past their rows.
fn long_accounts() -> Vec<String> {
    [
        "work-account-shared-by-the-whole-research-team-for-long-running-batch-jobs",
        "personal",
        "an-evening-and-weekend-account-kept-for-experiments-that-should-never-touch-work",
    ]
    .map(str::to_owned)
    .to_vec()
}

/// `schema`'s defaults with `user` saved over them in the person's own
/// settings, each value the person saved reported as theirs.
pub(super) fn saved(schema: Schema, user: &Value) -> (Schema, Show) {
    let (schema, mut show) = sample::with_user(schema, user.clone());
    for (path, source) in &mut show.sources {
        if user.pointer(path).is_some() {
            *source = "user".into();
        }
    }
    let mut leaves = Vec::new();
    leaves_of(user, "", &mut leaves);
    for path in leaves {
        show.sources.insert(path, "user".into());
    }
    (schema, show)
}

/// The pointer of every value in `value` that isn't an object holding
/// members: each list whole, as a list is changed whole.
fn leaves_of(value: &Value, at: &str, found: &mut Vec<String>) {
    match value.as_object() {
        Some(members) if !members.is_empty() => {
            for (name, member) in members {
                leaves_of(member, &editing::join(at, name), found);
            }
        }
        _ => found.push(at.to_owned()),
    }
}

/// The person's own routing rules: Anthropic's accounts in order, twenty
/// providers each with a rule of its own, three models and four tasks.
fn rules() -> Value {
    json!({
        "providers": {
            "alibaba-token-plan": {"pin_only": true},
            "anthropic": {
                "accounts": {"order": ["work", "personal"], "strategy": "ordered", "paid_credits": false},
                "keep_free_percent": 30.0
            },
            "anthropic-platform": {"subscription": false, "pin_only": true},
            "cerebras": {"models": ["cerebras/qwen-3-coder", "cerebras/gpt-oss-120b"]},
            "cline-pass": {"pin_only": true},
            "cloudflare-workers-ai": {
                "subscription": false,
                "models": ["cloudflare/llama-4", "cloudflare/qwen-3", "cloudflare/gemma-3"]
            },
            "deepseek": {"pin_only": true},
            "fireworks-ai": {"subscription": false, "models": ["fireworks/kimi-k2"]},
            "google": {"models": [
                "google/gemini-3-pro", "google/gemini-3-flash", "google/gemini-2.5-pro", "google/gemma-3"
            ]},
            "grok": {"pin_only": true},
            "kimi-code": {"keep_free_percent": 15.0},
            "kimi-for-coding": {"models": ["kimi/k2"]},
            "meta": {"prompt_cache": true},
            "ollama-cloud": {"pin_only": true},
            "openai": {"accounts": {"paid_credits": false}},
            "opencode": {"models": [
                "opencode/grok-code", "opencode/kimi-k2", "opencode/qwen-3-coder", "opencode/glm-4.6"
            ]},
            "opencode-go": {"models": ["opencode-go/glm-4.6", "opencode-go/kimi-k2"]},
            "openrouter": {"subscription": false, "pin_only": true},
            "typesafe": {"models": ["typesafe/coder"]},
            "xai": {"models": ["xai/grok-4", "xai/grok-code"]}
        },
        "models": {
            OPUS: {"only_for": [
                "prefrontal.mason", "prefrontal.sidekick", "design.review", "magic-context.summary"
            ]},
            "google/gemini-3-pro": {"only_for": ["prefrontal.sidekick", "magic-context.summary"]},
            "openai/gpt-5.5": {"elo": 1480}
        },
        "consumers": {
            "prefrontal.mason": {"mode": "demand"},
            "prefrontal.sidekick": {"ladder": [OPUS, "openai/gpt-5.5", "google/gemini-3-pro"]},
            "magic-context.summary": {"mode": "demand"},
            "colliculus.voice": {"ladder": ["openai/gpt-5.5"]}
        }
    })
}

/// The models the catalog lists, by the names people read.
fn models() -> Vec<ModelEntry> {
    [
        (OPUS, "Claude Opus 5.5", "Anthropic"),
        (
            "anthropic/claude-sonnet-4.5",
            "Claude Sonnet 4.5",
            "Anthropic",
        ),
        ("google/gemini-3-pro", "Gemini 3 Pro", "Google"),
        ("openai/gpt-5.5", "GPT-5.5", "OpenAI"),
    ]
    .into_iter()
    .map(|(id, name, provider)| ModelEntry {
        id: id.into(),
        name: Some(name.into()),
        provider: provider.into(),
        retired: false,
    })
    .collect()
}

/// Personal moved above Work and reviewed: the plan is the recorded
/// Everywhere edit plan (`plan-edit.json`) with its rows replaced by this
/// one change. When `changed`, Subconscious refused the approval because
/// the saved order changed, and the read since puts Backup second.
fn review(s: &mut App, changed: bool) {
    let key = everywhere();
    let before = json!(["work", "personal"]);
    let after = json!(["personal", "work"]);
    stage(s, &key, ORDER, after.clone());
    let mut plan = sample::everywhere_plan(
        ROUTING,
        json!([sample::row(
            ROUTING,
            ORDER,
            (before, "user"),
            (after, "user")
        )]),
    );
    plan.unstamped = true;
    let outcome = changed.then_some(ApplyAnswer::BaseChanged);
    sample::show_review(s, &key, plan, outcome);
    if changed {
        let mut user = rules();
        user["providers"]["anthropic"]["accounts"]["order"] = json!(["work", "backup"]);
        let (schema, mut now) = saved(served(), &user);
        now.base_generation = 2;
        let (_, mut above) = sample::with_defaults(schema);
        above.base_generation = now.base_generation;
        above.through = Some("fleet".into());
        Driver::sample_shows(&mut s.data, &key, now, above);
    }
}

/// Context and Memory Manager's pinned schema, cut to the settings the
/// pictures show: text compression, the per-model threshold (given the
/// model hint the module is asked to declare) and one setting changed only
/// under Everywhere, which the page links to.
fn memory() -> Schema {
    let mut raw: Value = serde_json::from_slice(include_bytes!(
        "../../../../fixtures/settings-census/magic-context.schema.json"
    ))
    .expect("the census schema");
    let properties = raw["properties"]
        .as_object_mut()
        .expect("the schema's settings");
    let mut kept = serde_json::Map::new();
    for name in [
        "caveman_text_compression",
        "execute_threshold_percentage",
        "clock_note",
    ] {
        if let Some(field) = properties.remove(name) {
            kept.insert(name.into(), field);
        }
    }
    kept["execute_threshold_percentage"]["x-ck-key-kind"] = json!("model_ref");
    *properties = kept;
    capy::decode(MEMORY, raw)
}

/// Context and Memory Manager under the project Billing of the workspace
/// Studio: compression on from the workspace, the minimum length and one
/// model's threshold set here, another model's from Everywhere.
fn project(s: &mut App, state: State) {
    let listing = json!({
        "workspaces": [
            {"workspaceId": "w-studio", "name": "Studio"},
            {"workspaceId": "w-research", "name": "Research"}
        ],
        "projects": [
            {"projectId": BILLING, "workspaceId": "w-studio", "name": "Billing"},
            {"projectId": "p-website", "workspaceId": "w-studio", "name": "Website"},
            {"projectId": "p-archive", "workspaceId": "w-research", "name": "Archive"},
            {"projectId": "p-notebook", "workspaceId": "w-research", "name": "Notebook"}
        ]
    });
    take_registry(
        &mut s.data,
        Some(serde_json::from_value(listing).expect("a registry listing")),
    );
    let first = s.windows.first_id();
    super::super::opening_level(s, first, Some((BILLING.into(), "Billing".into())));
    let schema = memory();
    let thresholds = |model: &str| editing::join("/execute_threshold_percentage", model);
    let (_, mut shown) = sample::with_defaults(schema.clone());
    shown.project_id = Some(BILLING.into());
    shown.effective["caveman_text_compression"] = json!({"enabled": true, "min_chars": 800});
    shown.effective["execute_threshold_percentage"] =
        json!({"default": 65, "openai/gpt-5.5": 70, OPUS: 60});
    for (path, source) in [
        ("/caveman_text_compression/enabled".to_owned(), "workspace"),
        (MIN_CHARS.to_owned(), "project"),
        (thresholds("default"), "default"),
        (thresholds("openai/gpt-5.5"), "user"),
        (thresholds(OPUS), "project"),
    ] {
        shown.sources.insert(path, source.into());
    }
    shown.sources.remove("/execute_threshold_percentage");
    let (_, mut above) = sample::with_defaults(schema.clone());
    above.project_id = shown.project_id.clone();
    above.through = Some("workspace".into());
    above.effective["caveman_text_compression"]["enabled"] = json!(true);
    above.effective["execute_threshold_percentage"] = json!({"default": 65, "openai/gpt-5.5": 70});
    let key = DraftKey::new(MEMORY, Level::Project(BILLING.into()));
    s.data.settings.schemas.insert(MEMORY.into(), Ok(schema));
    Driver::sample_shows(&mut s.data, &key, shown, above);
    match state {
        State::Scope => super::super::scope_picker::scene(s, ""),
        State::Invalid => {
            s.data
                .settings
                .draft_forms(&key)
                .expect("the draft opens")
                .type_value(MIN_CHARS, "50");
        }
        _ => {}
    }
}
