//! Read-only scenes use the same inventory and pricing decoders
//! as the pane. No scene installs a route or an effect runner.

use alfonso_core::sign_ins::{
    state::{Effect, InventoryWatch, PanelPhase, Read, ReadKind, State as Vault},
    words,
};
use alfonso_core::wire::{
    login::{Failure, Mode},
    sealed::LoginSubmission,
};
use chrono::Timelike;
use serde_json::{Value, json};

use super::{HandGiven, State, TITLE, session::Face};
use crate::state::App;

mod add;
mod after_save;
pub(crate) mod at_home;
mod card_personal;
mod cost;
mod gateway;
mod github;
pub(crate) mod goes_on;
pub(in crate::panes::sign_ins) mod losers;
mod media;
mod moving;
pub(in crate::panes::sign_ins) mod names;
pub(in crate::panes::sign_ins) mod other_account;
mod other_computers;
pub(crate) mod outside;
mod personal;
mod search;
pub(in crate::panes::sign_ins) mod shared;
mod this_computer_only;
mod v2;
mod versions;
pub(in crate::panes::sign_ins) mod withdrawn;

pub(crate) use github::GITHUB_CONNECTION_SCENES;

pub(crate) use after_save::SCENES as AFTER_SAVE_SCENES;
pub(crate) use at_home::SCENES as AT_HOME_SCENES;
pub(crate) use cost::SCENES as COST_SCENES;
pub(crate) use losers::SCENES as LOSER_SCENES;
pub(crate) use moving::SCENES as MOVE_SCENES;
pub(crate) use this_computer_only::SCENES as THIS_COMPUTER_ONLY_SCENES;
pub(crate) use versions::SCENES as VERSION_SCENES;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Preview {
    Rest,
    Opened,
    Needs,
    Verify,
    Ineligible,
    Suspended,
    Copy,
    Browser,
    Code,
    Expired,
    Key,
    /// A new key for a row whose old one still works.
    KeyWorks,
    KeyRefused,
    Add,
    Added,
    SignOut,
    SignedOut,
    Remove,
    Plan,
    PlanNone,
    Unavailable,
    Empty,
    Narrow,
    GatewayPick,
    GatewaySearch,
    GatewayForm,
    /// The gateway's form with a vendor chosen that no model can use a
    /// gateway for.
    GatewayNoModels,
    GatewayOther,
    PlainPick,
    PlainForm,
    GatewayRefused,
    GatewayAdded,
    GatewayOpened,
    GatewayLong,
    MediaChoice,
    /// One of the Add dialog's own scenes: its list, or one of its forms.
    AddDialog,
    /// The Add dialog's step that asks for a new key.
    AddKeyStep,
    /// The Add dialog's step that waits for a sign-in in the browser.
    AddBrowserStep,
    /// The same step for a sign-in made with the person's own app, which
    /// finishes in this computer's browser by itself.
    AddPersonalBrowserStep,
    /// A missing key in an automation's details in Flows, which draws none
    /// of this place.
    FlowKey,
}

impl Preview {
    pub(super) fn focuses_key(self) -> bool {
        matches!(self, Self::Key | Self::KeyWorks | Self::KeyRefused)
    }

    /// Whether a form's key field shows a sample key, as dots, in the
    /// gateway scenes that draw one typed.
    pub(super) fn types_key(self) -> bool {
        matches!(
            self,
            Self::GatewayForm
                | Self::GatewayNoModels
                | Self::GatewayOther
                | Self::PlainForm
                | Self::GatewayRefused
                | Self::GatewayLong
        )
    }

    /// The Add dialog's step a scene draws in place of the vault's sign-in,
    /// for the entry named `name`.
    pub(super) fn add_step(self, name: &str) -> Option<Face<'static>> {
        let (mode, submit, page) = match self {
            Self::AddKeyStep => (Mode::Key, LoginSubmission::Key, false),
            Self::AddBrowserStep | Self::AddPersonalBrowserStep => {
                (Mode::Loopback, LoginSubmission::Callback, true)
            }
            _ => return None,
        };
        Some(Face {
            id: None,
            phase: PanelPhase::Live(mode),
            words: Some(words::panel(mode, name, name)),
            question: None,
            account_id: None,
            problem: None,
            code: None,
            page,
            copy_link: page,
            verification: None,
            retry: None,
            submit: Some(submit),
            sample_key: false,
            personal: self == Self::AddPersonalBrowserStep,
            key_url: None,
            key_provider: None,
            key_note: None,
        })
    }

    pub(super) fn session(self, row: &str) -> Option<Face<'static>> {
        let (mode, phase, name, provider) = match (self, row) {
            (Self::Browser, "chatgpt") => (
                Mode::Loopback,
                PanelPhase::Live(Mode::Loopback),
                "ChatGPT",
                "OpenAI",
            ),
            (Self::Code, "chatgpt") => (
                Mode::Device,
                PanelPhase::Live(Mode::Device),
                "ChatGPT",
                "OpenAI",
            ),
            (Self::Expired, "chatgpt") => (
                Mode::Unknown,
                PanelPhase::Failed {
                    mode: Some(Mode::Loopback),
                    key_rejected: false,
                },
                "ChatGPT",
                "OpenAI",
            ),
            (Self::Key, "cf") => (
                Mode::Key,
                PanelPhase::Live(Mode::Key),
                "Cloudflare Workers AI",
                "Cloudflare",
            ),
            (Self::KeyWorks, "openai") => {
                (Mode::Key, PanelPhase::Live(Mode::Key), "OpenAI", "OpenAI")
            }
            (Self::KeyRefused, "cf") => (
                Mode::Key,
                PanelPhase::Failed {
                    mode: Some(Mode::Key),
                    key_rejected: true,
                },
                "Cloudflare Workers AI",
                "Cloudflare",
            ),
            _ => return None,
        };
        let mut wording = words::panel(mode, name, provider);
        if self == Self::Expired {
            wording.text = words::failure(Failure::Expired, Mode::Loopback, provider);
        }
        Some(Face {
            id: None,
            phase,
            words: Some(wording),
            question: None,
            account_id: None,
            problem: (self == Self::KeyRefused).then_some(
                "Cloudflare refused this key, so nothing was saved. Check the key and try again.",
            ),
            code: (self == Self::Code).then_some("WDJB-MJHT"),
            page: matches!(self, Self::Browser | Self::Code),
            copy_link: matches!(self, Self::Browser | Self::Code),
            verification: (self == Self::Code).then_some("https://device.example/"),
            retry: match self {
                Self::Expired => Some(words::SIGN_IN_AGAIN),
                Self::KeyRefused => Some(words::TRY_AGAIN),
                _ => None,
            },
            submit: match self {
                Self::Key | Self::KeyWorks => Some(LoginSubmission::Key),
                Self::Browser => Some(LoginSubmission::Callback),
                _ => None,
            },
            sample_key: matches!(self, Self::Key | Self::KeyWorks),
            personal: false,
            key_url: None,
            key_provider: None,
            key_note: None,
        })
    }
}

pub(crate) const SCENES: &[crate::Scene] = &[
    ("01-rest", |s| show(s, Preview::Rest)),
    ("02-opened", |s| show(s, Preview::Opened)),
    ("03-needs", |s| show(s, Preview::Needs)),
    ("04-verify", |s| show(s, Preview::Verify)),
    ("05-ineligible", |s| show(s, Preview::Ineligible)),
    ("sign-ins-suspended", |s| show(s, Preview::Suspended)),
    ("06-copy", |s| show(s, Preview::Copy)),
    ("07-browser", |s| show(s, Preview::Browser)),
    ("08-code", |s| show(s, Preview::Code)),
    ("09-expired", |s| show(s, Preview::Expired)),
    // A sign-in made again with another account than the saved one.
    ("sign-ins-other-account", other_account::short),
    ("sign-ins-other-account-long", other_account::long),
    ("sign-ins-other-account-unnamed", other_account::unnamed),
    ("sign-ins-lost-logins", |s| {
        other_computers::show(s, other_computers::Look::Lost)
    }),
    ("sign-ins-hidden-logins", |s| {
        other_computers::show(s, other_computers::Look::Hidden)
    }),
    ("sign-ins-hidden-logins-closed", |s| {
        other_computers::show(s, other_computers::Look::HiddenClosed)
    }),
    ("sign-ins-other-computers-long", |s| {
        other_computers::show(s, other_computers::Look::Long)
    }),
    // A sign-in that failed, and one that goes on, with the person elsewhere.
    ("sign-ins-failed-elsewhere", goes_on::failed),
    ("sign-ins-add-put-away", goes_on::added),
    ("10-key", |s| show(s, Preview::Key)),
    ("sign-ins-key-works", |s| show(s, Preview::KeyWorks)),
    ("11-key-refused", |s| show(s, Preview::KeyRefused)),
    ("12-add", |s| show(s, Preview::Add)),
    ("13-added", |s| show(s, Preview::Added)),
    ("14-signout", |s| show(s, Preview::SignOut)),
    ("15-signedout", |s| show(s, Preview::SignedOut)),
    ("16-remove", |s| show(s, Preview::Remove)),
    ("17-plan", |s| show(s, Preview::Plan)),
    ("sign-ins-plan-withdrawn", withdrawn::plan),
    ("18-plan-none", |s| show(s, Preview::PlanNone)),
    ("19-unavailable", |s| show(s, Preview::Unavailable)),
    ("20-empty", |s| show(s, Preview::Empty)),
    ("21-narrow", |s| show(s, Preview::Narrow)),
    ("sign-ins-long-labels", long_labels),
    ("sign-ins-v2-rows", |s| v2::show(s, false)),
    ("sign-ins-v2-long-words", |s| v2::show(s, true)),
    ("22-gateway-pick", |s| {
        gateway::show(s, Preview::GatewayPick)
    }),
    ("23-gateway-search", |s| {
        gateway::show(s, Preview::GatewaySearch)
    }),
    ("24-gateway-form", |s| {
        gateway::show(s, Preview::GatewayForm)
    }),
    ("25-gateway-other", |s| {
        gateway::show(s, Preview::GatewayOther)
    }),
    ("sign-ins-gateway-no-models", |s| {
        gateway::show(s, Preview::GatewayNoModels)
    }),
    ("26-plain-pick", |s| gateway::show(s, Preview::PlainPick)),
    ("27-plain-form", |s| gateway::show(s, Preview::PlainForm)),
    ("28-gateway-refused", |s| {
        gateway::show(s, Preview::GatewayRefused)
    }),
    ("29-gateway-added", |s| {
        gateway::show(s, Preview::GatewayAdded)
    }),
    ("30-gateway-opened", |s| {
        gateway::show(s, Preview::GatewayOpened)
    }),
    ("sign-ins-gateway-long-words", |s| {
        gateway::show(s, Preview::GatewayLong)
    }),
    ("sign-ins-media-choice", media::show),
    ("sign-ins-server-connect", server_sign_in_connect),
    // The Add dialog's scenes.
    ("add-provider-add", |s| add::show(s, add::Look::List)),
    ("add-provider-match", |s| add::show(s, add::Look::Match)),
    ("add-provider-auth", |s| add::show(s, add::Look::Auth)),
    ("add-provider-media", media::show),
    ("add-provider-account", |s| add::show(s, add::Look::Account)),
    ("add-provider-none", |s| add::show(s, add::Look::Nothing)),
    ("add-provider-gateway", |s| add::show(s, add::Look::Gateway)),
    ("add-provider-custom", |s| add::show(s, add::Look::Custom)),
    ("add-provider-entry", |s| add::show(s, add::Look::Entry)),
    ("add-provider-get-a-key-github", |s| {
        add::show(s, add::Look::GetKeyGitHub)
    }),
    ("add-provider-get-a-key-openai", |s| {
        add::show(s, add::Look::GetKeyOpenAI)
    }),
    ("add-provider-get-a-key-long", |s| {
        add::show(s, add::Look::GetKeyLong)
    }),
    ("add-provider-key-note", |s| {
        add::show(s, add::Look::KeyNote)
    }),
    ("add-provider-browser", |s| add::show(s, add::Look::Browser)),
    ("add-provider-long-words", |s| add::show(s, add::Look::Long)),
    ("add-provider-long-entry", |s| {
        add::show(s, add::Look::LongEntry)
    }),
    ("add-provider-key", |s| add::show(s, add::Look::KeyFields)),
    ("add-provider-key-named", |s| {
        add::show(s, add::Look::KeyNamed)
    }),
    ("add-provider-key-long-words", |s| {
        add::show(s, add::Look::KeyLong)
    }),
    ("add-provider-second-key", |s| {
        add::show(s, add::Look::SecondKey)
    }),
    ("add-provider-second-key-taken", |s| {
        add::show(s, add::Look::SecondKeyTaken)
    }),
    ("add-provider-second-key-long-words", |s| {
        add::show(s, add::Look::SecondKeyLong)
    }),
    ("add-provider-second-account", |s| {
        add::show(s, add::Look::SecondAccount)
    }),
    ("add-provider-warning", |s| add::show(s, add::Look::Warning)),
    ("add-provider-warning-long-words", |s| {
        add::show(s, add::Look::WarningLong)
    }),
    ("add-provider-warning-unreadable", |s| {
        add::show(s, add::Look::WarningUnreadable)
    }),
    // Add's setup for a sign-in made with the person's own app, and the
    // states the reference pictures don't draw.
    ("add-personal-google", |s| {
        personal::show(s, personal::Look::Google)
    }),
    ("add-personal-google-filled", |s| {
        personal::show(s, personal::Look::GoogleFilled)
    }),
    ("add-personal-google-refused", |s| {
        personal::show(s, personal::Look::GoogleRefused)
    }),
    ("add-personal-google-long-words", |s| {
        personal::show(s, personal::Look::GoogleLong)
    }),
    ("add-personal-google-browser", |s| {
        personal::show(s, personal::Look::GoogleBrowser)
    }),
    ("add-personal-slack", |s| {
        personal::show(s, personal::Look::Slack)
    }),
    ("add-personal-slack-picked", |s| {
        personal::show(s, personal::Look::SlackPicked)
    }),
    // A Catalog review's first sign-in to Slack with the person's own app,
    // and the states the reference pictures don't draw.
    ("catalog-personal-slack", |s| {
        card_personal::show(s, card_personal::Look::Setup)
    }),
    ("catalog-personal-slack-filled", |s| {
        card_personal::show(s, card_personal::Look::Filled)
    }),
    ("catalog-personal-slack-refused", |s| {
        card_personal::show(s, card_personal::Look::Refused)
    }),
    ("catalog-personal-slack-long-words", |s| {
        card_personal::show(s, card_personal::Look::Long)
    }),
    ("catalog-personal-slack-browser", |s| {
        card_personal::show(s, card_personal::Look::Browser)
    }),
    // Rows named by the service behind them: closed, one opened, before
    // Service Connections and the Catalog answered, and under long words.
    ("sign-ins-names", |s| names::show(s, names::Look::Closed)),
    ("sign-ins-names-opened", |s| {
        names::show(s, names::Look::Opened)
    }),
    ("sign-ins-names-unread", |s| {
        names::show(s, names::Look::Unread)
    }),
    ("sign-ins-names-long", |s| names::show(s, names::Look::Long)),
    // One key's connections of one name, told apart by their purposes.
    ("sign-ins-purposes", |s| {
        names::show(s, names::Look::Purposes)
    }),
    ("sign-ins-search", search::found),
    ("sign-ins-search-empty", search::nothing),
    // What Service Connections adds, in the states of the same-named
    // reference pictures and the states those don't draw.
    ("keys-search", |s| outside::show(s, outside::Look::Search)),
    ("keys-limit", |s| outside::show(s, outside::Look::Limit)),
    ("keys-bot", |s| outside::show(s, outside::Look::Bot)),
    ("keys-limit-form", |s| outside::show(s, outside::Look::Form)),
    ("keys-limit-refused", |s| {
        outside::show(s, outside::Look::Refused)
    }),
    ("keys-outside-unread", |s| {
        outside::show(s, outside::Look::Unread)
    }),
    ("keys-outside-long", |s| {
        outside::show(s, outside::Look::Long)
    }),
    // A key with two uses, listed under AI models and under Search: closed,
    // and opened under each.
    ("sign-ins-shared", |s| shared::show(s, shared::Look::Closed)),
    ("sign-ins-shared-models", |s| {
        shared::show(s, shared::Look::Models)
    }),
    ("sign-ins-shared-search", |s| {
        shared::show(s, shared::Look::Search)
    }),
];

/// The sign-in panel an install review's generic MCP server row started,
/// after the vault refused to start it with `discovery_unusable`, shown in
/// Sign-ins & keys (which also shows a card's open sign-in). Its words come
/// from core's own panel state; the window's gate is look-only and no
/// effect runner or route is installed, so nothing is sent.
fn server_sign_in_connect(s: &mut App) {
    if !s.sample() {
        return;
    }
    crate::panes::catalog::review_scenes::server_sign_in_connect(s);
    *s.windows.scene_mut().dialog = None;
    s.panes.sign_ins.preview = None;
    let place = s
        .views()
        .iter()
        .find(|view| view.template_name() == TITLE)
        .expect("Sign-ins & keys is a place")
        .id
        .clone();
    s.show_view(&place);
    s.windows.scene_mut().gate.look_only();
}

fn long_labels(s: &mut App) {
    show(s, Preview::Opened);
    let tail = "LongUnbrokenNameToCheckThatTheControlsStillHaveRoom";
    let mut sample = rows(Preview::Opened, 0);
    sample[0]["name"] = json!(format!("Claude{tail}"));
    sample[0]["identity"] = json!(format!("{tail}@example.com"));
    sample[0]["plan"]["name"] = json!(format!("Plan{tail}"));
    sample[1]["name"] = json!(format!("ChatGPT{tail}"));
    sample[1]["identity"] = json!(format!("{tail}@example.com"));
    let state: &mut State = &mut s.panes.sign_ins;
    state.vault = inventory(sample, false);
    assert!(state.vault.open_row("claude"));
    state.grants[0].label = format!("OpenCode{tail}");
    state.vault.set_grants(&[state.grants[0].grant()]);
}

/// The place at rest with the sample's rows, for another page's scene.
pub(crate) fn rest(s: &mut App) {
    show(s, Preview::Rest);
}

pub(super) fn show(s: &mut App, preview: Preview) {
    s.windows.scene_mut().gate.look_only();
    let place = s
        .views()
        .iter()
        .find(|view| view.template_name() == TITLE)
        .expect("Sign-ins & keys is a place")
        .id
        .clone();
    s.show_view(&place);
    let since = s
        .zone()
        .at(s.fleet_model().now)
        .and_then(|date| date.with_hour(14)?.with_minute(2))
        .map_or(0, |date| date.timestamp_millis());
    let mut vault = inventory_with(
        rows(preview, since),
        preview == Preview::Unavailable,
        providers(),
    );
    let target = match preview {
        Preview::Opened | Preview::SignOut | Preview::Remove | Preview::Plan => Some("claude"),
        Preview::Needs | Preview::Narrow => Some("chatgpt"),
        Preview::Browser | Preview::Code | Preview::Expired => Some("chatgpt"),
        Preview::Key | Preview::KeyRefused => Some("cf"),
        Preview::KeyWorks => Some("openai"),
        Preview::Added => Some("openrouter"),
        Preview::Verify | Preview::Ineligible | Preview::Suspended => Some("antigravity"),
        Preview::Copy => Some("copy"),
        Preview::SignedOut => Some("gmail"),
        Preview::PlanNone => Some("copilot"),
        Preview::Rest | Preview::Unavailable | Preview::Empty | Preview::Add => None,
        _ => unreachable!(
            "the gateway's and the voice-and-media scenes are set up in their own modules"
        ),
    };
    if let Some(id) = target {
        assert!(vault.open_row(id));
    }
    let mut state = State {
        vault,
        add: (preview == Preview::Add).then(Default::default),
        preview: Some(preview),
        ..State::default()
    };
    if preview == Preview::Remove {
        state.remove = state.vault.row_key("claude");
    }
    if matches!(preview, Preview::Plan | Preview::PlanNone) {
        let key = state
            .vault
            .row_key(target.expect("the plan picker has a row"))
            .unwrap();
        assert!(state.vault.open_plan_picker(&key));
    }
    if matches!(preview, Preview::Opened | Preview::SignOut) {
        state.grants = vec![HandGiven {
            id: "sample-grant".into(),
            label: "Claude sign-in plugin for OpenCode".into(),
            principal_kind: "plugin".into(),
            principal_id: "sample-opencode".into(),
            selector_kind: "exact".into(),
            selector: "claude".into(),
            operation: "use".into(),
        }];
        state.vault.set_grants(&[state.grants[0].grant()]);
    }
    *s.panes.sign_ins = state;
    super::add::open_in_scene(s);
}

/// The place with a Claude account, a Google one and a key of OpenCode's
/// under the ids the vault gives them, for the pictures of the programs
/// they need.
pub(crate) fn programs(s: &mut App) {
    show(s, Preview::Rest);
    let account =
        |id, name, provider| connector(id, name, "ai_models", "ok", Some(provider), false);
    let mut rows = vec![
        account("oauth:anthropic", "Claude", "anthropic"),
        account("antigravity:google", "Antigravity", "google"),
        connector(
            "apikey:opencode-zen",
            "OpenCode Zen",
            "ai_models",
            "ok",
            Some("opencode"),
            true,
        ),
        connector(
            "apikey:openai",
            "OpenAI",
            "ai_models",
            "ok",
            Some("openai"),
            true,
        ),
    ];
    rows[1]["groups"] = json!(["antigravity-native", "llm-provider"]);
    s.panes.sign_ins.vault = inventory(rows, false);
}

pub(super) fn inventory(rows: Vec<Value>, unavailable: bool) -> Vault {
    inventory_with(rows, unavailable, providers())
}

/// Gives the vault a list read on a connection open now: `logins`, each an
/// Anthropic account by its id and the state the vault gives it. For
/// another page's scene that shows what the app makes of the vault's
/// logins, as the status page's card does.
pub(crate) fn hold_logins(s: &mut App, logins: &[(&str, &str)]) {
    let rows = logins
        .iter()
        .map(|(id, state)| {
            // As the vault names them: by the account's own name, with the
            // label its id ends in.
            let mut login = connector(id, "Claude", "ai_models", state, Some("anthropic"), false);
            login["label"] = json!(id.rsplit(':').next());
            login
        })
        .collect();
    s.panes.sign_ins.vault = inventory(rows, false);
}

/// An API key in a scene's vault, whose cost nobody has said.
pub(crate) struct UncountedKey {
    pub(crate) id: &'static str,
    pub(crate) name: &'static str,
    pub(crate) label: Option<&'static str>,
    /// The fingerprint of the computer that keeps it, for a copy.
    pub(crate) home: Option<&'static str>,
}

/// Gives the vault a list of `keys`, as [`hold_logins`] does with logins,
/// for the scenes of Budgets: the cost of each that isn't a copy can be set.
pub(crate) fn hold_keys(s: &mut App, keys: &[UncountedKey]) {
    let rows = keys
        .iter()
        .map(|key| {
            let mut row = connector(key.id, key.name, "ai_models", "ok", None, true);
            // The cost dialog opens only for a key with a saving's real id.
            row["incarnation"] = json!("00000000000000000000000000000001");
            row["groups"] = json!(["llm-provider"]);
            row["label"] = json!(key.label);
            row["home_computer"] = json!(key.home.map(|home| format!("fed-computer:{home}")));
            row
        })
        .collect();
    let state = &mut *s.panes.sign_ins;
    state.vault = inventory(rows, false);
    state.cost.accept_scene_list(&state.vault);
}

pub(super) fn inventory_with(rows: Vec<Value>, unavailable: bool, providers: Vec<Value>) -> Vault {
    inventory_and_watch(rows, unavailable, providers).0
}

pub(super) fn inventory_and_watch(
    rows: Vec<Value>,
    unavailable: bool,
    providers: Vec<Value>,
) -> (Vault, InventoryWatch) {
    inventory_with_catalog(
        rows,
        if unavailable {
            json!({"result":{"error":{"code":"not_found"}}})
        } else {
            json!({"result":{"providers": providers}})
        },
    )
}

/// The inventory with `catalog` as the vault's whole `login.providers`
/// reply.
pub(super) fn inventory_with_catalog(rows: Vec<Value>, catalog: Value) -> (Vault, InventoryWatch) {
    inventory_reply(json!({"result":{"rows": rows}}), catalog)
}

fn inventory_reply(body: Value, catalog: Value) -> (Vault, InventoryWatch) {
    let mut vault = Vault::default();
    assert!(vault.open().is_empty());
    let reads = vault.reconnect();
    let mut list = Vec::new();
    for read in reads.iter().filter_map(read) {
        match read.kind {
            ReadKind::List => list = reply(&mut vault, read, body.clone()),
            ReadKind::Providers => {
                reply(&mut vault, read, catalog.clone());
            }
            _ => unreachable!("provider reads follow the inventory"),
        }
    }
    for read in list.iter().filter_map(read) {
        let body = match &read.kind {
            ReadKind::Prices(id) => {
                let tiers: &[(&str, &str)] = match id.as_str() {
                    "anthropic" => &[
                        ("pro", "Pro"),
                        ("max_5x", "Max 5x"),
                        ("max_20x", "Max 20x"),
                        ("team", "Team"),
                    ],
                    "openai" | "google" => &[("pro", "Pro")],
                    _ => &[],
                };
                let prices: Vec<_> = tiers.iter().map(|(tier, name)| json!({"provider_id":id,"tier":tier,"name":name,"price":{"minor_units":1}})).collect();
                json!({"result":{"prices":prices}})
            }
            ReadKind::ProviderName(id) => {
                let name = match id.as_str() {
                    "anthropic" => "Anthropic",
                    "openai" => "OpenAI",
                    "google" => "Google",
                    "cloudflare-workers-ai" => "Cloudflare",
                    _ => "GitHub",
                };
                json!({"result":{"models":{"one":{"provider.name":name}}}})
            }
            // No plugin of the sample needs more than its sign-in has.
            ReadKind::NeededScopes(provider) => json!({"provider": provider, "scopes": []}),
            _ => unreachable!("the inventory only asks for provider data"),
        };
        reply(&mut vault, read, body);
    }
    let watch = reads
        .into_iter()
        .find_map(|effect| match effect {
            Effect::WatchInventory(watch) => Some(watch),
            _ => None,
        })
        .expect("opening the inventory starts a watch");
    (vault, watch)
}

fn read(effect: &Effect) -> Option<&Read> {
    if let Effect::Read(read) = effect {
        Some(read)
    } else {
        None
    }
}

fn reply(vault: &mut Vault, read: &Read, value: Value) -> Vec<Effect> {
    vault.read_reply(
        read,
        Ok(&serde_json::to_vec(&value).expect("the sample reply serializes")),
    )
}

pub(super) fn rows(preview: Preview, since: i64) -> Vec<Value> {
    if preview == Preview::Empty {
        return Vec::new();
    }
    let mut claude = connector(
        "claude",
        "Claude",
        "ai_models",
        "ok",
        Some("anthropic"),
        false,
    );
    claude["plan"] = json!({"tier":"max_20x","name":"Max 20x","source":"detected"});
    claude["permissions"] = json!(["sample-grant"]);
    let mut chatgpt = connector(
        "chatgpt",
        "ChatGPT",
        "ai_models",
        "needs_sign_in",
        Some("openai"),
        false,
    );
    if matches!(preview, Preview::Needs | Preview::Narrow) {
        chatgpt["plan"] = json!({"tier":"pro","name":"Pro","source":"operator"});
    }
    let mut rows = vec![claude, chatgpt];
    if preview != Preview::Narrow {
        rows.push(connector(
            "openai",
            "OpenAI",
            "ai_models",
            "ok",
            Some("openai"),
            true,
        ));
    }
    rows.push(connector(
        "cf",
        "Cloudflare Workers AI",
        "ai_models",
        "key_refused",
        Some("cloudflare-workers-ai"),
        true,
    ));
    if preview != Preview::Narrow {
        let mut copy = connector(
            "copy",
            "Claude",
            "ai_models",
            "ok",
            Some("anthropic"),
            false,
        );
        copy["home_computer"] = json!("fed-computer:sample-home");
        copy["setup"] = json!([{"step":"home","state":"unknown"}]);
        rows.push(copy);
    }
    if matches!(preview, Preview::Verify | Preview::Ineligible) {
        let mut google = connector(
            "antigravity",
            "Antigravity",
            "ai_models",
            "ok",
            Some("google"),
            false,
        );
        google["plan"] = json!({"tier":"pro","name":"Pro","source":"detected"});
        google["condition"] = if preview == Preview::Verify {
            json!({"reason":"provider_verification_required","since_ms":since,"action_url":"https://accounts.google.com/"})
        } else {
            json!({"reason":"provider_ineligible","since_ms":since})
        };
        rows.push(google);
    }
    if preview == Preview::Suspended {
        rows.extend(suspended(since));
    }
    if preview == Preview::PlanNone {
        rows.push(connector(
            "copilot",
            "GitHub Copilot",
            "ai_models",
            "ok",
            Some("github-copilot"),
            false,
        ));
    }
    rows.push(connector(
        "brave",
        "Brave Search",
        "search",
        "ok",
        None,
        true,
    ));
    rows.push(connector(
        "gmail",
        "Gmail",
        "communication",
        "signed_out",
        None,
        false,
    ));
    if preview == Preview::Added {
        rows.push(connector(
            "openrouter",
            "OpenRouter",
            "ai_models",
            "ok",
            None,
            true,
        ));
    }
    rows
}

/// Two Antigravity sign-ins Google suspended: one that needs a new sign-in
/// as well, which the scene opens, and one signed out, labelled `work`. The
/// vault reports a suspension with no page to open.
fn suspended(since: i64) -> [Value; 2] {
    let mut rows = [
        ("antigravity", "needs_sign_in"),
        ("antigravity-work", "signed_out"),
    ]
    .map(|(id, state)| {
        let mut row = connector(id, "Antigravity", "ai_models", state, Some("google"), false);
        row["groups"] = json!(["antigravity-native"]);
        row["condition"] = json!({"reason":"provider_suspended","since_ms":since});
        row
    });
    rows[0]["plan"] = json!({"tier":"pro","name":"Pro","source":"detected"});
    rows[1]["label"] = json!("work");
    rows
}

fn providers() -> Vec<Value> {
    [
        (
            "claude:anthropic",
            "anthropic",
            "Claude",
            "browser",
            false,
            false,
        ),
        (
            "chatgpt:openai",
            "openai",
            "ChatGPT",
            "device",
            false,
            false,
        ),
        (
            "copilot:github",
            "github-copilot",
            "GitHub Copilot",
            "device",
            false,
            false,
        ),
        ("apikey:openai", "openai", "OpenAI", "key", false, false),
        (
            "apikey:openrouter",
            "openrouter",
            "OpenRouter",
            "key",
            false,
            false,
        ),
        ("apikey:brave", "brave", "Brave Search", "key", false, false),
        (
            "apikey:cloudflare-workers-ai",
            "cloudflare-workers-ai",
            "Cloudflare Workers AI",
            "key",
            true,
            false,
        ),
    ]
    .into_iter()
    .map(|(id, provider, name, mode, account, device)| {
        json!({"id":id,"provider":provider,"display_name":name,"mode":mode,
            "account_id":if account { "required" } else { "none" }, "device_option":device})
    })
    .collect()
}

pub(super) fn connector(
    id: &str,
    name: &str,
    category: &str,
    status: &str,
    provider: Option<&str>,
    key: bool,
) -> Value {
    json!({
        "id": id, "incarnation": "sample", "kind": if key { "api_key" } else { "account" },
        "name": name, "category": category, "status": {"state": status},
        "setup": [], "permissions": [], "identity": (!key).then_some("person@example.com"),
        "fusiform_provider_id": provider,
    })
}
