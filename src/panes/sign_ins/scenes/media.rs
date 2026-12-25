//! A scene of the list of what can be added, while the vault is
//! set to ask whether a new key also serves voice and media: the vault's
//! recorded catalog at that setting, with OpenAI's key picked and its switch
//! shown off, as the list first offers it. No scene installs a route, and
//! the window only looks.

use serde_json::Value;

use super::super::add::{Pick, Picker};
use super::{Preview, State, TITLE, connector, inventory_with_catalog};
use crate::state::App;

pub(super) fn catalog() -> Value {
    let sample: Value = serde_json::from_slice(include_bytes!(
        "../../../../fixtures/vault-safety-settings-v1/vault-safety-settings.json"
    ))
    .expect("the recorded catalog reads");
    sample["login.providers"]["ask"]["reply"]["body"].clone()
}

pub(super) fn show(s: &mut App) {
    s.windows.scene_mut().gate.look_only();
    let place = s
        .views()
        .iter()
        .find(|view| view.template_name() == TITLE)
        .expect("Sign-ins & keys is a place")
        .id
        .clone();
    s.show_view(&place);
    let rows = vec![connector(
        "claude",
        "Claude",
        "ai_models",
        "ok",
        Some("anthropic"),
        false,
    )];
    let (vault, _) = inventory_with_catalog(rows, catalog());
    let entry = "apikey:openai";
    assert!(
        vault
            .providers()
            .and_then(|entries| entries.iter().find(|row| row.id == entry))
            .is_some_and(|row| row.media_choice),
        "the recorded catalog asks about OpenAI's key"
    );
    *s.panes.sign_ins = State {
        vault,
        add: Some(Picker::scene(
            "openai",
            Some(Pick::Provider(entry.into())),
            false,
        )),
        preview: Some(Preview::MediaChoice),
        ..State::default()
    };
    super::super::add::open_in_scene(s);
}
