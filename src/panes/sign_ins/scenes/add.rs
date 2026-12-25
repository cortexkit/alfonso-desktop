//! Scenes of the Add dialog: the list at rest, a search that finds one
//! entry (a key, a sign-in with a choice of browser or code, a key that
//! needs its account), a search that finds none, the two forms, the steps
//! the list continues to, and the form for a key the vault keeps as several
//! values. The vault's catalog is the recorded `login.providers` reply at
//! the setting that asks about voice and media, with App Store Connect's
//! row as the token-key samples record it; no scene installs a route, and
//! the window only looks.

use alfonso_core::sign_ins::key_name;
use alfonso_core::sign_ins::state::State as Vault;
use alfonso_core::wire::login::create::KeyText;
use rune::TextEdit;
use serde_json::{Value, json};

use super::super::add::{Pick, Picker, open_in_scene};
use super::super::create::{FieldsForm, Form, GatewayForm, PlainForm};
use super::super::key_form::{KeyForm, Value as Held};
use super::{Preview, State, TITLE, inventory_with_catalog};
use crate::state::App;

/// App Store Connect's key, which the vault keeps as several values.
const STORE: &str = "tokenkey:appstoreconnect";
/// Antigravity's browser sign-in, as the vault's catalog names it.
const ANTIGRAVITY: &str = "antigravity:google";
/// GitHub's API key entry.
const GITHUB_KEY: &str = "apikey:github";
/// OpenAI's API key entry.
const OPENAI_KEY: &str = "apikey:openai";
/// The key entry of the vault's `note` sample: a single key with a sentence
/// to read above its field, recorded beside its `key_url`.
const NOTE_KEY: &str = "apikey:google";

/// A provider row from the vault's recorded catalog that carries `key_url`.
fn key_row_with_address(id: &str) -> Value {
    let samples: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/login-warning-v1/login-providers.json"
    ))
    .expect("the key address samples read");
    samples["cases"]["desktop"]["body"]["result"]["providers"]
        .as_array()
        .expect("the recorded catalog lists providers")
        .iter()
        .find(|row| row["id"] == id)
        .unwrap_or_else(|| panic!("the recorded catalog lists {id}"))
        .clone()
}

/// `NOTE_KEY`'s catalog row as the `note` hand-over records it, with its
/// `note` and `key_url`.
fn key_row_with_note() -> Value {
    let samples: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/login-provider-note-v1/login-providers.json"
    ))
    .expect("the note samples read");
    samples["cases"]["desktop"]["body"]["result"]["providers"]
        .as_array()
        .expect("the recorded catalog lists providers")
        .iter()
        .find(|row| row["id"] == NOTE_KEY)
        .expect("the recorded catalog lists the note key")
        .clone()
}
/// Claude's browser sign-in with a plan.
const CLAUDE: &str = "oauth:anthropic";

/// App Store Connect's catalog row as the vault's token-key samples record
/// it.
fn token_key_row() -> Value {
    let samples: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/token-key-v1/desktop-key.json"
    ))
    .expect("the token-key samples read");
    samples["login.providers_row"].clone()
}

/// App Store Connect's form as Continue opens it, filled in with made-up
/// values for the named looks. The chosen file is only named: no file is
/// read, and its text is a made-up word.
fn key_form(vault: &Vault, look: Look) -> Option<Form> {
    let entry = vault.providers()?.iter().find(|entry| entry.id == STORE)?;
    let mut values = KeyForm::new(&entry.fields);
    let long = |words: &str| match look {
        Look::KeyLong => format!("{words}{TAIL}{TAIL}"),
        _ => words.to_owned(),
    };
    if matches!(look, Look::KeyNamed | Look::KeyLong) {
        let typed = ["Example issuer", "Example ID"];
        let mut typed = typed.iter();
        for value in &mut values.values {
            match value {
                Held::Text(edit) => {
                    **edit = TextEdit::new(typed.next().copied().unwrap_or_default());
                }
                Held::File { name, text, .. } => {
                    *name = Some(long("Example.p8"));
                    *text = Some(KeyText::new("example".into()));
                }
            }
        }
        values.label = TextEdit::new(match look {
            Look::KeyLong => format!("testflight-{}", &TAIL[..TAIL.len().min(40)]),
            _ => "testflight-watch".into(),
        });
    }
    Some(Form::Fields(Box::new(FieldsForm {
        entry: entry.clone(),
        this_computer_only: true,
        number: 1,
        generation: vault.generation(),
        values,
    })))
}

/// What a scene shows.
#[derive(Clone, Copy)]
pub(super) enum Look {
    /// The list as Add opens it: nothing typed, nothing picked.
    List,
    /// A search that finds DeepSeek's key, picked by the typing.
    Match,
    /// A search that finds ChatGPT, which signs in with the browser or a
    /// code.
    Auth,
    /// A search that finds Cloudflare's key, which needs its account.
    Account,
    /// A search that finds no provider.
    Nothing,
    /// The gateway's form, with an address, its models and a name.
    Gateway,
    /// The form for a key under a name, with the service typed.
    Custom,
    /// The step that asks for DeepSeek's key.
    Entry,
    /// The step that waits for ChatGPT's sign-in in the browser.
    Browser,
    /// Long words wherever a name goes: the search, an entry's name and
    /// the no-match line.
    Long,
    /// A key's step for an entry with a long name.
    LongEntry,
    /// The form for App Store Connect's key, which the vault keeps as
    /// several values, as Continue opens it: nothing filled in yet.
    KeyFields,
    /// The same form filled in with made-up values and a name.
    KeyNamed,
    /// The same form for an entry whose name, field labels, chosen file
    /// and typed name are all long words.
    KeyLong,
    /// OpenAI's API key picked while the vault already holds one: the Name
    /// field starts with the first free name and says why.
    SecondKey,
    /// The same, after the vault refused the name typed as one it has.
    SecondKeyTaken,
    /// A second key for an entry with a long name, under a long name.
    SecondKeyLong,
    /// Antigravity's browser sign-in picked while the vault already holds
    /// an Antigravity account: the Name field starts with `account-2` and
    /// says why.
    SecondAccount,
    /// The warning Continue leads to for a Claude plan, before anything
    /// opens in the browser.
    Warning,
    /// A warning in long words, for an entry with a long name, whose key
    /// the list doesn't offer.
    WarningLong,
    /// A warning this version can't show.
    WarningUnreadable,
    /// GitHub's key step, with its link to where a key is made.
    GetKeyGitHub,
    /// OpenAI's API key step, with its link to where a key is made.
    GetKeyOpenAI,
    /// The link on a key step whose provider's name is long words.
    GetKeyLong,
    /// A provider's key step with the vault's sentence above the key field.
    KeyNote,
}

#[cfg(test)]
impl Look {
    /// Every scene of the Add dialog.
    const ALL: [Self; 25] = [
        Self::List,
        Self::Match,
        Self::Auth,
        Self::Account,
        Self::Nothing,
        Self::Gateway,
        Self::Custom,
        Self::Entry,
        Self::Browser,
        Self::Long,
        Self::LongEntry,
        Self::KeyFields,
        Self::KeyNamed,
        Self::KeyLong,
        Self::SecondKey,
        Self::SecondKeyTaken,
        Self::SecondKeyLong,
        Self::SecondAccount,
        Self::Warning,
        Self::WarningLong,
        Self::WarningUnreadable,
        Self::GetKeyGitHub,
        Self::GetKeyOpenAI,
        Self::GetKeyLong,
        Self::KeyNote,
    ];
}

const TAIL: &str = "LongUnbrokenNameToCheckThatTheControlsStillHaveRoom";

fn catalog(look: Look) -> Value {
    let mut catalog = super::media::catalog();
    let providers = catalog["result"]["providers"]
        .as_array_mut()
        .expect("the recorded catalog lists providers");
    // App Store Connect's row exactly as the token-key samples record it.
    let store = token_key_row();
    providers.retain(|entry| entry["id"] != store["id"]);
    providers.push(store);
    if matches!(look, Look::KeyLong) {
        let store = providers
            .last_mut()
            .expect("App Store Connect's row was just added");
        store["display_name"] = json!(format!("Store{TAIL}{TAIL}"));
        for field in store["fields"]
            .as_array_mut()
            .expect("the row lists its fields")
        {
            field["label"] = json!(format!(
                "{}{TAIL}",
                field["label"].as_str().unwrap_or_default()
            ));
        }
    }
    if matches!(look, Look::Long | Look::LongEntry | Look::SecondKeyLong) {
        let providers = catalog["result"]["providers"]
            .as_array_mut()
            .expect("the recorded catalog lists providers");
        providers.insert(
            0,
            json!({
                "id": "apikey:long", "provider": "long",
                "display_name": format!("Provider{TAIL}{TAIL}"),
                "mode": "key", "account_id": "required", "device_option": false,
                "media_choice": true,
            }),
        );
    }
    if let Some(warning) = warning(look) {
        let entry = catalog["result"]["providers"]
            .as_array_mut()
            .expect("the recorded catalog lists providers")
            .iter_mut()
            .find(|entry| entry["id"] == CLAUDE)
            .expect("the recorded catalog lists Claude");
        entry["warning"] = warning;
        if matches!(look, Look::WarningLong) {
            entry["display_name"] = json!(format!("Claude{TAIL}{TAIL}"));
        }
    }
    // The recorded catalog already lists Google's two browser sign-ins,
    // Antigravity and Gemini, which the second-account scene picks from.
    if matches!(
        look,
        Look::GetKeyGitHub | Look::GetKeyOpenAI | Look::GetKeyLong
    ) {
        let id = if matches!(look, Look::GetKeyOpenAI) {
            OPENAI_KEY
        } else {
            GITHUB_KEY
        };
        let providers = catalog["result"]["providers"]
            .as_array_mut()
            .expect("the recorded catalog lists providers");
        let mut row = key_row_with_address(id);
        if matches!(look, Look::GetKeyLong) {
            row["display_name"] = json!(format!("GitHub{TAIL}{TAIL}"));
        }
        providers.retain(|entry| entry["id"] != row["id"]);
        providers.push(row);
    }
    if matches!(look, Look::KeyNote) {
        let providers = catalog["result"]["providers"]
            .as_array_mut()
            .expect("the recorded catalog lists providers");
        let row = key_row_with_note();
        providers.retain(|entry| entry["id"] != row["id"]);
        providers.push(row);
    }
    catalog
}

/// What the vault says before a sign-in with a Claude plan, as the scenes
/// show it.
fn warning(look: Look) -> Option<Value> {
    let text = "Anthropic doesn't allow using a Claude plan in other companies' apps, and it can \
        block your Claude account without notice. This also counts for reading your usage \
        limits. With an API key you're on the safe side.";
    let rules = "https://code.claude.com/docs/en/legal-and-compliance";
    Some(match look {
        Look::Warning => json!({
            "text": text,
            "rules": {"title": "Anthropic's rules", "url": rules},
            "instead": "apikey:anthropic",
        }),
        Look::WarningLong => json!({
            "text": format!("{text} {TAIL}{TAIL}{TAIL} {text}"),
            "rules": {"title": format!("Rules{TAIL}{TAIL}"), "url": rules},
            "instead": "apikey:nobody",
        }),
        Look::WarningUnreadable => json!({"words": text}),
        _ => return None,
    })
}

pub(super) fn show(s: &mut App, look: Look) {
    s.windows.scene_mut().gate.look_only();
    let place = s
        .views()
        .iter()
        .find(|view| view.template_name() == TITLE)
        .expect("Sign-ins & keys is a place")
        .id
        .clone();
    s.show_view(&place);
    let mut rows = super::gateway::rows(Preview::AddDialog);
    // The vault already holds a key or an account for the entry the
    // second-key and second-account scenes pick.
    match look {
        Look::SecondKey | Look::SecondKeyTaken => rows.push(super::connector(
            "apikey:openai",
            "OpenAI",
            "ai_models",
            "ok",
            Some("openai"),
            true,
        )),
        Look::SecondKeyLong => rows.push(super::connector(
            "apikey:long",
            "Long",
            "ai_models",
            "ok",
            None,
            true,
        )),
        Look::SecondAccount => rows.push(super::connector(
            ANTIGRAVITY,
            "Antigravity",
            "ai_models",
            "ok",
            Some("google"),
            false,
        )),
        _ => {}
    }
    let (vault, _) = inventory_with_catalog(rows, catalog(look));
    assert!(
        vault.gateway_choices().is_some(),
        "the recorded catalog offers gateways"
    );
    let provider = |id: &str| Some(Pick::Provider(id.into()));
    let long = format!("Provider{TAIL}");
    let (query, entry, preview) = match look {
        Look::List | Look::Gateway | Look::Custom => ("", None, Preview::AddDialog),
        Look::Match => ("DeepSeek", provider("apikey:deepseek"), Preview::AddDialog),
        Look::Auth => ("ChatGPT", provider("chatgpt:openai"), Preview::AddDialog),
        Look::Account => (
            "Cloudflare",
            provider("apikey:cloudflare-workers-ai"),
            Preview::AddDialog,
        ),
        Look::Nothing => ("acme", None, Preview::AddDialog),
        Look::Entry => ("DeepSeek", provider("apikey:deepseek"), Preview::AddKeyStep),
        Look::Browser => (
            "ChatGPT",
            provider("chatgpt:openai"),
            Preview::AddBrowserStep,
        ),
        Look::Long | Look::SecondKeyLong => {
            (long.as_str(), provider("apikey:long"), Preview::AddDialog)
        }
        Look::SecondKey | Look::SecondKeyTaken => {
            ("OpenAI (API", provider("apikey:openai"), Preview::AddDialog)
        }
        Look::SecondAccount => ("ant", provider(ANTIGRAVITY), Preview::AddDialog),
        Look::Warning | Look::WarningLong | Look::WarningUnreadable => {
            ("Claude", provider(CLAUDE), Preview::AddDialog)
        }
        Look::LongEntry => (long.as_str(), provider("apikey:long"), Preview::AddKeyStep),
        Look::KeyFields | Look::KeyNamed | Look::KeyLong => {
            ("App Store", provider(STORE), Preview::AddDialog)
        }
        Look::GetKeyGitHub | Look::GetKeyLong => {
            ("github", provider(GITHUB_KEY), Preview::AddKeyStep)
        }
        Look::GetKeyOpenAI => ("OpenAI", provider(OPENAI_KEY), Preview::AddKeyStep),
        Look::KeyNote => ("AI Studio", provider(NOTE_KEY), Preview::AddKeyStep),
    };
    let mut picker = Picker::scene(query, entry, false);
    if matches!(look, Look::Long | Look::SecondKeyLong) {
        picker.account = TextEdit::new(format!("account-{TAIL}"));
    }
    match look {
        Look::SecondKey | Look::SecondAccount => {
            let free = vault.free_name(match look {
                Look::SecondAccount => ANTIGRAVITY,
                _ => "apikey:openai",
            });
            picker.name = TextEdit::new(free.as_deref().unwrap_or_default());
            picker.suggested = free;
        }
        Look::SecondKeyTaken => {
            picker.name = TextEdit::new("work");
            picker.refused = Some((
                "work".into(),
                key_name::taken(key_name::Kind::Key, Some("work"), "OpenAI"),
            ));
        }
        Look::SecondKeyLong => picker.name = TextEdit::new(format!("key-{TAIL}{TAIL}")),
        Look::Warning | Look::WarningLong | Look::WarningUnreadable => picker.warned = true,
        _ => {}
    }
    let mut state = State {
        vault,
        add: Some(picker),
        preview: Some(preview),
        ..State::default()
    };
    match look {
        Look::Gateway => {
            state.create = Some(Form::Gateway(Box::new(GatewayForm::filled(
                "https://llm.acme.example/v1",
                "acme",
            ))));
        }
        Look::Custom => {
            state.create = Some(Form::Plain(Box::new(PlainForm::filled("acme-search"))));
        }
        Look::KeyFields | Look::KeyNamed | Look::KeyLong => {
            if let Some(picker) = state.add.as_mut() {
                picker.continued = true;
            }
            state.create = key_form(&state.vault, look);
        }
        _ => {}
    }
    *s.panes.sign_ins = state;
    open_in_scene(s);
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    /// Each scene's catalog lists every entry once. The recorded catalog the
    /// scenes start from may come to list a row a scene also adds, as it
    /// came to list Google's two browser sign-ins; a doubled entry would
    /// draw twice in the list under one key.
    #[test]
    fn each_scene_catalog_lists_every_entry_once() {
        for look in Look::ALL {
            let catalog = catalog(look);
            let providers = catalog["result"]["providers"].as_array().unwrap();
            let mut seen = HashSet::new();
            for entry in providers {
                let id = entry["id"].as_str().unwrap();
                assert!(seen.insert(id), "{id} is listed twice");
            }
        }
    }
}
