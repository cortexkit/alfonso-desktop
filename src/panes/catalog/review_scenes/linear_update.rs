//! The update of CortexKit's Linear plugin from 1.0.0 to 1.0.1, as the
//! Catalog's Updates list opens it: Service Connections' published Linear
//! example (`fixtures/plugin-review-v2/linear-with-picks.json`), its one
//! plugin fact moved to 1.0.1 at the same address and set into the recorded
//! update review the way [`super::permissions`] sets its examples. The
//! release names itself "Linear", brings the skill `linear-guide`, needs its
//! one MCP server address signed in (the vault says it is), and asks which
//! of the sample fleet's Fonsos may use it. The review is read through the
//! live decoder and checked by core's rules. Nothing is sent.

use serde_json::{Value, json};

use super::{Then, open_change, permissions};
use crate::dialog::Dialog;
use crate::state::App;

const LINEAR: &str = include_str!("../../../../fixtures/plugin-review-v2/linear-with-picks.json");

/// The release's own title and summary, as the publisher lists them.
pub(crate) const TITLE: &str = "Linear";
pub(crate) const SUMMARY: &str = "Track issues and projects in Linear.";
/// The question Service Connections serves over its list of Fonsos.
pub(crate) const QUESTION: &str = "Which other Fonsos may use Linear? Fonsos with access keep it.";
pub(crate) const FROM: &str = "1.0.0";
pub(crate) const TO: &str = "1.0.1";
/// The skill the release brings.
pub(crate) const SKILL: &str = "linear-guide";

/// The update's review over the scene's window, as it reads, with the
/// plugin's server address signed in.
pub(crate) fn show(s: &mut App) {
    open(s, None, TITLE);
}

/// The same update with long words where the package's name and the
/// release's title go, to see the heading's lines give way.
pub(crate) fn lengthened(s: &mut App) {
    open(s, Some(LONG_PACKAGE), LONG_TITLE);
}

/// Keep the package on one line by itself. A dated version makes the
/// combined heading overflow even with the narrower Windows font.
pub(crate) const LONG_PACKAGE: &str =
    "@cortexkit/plugin-linear-issues-projects-cycles-and-roadmaps-for-every-team";
pub(crate) const LONG_FROM: &str = "0.20261219.99";
const LONG_TITLE: &str = "Linear issues, projects, cycles and roadmaps for every team";

/// The update's review, its package renamed to `package` when given, its
/// release titled `title`, offering every Fonso of the fleet: Service
/// Connections offers each one, named once, none picked.
fn open(s: &mut App, package: Option<&str>, title: &str) {
    let mut agents: Vec<_> = s.model.agents.iter().collect();
    agents.sort_by_key(|agent| agent.name.to_lowercase());
    let mut options: Vec<Value> = Vec::new();
    for agent in agents {
        if !options.iter().any(|option| option["label"] == agent.name) {
            options.push(json!({"id": agent.id, "label": agent.name}));
        }
    }
    let fleet = json!({
        "key": "alfonsos",
        "kind": "alfonso",
        "label": QUESTION,
        "min": 0,
        "max": options.len(),
        "options": options,
    });
    open_with(s, package, title, true, Some(vec![fleet]));
}

/// The Linear plugin's review as the Catalog shows it once Service
/// Connections' check has answered with the lists `served` (its
/// `card_picks` sections, or none when it served none): an update from
/// 1.0.0 when `update`, an install otherwise.
#[cfg(test)]
pub(crate) fn checked(s: &mut App, update: bool, served: Option<Vec<Value>>) {
    open_with(s, None, TITLE, update, served);
}

/// The review, offering the lists `sections` to pick from, or none.
fn open_with(
    s: &mut App,
    package: Option<&str>,
    title: &str,
    update: bool,
    sections: Option<Vec<Value>>,
) {
    let raw: Value = serde_json::from_str(LINEAR).expect("a published example");
    let mut fact = raw["result"]["facts"][0].clone();
    if let Some(package) = package {
        fact["package"] = json!(package);
    }
    let address = fact["connector"]["url"].clone();
    fact["version"] = json!(TO);
    // The update keeps the address, its tools and its access as they were.
    if update {
        let from = if package == Some(LONG_PACKAGE) {
            LONG_FROM
        } else {
            FROM
        };
        fact["update"] = json!({"from_version": from, "keeps_access": true, "rows": []});
    }
    // The published review names the plugin's server by its exact address,
    // as a generic MCP server sign-in.
    fact["needs"] = json!([{"provider": "mcp", "resource": address}]);
    let (change, review) = permissions::review(fact);
    let mut json: Value = serde_json::from_slice(&review).expect("a review");
    let result = &mut json["result"];
    let package = change.1.clone();
    result["subject"]["title"] = json!(title);
    result["subject"]["summary"] = json!(SUMMARY);
    let line = &mut result["packages"][0];
    line["summary"] = json!(SUMMARY);
    line["bundled_skills"] = json!([
        {"name": SKILL, "path": format!("skills/{SKILL}/SKILL.md")}
    ]);
    match sections {
        // The review carries each list for the exact release it is for.
        Some(mut sections) => {
            for section in &mut sections {
                section["package"] = json!(package);
                section["version"] = json!(TO);
            }
            result["picks"] = json!({ "sections": sections });
        }
        None => {
            if let Some(members) = result.as_object_mut() {
                members.remove("picks");
            }
        }
    }
    let review = serde_json::to_vec(&json).expect("a review");
    open_change(s, None, change, review, Then::Read);
    let needs = match &*s.windows.scene_mut().dialog {
        Some(Dialog::CatalogReview(opened)) => opened
            .dialog
            .reviewed()
            .map(|shown| alfonso_core::connect::review_needs(&shown.assessment().connections))
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    crate::panes::sign_ins::connect_samples::servers_connected(s, &needs);
}
