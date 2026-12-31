//! A full update list for comparing the page at different widths.

use super::{Computer, Finish, PackageUpdate, Pending, Section, Updates, light_report, pending};
use crate::state::App;
use alfonso_core::panes::catalog::update::service::{DiscoveryStamp, Freshness, Projection};
use alfonso_core::panes::settings::updates::{Changelog, Changes, ReleaseNote};
use alfonso_core::wire::projects::update_check;
use serde_json::json;

pub(super) fn show(s: &mut App) {
    light_report(s, facts);
    appearance_and_catalog(s);
}

pub(super) fn narrow(s: &mut App) {
    use crate::views::{Axis, Child, Component, Extent, Node};

    show(s);
    let root = s.windows.scene().view.root.clone();
    s.set_shown_root(Node::Split {
        axis: Axis::Row,
        children: vec![
            Child {
                node: root,
                size: Extent::Px(crate::ui::scale::UPDATES_NARROW),
            },
            Child {
                node: Node::pane(83, Component::Fleet),
                size: Extent::Fr(1.),
            },
        ],
    });
}

pub(super) fn open_short(s: &mut App) {
    show(s);
    s.windows
        .scene_mut()
        .update_changes
        .insert(("broca".into(), "0.4.300".into()));
}

pub(super) fn open_short_dark(s: &mut App) {
    open_short(s);
    s.pick_theme(alfonso_core::appearance::Theme::Dark);
}

pub(super) fn open_long(s: &mut App) {
    show(s);
    s.windows
        .scene_mut()
        .update_changes
        .insert(("prefrontal".into(), "0.1.13".into()));
}

pub(super) fn no_changes(s: &mut App) {
    light_report(s, |checked_at| {
        let mut sample = facts(checked_at);
        if let Section::Known(found) = &mut sample.computer {
            for part in &mut found.pending {
                part.changes = None;
            }
        }
        sample
    });
    appearance_and_catalog(s);
}

fn appearance_and_catalog(s: &mut App) {
    s.pick_accent(alfonso_core::appearance::Accent::Ink);
    s.model.now = chrono::DateTime::parse_from_rfc3339("2026-12-30T12:00:00Z")
        .unwrap()
        .timestamp_millis();
    let rows = packages()
        .into_iter()
        .map(|offer| {
            let update = if offer.package == "@cortexkit/plugin-meeting-notes" {
                json!({"version": offer.to, "manual_reason": "asks"})
            } else {
                json!({"version": offer.to})
            };
            json!({
                "kind": "plugin", "name": offer.package, "title": offer.name,
                "version": offer.from, "pinned": true, "selected": true, "here": "active",
                "publisher": {"scope": "@cortexkit", "first_party": true},
                "used_by": {"agents": [], "projects": [], "computer": []}, "update": update,
            })
        })
        .collect::<Vec<_>>();
    let reply = json!({"result": {
        "packages": rows, "updates": {"checked_at_ms": 1, "complete": true},
        "auto_updates": {"log_position": 0, "on": false},
    }});
    let snapshot = update_check::installed_reply(reply.to_string().as_bytes()).unwrap();
    let stamp = DiscoveryStamp {
        generation: 1,
        target: "scene".into(),
        accepted_read: 1,
    };
    let offers = Projection::from_read(snapshot, stamp, Freshness::Current);
    crate::source::catalog_reads::stand_in_offers(s, |held| *held = Some(offers));
}

fn packages() -> Vec<PackageUpdate> {
    [
        (
            "Issue Tracker",
            "@cortexkit/plugin-issue-tracker",
            "1.6.0",
            "1.7.0",
        ),
        (
            "Meeting Notes",
            "@cortexkit/plugin-meeting-notes",
            "2.3.1",
            "2.4.0",
        ),
    ]
    .map(|(name, package, from, to)| PackageUpdate {
        name: name.into(),
        package: package.into(),
        from: from.into(),
        to: to.into(),
    })
    .into()
}

const PARTS: &[(&str, &str, Option<&str>, &str)] = &[
    ("core", "CortexKit", Some("0.25.65"), "0.25.66"),
    ("alfonso-desktop", "Alfonso", Some("0.2.3"), "0.3.0"),
    ("prefrontal", "Agent Coordination", Some("0.1.11"), "0.1.13"),
    (
        "aft",
        "Agent Foundational Toolkit",
        Some("0.79.0"),
        "0.80.0",
    ),
    ("ento", "Agents & Projects", Some("0.7.53"), "0.7.54"),
    ("autonomy", "Automations", Some("0.3.96"), "0.3.97"),
    ("occipital", "Chats", Some("0.12.71"), "0.12.72"),
    ("callosum", "Connected Devices", Some("0.1.11"), "0.1.12"),
    ("magic-context", "Context", Some("0.8.16"), "0.8.17"),
    ("claustrum", "Credential Vault", Some("0.7.59"), "0.7.60"),
    ("cingulate", "Permissions", Some("0.5.93"), "0.5.94"),
    ("model-catalog", "Model Catalog", None, "0.2.61"),
    ("broca", "Model Runner", Some("0.4.297"), "0.4.300"),
    ("routing", "Routing", Some("0.2.36"), "0.2.37"),
    ("sessions", "Sessions", Some("0.8.75"), "0.8.76"),
    ("voice-media", "Voice & Media", Some("1.2.20"), "1.2.21"),
];

fn part((id, name, from, to): (&str, &str, Option<&str>, &str)) -> Pending {
    let finish = match id {
        "core" => Finish::ServiceRestarts,
        "alfonso-desktop" => Finish::RestartAlfonso,
        _ => Finish::ModuleRestarts,
    };
    let mut row = pending(id, name, from.unwrap_or_default(), to, finish);
    row.from = from.map(str::to_owned);
    row.notes = super::Notes::from_url(&format!(
        "https://github.com/cortexkit/{id}/releases/tag/v{to}"
    ));
    row.changes = notes(id);
    row
}

fn notes(id: &str) -> Option<Changes> {
    let release = |version: &str, date: &str, notes: &str| ReleaseNote {
        version: version.into(),
        published_at: Some(date.into()),
        notes: notes.into(),
        truncated: false,
    };
    let entries = match id {
        "aft" => vec![release(
            "0.80.0",
            "2026-12-30T07:10:18Z",
            include_str!("notes/aft-v0.80.0.md"),
        )],
        "alfonso-desktop" => vec![release(
            "0.3.0",
            "2026-12-30T07:56:51Z",
            include_str!("notes/alfonso-desktop-v0.3.0.md"),
        )],
        "callosum" => vec![release(
            "0.1.12",
            "2026-12-30T07:26:38Z",
            include_str!("notes/callosum-v0.1.12.md"),
        )],
        "broca" => vec![
            release(
                "0.4.300",
                "2026-12-30T06:08:00Z",
                include_str!("notes/broca-v0.4.300.md"),
            ),
            release(
                "0.4.299",
                "2026-12-29T20:26:19Z",
                include_str!("notes/broca-v0.4.299.md"),
            ),
            release(
                "0.4.298",
                "2026-12-29T13:13:18Z",
                include_str!("notes/broca-v0.4.298.md"),
            ),
        ],
        "prefrontal" => vec![
            release(
                "0.1.13",
                "2026-12-30T01:11:29Z",
                include_str!("notes/prefrontal-v0.1.13.md"),
            ),
            release(
                "0.1.12",
                "2026-12-29T21:13:52Z",
                include_str!("notes/prefrontal-v0.1.12.md"),
            ),
        ],
        "cingulate" => return Some(Changes::WithCortexKit),
        _ => return None,
    };
    Some(Changes::Listed(Changelog {
        entries,
        earlier_missing: false,
    }))
}

pub(super) fn facts(checked_at: Option<i64>) -> Updates {
    Updates {
        checked_at,
        own: Default::default(),
        computer: Section::Known(Computer {
            pending: PARTS.iter().copied().map(part).collect(),
            skipped: vec![super::skip(
                "Local Models",
                "CortexKit setup does not manage this copy.",
            )],
            ..Computer::default()
        }),
        catalog: Section::Known(packages()),
    }
}
