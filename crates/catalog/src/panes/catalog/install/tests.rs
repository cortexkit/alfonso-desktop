//! The side's action for a package that isn't installed: which button,
//! and the line under it.

use serde_json::json;

use super::*;

fn package(name: &str, kind: &str, first_party: bool) -> Package {
    let mut row = json!({
        "name": name,
        "kind": kind,
        "latest_version": "1.0.0",
        "summary": "A package.",
        "first_party": first_party,
        "published_at": "2026-12-07T09:00:00Z",
    });
    if kind == "memory-profile" {
        row["memory"] = json!({"role": "project", "serves": ["@cortexkit/swe"]});
    }
    serde_json::from_value(row).unwrap()
}

/// Install opens a review for skills, flows, personas and plugins. Project
/// memory packs open the project picker instead. An ability without a list
/// of supported systems offers neither action.
#[test]
fn each_kind_offers_its_action() {
    let skill = action(&package("@cortexkit/skill-flows", "skill", true), false).unwrap();
    assert_eq!(
        skill,
        Action {
            button: "Install".into(),
            enabled: true,
            press: Press::Review,
            line: "Installs on all your computers. Every Fonso can then look it up. To keep it in a Fonso\u{2019}s prompt, choose Pinned for it under Skills in that Fonso\u{2019}s details.".into(),
        }
    );
    let flow = action(&package("@cortexkit/board-tidy", "flow", true), false).unwrap();
    assert_eq!(flow.button, REVIEW);
    assert_eq!(
        flow.line,
        "Installs on your computers that run automations. It stays off until you approve it for a Fonso."
    );
    let persona = action(&package("@example/persona-cto", "persona", false), false).unwrap();
    assert_eq!(persona.button, REVIEW);
    assert_eq!(
        persona.line,
        "Use this persona when you hire a Fonso or change an existing Fonso’s persona. Its automations install only on your computers that run automations."
    );
    let pack = action(
        &package("@cortexkit/memory-swe", "memory-profile", true),
        false,
    )
    .unwrap();
    assert_eq!(pack.button, "Use for a project\u{2026}");
    assert_eq!(pack.press, Press::PickProject);
    assert_eq!(
        pack.line,
        "You pick the project, see how many memories it touches, and verify it\u{2019}s you."
    );
    // A plugin the catalog lists installs as the others do; installing it
    // connects nothing.
    let plugin = action(&package("@cortexkit/plugin-linear", "plugin", true), false).unwrap();
    assert_eq!(
        (plugin.button.as_str(), plugin.press),
        ("Install", Press::Review)
    );
    assert_eq!(plugin.line, PLUGIN_NOTE);
    assert_eq!(
        action(&package("@cortexkit/thing", "ability", true), false),
        None
    );
}

/// A package Entorhinal's record lists as installed, at any version, offers
/// no review of installing it: what uses it, its update and its removal stand there. A
/// memory pack is still used for a project from here.
#[test]
fn an_installed_package_offers_no_install() {
    let skill = package("@cortexkit/skill-flows", "skill", true);
    assert_eq!(action(&skill, true), None);
    let pack = package("@cortexkit/memory-swe", "memory-profile", true);
    assert_eq!(action(&pack, true).unwrap().press, Press::PickProject);
}
