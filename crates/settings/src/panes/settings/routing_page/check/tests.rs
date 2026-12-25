//! What may be saved on AI Model Routing's page, over the draft samples in
//! `fixtures/route-settings-draft-3/` and settings of the module built to
//! go with them.

use serde_json::json;

use super::*;
use crate::panes::settings::levels::{Half, test_data};
use crate::wire::routing_page::page_reply;
use crate::wire::settings::{decode_modules, decode_schema};

mod edits;
mod plan;
mod read;

const PAGE: &str = fixture!("route-settings-draft-3/page.reply.json");
const PAGE_CHANGE: &str = fixture!("route-settings-draft-3/page-change.reply.json");

/// The two paths the sample's draft writes. The model's id has a slash,
/// which is written `~1` in a path.
const SCALE: &str = "/quality_at_100";
const TERRA: &str = "/models/openai~1gpt-6.1-terra/not_for";

/// How a plan with several sign-ins picks one. The settings built here hold
/// `hybrid`; its default is `sticky`.
const STRATEGY: &str = "/accounts/strategy";

/// The sample's base generation.
const GENERATION: u64 = 17;

fn sample(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn page(reply: &Value) -> Page {
    page_reply(reply.to_string().as_bytes()).unwrap()
}

/// `reply` with the member at `pointer` set to `value`.
fn with(reply: &Value, pointer: &str, value: Value) -> Value {
    let mut reply = reply.clone();
    *reply.pointer_mut(pointer).expect(pointer) = value;
    reply
}

/// The sample's page for a draft that holds `edits` instead.
fn drafted(edits: Value) -> Page {
    page(&with(&sample(PAGE_CHANGE), "/edits", edits))
}

/// An edit of this computer's own routing settings.
fn set(path: &str, value: Value) -> Value {
    json!({"module_id": "striatum", "layer": "user", "path": path, "set": value})
}

fn remove(path: &str) -> Value {
    json!({"module_id": "striatum", "layer": "user", "path": path, "remove": true})
}

/// The schema routing serves today, with the scale's setting that its page
/// writes, and the pay-per-token switch for every plan at once that older
/// schemas have.
fn schema() -> Schema {
    let mut served = sample(fixture!("route-settings-schema-v1.2/served.json"));
    let user = json!(["user"]);
    served["properties"]["quality_at_100"] = json!({"type": "number", "x-ck-layers": user});
    served["properties"]["accounts"]["properties"]["metered_fallback"] =
        json!({"type": "boolean", "default": false, "x-ck-layers": user});
    decode_schema(
        json!({"module_id": "striatum", "schema_digest": "served", "schema": served})
            .to_string()
            .as_bytes(),
    )
    .unwrap()
}

/// Settings as the app has read them, with routing as the one provider.
struct Settings {
    state: SettingsState,
    reads: Reads,
    names: ModuleNames,
}

impl Settings {
    /// Everything read, at the sample's generation.
    fn read() -> Self {
        let mut settings = Self::unread();
        settings.read_again(GENERATION, own(), |_| {});
        settings
    }

    /// The module's schema is here and its settings aren't yet.
    fn unread() -> Self {
        let mut state = SettingsState::default();
        state.schemas.insert("striatum".into(), Ok(schema()));
        let mut settings = Self {
            state,
            reads: Reads::default(),
            names: names(),
        };
        settings.watch("served", None);
        settings
    }

    /// What Settings' watch says of the module.
    fn watch(&mut self, schema_digest: &str, pending_plan: Option<&str>) {
        let modules = json!({"stamped": true, "modules": [{
            "module_id": "striatum", "gated": true, "status": "adopted",
            "schema_digest": schema_digest, "approved_generation": GENERATION,
            "pending_plan": pending_plan
        }]});
        self.state.modules = Some(Ok(decode_modules(modules.to_string().as_bytes()).unwrap()));
    }

    /// The module's settings at Everywhere are asked for and answered:
    /// `own` is this computer's document, and `change` may still alter the
    /// reply.
    fn read_again(&mut self, generation: u64, own: Value, change: impl FnOnce(&mut Show)) {
        let read = self
            .reads
            .begin(key(), None, &test_data::registry(), 1)
            .unwrap();
        let mut shown = test_data::show(
            &read,
            Half::Shown,
            generation,
            own.clone(),
            json!({STRATEGY: "user", TERRA: "user"}),
        );
        test_data::layer(&mut shown, "user", None, None, own);
        change(&mut shown);
        let above = test_data::show(
            &read,
            Half::Above,
            generation,
            json!({"accounts": {"strategy": "sticky"}, "models": {}}),
            json!({STRATEGY: "default", "/models": "default"}),
        );
        for (half, show) in [(Half::Shown, shown), (Half::Above, above)] {
            assert!(self.reads.receive(&mut self.state, &read, half, Some(show)));
        }
    }

    fn savable(&self, page: &Page) -> Result<Vec<Edit>, Unsavable> {
        savable(page, &self.state, &self.reads, &self.names)
    }

    fn press(&self, page: &Page) -> Press {
        Press::new(page, &self.state, &self.reads, &self.names)
            .unwrap_or_else(|why| panic!("the draft can be saved, but: {why:?}"))
    }
}

/// This computer's own routing settings.
fn own() -> Value {
    json!({
        "accounts": {"strategy": "hybrid"},
        "models": {"openai/gpt-6.1-terra": {"not_for": ["example.untitled"]}}
    })
}

/// The running modules, with routing as the one provider.
fn names() -> ModuleNames {
    let catalog = json!({"generation": 1, "modules": [{
        "module_id": "striatum", "display_name": "AI Model Routing", "ready": true,
        "roles": [], "control_ops": [], "nonce_verified": true,
        "capabilities": {
            "provides": ["routing/v1", crate::wire::routing_page::CAPABILITY],
            "requires": [], "must_never_reach": []
        }
    }]});
    let names = ModuleNames::from_catalog(&serde_json::from_value(catalog).unwrap());
    assert!(names.routing_page());
    names
}
