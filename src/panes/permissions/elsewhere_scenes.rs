//! Pictures of the Permissions page with what counts on the person's other
//! computers: the rows of two of them among this computer's, one Fonso on
//! two computers, a computer that isn't connected, one that was never read,
//! one that needs an update, long words in every place, and the question
//! before a permission of another computer is revoked.
//!
//! Each computer's list is a made-up reply that takes the way of a live one
//! through the app's own reader. The computers have no link, so nothing is
//! read, asked of the input gate or sent.

use alfonso_core::panes::permissions::elsewhere::Reach;
use alfonso_core::wire::computers;
use alfonso_core::wire::permissions::{self, Permissions};
use alfonso_core::wire::projects::computers::Locations;
use serde_json::{Value, json};

use super::scenes::{NOW, PANE, land};
use super::{elsewhere, removal_note};
use crate::source::permission_reads::elsewhere as reads;
use crate::state::App;
use crate::views::Component;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("permission-elsewhere-list", list),
    ("permission-elsewhere-list-warm", list_warm),
    ("permission-elsewhere-same-fonso", same_fonso),
    ("permission-elsewhere-away", away),
    ("permission-elsewhere-away-reached", away_reached),
    ("permission-elsewhere-unread", unread),
    ("permission-elsewhere-older", older),
    ("permission-elsewhere-long", long),
    ("permission-elsewhere-question", question),
];

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

/// This computer and the two paired ones, by machine id.
const LAPTOP: &str = "75bc40e39a2f6d18c4b7e0a3d5f1c8b2";
const STUDIO: &str = "f358a05c4d1e9b27a6c3e8f0b5d2a7c1";
const HOME_PC: &str = "2d90b7e4c61f4a3895d2e07ab84c1f63";

/// Service Connections, and Browser and Computer Use.
const CONNECTIONS: &str = "plexus";
const BROWSER: &str = "cerebellum";

/// One permission: its module, its id there, who holds it, what it is for
/// and covers, and how long ago it was given.
type Row<'a> = (&'a str, &'a str, &'a str, &'a str, &'a str, i64);

const HERE: [Row<'static>; 3] = [
    (
        CONNECTIONS,
        "1",
        "Cedar",
        "Send email with Gmail",
        "to zoe@example.com",
        5 * DAY,
    ),
    (
        BROWSER,
        "1",
        "Cedar",
        "Open websites",
        "example.org and everything below it",
        3 * HOUR,
    ),
    (
        BROWSER,
        "2",
        "Marble",
        "TextEdit",
        "the app TextEdit",
        2 * DAY,
    ),
];

const ON_STUDIO: [Row<'static>; 2] = [
    (
        CONNECTIONS,
        "1",
        "Cedar",
        "Notion",
        "read and change pages",
        20 * HOUR,
    ),
    (
        BROWSER,
        "4",
        "Maple",
        "Open websites",
        "news.example.net only",
        9 * DAY,
    ),
];

const ON_HOME_PC: [Row<'static>; 1] = [(
    CONNECTIONS,
    "1",
    "Marble",
    "Send email with Gmail",
    "to anyone at example.com",
    DAY,
)];

/// One permission the person gave for the laptop and studio at once, as
/// either computer lists it.
fn on_both(serving: &str, agent: &dyn Fn(&str) -> String) -> Value {
    let computer = |machine: &str, name: &str| {
        json!({
            "machine_id": machine, "name": name, "name_source": "paired",
            "reason": null, "result_at_ms": NOW - 4 * DAY + MINUTE, "revision": 1,
            "state": "applied", "this_computer": machine == serving,
        })
    };
    json!({
        "id": "9", "module": CONNECTIONS, "scope": "action_rule",
        "subject_label": "Google Calendar", "scope_label": "add and change events",
        "granted_at_ms": NOW - 4 * DAY,
        "holder": {"kind": "agent", "agent_id": agent("Marble")},
        "fleet": {
            "computers": [computer(LAPTOP, "laptop"), computer(STUDIO, "studio")],
            "grant_id": "7c1f".repeat(8), "record_digest": "a93e".repeat(16),
            "row_key": "calendar", "revoke_all": true,
        },
    })
}

fn reply(rows: &[Row<'_>], shared: Option<Value>, agent: &dyn Fn(&str) -> String) -> Value {
    let module = |module: &str| {
        let grants: Vec<Value> = rows
            .iter()
            .filter(|row| row.0 == module)
            .map(|(module, id, holder, subject, scope, age)| {
                let kind = match *subject {
                    "TextEdit" => "app",
                    "Open websites" => "site",
                    _ => "action_rule",
                };
                json!({
                    "id": id, "module": module, "scope": kind,
                    "subject_label": subject, "scope_label": scope,
                    "granted_at_ms": NOW - age,
                    "holder": {"kind": "agent", "agent_id": agent(holder)},
                })
            })
            .chain(shared.clone().filter(|_| module == CONNECTIONS))
            .collect();
        json!({"module": module, "status": "ok", "grants": grants})
    };
    json!({
        "version": "permission-elsewhere-scene",
        "modules": [module(CONNECTIONS), module(BROWSER)],
    })
}

/// How a picture shows one paired computer.
struct There<'a> {
    machine: &'static str,
    name: &'a str,
    reach: Reach,
    /// When its list last answered; none for one never read, which holds no
    /// rows.
    read_at: Option<i64>,
    rows: &'a [Row<'a>],
    shared: bool,
}

const STUDIO_READY: There<'static> = There {
    machine: STUDIO,
    name: "studio",
    reach: Reach::Ready,
    read_at: Some(NOW),
    rows: &ON_STUDIO,
    shared: true,
};
const HOME_PC_READY: There<'static> = There {
    machine: HOME_PC,
    name: "home-pc",
    reach: Reach::Ready,
    read_at: Some(NOW),
    rows: &ON_HOME_PC,
    shared: false,
};

/// The page alone with this computer's rows `here` and the paired computers
/// `there`. The sample fleet's first Fonsos go by the names the rows use.
fn show(s: &mut App, here: &[Row<'_>], there: &[There<'_>]) {
    crate::pane_outside(s, Component::Permissions);
    if !s.sample() {
        return;
    }
    s.pin_sample_time(NOW);
    let names = ["Cedar", "Marble", "Maple"];
    for (agent, name) in s.model.agents.iter_mut().zip(names) {
        agent.name = name.into();
    }
    let ids: Vec<String> = s
        .model
        .agents
        .iter()
        .map(|agent| agent.id.clone())
        .collect();
    let agent = |name: &str| {
        names
            .iter()
            .position(|held| *held == name)
            .and_then(|at| ids.get(at))
            .map_or_else(|| name.to_owned(), Clone::clone)
    };
    let devices: Vec<Value> = there
        .iter()
        .map(|one| {
            json!({
                "fingerprint": pairing(one.machine), "device_class": "computer",
                "name": one.name, "platform": "macos", "trust": "verified",
                "tunnel": if one.reach == Reach::Away { "closed:not_running" } else { "established" },
            })
        })
        .collect();
    let (inventory, _) = computers::inventory(
        json!({
            "self": {"fingerprint": pairing(LAPTOP), "account_name": "laptop"},
            "devices": devices,
        })
        .to_string()
        .as_bytes(),
    )
    .expect("the picture's computers");
    s.data.computers.inventory = Some(inventory);
    let pairings: Vec<(String, &str, bool)> = there
        .iter()
        .map(|one| (pairing(one.machine), one.machine, one.reach != Reach::Away))
        .collect();
    let paired: Vec<(&str, &str, bool)> = pairings
        .iter()
        .map(|(pairing, machine, ready)| (pairing.as_str(), *machine, *ready))
        .collect();
    let locations = Locations {
        generation: 1,
        this_computer: Some(LAPTOP.into()),
        projects: Default::default(),
        workspaces: Default::default(),
        skipped: 0,
    };
    crate::source::project_computers::scene(s, locations, &paired, []);
    let both = there.iter().any(|one| one.shared);
    land(
        s,
        &reply(here, both.then(|| on_both(LAPTOP, &agent)), &agent),
    );
    let lists = there
        .iter()
        .map(|one| {
            let mut held = Permissions::default();
            if one.read_at.is_some() {
                let shared = one.shared.then(|| on_both(one.machine, &agent));
                held.apply_read(permissions::inventory(&reply(one.rows, shared, &agent)));
            }
            (
                one.machine.to_owned(),
                pairing(one.machine),
                one.reach,
                one.read_at,
                held,
            )
        })
        .collect();
    reads::scene(s, lists);
}

fn pairing(machine: &str) -> String {
    format!("pairing-{machine}")
}

/// The rows of two other computers, and one permission that counts on two.
pub(super) fn list(s: &mut App) {
    show(s, &HERE, &[STUDIO_READY, HOME_PC_READY]);
}

fn list_warm(s: &mut App) {
    s.pick_theme(alfonso_core::appearance::Theme::Warm);
    list(s);
}

/// A Fonso that moved holds permissions on both computers.
fn same_fonso(s: &mut App) {
    let here = [HERE[0], HERE[1]];
    let there = [
        (
            CONNECTIONS,
            "1",
            "Cedar",
            "Send email with Gmail",
            "to zoe@example.com",
            40 * DAY,
        ),
        ON_STUDIO[0],
    ];
    show(
        s,
        &here,
        &[There {
            rows: &there,
            shared: false,
            ..STUDIO_READY
        }],
    );
}

/// Studio isn't connected: its rows stand as they were three hours ago.
fn away(s: &mut App) {
    let studio = There {
        reach: Reach::Away,
        read_at: Some(NOW - 3 * HOUR),
        ..STUDIO_READY
    };
    show(s, &HERE, &[studio, HOME_PC_READY]);
}

/// Studio isn't connected and the keyboard is on one of its rows, whose
/// button is off and says why.
fn away_reached(s: &mut App) {
    away(s);
    if !s.sample() {
        return;
    }
    let grant = elsewhere::with(s, STUDIO, |one| {
        one.held.inventory.as_ref()?.shown().next().cloned()
    });
    if let Some(grant) = grant {
        let page = &mut s.windows.scene_mut().panes.permissions;
        page.reach_there(PANE, STUDIO, grant);
    }
}

/// Studio isn't connected and never was since the app started.
fn unread(s: &mut App) {
    let studio = There {
        reach: Reach::Away,
        read_at: None,
        shared: false,
        ..STUDIO_READY
    };
    show(s, &HERE, &[studio, HOME_PC_READY]);
}

fn older(s: &mut App) {
    let studio = There {
        reach: Reach::Older,
        read_at: None,
        shared: false,
        ..STUDIO_READY
    };
    show(s, &HERE, &[studio, HOME_PC_READY]);
}

/// Long words in every place a name or a title goes.
fn long(s: &mut App) {
    let here = [(
        CONNECTIONS,
        "1",
        "Cedar",
        "Send email with the Willow Street studio's shared Gmail account",
        "to anyone at a-very-long-organisation-name-for-press-enquiries.example.com",
        5 * DAY,
    )];
    let there = [(
        CONNECTIONS,
        "1",
        "Cedar",
        "Printmaking workshop registrations and supplies",
        "read and change every page, database and comment in the workspace \
         willow-street-studio-and-printmaking-workshop",
        2 * DAY,
    )];
    show(
        s,
        &here,
        &[
            There {
                name: "the-big-computer-under-the-desk-in-the-willow-street-studio",
                rows: &there,
                shared: false,
                ..STUDIO_READY
            },
            There {
                name: "northern-field-station-observatory-control-room-computer",
                reach: Reach::Away,
                read_at: Some(NOW - 3 * HOUR),
                rows: &ON_HOME_PC,
                ..HOME_PC_READY
            },
        ],
    );
}

/// The question before studio's permission is revoked.
fn question(s: &mut App) {
    list(s);
    if !s.sample() {
        return;
    }
    let grant = elsewhere::with(s, STUDIO, |one| {
        one.held.inventory.as_ref()?.shown().next().cloned()
    });
    let asked = grant.and_then(|grant| elsewhere::asked(s, STUDIO, &grant));
    if let Some(asked) = asked {
        removal_note::show_sample(s, PANE, asked);
    }
}
