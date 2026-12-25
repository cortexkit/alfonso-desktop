//! A search gives destinations from every page and depth, found only by
//! the words that describe them, and never by what the person stored.

use serde_json::{Value, json};

use super::*;
use crate::appearance::{Accent, AppIcon, Theme};
use crate::input::Keys;
use crate::panes::settings::Listed;
use crate::panes::settings::levels::{Half, Reads, test_data};
use crate::panes::settings::state::SettingsState;
use crate::wire::catalog::ModelEntry;
use crate::wire::health::ModuleNames;
use crate::wire::settings::{DraftKey, decode_modules, decode_schema};

/// The module the synthetic catalog says provides routing.
const ROUTING: &str = "router";
/// Another module, whose maps carry the same names.
const OTHER: &str = "other";
const BILLING: &str = "billing-project";
/// An account id that happens to be a provider the catalog lists.
const ACCOUNT: &str = "anthropic";

/// A list of accounts, by id, in the order they are tried.
fn order() -> Value {
    json!({"type":"array", "title":"Preferred account order", "x-ck-ordered":true,
        "items":{"type":"string"}})
}

/// A module's settings: account order, providers, models, a map keyed by
/// model reference, a map keyed by account, a map keyed by project, a
/// folder, and settings of each scope and depth, one of them in a section
/// it names itself.
fn properties() -> Value {
    json!({
        "accounts": {"type":"object", "title":"Accounts", "properties":{"order": order()}},
        "providers": {"type":"object", "title":"Providers", "description":"Settings by provider.",
            "additionalProperties": {"type":"object", "properties": {
                "accounts": {"type":"object", "title":"Accounts", "properties":{"order": order()}}
            }}},
        "models": {"type":"object", "title":"Models",
            "patternProperties": {"^.+/.+$": {"type":"object", "properties": {
                "only_for": {"type":"array", "title":"Allowed tasks", "items":{"type":"string"}}
            }}}},
        "limits": {"type":"object", "title":"Output limit", "x-ck-key-kind":"model_ref",
            "patternProperties":{"^.+$":{"type":"integer"}}},
        "by_account": {"type":"object", "title":"Account caps",
            "additionalProperties": {"type":"object", "properties": {
                "cap": {"type":"integer", "title":"Monthly cap"}
            }}},
        "folders": {"type":"object", "title":"Project folders",
            "additionalProperties": {"type":"string"}},
        "workdir": {"type":"string", "title":"Working folder", "x-ck-kind":"path", "x-ck-path":"folder"},
        "tuning": {"type":"integer", "title":"Deep tuning", "x-ck-level":"expert",
            "x-ck-layers":["user"]},
        "streaming": {"type":"boolean", "title":"Streaming", "x-ck-section":"Replies"},
        "secret": {"type":"string", "title":"Hidden", "x-ck-hidden":true}
    })
}

/// What both modules hold at the scope searched.
fn effective() -> Value {
    json!({
        "accounts": {"order": ["work-7f3a", "personal"]},
        "providers": {"anthropic": {"accounts": {"order": ["work-7f3a"]}}, "unlisted": {}},
        "models": {"anthropic/claude-opus-5-5": {"only_for": ["prefrontal.mason"]},
            "local/unknown": {}},
        "limits": {"anthropic/claude-opus-5-5": 4096, "default": 2048},
        "by_account": {ACCOUNT: {"cap": 5}, "work-7f3a": {"cap": 9}},
        "folders": {BILLING: "/Users/sam/projects/billing"},
        "workdir": "/Users/sam/projects/billing",
        "tuning": 7,
        "streaming": true
    })
}

fn catalog() -> Vec<ModelEntry> {
    vec![ModelEntry {
        id: "anthropic/claude-opus-5-5".into(),
        name: Some("Claude Opus 5.5".into()),
        provider: "Anthropic".into(),
        retired: false,
    }]
}

/// Module names whose catalog says `routing` provides routing.
fn names(routing: Option<&str>) -> ModuleNames {
    let modules: Vec<Value> = [ROUTING, OTHER]
        .into_iter()
        .map(|id| {
            let provides: Vec<&str> = if Some(id) == routing {
                vec!["routing/v1"]
            } else {
                Vec::new()
            };
            json!({"module_id": id, "display_name": if id == ROUTING {"AI Model Routing"} else {"Other"},
                "ready": true, "roles": [], "control_ops": [], "nonce_verified": true,
                "capabilities": {"provides": provides, "requires": [], "must_never_reach": []}})
        })
        .collect();
    ModuleNames::from_catalog(
        &serde_json::from_value(json!({"generation": 1, "modules": modules})).unwrap(),
    )
}

struct Fixture {
    state: SettingsState,
    reads: Reads,
    names: ModuleNames,
    catalog: Vec<ModelEntry>,
    level: Level,
    /// The pages the app lists only at times.
    own: Listed,
    /// The app icon picked, where Settings offers the choice.
    icon: Option<AppIcon>,
}

impl Fixture {
    /// Both modules read at `level`, with `ROUTING` verified as routing's
    /// provider.
    fn new(level: Level) -> Self {
        let mut state = SettingsState {
            modules: Some(Ok(decode_modules(
                json!({"stamped": true, "modules": [
                    {"module_id": ROUTING, "status":"adopted", "gated":true},
                    {"module_id": OTHER, "status":"adopted", "gated":true}
                ]})
                .to_string()
                .as_bytes(),
            )
            .unwrap())),
            ..SettingsState::default()
        };
        for id in [ROUTING, OTHER] {
            let schema = decode_schema(
                json!({"module_id": id, "schema_digest": "d",
                    "schema": {"type":"object", "properties": properties()}})
                .to_string()
                .as_bytes(),
            )
            .unwrap();
            state.schemas.insert(id.into(), Ok(schema));
        }
        let mut fixture = Self {
            state,
            reads: Reads::default(),
            names: names(Some(ROUTING)),
            catalog: catalog(),
            level,
            own: Listed::default(),
            icon: None,
        };
        for id in [ROUTING, OTHER] {
            fixture.read(id, effective());
        }
        fixture
    }

    fn read(&mut self, module: &str, effective: Value) {
        let key = DraftKey::new(module, self.level.clone());
        let read = self.reads.begin(key, None, &[], 0).unwrap();
        for half in [Half::Shown, Half::Above] {
            let show = test_data::show(&read, half, 1, effective.clone(), json!({}));
            self.reads.receive(&mut self.state, &read, half, Some(show));
        }
    }

    /// Forgets every read, as before any module's settings were read at
    /// the scope.
    fn forget_reads(&mut self) {
        self.reads = Reads::default();
        self.state.show_pairs.clear();
    }

    fn index(&self, catalog: Catalog<'_>) -> Index {
        index(&Sources {
            state: &self.state,
            reads: &self.reads,
            names: &self.names,
            level: &self.level,
            catalog,
            app: AppValues {
                theme: Theme::Light,
                accent: Accent::Blue,
                icon: self.icon,
                keys: Keys::default(),
                microphone: None,
                mac: true,
                own: self.own,
            },
        })
    }

    fn find(&self, words: &str) -> Results {
        self.index(Catalog::Held(&self.catalog))
            .find(&query(words).unwrap())
    }
}

fn setting(module: &str, path: &str) -> Goal {
    Goal::Setting {
        module: module.into(),
        path: path.into(),
    }
}

fn goals(results: &Results) -> Vec<Goal> {
    results
        .found
        .iter()
        .map(|found| found.goal.clone())
        .collect()
}

/// Settings' own controls are found like any setting: the microphone under
/// Appearance & input's Input section, with what it is set to.
#[test]
fn the_microphone_is_found_under_appearance_and_input() {
    let fixture = Fixture::new(Level::User);
    let results = fixture.find("microph");
    assert_eq!(goals(&results), [Goal::Control(Control::Microphone)]);
    let microphone = &results.found[0];
    assert_eq!(microphone.title, "Microphone");
    assert_eq!(microphone.trail, ["Appearance & input", "Input"]);
    assert_eq!(microphone.summary.as_deref(), Some("System default"));
    assert_eq!(
        goals(&fixture.find("appearance & input")),
        [
            Goal::Page(Page::Appearance),
            Goal::Control(Control::Theme),
            Goal::Control(Control::Accent),
            Goal::Control(Control::Key(SendKey::Return)),
            Goal::Control(Control::Key(SendKey::Command)),
            Goal::Control(Control::Key(SendKey::Option)),
            Goal::Control(Control::Microphone),
        ],
        "the page comes first, then what its parents' name finds"
    );
}

/// The app icon is found by its name and its sentence, with the pick, only
/// where Settings shows its row.
#[test]
fn the_app_icon_is_found_only_where_settings_offers_it() {
    let goal = Goal::Control(Control::AppIcon);
    let mut fixture = Fixture::new(Level::User);
    assert!(!goals(&fixture.find("app icon")).contains(&goal));
    fixture.icon = Some(AppIcon::Butter);
    let results = fixture.find("app icon");
    assert_eq!(goals(&results).first(), Some(&goal));
    assert_eq!(results.found[0].trail, ["Appearance & input"]);
    assert_eq!(results.found[0].summary.as_deref(), Some("Butter"));
    assert_eq!(goal.anchor().path, "#appearance/app-icon");
}

/// The Updates page is found by its name only while the app lists it.
#[test]
fn updates_is_found_only_while_the_app_lists_it() {
    let mut fixture = Fixture::new(Level::User);
    assert!(!goals(&fixture.find("updates")).contains(&Goal::Page(Page::Updates)));
    fixture.own.updates = true;
    let results = fixture.find("updates");
    assert_eq!(goals(&results).first(), Some(&Goal::Page(Page::Updates)));
    assert_eq!(results.found[0].trail, [words::SEARCH_PAGE_TRAIL]);
    assert_eq!(Goal::Page(Page::Updates).anchor().path, "#updates");
}

/// So is the page about macOS's permissions, by its name and by what the
/// line under its title says.
#[test]
fn computer_permissions_is_found_only_while_the_app_lists_it() {
    let page = Goal::Page(Page::ComputerPermissions);
    let mut fixture = Fixture::new(Level::User);
    assert!(!goals(&fixture.find("permissions")).contains(&page));
    fixture.own.computer_permissions = true;
    assert_eq!(goals(&fixture.find("permissions")).first(), Some(&page));
    assert!(goals(&fixture.find("system settings")).contains(&page));
    assert_eq!(page.anchor().path, "#computer-permissions");
}

/// Every depth is searched: an Expert setting is found whatever the
/// switch shows, and a setting its module hides never is.
#[test]
fn every_depth_is_searched_and_hidden_settings_never_are() {
    let fixture = Fixture::new(Level::User);
    assert_eq!(
        goals(&fixture.find("deep tuning")),
        [setting(ROUTING, "/tuning"), setting(OTHER, "/tuning")]
    );
    assert!(fixture.find("hidden").found.is_empty());
}

/// A section a setting names with `x-ck-section` stands in its trail like a
/// group's title, and its name finds the settings in it.
#[test]
fn a_named_section_leads_to_its_settings() {
    let fixture = Fixture::new(Level::User);
    let streaming = fixture.find("streaming");
    assert_eq!(streaming.found[0].trail, ["AI Model Routing", "Replies"]);
    assert_eq!(
        goals(&fixture.find("replies")),
        [setting(ROUTING, "/streaming"), setting(OTHER, "/streaming")]
    );
}

/// In the module that provides routing, a provider and a model the
/// catalog lists are found by their names and ids, and the settings under
/// them by their parents' names.
#[test]
fn routing_s_providers_and_models_are_found_by_their_catalog_names() {
    let fixture = Fixture::new(Level::User);
    let results = fixture.find("Anthropic");
    let anthropic = setting(ROUTING, "/providers/anthropic");
    let order = setting(ROUTING, "/providers/anthropic/accounts/order");
    let opus = setting(ROUTING, "/models/anthropic~1claude-opus-5-5");
    assert_eq!(
        goals(&results),
        [
            anthropic.clone(),
            opus.clone(),
            // A model reference's key is public in any module.
            setting(ROUTING, "/limits/anthropic~1claude-opus-5-5"),
            setting(OTHER, "/limits/anthropic~1claude-opus-5-5"),
            // Then what is under Anthropic, by its parents' names.
            setting(ROUTING, "/providers/anthropic/accounts"),
            order.clone(),
        ],
        "the account id {ACCOUNT} under Account caps, and the other module's providers, are no match"
    );
    let found = |goal: &Goal| {
        results
            .found
            .iter()
            .find(|found| found.goal == *goal)
            .unwrap()
    };
    assert_eq!(found(&anthropic).title, "Anthropic");
    assert_eq!(found(&anthropic).trail, ["AI Model Routing", "Providers"]);
    assert_eq!(found(&order).title, "Preferred account order");
    assert_eq!(
        found(&order).trail,
        ["AI Model Routing", "Providers", "Anthropic", "Accounts"]
    );
    assert_eq!(
        found(&order).summary.as_deref(),
        Some("1 item"),
        "a list says how many, never which accounts"
    );
    assert_eq!(goals(&fixture.find("claude opus 5.5"))[0], opus);
    assert_eq!(
        goals(&fixture.find("anthropic/claude-opus-5-5"))[0],
        opus,
        "a model is found by its id too"
    );
    assert!(
        fixture.find("unlisted").found.is_empty() && fixture.find("local/unknown").found.is_empty(),
        "a key the catalog doesn't list exactly is no match"
    );
}

/// Without a verified routing provider, or without the catalog, no
/// provider or model key is found, and the search says names couldn't
/// be checked rather than that nothing matches.
#[test]
fn provider_names_need_the_verified_provider_and_the_catalog() {
    let mut fixture = Fixture::new(Level::User);
    let without = fixture
        .index(Catalog::Unavailable)
        .find(&query("unlisted").unwrap());
    assert!(without.found.is_empty());
    assert!(without.coverage.names_unchecked);
    assert_eq!(without.notes(), [words::SEARCH_NAMES_UNCHECKED]);
    let reading = fixture.index(Catalog::Reading).find(&query("zzz").unwrap());
    assert!(reading.coverage.reading);
    assert_eq!(reading.notes(), [words::SEARCH_READING]);

    fixture.names = names(None);
    assert!(
        !goals(&fixture.find("anthropic")).contains(&setting(ROUTING, "/providers/anthropic")),
        "no provider is verified"
    );
    fixture.names = names(Some(OTHER));
    let found = goals(&fixture.find("Anthropic"));
    assert!(
        found.contains(&setting(OTHER, "/providers/anthropic"))
            && !found.contains(&setting(ROUTING, "/providers/anthropic")),
        "only the verified provider's map"
    );
}

/// An account id, a project's id and a project's folder are never
/// found, even where the account id is a provider's name.
#[test]
fn account_ids_project_ids_and_paths_are_never_found() {
    let fixture = Fixture::new(Level::User);
    for words in [
        "work-7f3a",
        "7f3a",
        BILLING,
        "/Users/sam/projects/billing",
        "sam/projects",
        "prefrontal.mason",
        "monthly cap",
    ] {
        assert_eq!(goals(&fixture.find(words)), [], "{words}");
    }
    assert!(
        !goals(&fixture.find(ACCOUNT)).contains(&setting(ROUTING, "/by_account/anthropic")),
        "an account key that is a provider's name"
    );
    // The settings that hold them are found by their own words.
    assert_eq!(
        goals(&fixture.find("working folder")),
        [setting(ROUTING, "/workdir"), setting(OTHER, "/workdir")]
    );
    assert_eq!(
        fixture.find("working folder").found[0].summary,
        None,
        "a folder's value is never shown"
    );
}

#[test]
fn search_omits_marked_personal_maps_even_when_their_entries_are_saved() {
    const PROJECT: &str = "pj-0123456789abcdef";
    let mut fixture = Fixture::new(Level::User);
    for apply in ["live", "restart"] {
        let map = json!({
            "type":"object", "title":"Per-project scheduler", "x-ck-key-kind":"project_ref",
            "x-ck-layers":["user"], "x-ck-apply":apply,
            "patternProperties":{"^pj-[0-9a-f]{16}$":{
                "type":"object", "x-ck-layers":["user"], "x-ck-apply":"live", "properties":{
                    "nightly": {"type":"boolean", "title":"Nightly scheduler",
                        "x-ck-layers":["user"], "x-ck-apply":"live"}
                }
            }}
        });
        let schema = decode_schema(
            json!({"module_id":OTHER, "schema_digest":"d", "schema":{"type":"object", "properties":{
                "top":map,
                "group":{"type":"object", "properties":{
                    "object":{"type":"object", "properties":{
                        "nested":map,
                        "ordinary":{"type":"boolean", "title":"Stack scheduler"}
                    }}
                }}
            }}})
            .to_string()
            .as_bytes(),
        )
        .unwrap();
        fixture.state.schemas.insert(OTHER.into(), Ok(schema));
        let saved = json!({PROJECT:{"nightly":true}});
        fixture.read(
            OTHER,
            json!({"top":saved, "group":{"object":{"nested":saved,"ordinary":true}}}),
        );
        for words in ["per-project scheduler", PROJECT, "nightly scheduler"] {
            assert_eq!(goals(&fixture.find(words)), [], "{apply}: {words}");
        }
        assert_eq!(
            goals(&fixture.find("stack scheduler")),
            [setting(OTHER, "/group/object/ordinary")]
        );
    }
}

/// A search reads the window's scope: what that scope can change opens
/// there, what only Everywhere can change says so, and nothing widens.
#[test]
fn a_match_says_whether_the_window_s_scope_can_change_it() {
    let fixture = Fixture::new(Level::Project(BILLING.into()));
    let tuning = fixture.find("deep tuning");
    assert_eq!(tuning.found[0].reach, Reach::Everywhere);
    let streaming = fixture.find("streaming");
    assert_eq!(streaming.found[0].reach, Reach::Here);
    assert_eq!(streaming.found[0].summary.as_deref(), Some("On"));

    let mut properties = properties();
    properties["pinned"] = json!({"type":"integer", "title":"Pinned", "x-ck-layers":["project"]});
    properties["locked"] = json!({"type":"integer", "title":"Locked", "x-ck-layers":[]});
    let mut fixture = Fixture::new(Level::User);
    let schema = decode_schema(
        json!({"module_id": OTHER, "schema_digest": "e",
            "schema": {"type":"object", "properties": properties}})
        .to_string()
        .as_bytes(),
    )
    .unwrap();
    fixture.state.schemas.insert(OTHER.into(), Ok(schema));
    assert_eq!(
        fixture.find("pinned").found[0].reach,
        Reach::Choose {
            why: words::ONLY_PROJECT,
            eligible: Eligible {
                everywhere: false,
                workspace: false,
                project: true
            }
        }
    );
    assert_eq!(
        fixture.find("locked").found[0].reach,
        Reach::Nowhere(words::NOT_HERE_YET)
    );
}

/// A group whose every member only a project can change opens only at a
/// project, as its members do, whatever levels the group itself allows:
/// so does such a group nested in it, and a member its module hides
/// changes nothing. A group with a member another level shares, or with
/// one no level can change, opens where the search is, and only its
/// project-only member asks for a project. Every match keeps its parents.
#[test]
fn a_group_of_project_only_settings_asks_for_a_project_like_its_members() {
    let mut properties = properties();
    properties["tools"] = json!({"type":"object", "title":"Tools", "properties": {
        "only": {"type":"object", "title":"Only projects", "properties": {
            "first": {"type":"boolean", "title":"First pin", "x-ck-layers":["project"]},
            "inner": {"type":"object", "title":"Inner projects", "properties": {
                "deep": {"type":"boolean", "title":"Deep pin", "x-ck-layers":["project"]}
            }},
            "gone": {"type":"boolean", "title":"Gone pin", "x-ck-hidden":true}
        }},
        "mixed": {"type":"object", "title":"Mixed group", "properties": {
            "shared": {"type":"integer", "title":"Shared limit"},
            "pinned": {"type":"boolean", "title":"Mixed pin", "x-ck-layers":["project"]}
        }},
        "fixed": {"type":"object", "title":"Fixed group", "properties": {
            "locked": {"type":"integer", "title":"Locked limit", "x-ck-layers":[]},
            "pinned": {"type":"boolean", "title":"Fixed pin", "x-ck-layers":["project"]}
        }}
    }});
    let schema = decode_schema(
        json!({"module_id": OTHER, "schema_digest": "groups",
            "schema": {"type":"object", "properties": properties}})
        .to_string()
        .as_bytes(),
    )
    .unwrap();
    let project_only = Reach::Choose {
        why: words::ONLY_PROJECT,
        eligible: Eligible {
            everywhere: false,
            workspace: false,
            project: true,
        },
    };
    let found = |fixture: &Fixture, title: &str| {
        fixture
            .find(title)
            .found
            .into_iter()
            .find(|found| found.title == title && found.goal.anchor().module == OTHER)
    };
    let reach = |fixture: &Fixture, title: &str| {
        found(fixture, title)
            .unwrap_or_else(|| panic!("{title} is not found"))
            .reach
    };
    let mut everywhere = Fixture::new(Level::User);
    everywhere
        .state
        .schemas
        .insert(OTHER.into(), Ok(schema.clone()));
    // A workspace's search before its settings are read: the same rule.
    let mut workspace = Fixture::new(Level::User);
    workspace.forget_reads();
    workspace.level = Level::Workspace("W".into());
    workspace
        .state
        .schemas
        .insert(OTHER.into(), Ok(schema.clone()));
    for fixture in [&everywhere, &workspace] {
        for title in [
            "Only projects",
            "Inner projects",
            "First pin",
            "Deep pin",
            "Mixed pin",
            "Fixed pin",
        ] {
            assert_eq!(reach(fixture, title), project_only, "{title}");
        }
        for title in ["Mixed group", "Shared limit", "Fixed group"] {
            assert_eq!(reach(fixture, title), Reach::Here, "{title}");
        }
        assert_eq!(
            reach(fixture, "Locked limit"),
            Reach::Nowhere(words::NOT_HERE_YET)
        );
        assert!(found(fixture, "Gone pin").is_none());
        assert_eq!(
            found(fixture, "Deep pin").unwrap().trail,
            ["Other", "Tools", "Only projects", "Inner projects"]
        );
        assert_eq!(
            found(fixture, "Only projects").unwrap().goal,
            setting(OTHER, "/tools/only")
        );
    }
    let mut project = Fixture::new(Level::Project(BILLING.into()));
    project.state.schemas.insert(OTHER.into(), Ok(schema));
    for title in [
        "Only projects",
        "Inner projects",
        "Deep pin",
        "Mixed group",
        "Mixed pin",
    ] {
        assert_eq!(reach(&project, title), Reach::Here, "{title}");
    }
}

/// The search says which settings it couldn't look through: settings
/// still being read, ones that couldn't be read, and a module list that
/// failed, when Settings' own pages are still searched. It says nothing
/// matches only once everything was searched.
#[test]
fn a_search_tells_reading_partial_unavailable_and_empty_apart() {
    let fixture = Fixture::new(Level::User);
    assert_eq!(fixture.find("zzz").notes(), [words::NO_MATCHES]);

    // The other module's settings at the scope aren't read yet: its
    // model references wait for them, and the search asks for them.
    let mut unread = Fixture::new(Level::User);
    unread.forget_reads();
    unread.read(ROUTING, effective());
    let results = unread.find("zzz");
    assert!(results.coverage.reading);
    assert_eq!(results.wanted, BTreeSet::from([OTHER.to_owned()]));
    assert_eq!(results.notes(), [words::SEARCH_READING]);

    let mut failed = Fixture::new(Level::User);
    failed
        .state
        .schemas
        .insert(OTHER.into(), Err("couldn't be read".into()));
    let results = failed.find("zzz");
    assert!(results.coverage.incomplete && !results.coverage.reading);
    assert_eq!(results.notes(), [words::SEARCH_INCOMPLETE]);

    let mut unavailable = Fixture::new(Level::User);
    unavailable.state.modules = Some(Err("CortexKit isn't running.".into()));
    let results = unavailable.find("microphone");
    assert_eq!(goals(&results), [Goal::Control(Control::Microphone)]);
    assert_eq!(
        results.notes(),
        [format!(
            "{} CortexKit isn't running.",
            words::SEARCH_UNAVAILABLE
        )]
    );
}

/// A setting shown only while another has a value waits for its module's
/// settings to be read before it is offered: the search asks for them for
/// that match alone.
#[test]
fn a_conditional_setting_waits_for_its_module_s_settings() {
    let mut properties = properties();
    properties["mode"] = json!({"type":"string", "title":"Mode", "enum":["local","remote"]});
    properties["remote_url"] = json!({"type":"string", "title":"Remote address",
        "x-ck-shown-when": {"setting":"/mode", "equals":"remote"}});
    let mut fixture = Fixture::new(Level::User);
    for id in [ROUTING, OTHER] {
        let schema = decode_schema(
            json!({"module_id": id, "schema_digest": "c",
                "schema": {"type":"object", "properties": properties.clone()}})
            .to_string()
            .as_bytes(),
        )
        .unwrap();
        fixture.state.schemas.insert(id.into(), Ok(schema));
    }
    fixture.forget_reads();
    let mut local = effective();
    local["mode"] = json!("local");
    fixture.read(ROUTING, local);
    let results = fixture.find("remote address");
    assert_eq!(
        goals(&results),
        [],
        "hidden in the module read, unknown in the other"
    );
    assert!(results.wanted.contains(OTHER));
    assert!(results.coverage.reading);
    let mut remote = effective();
    remote["mode"] = json!("remote");
    fixture.read(OTHER, remote);
    assert_eq!(
        goals(&fixture.find("remote address")),
        [setting(OTHER, "/remote_url")]
    );
}

/// A match is held by its identity while picked: a setting by its module
/// and pointer, Settings' own pages and controls by names no pointer has.
#[test]
fn a_match_is_held_by_its_identity() {
    assert_eq!(
        setting(ROUTING, "/providers/anthropic").anchor(),
        Anchor {
            module: ROUTING.into(),
            path: "/providers/anthropic".into()
        }
    );
    assert_eq!(
        Goal::Control(Control::Microphone).anchor().path,
        "#appearance/microphone"
    );
    assert_eq!(Goal::Page(Page::Safety).anchor().path, "#safety");
    assert_eq!(
        Goal::Page(Page::Module(ROUTING.into())).anchor(),
        Anchor {
            module: ROUTING.into(),
            path: String::new()
        }
    );
}

/// Routing's global pay-per-token fallback is never a destination in the
/// module that routes, nor in any module while no provider is known (as
/// before the first catalog read). Once a provider is known, a module that
/// doesn't route keeps its own setting at the same place.
#[test]
fn the_global_pay_per_token_fallback_is_never_found_where_it_is_guarded() {
    let mut fixture = Fixture::new(Level::User);
    let mut properties = properties();
    properties["accounts"]["properties"]["metered_fallback"] =
        json!({"type":"boolean", "title":"Allow pay-per-token fallback"});
    for id in [ROUTING, OTHER] {
        let schema = decode_schema(
            json!({"module_id": id, "schema_digest": "d",
                "schema": {"type":"object", "properties": properties}})
            .to_string()
            .as_bytes(),
        )
        .unwrap();
        fixture.state.schemas.insert(id.into(), Ok(schema));
    }
    let fallback = |module: &str| setting(module, crate::panes::settings::routing::GLOBAL_FALLBACK);
    assert_eq!(goals(&fixture.find("pay-per-token")), [fallback(OTHER)]);
    for names in [ModuleNames::default(), names(None)] {
        fixture.names = names;
        assert!(fixture.find("pay-per-token").found.is_empty());
    }
    // The settings beside it are still found.
    assert!(
        goals(&fixture.find("preferred account order"))
            .contains(&setting(ROUTING, "/accounts/order"))
    );
}
