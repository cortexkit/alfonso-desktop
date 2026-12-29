//! Pictures of the Projects place once this computer's directory has named the
//! computers that hold its folders, one per placement state: phrasebook's page
//! and the Bakehouse workspace's page with the folders on each computer and
//! where each head is held; the new project form on this computer and on
//! Workshop, with its folder chosen there, with no folder, and the new
//! workspace form on Workshop; and Workshop's folder browser, open from that
//! form on a Windows drive. Further pictures show the same facts with the page
//! out of sight, a second window beside the one holding the form, and folders
//! chosen on a Mac and on Linux.
//!
//! This computer is Studio. Workshop, a Windows computer, is paired and
//! reachable; Laptop is paired but its link hasn't answered, so it is away. The
//! directory is the recorded `project-computers-v1.1` reply and each listing
//! and folder page has the served reply's shape, with the picture's own
//! computers, records and paths put in. The pictures have no connection: a
//! paired computer's link reads nothing and sends nothing, and no Add is
//! pressed.

use alfonso_core::model::Place as Held;
use alfonso_core::panes::details_dialog::folder_browser::Browser;
use alfonso_core::wire::computers::{Device, Inventory};
use alfonso_core::wire::folder_browse;
use alfonso_core::wire::projects::{Listing, computers as directory};
use rune::Tx;
use serde_json::{Value, json};

use super::computers::Known;
use super::paired::{self, Picked};
use super::scenes::{CK, MC, NOTES};
use super::*;

const COMPUTERS: &str = include_str!("../../../fixtures/project-computers-v1/fleet-v1.1.json");
const PLACES: &str = include_str!("../../../fixtures/folder-browse-v1/windows-places.json");
const PAGE: &str = include_str!("../../../fixtures/folder-browse-v1/windows-folder-page-2.json");

/// Each computer's machine id. Studio's is the one the recorded directory
/// gives this computer.
const STUDIO: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
pub(super) const WORKSHOP: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const LAPTOP: &str = "cccccccccccccccccccccccccccccccc";
/// A computer on Linux, paired in the picture of a folder chosen there.
const SHED: &str = "dddddddddddddddddddddddddddddddd";
/// The pairings' fingerprints: only the key into the paired links.
const WORKSHOP_PAIRING: &str = "workshop-pairing";
const LAPTOP_PAIRING: &str = "laptop-pairing";
const SHED_PAIRING: &str = "shed-pairing";

/// The Bakehouse workspace's folder on Workshop, and phrasebook's.
const WORKSHOP_CK: &str = r"D:\Work\Projects";
const WORKSHOP_MC: &str = r"D:\Work\Projects\phrasebook";
/// The garden folders on Workshop the forms choose.
const ORCHARD: &str = r"D:\Work\garden\orchard";
const PLANNER: &str = r"D:\Work\garden\planner";

/// Registered in `scene_table.rs`. Each state `<state>` is drawn from
/// `placement-<state>`; the others are further pictures of the same facts.
/// Every one needs `--sample`: without it the window is the person's own, and
/// only the Projects page is shown, with nothing made up.
pub(crate) const PLACEMENT_SCENES: &[crate::Scene] = &[
    ("placement-projects-project", |s| offline(s, project)),
    ("placement-projects-heads", |s| offline(s, heads)),
    ("placement-projects-adding", |s| offline(s, adding)),
    ("placement-projects-adding-no-git", |s| {
        offline(s, adding_no_git)
    }),
    ("placement-projects-adding-nofolder", |s| {
        offline(s, adding_no_folder)
    }),
    ("placement-projects-adding-workspace", |s| {
        offline(s, adding_workspace)
    }),
    ("placement-browse-windows", |s| offline(s, browse_windows)),
    ("placement-out-of-sight", |s| offline(s, out_of_sight)),
    ("placement-second-window", |s| offline(s, second_window)),
    ("placement-paths-macos", |s| offline(s, paths_macos)),
    ("placement-paths-linux", |s| offline(s, paths_linux)),
    ("new-fonso-elsewhere-step", |s| offline(s, elsewhere_step)),
    ("new-fonso-elsewhere-form", |s| {
        offline(s, |s| elsewhere_form(s, true))
    }),
    ("new-fonso-elsewhere-missing", |s| {
        offline(s, |s| elsewhere_form(s, false))
    }),
    ("new-fonso-elsewhere-added", |s| offline(s, elsewhere_added)),
];

/// Sets up the picture `scene` in the sample window only. A window run
/// without `--sample` reads the person's own fleet: it shows the Projects
/// page and gets no made-up computers, folders or forms.
pub(super) fn offline(s: &mut App, scene: fn(&mut App)) {
    // The form, inventory and folder browser are populated before and
    // after the directory read, so guard the entire scene, not just the read.
    if s.run().uses_sample_data() && s.sample() && s.live.is_none() {
        scene(s);
    } else {
        s.show_view_keyed(rules::TITLE);
    }
}

fn harbor(s: &mut App, has_workspace: bool) {
    let pairs = [(WORKSHOP_PAIRING, WORKSHOP, true, "Harbor")];
    inventory(s, &pairs);
    let mut directory = locations();
    let mut name = |computer: &mut directory::Computer| {
        if computer.machine == WORKSHOP {
            computer.name = Some("Harbor".into());
        }
        computer.machine != LAPTOP && (computer.machine != WORKSHOP || has_workspace)
    };
    for copies in directory.projects.values_mut() {
        copies.retain_mut(|copy| name(&mut copy.computer));
    }
    for copies in directory.workspaces.values_mut() {
        copies.retain_mut(&mut name);
    }
    let mut listing = workshop_listing();
    if !has_workspace {
        listing.workspaces = Some(Vec::new());
        listing.projects = Some(Vec::new());
    }
    crate::source::project_computers::scene(
        s,
        directory,
        &[(WORKSHOP_PAIRING, WORKSHOP, true)],
        [(WORKSHOP.into(), listing)],
    );
}

fn elsewhere_step(s: &mut App) {
    use crate::panes::commands::new_alfonso::{Flow as ShownFlow, scene_list};
    use alfonso_core::panes::new_alfonso::{Flow, Space};

    super::scene(s, "narrow");
    harbor(s, true);
    let mut flow = Flow::new("");
    flow.enter_project(
        Space::Listed {
            id: CK.into(),
            name: "Bakehouse".into(),
        },
        "",
    );
    scene_list(s, ShownFlow::standing(flow), "");
}

fn elsewhere_form(s: &mut App, has_workspace: bool) {
    super::scene(s, "adding");
    let own = &mut *s.windows.scene_mut().panes.projects;
    own.cursor = None;
    own.opened = false;
    harbor(s, has_workspace);
    on(s, WORKSHOP, |form| {
        form.project_name = TextEdit::default();
        form.project_folder = None;
        form.git = None;
    });
}

fn elsewhere_added(s: &mut App) {
    super::scene(s, "narrow");
    harbor(s, true);
    let window = s.windows.first_id();
    let pane = visible(s, window).expect("the Projects pane in the picture");
    s.panes.projects.made = Some(paired::Made {
        window,
        pane,
        words: said_added(),
        hire: Some(paired::AddedProject {
            attempt: 1,
            id: "pj-orchard".into(),
            name: "Orchard".into(),
            fingerprint: WORKSHOP_PAIRING.into(),
            computer: "Harbor".into(),
        }),
    });
}

fn said_added() -> String {
    alfonso_core::panes::projects::paired::Change::Project { project: "Orchard" }
        .done("Harbor", false)
}

/// phrasebook's page: its two folders here, its folder on Workshop and
/// Laptop away, counted as three computers; its head held here and its two
/// hires on Workshop.
fn project(s: &mut App) {
    super::scene(s, "project");
    computers(s, Peers::Usual);
    for (name, machine) in [("Mae", STUDIO), ("Maeve", WORKSHOP), ("Maja", WORKSHOP)] {
        if let Some(agent) = fleet_id(s, name) {
            held(s, &agent, machine);
        }
    }
}

/// The Bakehouse workspace's page: its folder here and on Workshop, Laptop
/// away, and each head named by the computer that holds it.
fn heads(s: &mut App) {
    super::heads_scenes::heads(s, false);
    computers(s, Peers::Usual);
    for (head, machine) in [
        ("Theodore", WORKSHOP),
        ("Colin", WORKSHOP),
        ("Clio", STUDIO),
        ("Mae", STUDIO),
        ("Conrad", WORKSHOP),
        ("Alma", WORKSHOP),
    ] {
        held(s, head, machine);
    }
    // The other projects' heads are held here too.
    for name in ["Almeda", "Stella", "Ava", "Olive"] {
        if let Some(agent) = fleet_id(s, name) {
            held(s, &agent, STUDIO);
        }
    }
}

/// The new project form on this computer, its folder chosen here.
pub(super) fn adding(s: &mut App) {
    super::scene(s, "adding");
    computers(s, Peers::Usual);
}

/// The new project form in Bakehouse on Workshop, with the orchard folder
/// chosen there and the name typed. A paired computer's folder is never
/// checked for a Git repository here, so the form leaves the kind for later.
fn adding_no_git(s: &mut App) {
    super::scene(s, "adding");
    computers(s, Peers::Usual);
    on(s, WORKSHOP, |form| {
        form.project_name = TextEdit::new("Orchard");
        form.project_folder = Some(ORCHARD.into());
        form.git = None;
    });
}

/// The new project form in Side projects on Workshop, with no folder.
fn adding_no_folder(s: &mut App) {
    super::scene(s, "adding");
    let own = &mut *s.windows.scene_mut().panes.projects;
    own.cursor = Some(Pick::Workspace("side".into()));
    own.opened = true;
    computers(s, Peers::Usual);
    on(s, WORKSHOP, |form| {
        form.kind = FormKind::Project {
            workspace: "side".into(),
            name: "Side projects".into(),
        };
        form.project_name = TextEdit::new("Reading list");
        form.project_folder = None;
        form.git = None;
        form.no_folder = true;
    });
}

/// The new workspace form on Workshop: Garden, with no folder of its own,
/// and its first project in the planner folder chosen there, named by it.
fn adding_workspace(s: &mut App) {
    super::scene(s, "adding-workspace");
    computers(s, Peers::Usual);
    on(s, WORKSHOP, |form| {
        form.workspace_folder = None;
        form.project_folder = Some(PLANNER.into());
        form.project_name = TextEdit::new("planner");
        form.suggested = Some("planner".into());
        form.git = None;
    });
}

/// Workshop's folder browser over the new project form in Bakehouse, open
/// on the orchard folder of its D: drive.
fn browse_windows(s: &mut App) {
    super::scene(s, "adding");
    computers(s, Peers::Usual);
    on(s, WORKSHOP, |form| {
        form.project_name = TextEdit::new("");
        form.project_folder = None;
        form.git = None;
    });
    let drive = ("Data (D:)", r"D:\");
    browse(
        s,
        &[
            ("home", "Home", r"C:\Users\ada"),
            ("drive", drive.0, drive.1),
        ],
        &[
            (drive, vec![("Work", r"D:\Work")]),
            (("Work", r"D:\Work"), vec![("garden", r"D:\Work\garden")]),
            (("garden", r"D:\Work\garden"), vec![("orchard", ORCHARD)]),
            (
                ("orchard", ORCHARD),
                vec![
                    ("Estimates", r"D:\Work\garden\orchard\Estimates"),
                    ("Photos", r"D:\Work\garden\orchard\Photos"),
                    ("Planting plans", r"D:\Work\garden\orchard\Planting plans"),
                    ("Watering", r"D:\Work\garden\orchard\Watering"),
                ],
            ),
        ],
    );
}

/// The same facts with the window on another page: no Projects pane is in
/// sight, so nothing of a paired computer is read.
fn out_of_sight(s: &mut App) {
    project(s);
    s.show_page("Focus");
}

/// The new project form on Workshop is open in another window; this one
/// shows the same place, where Add a project… opens nothing while it is.
fn second_window(s: &mut App) {
    adding_no_git(s);
    let first = s.windows.first_window();
    let opening = crate::state::window::Opening {
        view: crate::views::View::clone(crate::shown::Shown::peek(&first.view)),
        rail_open: *first.rail_open,
        rail_place_rows: first.rail_split.rows,
        rail_list: first.rail_list.clone(),
        focus: first.focus.clone(),
        alone: None,
        looks_only: first.gate.looks_only(),
    };
    s.windows
        .add(crate::state::window::WindowState::new(opening));
    s.refresh_views();
    let Some(&other) = s.windows.ids().last() else {
        return;
    };
    if let Some(form) = s.panes.projects.form.as_mut() {
        form.window = other;
    }
}

/// The new project form on Laptop, reachable in this picture, with a
/// folder chosen on its Mac drive.
fn paths_macos(s: &mut App) {
    super::scene(s, "adding");
    computers(s, Peers::LaptopReachable);
    on(s, LAPTOP, |form| {
        form.project_name = TextEdit::new("orchard");
        form.project_folder = Some("/Users/ada/Work/garden/orchard".into());
        form.suggested = Some("orchard".into());
        form.git = None;
    });
}

/// The new workspace form on Shed, a Linux computer, with both folders
/// chosen there.
fn paths_linux(s: &mut App) {
    super::scene(s, "adding-workspace");
    computers(s, Peers::WithShed);
    on(s, SHED, |form| {
        form.workspace_folder = Some("/home/ada/Work/garden".into());
        form.project_folder = Some("/home/ada/Work/garden/planner".into());
        form.project_name = TextEdit::new("planner");
        form.suggested = Some("planner".into());
        form.git = None;
    });
}

/// Which computers a picture pairs with this one.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Peers {
    /// Workshop reachable, Laptop away.
    Usual,
    /// Workshop and Laptop both reachable.
    LaptopReachable,
    /// As usual, with Shed reachable too.
    WithShed,
}

/// Gives the picture this computer's name, its pairings and their names,
/// this computer's directory of computers, and the listing of each paired
/// computer that answers, as a window's first reads would.
fn computers(s: &mut App, peers: Peers) {
    let laptop = peers == Peers::LaptopReachable;
    let mut pairings = vec![
        (WORKSHOP_PAIRING, WORKSHOP, true, "Workshop"),
        (LAPTOP_PAIRING, LAPTOP, laptop, "Laptop"),
    ];
    if peers == Peers::WithShed {
        pairings.push((SHED_PAIRING, SHED, true, "Shed"));
    }
    inventory(s, &pairings);
    let mut listings = vec![(WORKSHOP.to_owned(), workshop_listing())];
    if laptop {
        listings.push((LAPTOP.to_owned(), plain_listing()));
    }
    if peers == Peers::WithShed {
        listings.push((SHED.to_owned(), plain_listing()));
    }
    let paired: Vec<(&str, &str, bool)> = pairings
        .iter()
        .map(|&(pairing, machine, reachable, _)| (pairing, machine, reachable))
        .collect();
    crate::source::project_computers::scene(s, locations(), &paired, listings);
}

/// This computer's name, Studio, and each paired computer's name, as the
/// local inventory of computers gives them.
fn inventory(s: &mut App, pairings: &[(&str, &str, bool, &str)]) {
    let inventory = s.data.computers.inventory.get_or_insert_with(|| Inventory {
        fingerprint: None,
        name: None,
        devices: Vec::new(),
        unpaired_hub: None,
        local_network_refused: false,
        ..Inventory::default()
    });
    inventory.name = Some("Studio".into());
    inventory
        .devices
        .retain(|device| !pairings.iter().any(|(id, ..)| *id == device.fingerprint));
    inventory.devices.extend(
        pairings
            .iter()
            .map(|&(fingerprint, _, reachable, name)| Device {
                fingerprint: fingerprint.into(),
                name: Some(name.into()),
                platform: None,
                class: "computer".into(),
                trust: None,
                tunnel: if reachable { "established" } else { "dormant" }.into(),
                carrier: None,
                last_seen: None,
                shares: None,
                remote_pairing: None,
                vault_held: None,
                pairing_release_build: None,
                proof: None,
                hub_conflict: None,
                ..Device::default()
            }),
    );
}

/// This computer's directory: Studio, Workshop and Laptop each hold a
/// folder of phrasebook, and the Bakehouse workspace; Studio holds the
/// other projects with folders, and Studio and Workshop hold Side projects.
fn locations() -> directory::Locations {
    let rows: Vec<Value> = serde_json::from_str(COMPUTERS).expect("the recorded directory");
    let mut reply = rows[0]["reply"].clone();
    let holder = |machine: &str, name: &str| json!({"machine": machine, "name": name, "rootKeys": [], "unkeyed": true});
    let member = |machine: &str, name: &str| json!({"machine": machine, "name": name});
    reply["result"]["thisComputer"] = json!(STUDIO);
    reply["result"]["projects"] = json!([
        {"projectId": MC, "computers": [
            holder(STUDIO, "Studio"), holder(WORKSHOP, "Workshop"), holder(LAPTOP, "Laptop"),
        ]},
        {"projectId": "occi", "computers": [holder(STUDIO, "Studio")]},
        {"projectId": NOTES, "computers": [holder(STUDIO, "Studio")]},
    ]);
    reply["result"]["workspaces"] = json!([
        {"workspaceId": CK, "computers": [
            member(STUDIO, "Studio"), member(WORKSHOP, "Workshop"), member(LAPTOP, "Laptop"),
        ]},
        {"workspaceId": "side", "computers": [member(STUDIO, "Studio"), member(WORKSHOP, "Workshop")]},
    ]);
    directory::locations(&serde_json::to_vec(&reply).expect("a directory reply"))
        .expect("the recorded directory's shape")
}

/// Workshop's own list: the Bakehouse workspace in its Projects folder,
/// with phrasebook's folder approved there, and Side projects with no
/// folder.
fn workshop_listing() -> Listing {
    serde_json::from_value(json!({
        "workspaces": [
            {"workspaceId": CK, "name": "Bakehouse", "root": WORKSHOP_CK},
            {"workspaceId": "side", "name": "Side projects", "root": null},
        ],
        "projects": [{
            "projectId": MC, "name": "phrasebook", "workspaceId": CK,
            "roots": [WORKSHOP_MC],
            "rootRecords": [{"root": WORKSHOP_MC, "approval": {"state": "approved"}}],
        }],
    }))
    .expect("a listing in the served shape")
}

/// A computer that holds the workspaces with no folder and no projects.
fn plain_listing() -> Listing {
    serde_json::from_value(json!({
        "workspaces": [
            {"workspaceId": CK, "name": "Bakehouse", "root": null},
            {"workspaceId": "side", "name": "Side projects", "root": null},
        ],
        "projects": [],
    }))
    .expect("a listing in the served shape")
}

/// The id of the sample fleet's Alfonso shown as `name`.
fn fleet_id(s: &App, name: &str) -> Option<String> {
    s.data
        .fleet
        .agents
        .values()
        .find(|agent| agent.display_name == name)
        .map(|agent| agent.agent_id.clone())
}

/// Alfonso `agent`'s place: held on the computer with machine id `machine`.
fn held(s: &mut App, agent: &str, machine: &str) {
    let here = machine == STUDIO;
    s.data.places.by_agent.insert(
        agent.to_owned(),
        Held {
            agent_id: agent.to_owned(),
            status: if here { "held_here" } else { "held_elsewhere" }.into(),
            holder_name: None,
            holder_box: Some(machine.to_owned()),
            archive_id: None,
            archived_on: None,
            archived_on_name: None,
            stale: false,
            moving: None,
        },
    );
}

/// Picks the paired computer `machine` in the open form, as its Computer
/// choice does, with what was chosen there since set by `change`. A
/// folder chosen there keeps the offers it was chosen over.
pub(super) fn on(s: &mut App, machine: &str, change: impl FnOnce(&mut Form)) {
    let picked = {
        let known = Known::new(s);
        paired::reach(s, &known, machine).map(|reach| Picked {
            machine: machine.to_owned(),
            fingerprint: reach.fingerprint,
            link: reach.binding.as_ref().map(|binding| binding.number),
            label: reach.label,
        })
    };
    let Some(picked) = picked else {
        return;
    };
    let chosen_on = s
        .data
        .computer_bindings
        .get(&picked.fingerprint)
        .and_then(|binding| {
            s.data
                .details_actions
                .offers
                .catalog(&picked.fingerprint, binding)
                .cloned()
        });
    if let Some(form) = s.panes.projects.form.as_mut() {
        form.place = paired::Place::Paired(picked);
        change(form);
        form.chosen_on =
            chosen_on.filter(|_| form.project_folder.is_some() || form.workspace_folder.is_some());
    }
}

/// A folder named `name` at `path`, as a folder page names it.
type Named<'a> = (&'a str, &'a str);

/// Opens the folder browser from the open form's project folder, reads its
/// places (`places`, each kind, label and path), then opens each page of
/// `pages` in turn, answering with the folders under it, as the person's
/// presses and the computer's replies would.
fn browse(s: &mut App, places: &[(&str, &str, &str)], pages: &[(Named<'_>, Vec<Named<'_>>)]) {
    let Some(pane) = s.panes.projects.form.as_ref().map(|form| form.pane) else {
        return;
    };
    super::browse::open_for_form(s, pane, false, &mut Tx::default());
    let mut reply = json_of(PLACES);
    reply["result"]["places"] = places
        .iter()
        .map(|(kind, label, path)| json!({"kind": kind, "label": label, "path": path}))
        .collect();
    let places = folder_browse::places_reply(Ok(bytes(&reply)));
    with_browser(s, |browser| {
        if let Some((request, _)) = browser.start() {
            browser.finish_places(request, places);
        }
    });
    let mut above: Vec<Named<'_>> = Vec::new();
    for ((name, path), inside) in pages {
        let page = page(name, path, &above, inside);
        with_browser(s, |browser| {
            browser.open(None, path);
            if let Some((request, _)) = browser.start() {
                browser.finish_page(request, page);
            }
        });
        above.push((name, path));
    }
}

/// A complete page of the folder `name` at `path`, below `above`, holding
/// `inside`, in the recorded page's shape.
fn page(
    name: &str,
    path: &str,
    above: &[Named<'_>],
    inside: &[Named<'_>],
) -> Result<folder_browse::Page, folder_browse::Failure> {
    let named = |pairs: &[Named<'_>]| -> Value {
        pairs
            .iter()
            .map(|(name, path)| json!({"name": name, "path": path}))
            .collect()
    };
    let mut reply = json_of(PAGE);
    reply["result"]["name"] = json!(name);
    reply["result"]["path"] = json!(path);
    reply["result"]["parents"] = named(above);
    reply["result"]["folders"] = named(inside);
    reply["result"]["total"] = json!(inside.len());
    folder_browse::page_reply(Ok(bytes(&reply)))
}

fn with_browser(s: &mut App, change: impl FnOnce(&mut Browser)) {
    let window = s.windows.first_id();
    if let Some(browser) = super::browse::browser_mut(s, window) {
        change(browser);
    }
}

/// The reply of the recorded exchange `sample`.
fn json_of(sample: &str) -> Value {
    let exchange: Value = serde_json::from_str(sample).expect("a recorded exchange");
    exchange["reply"].clone()
}

fn bytes(value: &Value) -> Vec<u8> {
    value.to_string().into_bytes()
}
