//! A Fonso asks to use a file outside its project. The choice that covers more
//! than this once says for how long and for which folder, in words that the
//! service serves on the option itself.

use serde_json::{Value, json};

use super::sandbox_scenes::install;
use crate::state::App;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("file-access-fonso", |s| {
        recorded(
            s,
            include_str!("../../../fixtures/windows-paths-v1.2/covered-folders.json"),
            "/folder/get/reply/result",
        )
    }),
    ("file-access-worker", |s| {
        recorded(
            s,
            include_str!("../../../fixtures/phone-ordinary-cards-v1.4/tool-permission.json"),
            "/steps/14/reply/result",
        )
    }),
    // The longest label the service makes, about 80 characters.
    ("file-access-long", |s| {
        show(
            s,
            "Allow changes in quarterly-orch…wering-notes-2026 until this worker ends, always",
        )
    }),
    ("file-access-complete", |s| compare_paths(s, None)),
    ("file-access-left-out", |s| {
        compare_paths(
            s,
            Some(concat!(
                "/example/orchard/archived-watering-plans/",
                "GardenInventoryAndWateringReportsForTheNorthAndSouthOrchards-2027-April.tsv"
            )),
        )
    }),
];

pub(super) fn path_card(now: i64, unnamed: Option<&str>) -> Value {
    let paths = [Some("/example/orchard/inventory.txt"), unnamed];
    json!({
        "createdAtMs": now,
        "expiresAtMs": now + 600_000,
        "elicitationId": "orchard-inventory",
        "kind": "tool_permission",
        "options": [
            {"effect": "grant", "id": "allow_once", "label": "Allow once"},
            {"effect": "decline", "id": "deny", "label": "Don’t allow"},
        ],
        "paths": paths.into_iter().flatten().collect::<Vec<_>>(),
        "prompt": "Clio wants to read inventory.txt",
        "facts": [{"label": "Folder", "value": "/example/orchard"}],
        "requesterLabel": "reserved:aft",
        "state": "pending",
        "subject": {"agentId": "agent-clio", "headAgentId": "agent-clio", "label": "Clio"},
        "title": "Fonso permission",
    })
}

fn compare_paths(s: &mut App, unnamed: Option<&str>) {
    if s.sample() {
        s.windows.scene_mut().gate.look_only();
        install(s, &path_card(s.model.now, unnamed));
    }
}

/// A card as Approvals recorded it, filed just now.
fn recorded(s: &mut App, set: &str, card: &str) {
    if !s.sample() {
        return;
    }
    s.windows.scene_mut().gate.look_only();
    let set: Value = serde_json::from_str(set).expect("a recorded set");
    let mut card = set.pointer(card).expect("the recorded card").clone();
    let now = s.model.now;
    card["createdAtMs"] = json!(now);
    card["servedAtMs"] = json!(now);
    install(s, &card);
}

fn show(s: &mut App, covers: &str) {
    if !s.sample() {
        return;
    }
    s.windows.scene_mut().gate.look_only();
    let now = s.model.now;
    install(
        s,
        &json!({
            "createdAtMs": now,
            "expiresAtMs": now + 600_000,
            "servedAtMs": now,
            "default": "deny",
            "elicitationId": "file-access",
            "facts": [
                {"label": "Action", "value": "Reads files"},
                {"label": "Paths", "value": "/example/orchard/approved-1223/inventory.txt"},
                {"label": "Reason", "value": "Read the garden inventory."},
            ],
            "kind": "tool_permission",
            "operation": "read",
            "options": [
                {"effect": "grant", "id": "allow_once", "label": "Allow once"},
                {"effect": "grant", "id": "allow_scope", "label": covers},
                {"effect": "decline", "id": "deny", "label": "Don’t allow"},
            ],
            "paths": ["/example/orchard/approved-1223/inventory.txt"],
            "prompt": "Clio wants to read 1 path: /example/orchard/approved-1223/inventory.txt",
            "reason": "Read the garden inventory.",
            "requesterLabel": "reserved:aft",
            "requesterName": "Agent Foundational Toolkit",
            "state": "pending",
            "subject": {"agentId": "agent-clio", "headAgentId": "agent-clio", "label": "Clio"},
            "title": "Fonso permission",
            "tool": "read",
        }),
    );
}
