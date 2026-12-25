//! Pictures of the Catalog's MCP servers: the MCP servers tab with a server
//! installed by its address, a local program installed and a program found
//! in this computer's MCP server settings that isn't installed, its side,
//! Install MCP server at its review in local mode (with no Fonso picked,
//! with picks, and after the two refusals that keep the dialog open with a
//! changed button), and the Plugins tab's words. Built from Service
//! Connections' recorded overview with its counts of Fonsos
//! (`fixtures/connections-app-v1.13/overview-enabled-for.json`) and
//! the recorded program not installed and refusals of
//! `fixtures/connections-local-mcp-v1.2`, over the Catalog's own
//! picture, with the sample fleet's Fonsos for the picks. Nothing is sent
//! from a picture.

use alfonso_core::panes::catalog::{Chip, Pick};
use alfonso_core::wire::connections::add_mcp::adopt_reply;
use alfonso_core::wire::connections::{NotAdded, overview_and_targets};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::Opened;
use crate::dialog::Dialog;
use crate::state::App;

const BASE: &[u8] =
    include_bytes!("../../../fixtures/connections-app-v1.13/overview-enabled-for.json");
const LOCAL: &[u8] = include_bytes!("../../../fixtures/connections-local-mcp-v1.2/overview.json");
const REFUSALS: &[u8] =
    include_bytes!("../../../fixtures/connections-local-mcp-v1.2/adopt-refusals.json");
/// The Alfonsos the pictures with picks pick.
const PICKED: [&str; 2] = ["Clio", "Alma"];
/// The program not installed the pictures show.
const NOTES: &str = "acme-notes";
/// A slug long enough to run past a row.
const LONG: &str = "acme-notes-with-a-rather-long-slug-that-runs-on-past-the-row";

pub(crate) const SCENES: &[crate::Scene] = &[
    ("catalog-mcp-servers", |s| {
        servers(s, false);
    }),
    ("catalog-mcp-servers-installed", |s| {
        servers(s, false);
        pick(s, Pick::LocalServer("plugin-added__acme_files".into()));
    }),
    ("catalog-mcp-servers-address", |s| {
        servers(s, false);
        pick(s, Pick::Server("plugin-added__teamdocs".into()));
    }),
    ("catalog-mcp-install-empty", |s| show(s, false, None, false)),
    ("catalog-mcp-install-picks", |s| show(s, true, None, false)),
    ("catalog-mcp-install-changed", |s| {
        show(s, true, Some("server_changed"), false);
    }),
    ("catalog-mcp-install-busy", |s| {
        show(s, true, Some("adapter_unavailable"), false);
    }),
    ("catalog-plugins-words", |s| {
        servers(s, false);
        let window = s.windows.first_id();
        let catalog = &mut s.windows.get_mut(window).panes.catalog;
        catalog.chip = Chip::Plugins;
        catalog.pick = Some(Pick::Package("@cortexkit/plugin-linear".into()));
    }),
    // Long words where a slug, a name and a program go.
    ("catalog-mcp-servers-long", |s| {
        servers(s, true);
    }),
    ("catalog-mcp-install-long", |s| show(s, true, None, true)),
];

/// The overview the pictures hold: Service Connections' recorded overview
/// with a count on every plugin install (`overview-enabled-for.json`: a
/// server installed by its address enabled for one Fonso, a local program
/// installed with none, and two catalog plugins at none and three), and
/// after it the recorded program not installed, whose slug and program are
/// long when `long`.
fn overview(long: bool) -> Value {
    let mut body: Value = serde_json::from_slice(BASE).expect("the recorded overview");
    let local: Value = serde_json::from_slice(LOCAL).expect("the recorded local overview");
    let mut notes = local["connections"][1].clone();
    if long {
        notes["server"] = json!(LONG);
        notes["args"] = json!([
            "-y",
            "@acme/mcp-notes-server-with-a-long-package-name",
            "--folder",
            "/Users/ada/Documents/a/very/long/path/to/the/team/notes/folder",
        ]);
    }
    body["connections"]
        .as_array_mut()
        .expect("connections")
        .push(notes);
    body
}

/// The Catalog's picture with [`overview`] held, on the MCP servers tab,
/// the program not installed picked.
fn servers(s: &mut App, long: bool) {
    let (_, catalog) = crate::panes::catalog::connection_scenes::SCENES
        .iter()
        .find(|(name, _)| *name == "catalog-ok")
        .expect("the Catalog's picture");
    catalog(s);
    let bytes = serde_json::to_vec(&overview(long)).expect("an overview encodes");
    let (overview, targets) =
        overview_and_targets(Ok(bytes)).expect("the pictures' overview reads");
    s.data.connections.overview = Some(overview);
    s.data.connections.targets = targets;
    // What uses each plugin agrees with the overview's counts.
    crate::panes::catalog::connection_scenes::installed_as_counted(s);
    let window = s.windows.first_id();
    s.windows.get_mut(window).panes.catalog.chip = Chip::McpServers;
    pick(s, Pick::NotInstalled(not_installed(s)));
}

fn pick(s: &mut App, pick: Pick) {
    let window = s.windows.first_id();
    s.windows.get_mut(window).panes.catalog.pick = Some(pick);
}

/// The slug of the program not installed the pictures hold.
fn not_installed(s: &App) -> String {
    held(s).map_or_else(|| NOTES.into(), |row| row.server)
}

fn held(s: &App) -> Option<NotAdded> {
    s.data
        .connections
        .overview
        .as_ref()?
        .not_added
        .first()
        .cloned()
}

/// The dialog at its review over the MCP servers tab, with the pictures'
/// Fonsos picked when `picked`, after the recorded refusal `refused` when
/// one is named, for the long slug when `long`.
fn show(s: &mut App, picked: bool, refused: Option<&str>, long: bool) {
    servers(s, long);
    let Some(row) = held(s) else {
        return;
    };
    let mut opened = Opened::local(&row, true);
    let candidates = super::offered(s, &opened);
    if picked {
        for name in PICKED {
            if let Some(candidate) = candidates.iter().find(|one| one.name == name) {
                opened.core.toggle_pick(&candidate.id.clone(), &candidates);
            }
        }
    }
    if let Some(case) = refused {
        // A picture has no daemon link; the press is made as on link 1.
        if let Ok(approval) = opened.core.local_approval(false, &candidates, Some(1)) {
            opened.core.local_pressed(&approval, 1);
            opened.core.local_report(1, &adopt_reply(recorded(case)));
        }
    }
    let window = s.windows.first_id();
    s.place_dialog(window, Dialog::AddServer(Box::new(opened)));
}

/// The recorded refusal `case`, as the client hands it over.
fn recorded(case: &str) -> Result<Vec<u8>, CallError> {
    let cases: Value = serde_json::from_slice(REFUSALS).expect("the recorded refusals");
    let body = cases[case]["reply"]["body"].clone();
    Err(CallError::Module(
        serde_json::from_value(body).expect("a recorded refusal"),
    ))
}
