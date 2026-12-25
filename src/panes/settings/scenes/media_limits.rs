//! Pictures of Voice and Media's request limits: the Add sheet with a
//! provider picked, the sheet once every provider has a limit, and the page
//! listing saved limits, one of them for a provider Voice and Media no
//! longer serves under a long id.

use alfonso_core::panes::settings::Page;
use alfonso_core::wire::health::ModuleNames;
use alfonso_core::wire::settings::{Schema, Show, decode_schema, decode_show};
use serde_json::{Value, json};

use super::super::{fields, sample, settings_pane};
use super::*;

/// Which picture a scene draws.
#[derive(Clone, Copy)]
pub(crate) enum Limits {
    /// The sheet open over an empty page, OpenAI picked and a limit typed.
    Sheet,
    /// The sheet open once every provider Voice and Media lists already
    /// has a limit.
    AllLimited,
    /// The page with saved limits, one for a provider no longer served.
    Listed,
}

const MODULE: &str = "colliculus";

/// Voice and Media's schema as its build serves it, pinned in `fixtures/`.
fn schema() -> Option<Schema> {
    let schema: Value = serde_json::from_slice(include_bytes!(
        "../../../../fixtures/settings-census/colliculus.schema.json"
    ))
    .ok()?;
    decode_schema(
        &serde_json::to_vec(&json!({
            "module_id": MODULE, "schema_digest": "census", "schema": schema
        }))
        .ok()?,
    )
    .ok()
}

fn show(here: &Value) -> Option<Show> {
    decode_show(
        &serde_json::to_vec(&json!({
            "module_id": MODULE, "base_generation": 3, "project_id": null,
            "effective": here, "sources": {}, "stamped": true,
            "layers": [{"layer": "user", "document": here}]
        }))
        .ok()?,
    )
    .ok()
}

/// Voice and Media declaring three remote providers and one engine on
/// this computer.
fn names() -> Option<ModuleNames> {
    let engines = json!([
        {"provider": "openai", "local": false},
        {"provider": "google", "local": false},
        {"provider": "elevenlabs", "local": false},
        {"provider": "whisper", "local": true}
    ]);
    let list = serde_json::from_value(json!({
        "op": "catalog.list", "generation": 1,
        "modules": [{"module_id": MODULE, "display_name": "Voice and Media",
            "roles": [], "control_ops": [],
            "role_declarations": {"media-provider/v1": {"engines": engines}}}]
    }))
    .ok()?;
    Some(ModuleNames::from_catalog(&list))
}

pub(crate) fn scene(s: &mut App, picture: Limits) {
    let here = match picture {
        Limits::Sheet => json!({}),
        Limits::AllLimited => {
            json!({"provider_rate_per_min": {"openai": 60, "google": 30, "elevenlabs": 10}})
        }
        Limits::Listed => json!({"provider_rate_per_min": {
            "openai": 60,
            "a-provider-from-an-older-release-with-a-very-long-identifier": 5
        }}),
    };
    sample::setup(s, Page::Values(MODULE.into(), media_limits::MAP.into()));
    let (Some(schema), Some(show), Some(names)) = (schema(), show(&here), names()) else {
        return;
    };
    if let Some(Ok(roster)) = &mut s.data.settings.modules
        && let Ok(row) = serde_json::from_value(json!({
            "module_id": MODULE, "display_name": "Voice and Media", "gated": true,
            "status": "adopted"
        }))
    {
        roster.modules.push(row);
    }
    sample::install(s, (schema, show));
    s.data.apply_module_names(names);
    if matches!(picture, Limits::Listed) {
        return;
    }
    let window = s.windows.first_id();
    let Some(pane) = settings_pane(s, window) else {
        return;
    };
    let opener = fields::control_key(pane, media_limits::MAP);
    let place = Place::Map(media_limits::MAP);
    if !start(s, window, media_limits::MAP, place, opener) || matches!(picture, Limits::AllLimited)
    {
        return;
    }
    let Some(Dialog::SettingsAdd(opened)) = &mut *s.windows.get_mut(window).dialog else {
        return;
    };
    opened.own = Own::Limits {
        picked: Some("openai".into()),
    };
    if let Some(Slot {
        input: Input::Typed { edit, touched },
        ..
    }) = opened.slots.first_mut()
    {
        **edit = TextEdit::new("60");
        *touched = true;
    }
}
