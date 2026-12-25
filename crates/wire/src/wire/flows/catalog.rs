//! Basal's display metadata for copies, persona flows and template packages.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};
use subc_client_rs::SubcConsumer;

use super::when::{Ends, When, read_when};
use super::{Op, body, call_options, describe_for, request, text};

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct Display {
    pub template: Option<String>,
    pub params: Option<BTreeMap<String, Value>>,
    pub made_by: Option<Maker>,
    pub persona: Option<PersonaFlow>,
    pub icon: Option<String>,
    pub name: Option<Name>,
    pub expires_at_ms: Option<i64>,
    // Who keeps the copy in place. Absent means nobody does, so the copy is
    // its owner's to uninstall: Basal omits the field for such a copy, and
    // builds older than flows-phone-v1.7 never send it.
    #[serde(default, deserialize_with = "keeper")]
    pub managed_by: Option<Keeper>,
    // When the serving version runs, as facts beside the `trigger` words.
    // Basal sends it only while the version's manifest is available, and
    // older builds never do; without it the words are all there is.
    #[serde(default, deserialize_with = "read_when")]
    pub when: Option<When>,
    // How the author declared the flow stops. Basal leaves it out when the
    // serving version declares no ending, and older builds never send it:
    // either way no ending is declared, which says nothing more.
    #[serde(default)]
    pub ends: Option<Ends>,
}

/// What keeps a flow's copy in place: it puts the copy back if it is
/// removed, so the copy can be turned off but not uninstalled.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Keeper {
    /// A Prefrontal persona, which keeps one copy for each Alfonso with it.
    Persona {
        persona_id: String,
        // The persona's display title; a persona registered without one
        // has none to send.
        #[serde(default)]
        title: Option<String>,
    },
    /// A module, by its id.
    Module { module: String },
    /// Something this app can't name: a kind of keeper Basal added later,
    /// or one whose fields this app can't read. The copy is kept all the
    /// same.
    #[serde(other)]
    Unknown,
}

/// Reads `managed_by`. A keeper this app can't read still keeps the copy,
/// so it reads as [`Keeper::Unknown`] rather than costing the whole row.
fn keeper<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Keeper>, D::Error> {
    Ok(Option::<Value>::deserialize(from)?
        .filter(|value| !value.is_null())
        .map(|value| serde_json::from_value(value).unwrap_or(Keeper::Unknown)))
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Maker {
    Agent { agent_id: String },
    Module { module: String },
    Operator,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct PersonaFlow {
    pub package: String,
    pub id: String,
    // The persona's display title, when basal registered one with it; older
    // replies omit the field, which means the persona has no title to show.
    #[serde(default)]
    pub title: Option<String>,
    pub source_kind: String,
    pub module: Option<String>,
    pub off: bool,
    pub reason: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Name {
    pub text: String,
    pub parts: Vec<NamePart>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum NamePart {
    Text { text: String },
    Time { time_ms: i64 },
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Template {
    pub name: String,
    pub title: Option<String>,
    pub purpose: Option<String>,
    pub icon: Option<String>,
    pub version: u64,
    pub copies: Option<u64>,
    pub made_by: Option<TemplateMakers>,
    pub params: Vec<Parameter>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct TemplateMakers {
    pub agents: Option<bool>,
    pub personas: Option<Vec<String>>,
    // Each listed persona's display title by id, when basal knows it; older
    // replies omit the map, and a listed id missing from it has no title.
    #[serde(default)]
    pub persona_titles: Option<BTreeMap<String, String>>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Parameter {
    pub name: String,
    pub title: Option<String>,
    pub labels: Option<BTreeMap<String, String>>,
}

pub fn templates_reply(bytes: &[u8]) -> Result<Vec<Template>, String> {
    body(bytes).and_then(|value| templates(&value))
}

/// A template catalog body, without the live result envelope.
pub fn templates(value: &Value) -> Result<Vec<Template>, String> {
    let rows = value
        .get("templates")
        .and_then(Value::as_array)
        .ok_or("a template list without its templates")?;
    Ok(rows
        .iter()
        .filter_map(|row| match serde_json::from_value(row.clone()) {
            Ok(template) => Some(template),
            Err(error) => {
                let id = text(row, "name").unwrap_or_else(|| "?".into());
                crate::log_line!("flows: skipped template {id}: {error}");
                None
            }
        })
        .collect())
}

pub async fn fetch_templates(consumer: &SubcConsumer) -> Result<Vec<Template>, String> {
    let (target, identity, bytes) = request(Op::BasalFlowTemplates, &json!({}));
    match super::super::call(consumer, target, identity, bytes, call_options()).await {
        Ok(bytes) => templates_reply(&bytes),
        Err(error) => Err(describe_for(&error, false, "the templates", false)),
    }
}
