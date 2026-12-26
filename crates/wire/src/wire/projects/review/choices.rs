//! What a review asks of the person besides approving: the services its
//! packages need connected, and the lists it asks them to pick from. The
//! shapes are the ones `sections.json` of `fixtures/catalog-review-v2/`
//! records.
//!
//! A need is information: a package starts working once its service is
//! connected, and connecting is a separate step. A pick is part of the
//! approval: the apply names exactly what was picked, by each list's key.

use serde::Deserialize;
use serde::de::{Deserializer, Error as _};
use serde_json::Value;

use super::body::PackageRef;
use super::handle::ConnectRef;
use crate::wire::card_picks;

/// A service one package of the review needs connected, and the handle a
/// connection made from this review is kept under.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Need {
    pub connect_ref: ConnectRef,
    /// The module that uses the connection, such as `plexus`.
    pub consumer: String,
    pub package: String,
    pub version: String,
    pub provider: String,
    /// The exact address a sign-in for an MCP server belongs to. The
    /// install review recordings before this one show other kinds of
    /// sign-in with no address, so the member may be left out.
    #[serde(default)]
    pub resource: Option<String>,
}

/// The lists a review asks the person to pick from.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Picks {
    pub sections: Vec<Pick>,
}

/// The fewest and the most packages one list asks for together.
const TOGETHER: std::ops::RangeInclusive<usize> = 2..=16;

/// One list to pick from, for one exact package version or for several
/// plugins at once, for each of which the one answer counts.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(from = "RawPick")]
pub struct Pick {
    /// What the apply names the list by.
    pub key: String,
    /// What is picked, in the service's words: `ability` (something a
    /// module lets the package use, such as calendars), `destination`
    /// (where the package posts) or `alfonso` (who may use a plugin).
    pub kind: String,
    pub label: String,
    pub min: u32,
    pub max: u32,
    pub options: Vec<PickOption>,
    /// The packages the list is for, by name. Empty when the service didn't
    /// say in a way it can be read: neither or both of its two forms, or
    /// several that aren't 2 to 16 different ones in the order of their
    /// names. Such a list can't be offered.
    pub packages: Vec<PackageRef>,
    /// The module whose things an `ability` list offers. Both `destination`
    /// and `alfonso` lists leave the member out.
    pub provider_module: Option<String>,
    /// A line the service adds under the list's label, such as who keeps
    /// access whatever is picked. Plain text held to the label's rules
    /// ([`Pick::plain`]); most lists leave the member out.
    pub note: Option<String>,
    /// The options that start picked, such as the Fonsos whose access an
    /// update ends. The person can change them, and only what is picked at
    /// approval counts. The member is left out when nothing starts picked.
    pub preselected: Option<Vec<String>>,
    /// The permissions its ticks give, as served, for the person to sign
    /// ([`crate::permission_sign::review`]). Only an app that says it accepts
    /// them gets a list with them ([`super::accepting_signed_picks`]).
    pub grant: Option<Value>,
}

/// A list as sent. It names its one package in `package` and `version`, or
/// several in `packages`, which only an app that says it accepts them gets
/// ([`super::accepting_shared_lists`]).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPick {
    key: String,
    kind: String,
    label: String,
    min: u32,
    max: u32,
    options: Vec<PickOption>,
    #[serde(default)]
    package: Option<String>,
    #[serde(default)]
    version: Option<String>,
    #[serde(default)]
    packages: Option<Vec<PackageRef>>,
    #[serde(default)]
    provider_module: Option<String>,
    #[serde(default)]
    note: Option<String>,
    #[serde(default)]
    preselected: Option<Vec<String>>,
    #[serde(default, deserialize_with = "grant")]
    grant: Option<Value>,
}

/// Without the switch this app never asks for such a list, and reads one as
/// a member it doesn't know.
fn grant<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Value>, D::Error> {
    if !crate::permission_sign::offered() {
        return Err(D::Error::unknown_field("grant", &[]));
    }
    Value::deserialize(d).map(Some)
}

impl From<RawPick> for Pick {
    fn from(raw: RawPick) -> Self {
        let packages = match (raw.package, raw.version, raw.packages) {
            (Some(package), Some(version), None) => vec![PackageRef { package, version }],
            (None, None, Some(several))
                if TOGETHER.contains(&several.len())
                    && several
                        .windows(2)
                        .all(|pair| pair[0].package < pair[1].package) =>
            {
                several
            }
            _ => Vec::new(),
        };
        Self {
            key: raw.key,
            kind: raw.kind,
            label: raw.label,
            min: raw.min,
            max: raw.max,
            options: raw.options,
            packages,
            provider_module: raw.provider_module,
            note: raw.note,
            preselected: raw.preselected,
            grant: raw.grant,
        }
    }
}

/// One option of a list, named by the id the apply sends back unchanged.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PickOption {
    pub id: String,
    pub label: String,
}

impl Pick {
    /// Whether the list's label and note are plain text that can't change
    /// the lines around them: no control characters, no line or paragraph
    /// separators, and no characters that change the reading order. The
    /// service refuses such a label or note; one that arrives anyway can't
    /// be shown as the person would read it, so the list isn't offered.
    pub fn plain(&self) -> bool {
        let plain = |text: &str| !text.chars().any(crate::wire::disguises_text);
        plain(&self.label) && self.note.as_deref().is_none_or(plain)
    }

    /// The list as the app's shared rules for picks take it.
    pub fn section(&self) -> card_picks::Section {
        card_picks::Section {
            key: self.key.clone(),
            label: self.label.clone(),
            min: self.min,
            max: self.max,
            options: self
                .options
                .iter()
                .map(|option| card_picks::PickOption {
                    id: option.id.clone(),
                    label: option.label.clone(),
                    detail: None,
                })
                .collect(),
            item_noun: None,
            default: self.preselected.clone().unwrap_or_default(),
            exclusive: Vec::new(),
            searchable: false,
            empty: None,
            input: None,
        }
    }
}
