//! The persona a head's hire proposal names, and what comes with it.
//!
//! A proposal names its persona in `agent.hire`'s own terms: a persona that
//! comes with Prefrontal by its id, a persona from the Catalog by its
//! package (installed with the hire), or one the head wrote for this hire
//! (`compose`), which Prefrontal saves in the hire's workspace once the
//! person approves. A written persona's text comes as the proposal's
//! Markdown attachment.
//!
//! A Catalog persona may offer lists the person picks from, such as which
//! calendars it may read (`picks`). Approve sends the person's picks as
//! `selections`, each list's chosen ids under its `key`, and Prefrontal
//! refuses an approval whose picks don't fit a list. A proposal may also
//! change the persona's own choices of what the Alfonso may use
//! (`configuration`), which a changed hire copies.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::{Value, json};

/// The persona a proposal names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Persona {
    /// A persona that comes with Prefrontal, by id.
    Builtin(String),
    /// A persona from the Catalog, installed with the hire.
    Catalog(Package),
    /// A persona the head wrote for this hire.
    Composed(Composed),
}

/// A Catalog persona, by its package.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Package {
    /// The full name, `@scope/name`.
    pub package: String,
    /// The head's own proposal may leave it out to take the newest; the
    /// card Prefrontal files names the version its install review picked.
    #[serde(default)]
    pub version: Option<String>,
}

/// A persona the head wrote for this hire.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Composed {
    /// The composition as the head sent it. A changed hire sends it back
    /// unchanged, so Prefrontal saves what the person was shown.
    pub compose: Value,
    pub title: String,
    pub summary: Option<String>,
    /// The persona's id it is built on, which comes with Prefrontal.
    pub extends: Option<String>,
}

/// The members of a composition the card shows. Prefrontal requires each
/// of them; the card still shows a persona that lacks one, with less said.
#[derive(Deserialize)]
struct RawCompose {
    title: String,
    /// Shown under the title; without it the line starts with what the
    /// persona is built on.
    #[serde(default)]
    summary: Option<String>,
    /// Without it the line doesn't say what the persona is built on.
    #[serde(default)]
    extends: Option<String>,
}

impl Persona {
    /// The persona as a proposal's `persona` member names it: an id, a
    /// `{package, version}`, or a `{compose: …}`. None for another shape.
    pub fn read(value: &Value) -> Option<Self> {
        if let Some(id) = value.as_str() {
            return Some(Self::Builtin(id.to_owned()));
        }
        if let Some(compose) = value.get("compose") {
            compose.as_object()?;
            let raw: RawCompose = serde_json::from_value(compose.clone()).ok()?;
            return Some(Self::Composed(Composed {
                compose: compose.clone(),
                title: raw.title,
                summary: raw.summary.filter(|summary| !summary.trim().is_empty()),
                extends: raw.extends,
            }));
        }
        // Only an object names a package: serde would also read a list as
        // the struct's members in order.
        value.as_object()?;
        serde_json::from_value(value.clone())
            .ok()
            .map(Self::Catalog)
    }

    /// The persona's id among those that come with Prefrontal, if it is one.
    pub fn builtin(&self) -> Option<&str> {
        match self {
            Self::Builtin(id) => Some(id),
            _ => None,
        }
    }
}

/// One list a Catalog persona offers to pick from.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Section {
    /// What Approve names the person's picks from this list by.
    pub key: String,
    pub label: String,
    /// How many of its options the person picks, at least and at most.
    pub min: usize,
    pub max: usize,
    pub options: Vec<Choice>,
}

/// One option of a list.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Choice {
    pub id: String,
    pub label: String,
}

#[derive(Deserialize)]
struct RawPicks {
    sections: Vec<Section>,
}

/// The lists a proposal's `picks` member offers. None when it can't be
/// read: an approval can't then name the picks Prefrontal requires.
pub fn picks(value: &Value) -> Option<Vec<Section>> {
    match serde_json::from_value::<RawPicks>(value.clone()) {
        Ok(picks) => Some(picks.sections),
        Err(error) => {
            log_line!("asks: a hire's picks this app cannot read: {error}");
            None
        }
    }
}

/// One change a proposal makes to the persona's own choices of what the
/// Alfonso may use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    /// The change as the head proposed it, which a changed hire sends
    /// unchanged.
    pub raw: Value,
    /// `capability`, `flow` or `skill`.
    pub kind: String,
    /// The capability's tag, the flow's package or the skill's id.
    pub id: String,
    /// Whether it turns the item on or off; none for a change that only
    /// picks how the item reaches the model or which module serves it.
    pub checked: Option<bool>,
}

#[derive(Deserialize)]
struct RawChange {
    kind: String,
    id: String,
    /// Left out of a change that doesn't turn the item on or off.
    #[serde(default)]
    checked: Option<bool>,
}

/// A proposal's `configuration` member, row by row. None when a row can't
/// be read, since a changed hire must copy every change or none.
pub fn changes(value: &Value) -> Option<Vec<Change>> {
    let rows = value.as_array()?;
    rows.iter()
        .map(|row| {
            let raw: RawChange = serde_json::from_value(row.clone())
                .inspect_err(|error| {
                    log_line!("asks: a hire's configuration change this app cannot read: {error}");
                })
                .ok()?;
            Some(Change {
                raw: row.clone(),
                kind: raw.kind,
                id: raw.id,
                checked: raw.checked,
            })
        })
        .collect()
}

/// The person's picks, each list's chosen ids in the order the person
/// chose them, under the list's key.
pub type Selections = BTreeMap<String, Vec<String>>;

/// The `selections` member an approval carries.
pub fn selections_param(selections: &Selections) -> Value {
    json!(selections)
}
