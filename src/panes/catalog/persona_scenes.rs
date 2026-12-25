//! The Catalog with personas on its side: this computer's private persona
//! Reviewer, a copy of Code 2.0.0, above the CortexKit personas Code, Chat
//! and Code and web, with Code installed here. The packages, what is
//! installed and the private list are synthetic and go through the live
//! decoders; the window never stands them in for a read.

use alfonso_core::panes::catalog::{Chip, Pick};
use alfonso_core::wire::cloud_catalog::browse::{self, Kind};
use alfonso_core::wire::persona_authoring::SlotReference;
use alfonso_core::wire::persona_authoring::private::list_reply;
use serde_json::json;

use super::lifecycle_scenes::{add, catalog_version, installed, offer, used_by};
use super::scenes::story;
use crate::state::App;

/// The computer the scenes name.
pub(crate) const COMPUTER: &str = "Studio";
pub(crate) const CODE: &str = "@cortexkit/persona-code";

/// The private persona's slot reference.
pub(crate) fn reviewer() -> SlotReference {
    SlotReference::parse(&format!("local:persona-reviewer@{}", "a1".repeat(32)))
        .expect("a slot reference")
}

/// Reviewer as `persona.list` would give it: version 1, built on nothing,
/// copied from Code 2.0.0, and used by the Fonso Mira and quick-session
/// slot 0.
pub(crate) fn private_list() -> alfonso_core::wire::persona_authoring::private::PersonaList {
    let slot = reviewer();
    let digest = slot.digest.as_str().to_owned();
    let name = "local:persona-reviewer";
    let reply = json!({"result": {"personas": [{
        "created_at_ms": 0, "updated_at_ms": 0,
        "description": "Checks changes against project guidelines.",
        "digest": digest, "id": name, "name": name, "latest": true, "lineage": "<lineage>",
        "extends": null, "forked_from": {"name": CODE, "version": "2.0.0"},
        "selectable": true, "selector": {"package": name, "version": digest},
        "slot": slot.to_string(), "source": {"digest": digest, "kind": "local"},
        "title": "Reviewer", "version": 1,
        "used_by": {
            "agents": [{"agent_id": "mira", "name": "Mira", "version": 1}],
            "slots": [{"slot": 0, "version": 1}],
        },
    }]}});
    list_reply(Ok(&serde_json::to_vec(&reply).expect("a sample list"))).expect("the sample list")
}

/// The Catalog's personas as these scenes list them, in place of the
/// story's own.
pub(super) fn personas(s: &mut App, code_version: &str) {
    let packages: Vec<_> = [
        (
            "persona-code",
            "Code",
            "Works with files in the project folder.",
        ),
        ("persona-chat", "Chat", "A conversation without tools."),
        (
            "persona-code-web",
            "Code and web",
            "Adds web search to Code.",
        ),
    ]
    .into_iter()
    .map(|(name, title, summary)| {
        json!({
            "name": format!("@cortexkit/{name}"), "title": title, "kind": "persona",
            "latest_version": "2.0.0", "first_party": true,
            "published_at": "2026-12-10T09:00:00Z", "summary": summary,
        })
    })
    .collect();
    let page = json!({"schema": "ck-catalog-browse/v1", "next_cursor": null, "packages": packages});
    let page = browse::decode(&serde_json::to_vec(&page).expect("a sample page"))
        .expect("the sample page");
    let held = &mut *s.data.cloud_catalog;
    let packages = held.packages.get_or_insert_with(Vec::new);
    packages.retain(|package| package.kind != Kind::Persona);
    packages.splice(0..0, page.packages);
    catalog_version(s, CODE, code_version, "2026-12-16T09:00:00Z");
    installed(s, |rows| add(rows, CODE, "persona", "2.0.0"));
    *s.data.this_computer = Some(COMPUTER.into());
    crate::source::persona_list::scene(s, private_list());
}

/// The Catalog's personas with Reviewer picked: its card with Edit…,
/// Fork…, Publish… and Delete….
pub(crate) fn private(s: &mut App) {
    story(s, Chip::Personas, None);
    personas(s, "2.0.0");
    s.windows.scene_mut().panes.catalog.pick = Some(Pick::Private(reviewer()));
}

/// The Catalog's personas with Code picked, installed at 2.0.0, and 2.1.0
/// offered by this computer as an update.
pub(crate) fn update(s: &mut App) {
    story(s, Chip::Personas, None);
    personas(s, "2.1.0");
    offer(s, CODE, "2.1.0");
    used_by(s, CODE, &[], "prefrontal");
    s.windows.scene_mut().panes.catalog.pick = Some(Pick::Package(CODE.into()));
}
