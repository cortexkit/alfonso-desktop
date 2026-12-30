//! Disconnected pictures of the tools a plugin's server lists, on the
//! Catalog's side under its Connection section, named as the reference
//! pictures they are checked against (`server-tools`, `server-review`,
//! `server-changed`, `server-label`, `server-off`), and the states those
//! don't draw: the review of a tool that only changes data, long unbroken
//! words wherever the server's words go, hundreds of tools, a row opened on
//! a description long enough to scroll, a search, filters that narrow the
//! rows, and a search that finds nothing.
//!
//! Also many tools waiting for approval at once, those of a made-up issue
//! tracker the person added by its address
//! (`dialog::approve_tools::sample`): the line that says how many, and the
//! dialog Review all… opens, with a description open, scrolled inside a
//! long group, with two tools changed while it was open, and while it waits
//! for this computer.
//!
//! The plugin is `@cortexkit/plugin-linear` from the Catalog's sample list
//! (`scenes::story`), installed at the catalog's version, its catalog row
//! saying its server lists its tools. Its connection is the pinned overview
//! sample's, and its tools the pinned tool list sample's
//! (`fixtures/connections-app-v1.13`), both read through the live decoders.
//! The answers are handed to the shared tool state as if the reads had been
//! sent and answered: a picture sends nothing, and its window's presses are
//! look only.

use alfonso_core::panes::catalog::{Chip, Pick};
use alfonso_core::panes::connections::tools::approve_all::Place;
use alfonso_core::panes::connections::tools::find::{Filters, LabelFilter, StatusFilter};
use alfonso_core::panes::connections::tools::shared::{DraftKind, Shared};
use alfonso_core::panes::connections::tools::write::{Action, Write};
use alfonso_core::wire::cloud_catalog::browse::{Plugin, ToolSource};
use alfonso_core::wire::connections::overview_and_targets;
use alfonso_core::wire::connections::tools::{List, Refusal, list_reply};
use alfonso_core::wire::profile::Savviness;
use serde_json::{Value, json};

use super::lifecycle_scenes::{add, catalog_version, installed, used_by};
use super::scenes::{level, story};
use super::tools;
use crate::dialog::approve_tools::{self, sample};
use crate::panes::sign_ins::scenes::outside::{account, hold_rows};
use crate::shown::Shown;
use crate::state::App;

const OVERVIEW: &[u8] = include_bytes!("../../../fixtures/connections-app-v1.13/overview.json");
const TOOLS: &[u8] = include_bytes!("../../../fixtures/connections-app-v1.13/tools.json");

/// The recorded overview of a plugin whose service replaced its whole list.
const LIST_CHANGED: &[u8] =
    include_bytes!("../../../fixtures/connections-app-v1.17/overview-tools-changed.json");

const LINEAR: &str = "@cortexkit/plugin-linear";

/// How many tools the busiest picture lists.
pub(crate) const MANY: usize = 240;

/// Long unbroken words where a tool's title, description and name go.
const LONG_TITLE: &str =
    "RemoveAnItemWithATitleLongEnoughToRunPastTheEdgeOfTheSideAndOnPastItAgain";
const LONG_DESCRIPTION: &str = "RemovesAnItemFromTheServiceWithADescriptionWrittenAsOneUnbrokenWordThatMustWrapAnywhereRatherThanPushTheRowsControlsOutOfSight";
const LONG_NAME: &str = "_with_a_name_long_enough_to_run_past_the_edge_of_the_side_and_on_past_it";
/// A description of several paragraphs, longer than its box shows at once.
const LONG_PROSE: &str = "Removes an item from the demo service. The item is gone for every member of the workspace once this runs, and nothing in the service keeps a copy.\nUse the item's own id from the list, not its title: two items can share a title, and only the id says which one is meant.\nThe service refuses to remove an item that another item still points at. Remove or change the other item first, or ask the person which one should go.\nRemoving an item does not remove its comments or its history, which stay readable by anyone who could read them before.\nWhen the service is busy it may answer that the item is locked. Wait and try again rather than removing it by another route.\nThis tool never asks for confirmation itself. The person approves each removal before it runs.";

pub(crate) const SCENES: &[crate::Scene] = &[
    ("server-tools", |s| show(s, Look::Tools)),
    ("server-added", |s| show(s, Look::Added)),
    ("server-address-remove-button", |s| {
        address_removal(s, false)
    }),
    ("server-address-remove-question", |s| {
        address_removal(s, true)
    }),
    ("server-review", |s| show(s, Look::Review)),
    ("server-changed", |s| show(s, Look::Changed)),
    ("server-label", |s| show(s, Look::Label)),
    ("server-off", |s| show(s, Look::Off)),
    // The review of a held tool labelled as changing data, which says the
    // confirmation sentence instead of the deletion one.
    ("server-review-write", |s| show(s, Look::ReviewWrite)),
    // Long unbroken words wherever the server's words and the sign-in's
    // name and account go, every row open, with a review open on the
    // first tool.
    ("server-tools-long", |s| show(s, Look::Long)),
    // The service replaced its list since the tools were first read.
    ("server-tools-replaced", |s| show(s, Look::Replaced)),
    // Hundreds of tools, in every state that offers controls.
    ("server-tools-many", |s| show(s, Look::Many)),
    // The first tool open, its description long enough to scroll in its
    // own box.
    ("server-tools-open", |s| show(s, Look::Open)),
    // Hundreds of tools searched for a part of their titles, the matches
    // marked.
    ("server-tools-search", |s| show(s, Look::Search)),
    // Hundreds of tools narrowed to those off and destructive, the Filter
    // button tinted. The menu itself keeps the rest of the window inert,
    // so it is checked by a press in the tests, not drawn here.
    ("server-tools-filter", |s| show(s, Look::Filter)),
    // A search that finds no tool.
    ("server-tools-nothing", |s| show(s, Look::Nothing)),
    // 135 tools waiting for approval: the line over the search.
    ("catalog-tools-held", |s| held(s, Together::Line)),
];

fn address_removal(s: &mut App, question: bool) {
    use crate::source::connections::add_server::stdio::side::sides_mut;
    use alfonso_core::panes::catalog::add_server::stdio::side::Request;
    use alfonso_core::wire::plugin_access;

    show(s, Look::Removal);
    let id = "plugin-added__teamdocs";
    let row = super::server(s, id)
        .expect("the added server")
        .row()
        .clone();
    let agents: Vec<_> = s
        .model
        .agents
        .iter()
        .take(2)
        .map(|agent| agent.id.clone())
        .collect();
    let plugins = serde_json::to_vec(&json!({"plugins": [{
        "package": "@local/plugin-teamdocs", "state": "granted", "tag": "teamdocs", "title": "Team docs"
    }]})).unwrap();
    let uses = plugin_access::listed(&plugins).expect("the sample plugin list reads");
    let sides = sides_mut(s);
    sides.link_changed(Some(1));
    if question {
        for read in sides.ask_removal(&row, agents).expect("the question opens") {
            let Request::ReadUses { question, agent } = read else {
                unreachable!("opening only reads who can use it")
            };
            sides.uses_answered(question, &agent, Some(&uses));
        }
        s.windows.scene_mut().panes.catalog.open = Some(super::Open::RemoveServer(id.into()));
    }
}

/// The dialog Review all… opens. It stands over the tool area, so these are
/// apart from the scenes whose tool area the tests point at and press.
pub(crate) const APPROVE_SCENES: &[crate::Scene] = &[
    // The dialog that approves them together.
    ("approve-tools", |s| held(s, Together::Dialog)),
    // The same with one tool's whole description open.
    ("approve-tools-open", |s| held(s, Together::Open)),
    // Scrolled to the middle of a long group, its heading in place.
    ("approve-tools-scrolled", |s| held(s, Together::Scrolled)),
    // Two tools changed in a list read again while it was open.
    ("approve-tools-changed", |s| held(s, Together::Changed)),
    // The approval out, waiting for this computer.
    ("approve-tools-waiting", |s| held(s, Together::Waiting)),
    // Long unbroken words wherever the server's words and its name go, the
    // first tool open and two tools sharing one title.
    ("approve-tools-long", |s| held(s, Together::Long)),
];

/// What a picture of many tools waiting for approval shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Together {
    Line,
    Dialog,
    Open,
    Scrolled,
    Changed,
    Waiting,
    Long,
}

/// The made-up tracker, as the person named it when they added it, and the
/// same with the longest name an added server may have, 64 letters.
const TRACKLY: &str = "Trackly";
const LONG_OWNER: &str = "TracklyWithTheLongestNameAnAddedServerMayBeGivenByThePersonHere!";

/// The made-up tracker picked under MCP servers, its 135 tools waiting for
/// approval beside three that can't be approved.
fn held(s: &mut App, look: Together) {
    level(s, Savviness::Technical);
    story(s, Chip::McpServers, None);
    let mut body: Value = serde_json::from_slice(OVERVIEW).expect("the sample overview");
    let mut server: Value = serde_json::from_str(include_str!(
        "../../../fixtures/connections-app-v1.13/mcp-overview-row.json"
    ))
    .expect("the sample server");
    let id = "plugin-added__trackly";
    server["app_key"] = json!("added__trackly");
    server["connection_id"] = json!(id);
    let owner = if look == Together::Long {
        LONG_OWNER
    } else {
        TRACKLY
    };
    server["name"] = json!(owner);
    server["plugin"] = json!("@local/plugin-trackly");
    server["url"] = json!("https://mcp.trackly.example/mcp");
    server["enabled_for"] = json!(3);
    server["state"] = json!("active");
    // Its three other tools are switched off or can't be approved.
    server["tools"] = json!({ "usable": 0, "held": 135 });
    body["connections"] = json!([server]);
    let digest = read_overview(s, &body);
    s.windows.scene_mut().panes.catalog.pick = Some(Pick::Server(id.into()));
    s.windows.scene_mut().gate.look_only();
    // As after a click on Review all…: no ring shows.
    *s.windows.scene_mut().pointer_led = true;

    let window = s.windows.first_id();
    let target = tools::target(s, window).expect("the picked server lists its tools");
    tools::show(s, window, Some(target.clone()));
    let mut rows = sample::tools();
    rows.extend(sample::blocked());
    if look == Together::Long {
        for (at, row) in rows.iter_mut().take(3).enumerate() {
            row["name"] = json!(format!("tool_{at}{LONG_NAME}"));
            row["title"] = json!(LONG_TITLE);
            row["description"] = json!(LONG_DESCRIPTION);
        }
        rows[2]["title"] = json!(format!("Once{LONG_TITLE}"));
    }
    let list = |rows: &[Value]| {
        let body = serde_json::to_vec(&json!({ "tools": rows })).expect("a sample tool list");
        list_reply(Ok(body)).expect("the sample tool list reads")
    };
    let first = list(&rows);
    let shared = &mut s.data.connection_tools.shared;
    shared.demand(std::slice::from_ref(&target));
    let sent = shared.overview_sent();
    shared.overview_answered(sent, Some(&digest));
    answer(shared, &first);
    if look == Together::Line {
        return;
    }
    let first = first.tools[0].name.clone();
    approve_tools::open_for_scene(s, &target, owner, |review| {
        if matches!(look, Together::Open | Together::Long) {
            review.show(&first, Some(true));
        }
        if look == Together::Scrolled {
            // The dialog opens with the keyboard's line in sight.
            review.go_to(&Place::Tool("create_view".into()));
        }
    });
    match look {
        Together::Changed => {
            rows[2]["revision"] = json!(format!("sha256:{}", "c".repeat(64)));
            rows[2]["description"] = json!("Lists the projects of the workspace and their budgets");
            rows[5]["title"] = json!("Get cycle and its issues");
            let shared = &mut s.data.connection_tools.shared;
            let sent = shared.overview_sent();
            shared.overview_answered(sent, Some("sha256:later"));
            answer(shared, &list(&rows));
            approve_tools::follow(s);
        }
        Together::Waiting => approve_tools::wait_for_scene(s),
        Together::Line
        | Together::Dialog
        | Together::Open
        | Together::Scrolled
        | Together::Long => {}
    }
}

/// What a picture shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Look {
    /// An added server has a saved connection, but no Catalog release.
    Added,
    Removal,
    /// The recorded list: a tool waiting for approval and a tool on.
    Tools,
    /// The review open on the tool waiting for approval.
    Review,
    /// Its approval refused because the tool changed meanwhile, and the
    /// list read again after it.
    Changed,
    /// The label editor open on the tool waiting for approval.
    Label,
    /// The tool waiting for approval switched off.
    Off,
    /// The review open on a tool waiting for approval that changes data.
    ReviewWrite,
    Long,
    /// The server's whole list replaced since it was first read.
    Replaced,
    Many,
    Open,
    Search,
    Filter,
    Nothing,
}

fn show(s: &mut App, look: Look) {
    let long = look == Look::Long;
    level(s, Savviness::Technical);
    story(s, Chip::Plugins, Some(Pick::Package(LINEAR.into())));
    if look == Look::Tools {
        super::sample_logos::hold_linear(s);
    }
    catalog_version(s, LINEAR, "2.3.0", "2026-12-02T09:00:00Z");
    installed(s, |rows| add(rows, LINEAR, "plugin", "2.3.0"));
    used_by(s, LINEAR, &["Clio", "Alma"], "plexus");
    for package in s.data.cloud_catalog.packages.iter_mut().flatten() {
        if package.name == LINEAR {
            package.plugin = Some(Plugin::Discovery {
                tools: ToolSource::FromServer,
            });
            if look == Look::Replaced {
                // The line under the heading names the service.
                package.title = Some("Linear".into());
            }
        }
    }
    let (name, identity) = if long {
        (
            "LinearWithANameLongEnoughToRunPastTheEdgeOfTheSide",
            "someone.with.a.very.long.address.that.must.wrap@long-company-names.example",
        )
    } else {
        ("Linear", "ada@example.com")
    };
    let rows = if look == Look::Removal {
        vec![account("oauth:teamdocs", "Team docs", "ada@example.com")]
    } else {
        vec![account("oauth:linear", name, identity)]
    };
    hold_rows(s, rows);
    let digest = hold_overview(s, look);
    s.windows.scene_mut().gate.look_only();

    let window = s.windows.first_id();
    let target = tools::target(s, window).expect("the selected server lists its tools");
    tools::show(s, window, Some(target.clone()));
    let list = list(look);
    let shared = &mut s.data.connection_tools.shared;
    shared.demand(std::slice::from_ref(&target));
    let sent = shared.overview_sent();
    shared.overview_answered(sent, Some(&digest));
    answer(shared, &list);
    let first = list.tools[0].clone();
    if look == Look::Changed {
        // Service Connections refuses an approval with
        // `tool_revision_changed` when the tool changed meanwhile (the
        // recorded `tools-stale-revision.json`); it reads as this refusal.
        let write = Write {
            target,
            tool: first.name.clone(),
            revision: first.revision.clone(),
            action: Action::Approve,
        };
        let sent = shared.send(&write).expect("no change to the tool is out");
        shared.settled(sent, Err(Refusal::RevisionChanged));
        answer(shared, &list);
    }
    let draft = match look {
        Look::Added | Look::Review | Look::ReviewWrite | Look::Long => Some(DraftKind::Review),
        Look::Label => Some(DraftKind::Label(None)),
        Look::Tools
        | Look::Replaced
        | Look::Removal
        | Look::Changed
        | Look::Off
        | Look::Many
        | Look::Open
        | Look::Search
        | Look::Filter
        | Look::Nothing => None,
    };
    let filters = Filters {
        status: StatusFilter::Off,
        label: LabelFilter::Destructive,
    };
    Shown::apply(&mut s.windows.scene_mut().panes.catalog, |own| {
        let area = &mut own.tools;
        match look {
            Look::Long => {
                for tool in &list.tools {
                    area.open_row_for_scene(&tool.name);
                }
            }
            Look::Open => area.open_row_for_scene(&first.name),
            Look::Search => area.find_for_scene("item 1", Filters::default()),
            Look::Filter => area.find_for_scene("", filters),
            Look::Nothing => area.find_for_scene("billing portal", Filters::default()),
            _ => return false,
        }
        true
    });
    if let Some(kind) = draft {
        let shared = &Shown::peek(&s.data.connection_tools).shared;
        let mut opened = false;
        Shown::apply(&mut s.windows.scene_mut().panes.catalog, |own| {
            opened = own.tools.open_for_scene(shared, &first, kind);
            opened
        });
        assert!(opened, "the draft opens on the first tool");
    }
}

/// The sample overview, with plugin-linear's connection working through
/// the vault's Linear sign-in, as a read of it answered. Returns its
/// digest.
fn hold_overview(s: &mut App, look: Look) -> String {
    let mut body: Value = serde_json::from_slice(OVERVIEW).expect("the sample overview");
    if matches!(look, Look::Added | Look::Removal) {
        let mut server: Value = serde_json::from_str(include_str!(
            "../../../fixtures/connections-app-v1.13/mcp-overview-row.json"
        ))
        .unwrap();
        server["state"] = json!("active");
        if look == Look::Removal {
            server["credential"] = json!("oauth:teamdocs");
            server["enabled_for"] = json!(2);
        }
        // A server installed by its address is listed under MCP servers.
        s.windows.scene_mut().panes.catalog.chip = Chip::McpServers;
        s.windows.scene_mut().panes.catalog.pick = Some(Pick::Server(
            server["connection_id"].as_str().unwrap().into(),
        ));
        body["connections"].as_array_mut().unwrap().push(server);
    }
    for connection in body["connections"].as_array_mut().into_iter().flatten() {
        if connection["plugin"] == LINEAR {
            connection["credential"] = json!("oauth:linear");
            connection["state"] = json!("active");
            if look == Look::Replaced {
                let recorded: Value =
                    serde_json::from_slice(LIST_CHANGED).expect("the recorded overview");
                connection["tools"] = recorded["connections"][0]["tools"].clone();
            }
        }
    }
    read_overview(s, &body)
}

/// Holds the overview `body` as if a read of it had answered, and gives its
/// digest.
fn read_overview(s: &mut App, body: &Value) -> String {
    let body = serde_json::to_vec(body).expect("a sample overview");
    let (overview, targets) = overview_and_targets(Ok(body)).expect("the sample overview reads");
    let digest = overview.digest.clone();
    let held = &mut s.data.connections;
    held.overview = Some(overview);
    held.targets = targets;
    digest
}

/// The sample tool list as `look` shows it, read as an answer.
fn list(look: Look) -> List {
    let mut recorded: Value = serde_json::from_slice(TOOLS).expect("the sample tool list");
    let mut body = recorded["reply"]["body"].take();
    let rows = body["tools"].as_array_mut().expect("the sample's tools");
    match look {
        Look::Off => rows[0]["status"] = json!("off"),
        Look::ReviewWrite => rows[0]["label"] = json!("write"),
        Look::Long => long(rows),
        Look::Many | Look::Search | Look::Filter | Look::Nothing => *rows = many(rows),
        Look::Open => rows[0]["description"] = json!(LONG_PROSE),
        Look::Added
        | Look::Removal
        | Look::Tools
        | Look::Replaced
        | Look::Review
        | Look::Changed
        | Look::Label => {}
    }
    list_reply(Ok(serde_json::to_vec(&body).expect("a sample tool list")))
        .expect("the sample tool list reads")
}

/// The recorded tools with long unbroken words, sharing one title so each
/// row names its tool too, and two more: one switched off while it waits
/// for approval, and one waiting after a change with both tags.
fn long(rows: &mut Vec<Value>) {
    for row in rows.iter_mut() {
        let name = format!("{}{LONG_NAME}", row["name"].as_str().unwrap_or_default());
        row["name"] = json!(name);
        row["title"] = json!(LONG_TITLE);
        row["description"] = json!(LONG_DESCRIPTION);
    }
    let mut off = rows[0].clone();
    off["name"] = json!(format!("archive{LONG_NAME}"));
    off["title"] = json!(format!("Archive{LONG_TITLE}"));
    off["status"] = json!("off");
    off["held_reason"] = json!("tool_changed_requires_approval");
    off["label"] = json!("write");
    off["label_source"] = json!("you");
    off["revision"] = json!(format!("sha256:{}", "1".repeat(64)));
    let mut changed = rows[0].clone();
    changed["name"] = json!(format!("export{LONG_NAME}"));
    changed["title"] = json!(format!("Export{LONG_TITLE}"));
    changed["held_reason"] = json!("tool_changed_requires_approval");
    changed["label"] = json!("unclassified");
    changed["label_source"] = json!("reviewed");
    changed["tags"] = json!(["repeatable", "external"]);
    changed["revision"] = json!(format!("sha256:{}", "2".repeat(64)));
    rows.extend([off, changed]);
}

/// [`MANY`] tools made from the recorded two, each named and titled by its
/// place: in turn waiting for approval, on, switched off while waiting,
/// and switched off.
fn many(rows: &[Value]) -> Vec<Value> {
    (0..MANY)
        .map(|at| {
            let mut row = rows[at % rows.len()].clone();
            let name = format!("{}_{at:03}", row["name"].as_str().unwrap_or_default());
            let title = format!("{} {}", row["title"].as_str().unwrap_or_default(), at + 1);
            row["name"] = json!(name);
            row["title"] = json!(title);
            if at % 4 >= 2 {
                row["status"] = json!("off");
            }
            row
        })
        .collect()
}

/// Answers every tool list the shared state wants read with `list`.
fn answer(shared: &mut Shared, list: &List) {
    for (target, sent) in shared.reads() {
        shared.list_answered(&target, sent, Ok(list.clone()));
    }
}
