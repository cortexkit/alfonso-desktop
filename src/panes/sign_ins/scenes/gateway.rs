//! Scenes of the forms that add a company AI gateway or a key under a
//! name, and of a gateway's row. The vault's list of choices is the
//! recorded `login.providers` reply; no scene installs a route, and the
//! window only looks.

use alfonso_core::sign_ins::state::{Effect, State as Vault};
use rune::TextEdit;
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::super::add::{Pick, Picker};
use super::super::create::{Form, GatewayForm, PlainForm};
use super::{Preview, State, TITLE, connector, inventory_with_catalog};
use crate::state::App;

const GATEWAY_ID: &str = "apikey:anthropic-gw-acme";

fn catalog() -> Value {
    let sample: Value = serde_json::from_slice(include_bytes!(
        "../../../../fixtures/vault-access-approval-vectors-v1.1/login-providers.gateway.json"
    ))
    .expect("the recorded catalog reads");
    sample["body"].clone()
}

fn gateway_row(name: &str, address: &str, headers: &[&str]) -> Value {
    let mut row = connector(GATEWAY_ID, GATEWAY_ID, "ai_models", "ok", None, true);
    row["groups"] = json!(["llm-gateway"]);
    row["gateway"] = json!({
        "name": name, "vendor": "anthropic", "base_url": address,
        "auth": {"header": "authorization", "scheme": "bearer"},
        "header_names": headers,
    });
    row
}

/// A Claude sign-in, two keys among the AI models, and a search key, with
/// the new gateway once it is added.
pub(super) fn rows(preview: Preview) -> Vec<Value> {
    let mut claude = connector(
        "claude",
        "Claude",
        "ai_models",
        "ok",
        Some("anthropic"),
        false,
    );
    claude["plan"] = json!({"tier":"max_20x","source":"detected"});
    let mut rows = vec![
        claude,
        connector("openai", "OpenAI", "ai_models", "ok", Some("openai"), true),
        connector(
            "cf",
            "Cloudflare Workers AI",
            "ai_models",
            "ok",
            Some("cloudflare-workers-ai"),
            true,
        ),
    ];
    match preview {
        Preview::GatewayAdded | Preview::GatewayOpened => {
            rows.push(gateway_row("acme", "https://llm.acme.example/v1", &[]));
        }
        Preview::GatewayLong => {
            let tail = "LongUnbrokenNameToCheckThatTheControlsStillHaveRoom";
            rows.push(gateway_row(
                &format!("acme{tail}"),
                &format!("https://llm.acme.example/v1/{tail}{tail}"),
                &["x-team", "x-tenant-with-a-long-name-to-check-wrapping-here"],
            ));
        }
        _ => {}
    }
    rows.push(connector(
        "brave",
        "Brave Search",
        "search",
        "ok",
        None,
        true,
    ));
    rows
}

fn gateway_form(address: &str) -> GatewayForm {
    GatewayForm::filled(address, "acme")
}

/// Has Model Catalog say that no model of `vendor` can be used through a
/// gateway, as its refusal would, and gives the vendor's place in the form's
/// Models choice.
fn no_models(vault: &mut Vault, vendor: &str) -> usize {
    let Some(Effect::Read(read)) = vault.follow_gateway_vendor(Some(vendor)) else {
        unreachable!("a vendor just chosen is asked about");
    };
    let refusal = json!({"code": "no_coverage", "message": "no billing plane declared"});
    let refusal = CallError::Module(serde_json::from_value(refusal).expect("a refusal reads"));
    vault.read_reply(&read, Err(&refusal));
    vault
        .gateway_choices()
        .and_then(|choices| choices.vendors.iter().position(|known| known.id == vendor))
        .expect("the recorded catalog lists the vendor")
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
    let (mut vault, _) = inventory_with_catalog(rows(preview), catalog());
    assert!(
        vault.gateway_choices().is_some(),
        "the recorded catalog offers gateways"
    );
    if matches!(preview, Preview::GatewayOpened | Preview::GatewayLong) {
        assert!(vault.open_row(GATEWAY_ID));
    }
    let mut state = State {
        vault,
        preview: Some(preview),
        ..State::default()
    };
    match preview {
        Preview::GatewayPick => state.add = Some(Picker::scene("", Some(Pick::Gateway), false)),
        Preview::GatewaySearch => state.add = Some(Picker::scene("acme", None, false)),
        Preview::PlainPick => state.add = Some(Picker::scene("", Some(Pick::Plain), false)),
        Preview::GatewayForm => {
            state.create = Some(Form::Gateway(Box::new(gateway_form(
                "https://llm.acme.example/v1",
            ))));
        }
        Preview::GatewayNoModels => {
            let mut form = gateway_form("https://llm.acme.example/v1");
            form.vendor = no_models(&mut state.vault, "openai");
            state.create = Some(Form::Gateway(Box::new(form)));
        }
        Preview::GatewayRefused => {
            state.create = Some(Form::Gateway(Box::new(gateway_form(
                "https://llm.acme.example/v1/messages",
            ))));
        }
        Preview::GatewayOther => {
            let mut form = gateway_form("https://llm.acme.example/v1");
            // Other comes after the vault's three named gateways.
            form.kind = 3;
            form.key_header = TextEdit::new("x-api-key");
            form.headers = vec![TextEdit::new("x-team: research")];
            state.create = Some(Form::Gateway(Box::new(form)));
        }
        Preview::PlainForm => {
            state.create = Some(Form::Plain(Box::new(PlainForm::filled("acme-search"))));
        }
        Preview::GatewayLong => {
            let tail = "LongUnbrokenNameToCheckThatTheControlsStillHaveRoom";
            let mut form = gateway_form(&format!("https://llm.acme.example/v1/{tail}{tail}"));
            form.kind = 3;
            form.key_header = TextEdit::new(format!("x-{tail}"));
            form.name = TextEdit::new(format!("acme{tail}"));
            form.headers = vec![TextEdit::new(format!("x-team: {tail}{tail}"))];
            state.create = Some(Form::Gateway(Box::new(form)));
        }
        _ => {}
    }
    *s.panes.sign_ins = state;
    super::super::add::open_in_scene(s);
}
