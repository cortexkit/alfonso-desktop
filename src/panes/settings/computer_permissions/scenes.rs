//! The Computer permissions page's scenes. Each builds the inventory and the
//! states a Mac would answer and names the macOS version itself, so every
//! system draws the same page and none is asked about its own permissions.

use alfonso_core::panes::settings::Page;
use alfonso_core::panes::settings::computer_permissions::Feature;
use alfonso_core::wire::permission_setup::{Gone, Reading};
use serde_json::{Value, json};
use subc_client_rs::{PermissionSetupProgram, PermissionSetupWatchSnapshot};

use super::super::{sample, views_mut};
use super::Opened;
use crate::state::App;

/// The macOS most scenes are drawn as.
const MACOS: i64 = 27;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("settings-computer-permissions-request", |s| {
        let rows = [
            ("computer-use", "accessibility", true, answered("granted")),
            (
                "computer-use",
                "screen-recording",
                true,
                Some(json!({
                    "state": "granted", "relaunch_required": true,
                })),
            ),
            ("calendar", "calendars", true, answered("not_requested")),
            ("reminders", "reminders", true, answered("granted")),
            ("contacts", "contacts", true, answered("denied")),
        ];
        page(s, Ok(reading(&rows)), MACOS);
        s.data.permission_setup.show_version((27, 3));
        s.data.permission_setup.show_requests();
        open(s, &[Feature::ComputerUse]);
    }),
    ("settings-computer-permissions-folders", |s| {
        page(s, Ok(reading(&usual("granted"))), MACOS);
        s.data.permission_setup.show_version((27, 3));
        open(s, &[Feature::MailAndMessages]);
    }),
    // Computer Use is open by itself, since two of its three are off.
    ("settings-computer-permissions", |s| {
        page(s, Ok(reading(&usual("denied"))), MACOS);
    }),
    ("settings-computer-permissions-mail", |s| {
        page(s, Ok(reading(&usual("granted"))), MACOS);
        open(s, &[Feature::Calendar, Feature::MailAndMessages]);
    }),
    // Between them, these two show every state the first two don't, and a
    // press that did nothing.
    ("settings-computer-permissions-states", |s| {
        page(s, Ok(reading(&other_states())), MACOS);
        open(s, &[Feature::ComputerUse, Feature::Calendar]);
    }),
    ("settings-computer-permissions-more-states", |s| {
        page(s, Ok(reading(&other_states())), MACOS);
        s.data.permission_setup.hold_failed_press(Feature::Contacts);
        open(
            s,
            &[
                Feature::Reminders,
                Feature::Contacts,
                Feature::MailAndMessages,
            ],
        );
    }),
    // The row comes after the rest, open by itself.
    ("settings-computer-permissions-local-network", |s| {
        page(s, Ok(reading(&usual("granted"))), MACOS);
        refuse_local_network(s, true);
    }),
    // The names System Settings had before macOS 15.
    ("settings-computer-permissions-macos-14", |s| {
        page(s, Ok(reading(&usual("denied"))), 14);
    }),
    ("settings-computer-permissions-checking", |s| {
        page(s, Ok(reading(&usual("denied")).without_states()), MACOS);
        s.data.permission_setup.checking = true;
    }),
    ("settings-computer-permissions-no-link", |s| {
        page(s, Err(Gone::NoLink), MACOS);
    }),
    ("settings-computer-permissions-still-empty", |s| {
        page(s, Err(Gone::Empty), MACOS);
        s.data.permission_setup.hold_still_empty();
    }),
    ("status-page-permission", |s| {
        crate::panes::status_page::scenes::hinted(s, &[COMPUTER_USE]);
    }),
    ("status-page-permissions", |s| {
        let mail = ("r2", "mail", ["full-disk-access"].as_slice());
        crate::panes::status_page::scenes::hinted(s, &[COMPUTER_USE, mail]);
    }),
];

/// A request as (id, feature, permissions).
pub(crate) type Asked = (&'static str, &'static str, &'static [&'static str]);

const COMPUTER_USE: Asked = ("r1", "computer-use", &["accessibility", "screen-recording"]);

/// One row as (feature, permission, whether its program is verified, what
/// the module answers for it).
pub(crate) type Sample = (&'static str, &'static str, bool, Option<Value>);

fn answered(state: &str) -> Option<Value> {
    Some(json!({ "state": state }))
}

/// Every row there is. Accessibility is allowed, the other two of Computer
/// Use are `rest`, and the module can't tell the others without using them.
pub(crate) fn usual(rest: &str) -> Vec<Sample> {
    let unknown = || answered("unknown");
    vec![
        ("computer-use", "accessibility", true, answered("granted")),
        ("computer-use", "screen-recording", true, answered(rest)),
        ("computer-use", "input-monitoring", true, answered(rest)),
        ("calendar", "calendars", true, unknown()),
        ("reminders", "reminders", true, unknown()),
        ("contacts", "contacts", true, unknown()),
        ("mail", "full-disk-access", true, unknown()),
        ("messages", "full-disk-access", true, unknown()),
    ]
}

/// The states [`usual`] doesn't show.
fn other_states() -> Vec<Sample> {
    let after_restart = json!({"state": "granted", "relaunch_required": true});
    vec![
        ("computer-use", "accessibility", true, None),
        (
            "computer-use",
            "screen-recording",
            true,
            Some(after_restart),
        ),
        (
            "computer-use",
            "input-monitoring",
            true,
            answered("unavailable"),
        ),
        ("calendar", "calendars", true, answered("not_requested")),
        ("reminders", "reminders", true, answered("granted")),
        ("contacts", "contacts", true, answered("denied")),
        ("mail", "full-disk-access", false, None),
    ]
}

/// Has macOS refuse the local network, or not, with the name its list has for
/// the app that asked.
pub(crate) fn refuse_local_network(s: &mut App, refused: bool) {
    crate::panes::computers::local_network::stand_in(s, refused);
    if let Some(inventory) = &mut s.data.computers.inventory {
        inventory.local_network_name = refused.then(|| "Connected Devices".to_owned());
    }
}

/// What a check found of `rows`, read as a live reply is.
pub(crate) fn reading(rows: &[Sample]) -> Reading {
    let program = |feature: &str| match feature {
        "computer-use" => "ck-cerebellum",
        "mail" | "messages" => "ck-cerebellum-fda",
        _ => "ck-cerebellum-pim",
    };
    let listed: Vec<Value> = rows
        .iter()
        .map(|(feature, permission, verified, _)| {
            json!({
                "feature": feature, "permission": permission, "program": program(feature),
                "install_id": verified.then(|| program(feature)),
            })
        })
        .collect();
    let inventory: subc_client_rs::PermissionSetupInventoryReply = serde_json::from_value(json!({
        "op": "permission.setup_inventory",
        "modules": [{
            "module_id": "cerebellum",
            "target": {"incarnation": "sample", "spawn": 1},
            "rows": listed,
        }],
    }))
    .expect("the sample inventory");
    let states: Vec<_> = rows
        .iter()
        .filter_map(|(feature, permission, _, answer)| {
            let mut answer = answer.clone()?;
            answer["feature"] = json!(feature);
            answer["permission"] = json!(permission);
            Some(serde_json::from_value(answer).expect("a sample state"))
        })
        .collect();
    let module = &inventory.modules[0];
    let answers = vec![(module.module_id, module.target.clone(), states)];
    // Installed as an app, as on every Mac but a developer's own.
    let names = [
        (
            PermissionSetupProgram::Cerebellum,
            "Browser and Computer Use".to_owned(),
        ),
        (
            PermissionSetupProgram::CerebellumFda,
            "Mail and Messages for Fonsos".to_owned(),
        ),
    ];
    Reading::checked(inventory, answers).named(names.into())
}

/// The open requests a watch would list.
pub(crate) fn requests(open: &[Asked]) -> PermissionSetupWatchSnapshot {
    let requests: Vec<Value> = open
        .iter()
        .map(|(id, feature, permissions)| {
            json!({
                "request_id": id, "module_id": "cerebellum",
                "target": {"incarnation": "sample", "spawn": 1},
                "feature": feature, "permissions": permissions, "remaining_ms": 300_000,
            })
        })
        .collect();
    serde_json::from_value(json!({"op": "permission.setup_watch", "requests": requests}))
        .expect("the sample requests")
}

fn page(s: &mut App, found: Result<Reading, Gone>, macos: i64) {
    sample::setup(s, Page::ComputerPermissions);
    s.data.permission_setup.hold(found, macos);
}

/// The rows as the person left them: `rows` open, and no others.
fn open(s: &mut App, rows: &[Feature]) {
    let window = s.windows.first_id();
    views_mut(s, window).permissions = Opened {
        rows: rows.iter().copied().collect(),
        settled: true,
        ..Opened::default()
    };
}
