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

/// This computer's list with the private persona Desk notes, of which the
/// person saved a second version, and Reviewer. The first is the persona of
/// Agent Coordination's `choices-local.json`, at that sample's digest.
pub(crate) fn private_versions() -> alfonso_core::wire::persona_authoring::private::PersonaList {
    let row = |slug: &str, digest: String, title: &str, version: u64, latest: bool| {
        let name = format!("local:persona-{slug}");
        json!({
            "created_at_ms": 0, "updated_at_ms": 0, "description": "Notes.",
            "digest": digest, "id": name, "name": name, "latest": latest,
            "lineage": format!("<{slug}>"), "extends": null, "forked_from": null,
            "selectable": true, "selector": {"package": name, "version": digest},
            "slot": format!("{name}@{digest}"), "source": {"digest": digest, "kind": "local"},
            "title": title, "version": version, "used_by": {"agents": [], "slots": []},
        })
    };
    let rows = [
        row("notes", OLDER_NOTES.into(), "Notes", 1, false),
        row("notes", "b2".repeat(32), "Desk notes", 2, true),
        row(
            "reviewer",
            "a1".repeat(32),
            "A reviewer whose title runs on past the end of any row it is given here",
            1,
            true,
        ),
    ];
    let reply = json!({"result": {"personas": rows}});
    list_reply(Ok(&serde_json::to_vec(&reply).expect("a sample list"))).expect("the sample list")
}

const OLDER_NOTES: &str = "3d26f47210527aab52c30b54d4cd85ea92060f770f5ccb73d497443f921addbc";

/// The personas Agent Coordination would then offer: the sample's, with every
/// kept version of each private one. With `waiting` there are two that can't be
/// picked: one of which this computer's list doesn't say which version is the
/// newest, and one that needs something not installed. A Fonso runs the older
/// version of Desk notes when `in_use`.
pub(crate) fn private_choices(
    in_use: bool,
    waiting: bool,
) -> alfonso_core::wire::agent_details::PersonaChoices {
    let mut record: serde_json::Value = serde_json::from_str(include_str!(
        "../../../fixtures/agent-persona-v1-hire-app-v1.13/choices-local.json"
    ))
    .expect("the sample");
    let choices = record["reply"]["result"]["choices"]
        .as_array_mut()
        .expect("the sample's choices");
    choices[2]["current"] = json!(in_use);
    let version = |name: &str, digest: String| {
        let mut choice = choices[2].clone();
        choice["current"] = json!(false);
        choice["id"] = json!(name);
        choice["title"] = json!(name);
        choice["source"]["digest"] = json!(digest);
        choice["selector"] = json!({"package": name, "version": digest});
        choice
    };
    let mut more = vec![
        version("local:persona-notes", "b2".repeat(32)),
        version("local:persona-reviewer", "a1".repeat(32)),
    ];
    if waiting {
        more.push(version("local:persona-travel", "c3".repeat(32)));
        more.push(version("local:persona-travel", "d4".repeat(32)));
        let mut errands = version("local:persona-errands", "e5".repeat(32));
        errands["selectable"] = json!(false);
        more.push(errands);
    }
    choices.append(&mut more);
    let reply = serde_json::to_vec(&record["reply"]).expect("the sample's reply");
    alfonso_core::wire::agent_details::persona_choices_reply(Ok(reply)).expect("the choices")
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

/// The approved Personas list with two private and two installed personas.
pub(crate) fn grouped(s: &mut App) {
    story(s, Chip::Personas, None);
    let rows = [
        (
            "reviewer",
            "a1",
            "Reviewer",
            "Checks changes against project guidelines.",
        ),
        (
            "morning-assistant",
            "b2",
            "Morning assistant",
            "Plans the day and keeps track of decisions.",
        ),
    ]
    .map(|(slug, digest, title, description)| {
        let name = format!("local:persona-{slug}");
        let digest = digest.repeat(32);
        json!({
            "created_at_ms": 0, "updated_at_ms": 0, "description": description,
            "digest": digest, "id": name, "name": name, "latest": true, "lineage": slug,
            "extends": null, "forked_from": null, "selectable": true,
            "selector": {"package": name, "version": digest}, "slot": format!("{name}@{digest}"),
            "source": {"digest": digest, "kind": "local"}, "title": title, "version": 1,
        })
    });
    let list = json!({"result": {"personas": rows}});
    crate::source::persona_list::scene(
        s,
        list_reply(Ok(&serde_json::to_vec(&list).unwrap())).unwrap(),
    );
    let packages = [
        (
            "@cortexkit/persona-assistant",
            "Assistant",
            "Helps with everyday tasks.",
        ),
        (
            "@cortexkit/persona-swe-head",
            "Software Head",
            "Leads work on a software project.",
        ),
    ];
    let page = json!({"schema": "ck-catalog-browse/v1", "next_cursor": null, "packages":
        packages.map(|(name, title, summary)| json!({"name": name, "title": title, "summary": summary,
            "kind": "persona", "latest_version": "2.0.0", "first_party": true,
            "published_at": "2026-12-10T09:00:00Z"}))
    });
    s.data.cloud_catalog.packages = Some(
        browse::decode(&serde_json::to_vec(&page).unwrap())
            .unwrap()
            .packages,
    );
    installed(s, |rows| {
        for (name, _, _) in packages {
            add(rows, name, "persona", "2.0.0");
        }
    });
}
