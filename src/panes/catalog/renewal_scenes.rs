//! The Catalog with a private persona, Meal planner, built on the Catalog
//! persona Assistant, around an update of Assistant: one that waits for an
//! edit, and a version of Meal planner that took one over by itself. The
//! list, the read and the packages are made up and go through the live
//! decoders; nothing is sent.

use alfonso_core::panes::catalog::{Chip, Pick};
use alfonso_core::wire::cloud_catalog::browse;
use alfonso_core::wire::persona_authoring::SlotReference;
use alfonso_core::wire::persona_authoring::private::{
    KeptVersion, PersonaList, list_reply, read_reply,
};
use serde_json::{Value, json};

use super::lifecycle_scenes::{add, installed};
use super::persona_scenes::personas;
use super::scenes::story;
use crate::state::App;

pub(crate) const ASSISTANT: &str = "@cortexkit/persona-assistant";
const NAME: &str = "local:persona-meal-planner";
const SUMMARY: &str = "Plans the week's meals and writes the shopping list.";

/// What the service says of Meal planner's newest version.
#[derive(Clone, Copy)]
pub(crate) enum Sample {
    /// Version 3, saved by a person on Assistant 1.2.0, while Assistant `to`
    /// waits for the `reason` the service gives.
    Waits {
        to: &'static str,
        reason: &'static str,
    },
    /// Version 4, which the service made for Assistant 1.3.0.
    Renewed,
}

/// A new major version of Assistant.
pub(crate) const MAJOR: Sample = Sample::Waits {
    to: "2.0.0",
    reason: "major_version",
};
/// A smaller one that Meal planner's own text can't be saved on.
pub(crate) const REFUSED: Sample = Sample::Waits {
    to: "1.4.0",
    reason: "persona_option_changed",
};

impl Sample {
    fn version(self) -> u64 {
        match self {
            Self::Waits { .. } => 3,
            Self::Renewed => 4,
        }
    }

    /// The version of Assistant that Meal planner builds on, and the one
    /// installed.
    fn bases(self) -> (&'static str, &'static str) {
        match self {
            Self::Waits { to, .. } => ("1.2.0", to),
            Self::Renewed => ("1.3.0", "1.3.0"),
        }
    }
}

/// The slot reference of Meal planner's newest version.
pub(crate) fn meal_planner() -> SlotReference {
    SlotReference::parse(&format!("{NAME}@{}", "c3".repeat(32))).expect("a slot reference")
}

/// `persona.list` with Meal planner's newest version as `sample` has it.
pub(crate) fn list_body(sample: Sample) -> Value {
    let slot = meal_planner();
    let digest = slot.digest.as_str();
    let mut row = json!({
        "created_at_ms": 0, "updated_at_ms": 0, "description": SUMMARY,
        "digest": digest, "id": NAME, "name": NAME, "latest": true, "lineage": "<lineage>",
        "extends": ASSISTANT, "forked_from": null, "selectable": true,
        "selector": {"package": NAME, "version": digest},
        "slot": slot.to_string(), "source": {"digest": digest, "kind": "local"},
        "title": "Meal planner", "version": sample.version(),
        "used_by": {
            "agents": [{"agent_id": "mira", "name": "Mira", "version": sample.version()}],
            "slots": [],
        },
    });
    match sample {
        Sample::Waits { to, reason } => {
            row["update"] = json!({
                "package": ASSISTANT, "from": sample.bases().0, "to": to, "reason": reason,
            });
        }
        Sample::Renewed => row["renewed"] = json!(true),
    }
    json!({"result": {"personas": [row]}})
}

/// `persona.read` of that version.
pub(crate) fn read_body(sample: Sample) -> Value {
    let mut read = json!({
        "body": {
            "capabilities": [], "extends": ASSISTANT, "flows": [], "options": [],
            "prompt": "prompt.md", "skills": [],
        },
        "created_at_ms": 0, "digest": meal_planner().digest.as_str(), "edited_from": null,
        "extends": ASSISTANT, "forked_from": null, "latest": true, "lineage": "<lineage>",
        "message_tool_snapshot": {}, "name": NAME,
        "prompt": "Plan five dinners for the week. Use what is in season.\n",
        "requires": {"packages": {ASSISTANT: sample.bases().0}},
        "summary": SUMMARY, "title": "Meal planner", "updated_at_ms": 0,
        "version": sample.version(),
    });
    if matches!(sample, Sample::Renewed) {
        read["renewed"] = json!(true);
    }
    json!({ "result": read })
}

pub(crate) fn list(sample: Sample) -> PersonaList {
    list_reply(Ok(list_body(sample).to_string().as_bytes())).expect("the sample list")
}

pub(crate) fn kept(sample: Sample) -> KeptVersion {
    let digest = meal_planner().digest;
    read_reply(&digest, Ok(read_body(sample).to_string().as_bytes())).expect("the sample read")
}

/// The Catalog's personas, Assistant among them under `title`, with Meal
/// planner picked as `sample` has it.
pub(crate) fn catalog(s: &mut App, sample: Sample, title: &str) {
    story(s, Chip::Personas, None);
    personas(s, "2.0.0");
    let (_, version) = sample.bases();
    let page = json!({"schema": "ck-catalog-browse/v1", "next_cursor": null, "packages": [{
        "name": ASSISTANT, "title": title, "kind": "persona", "latest_version": version,
        "first_party": true, "published_at": "2026-12-20T09:00:00Z",
        "summary": "Helps with everyday questions and errands.",
    }]});
    let page = browse::decode(page.to_string().as_bytes()).expect("the sample page");
    let packages = s.data.cloud_catalog.packages.get_or_insert_with(Vec::new);
    packages.splice(0..0, page.packages);
    installed(s, |rows| add(rows, ASSISTANT, "persona", version));
    crate::source::persona_list::scene(s, list(sample));
    if matches!(sample, Sample::Renewed) {
        crate::source::persona_list::renewals::scene(s, &kept(sample));
    }
    s.windows.scene_mut().panes.catalog.pick = Some(Pick::Private(meal_planner()));
}
