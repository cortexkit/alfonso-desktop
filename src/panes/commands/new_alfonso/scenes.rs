//! Pictures of New Alfonso's steps in the command list's box, over the
//! Focus page the person was on, drawn with no link from a sample registry
//! and fleet: five workspaces, Beehives' two projects, one with a head
//! and one without, and Bakehouse's phrasebook under Mae. Nothing here sends.

use alfonso_core::panes::new_alfonso::{self as rules, Space, Spot};
use alfonso_core::wire::{decode, projects::Listing};
use cortexkit_agent_identity::{AgentFleetIdentityReply, FleetAgentIdentity, Presence};
use rune::Tx;
use serde_json::{Value, json};

use super::{Flow, scene_form, scene_list};
use crate::Scene;
use crate::state::App;

/// Registered in `scene_table.rs`.
pub(crate) const SCENES: &[Scene] = &[
    ("newalf-list", list),
    ("newalf-workspace", workspace),
    ("newalf-workspace-typed", workspace_typed),
    ("newalf-project", project),
    ("newalf-hire", hire),
    ("newalf-hire-cannot-ask", |s| {
        hire(s);
        crate::dialog::hire::scenes::cannot_ask(s);
    }),
    ("newalf-hire-no-login-fits", |s| {
        hire(s);
        crate::dialog::hire::scenes::empty_models(
            s,
            alfonso_core::wire::head_model::EmptyReason::NoLoginFits,
        );
    }),
    ("newalf-hire-switched-off", |s| {
        hire(s);
        crate::dialog::hire::scenes::empty_models(
            s,
            alfonso_core::wire::head_model::EmptyReason::SwitchedOff,
        );
    }),
    ("newalf-hire-keys-withheld", |s| {
        hire(s);
        crate::source::vault_access::sample(&mut s.data);
        crate::dialog::hire::scenes::empty_models(
            s,
            alfonso_core::wire::head_model::EmptyReason::KeysWithheld(vec!["llm-gateway".into()]),
        );
    }),
    ("newalf-hire-new", hire_new),
    ("newalf-project-long", project_long),
    ("newalf-hire-long", hire_long),
    ("newalf-project-typed", project_typed),
    ("newalf-first-project", first_project),
    ("newalf-first-project-typed", first_project_typed),
    ("newalf-hire-nofolder", hire_no_folder),
    ("newalf-which-workspace", which_workspace),
    ("newalf-which-workspace-long", which_workspace_long),
    ("newalf-hire-moved", hire_moved),
    ("newalf-hire-moved-new", hire_moved_new),
];

const BASE: &str = "~/Work/Projects";

/// Words long enough to run past any room a name or a title has.
fn long(value: &str) -> String {
    format!("{value}{}", "-intercontinental-collaboration".repeat(4))
}

/// Bakehouse's projects, by id and name.
const BAKEHOUSE: [&str; 21] = [
    "bakery-orders",
    "trail-club",
    "phrasebook",
    "bakery-kitchen",
    "cake-photos",
    "order-emails",
    "home-energy",
    "shop-devices",
    "trail-app",
    "trail-maps",
    "trail-photos",
    "word-search",
    "plant-labels",
    "recipes",
    "price-list",
    "opening-hours",
    "shop-signs",
    "print-slips",
    "docs",
    "walk-songs",
    "bus-times",
];

/// The registry the pictures list, in the shape Entorhinal serves it:
/// every workspace's folder set and approved but moving-house's and
/// Choir's, so Beehives offers its head.
pub(super) fn registry(beehives: &str) -> Listing {
    let project = |id: &str, name: &str, workspace: &str, folder: String| {
        json!({"projectId": id, "name": name, "workspaceId": workspace, "roots": [folder],
            "rootRecords": [{"root": folder, "approval": {"state": "approved"}}]})
    };
    let mut projects: Vec<Value> = BAKEHOUSE
        .iter()
        .map(|name| project(name, name, "ck", format!("{BASE}/{name}")))
        .collect();
    for (id, workspace, folder) in [
        ("beehives-web", "beehives", "Beehives"),
        ("beehives-shop", "beehives", "Beehives"),
        ("moving-house", "house", "moving-house"),
        ("choir-notes", "choir", "Choir"),
        ("model-trains", "trains", "Model trains"),
    ] {
        projects.push(project(id, id, workspace, format!("{BASE}/{folder}/{id}")));
    }
    let approved = |id: &str, name: &str, folder: &str| {
        json!({"workspaceId": id, "name": name, "root": format!("{BASE}/{folder}"),
            "approval": {"state": "approved"}})
    };
    serde_json::from_value(json!({
        "workspaces": [
            approved("ck", "Bakehouse", "Bakehouse"),
            approved("beehives", beehives, "Beehives"),
            {"workspaceId": "house", "name": "moving-house", "root": null},
            {"workspaceId": "choir", "name": "Choir", "root": null},
            approved("trains", "Model trains", "Model trains"),
        ],
        "projects": projects,
    }))
    .expect("the pictures' registry")
}

/// The Alfonsos of the pictures' projects: a head in most, and more under
/// some, so the workspaces count differently. Mae heads
/// phrasebook and Juniper heads beehives-shop; beehives-web has no head yet.
pub(super) fn identities(s: &App, juniper: &str) -> Vec<FleetAgentIdentity> {
    let mut agents: Vec<(String, &str, &str, &str)> = Vec::new();
    for name in &BAKEHOUSE[..18] {
        let head = match *name {
            "bakery-orders" => "Clio".to_owned(),
            "phrasebook" => "Mae".into(),
            "bakery-kitchen" => "Stella".into(),
            other => other.to_uppercase(),
        };
        agents.push((head, "head", name, "ck"));
    }
    for (name, project) in [
        ("Celia", "phrasebook"),
        ("Maeve", "phrasebook"),
        ("Mae-3", "phrasebook"),
        ("Alva", "trail-club"),
        ("Almira", "trail-club"),
        ("Colin", "bakery-orders"),
        ("Clio-2", "bakery-orders"),
        ("Stella-2", "bakery-kitchen"),
        ("Stella-3", "bakery-kitchen"),
    ] {
        agents.push((name.into(), "hiree", project, "ck"));
    }
    agents.push((juniper.into(), "head", "beehives-shop", "beehives"));
    agents.push(("HOUSE".into(), "head", "moving-house", "house"));
    for at in 1..=3 {
        agents.push((format!("HOUSE-{at}"), "hiree", "moving-house", "house"));
    }
    agents.push(("CHOIR".into(), "head", "choir-notes", "choir"));
    for at in 1..=2 {
        agents.push((format!("CHOIR-{at}"), "hiree", "choir-notes", "choir"));
    }
    agents.push(("TRAINS".into(), "head", "model-trains", "trains"));
    let rows: Vec<Value> = agents
        .into_iter()
        .enumerate()
        .map(|(at, (name, role, project, workspace))| {
            // An Alfonso the sample's own rail already shows keeps that
            // id, so the hire form drawn over it starts on the same
            // harness and model as the rail's Alfonso. Any other name gets
            // an id of its own: the fleet is held by id, so every name
            // above is distinct.
            let id = s
                .model
                .agents
                .iter()
                .find(|agent| agent.name == name)
                .map_or_else(
                    || format!("agent_{:016x}", 0x9000 + at),
                    |agent| agent.id.clone(),
                );
            json!({"agentId": id, "displayName": name, "tag": "", "labels": [], "role": role,
                "project": {"id": project, "name": project, "canonicalRoot": BASE},
                "workspace": {"id": workspace, "name": workspace}})
        })
        .collect();
    let reply: AgentFleetIdentityReply = decode(
        &serde_json::to_vec(&json!({"result": {"agents": rows, "generation": 1,
            "incarnation": "pictures", "logPosition": 0, "token": "pictures:1",
            "unchanged": false}}))
        .expect("the pictures' fleet"),
    )
    .expect("the pictures' fleet");
    let Presence::Present(agents) = reply.agents else {
        unreachable!("the pictures' fleet is complete")
    };
    agents
}

/// The window as the pictures show it: the sample's Focus page, with the
/// registry and fleet above, and a gate that authorises nothing.
fn sample(s: &mut App, beehives: &str, juniper: &str) {
    s.data.projects.registry = Some(registry(beehives));
    let agents = identities(s, juniper);
    s.data.fleet.replace(agents);
    s.windows.scene_mut().gate.look_only();
}

/// The command list, searched for "new": its Create section.
fn list(s: &mut App) {
    sample(s, "Beehives", "Juniper");
    crate::panes::commands::open(s, crate::state::SCENE);
    crate::panes::commands::scene_query(s, "new");
}

/// The workspace step, from a search for "new".
fn workspace(s: &mut App) {
    sample(s, "Beehives", "Juniper");
    scene_list(s, Flow::standing(rules::Flow::new("new")), "");
}

/// The workspace step with a name no workspace has.
fn workspace_typed(s: &mut App) {
    sample(s, "Beehives", "Juniper");
    scene_list(s, Flow::standing(rules::Flow::new("new")), "Research");
}

fn in_workspace(id: &str, name: &str) -> rules::Flow {
    let mut flow = rules::Flow::new("new");
    flow.enter_project(
        Space::Listed {
            id: id.into(),
            name: name.into(),
        },
        "",
    );
    flow
}

/// Beehives' projects, and its head.
fn project(s: &mut App) {
    sample(s, "Beehives", "Juniper");
    scene_list(s, Flow::standing(in_workspace("beehives", "Beehives")), "");
}

/// Beehives' project step with a name no project of Beehives has, which makes a
/// project with no folder.
fn project_typed(s: &mut App) {
    sample(s, "Beehives", "Juniper");
    scene_list(
        s,
        Flow::standing(in_workspace("beehives", "Beehives")),
        "Hiring plan",
    );
}

/// The project step of a workspace the press on Hire makes, named Home.
fn in_new_workspace() -> rules::Flow {
    let mut flow = rules::Flow::new("new");
    flow.enter_project(
        Space::New {
            name: "Home".into(),
        },
        "Home",
    );
    flow
}

/// A new workspace's first project: from a folder, or with none.
fn first_project(s: &mut App) {
    sample(s, "Beehives", "Juniper");
    scene_list(s, Flow::standing(in_new_workspace()), "");
}

/// The same, with the project's name typed.
fn first_project_typed(s: &mut App) {
    sample(s, "Beehives", "Juniper");
    scene_list(s, Flow::standing(in_new_workspace()), "Personal");
}

/// The form for a project with no folder, in a workspace made with it.
fn hire_no_folder(s: &mut App) {
    sample(s, "Beehives", "Juniper");
    let mut flow = in_new_workspace();
    flow.enter_hire(
        Spot::NewProject {
            name: "Personal".into(),
            folder: None,
        },
        "Personal",
    );
    let flow = Flow::standing(flow);
    let Some(form) = scene_form(s, &flow) else {
        return;
    };
    let window = s.windows.first_id();
    crate::dialog::hire::show_in_steps(s, window, form, flow, &mut Tx::default());
    crate::dialog::hire::scenes::fill_for_no_folder(s);
}

/// A workspace and a head whose names run long.
fn project_long(s: &mut App) {
    let (beehives, juniper) = (long("Beehives"), long("Juniper"));
    sample(s, &beehives, &juniper);
    scene_list(s, Flow::standing(in_workspace("beehives", &beehives)), "");
}

/// The hire form as the last step of `flow`, filled as the hire pictures
/// fill it.
fn form(s: &mut App, flow: rules::Flow) {
    let flow = Flow::standing(flow);
    let Some(form) = scene_form(s, &flow) else {
        return;
    };
    let window = s.windows.first_id();
    crate::dialog::hire::show_in_steps(s, window, form, flow, &mut Tx::default());
    crate::dialog::hire::scenes::fill_for_picture(s);
}

/// phrasebook's form, under Mae.
fn hire(s: &mut App) {
    sample(s, "Beehives", "Juniper");
    let mut flow = in_workspace("ck", "Bakehouse");
    flow.enter_hire(
        Spot::Project {
            id: "phrasebook".into(),
            name: "phrasebook".into(),
        },
        "",
    );
    form(s, flow);
}

/// The form for a project made from a folder in a workspace made with it,
/// both marked new.
fn hire_new(s: &mut App) {
    sample(s, "Beehives", "Juniper");
    let mut flow = rules::Flow::new("new");
    flow.enter_project(
        Space::New {
            name: "Research".into(),
        },
        "Research",
    );
    flow.enter_hire(
        Spot::NewProject {
            name: "field-notes".into(),
            folder: Some(format!("{BASE}/Research/field-notes")),
        },
        "",
    );
    form(s, flow);
}

/// The form for a new project whose workspace's and folder's names run
/// long, in every crumb.
fn hire_long(s: &mut App) {
    sample(s, "Beehives", "Juniper");
    let mut flow = rules::Flow::new("new");
    flow.enter_project(
        Space::New {
            name: long("Research"),
        },
        "",
    );
    let name = long("field-notes");
    flow.enter_hire(
        Spot::NewProject {
            folder: Some(format!("{BASE}/Research/{name}")),
            name,
        },
        "",
    );
    form(s, flow);
}

/// A registry with two workspaces and the project `name` in none, as a
/// project added in the terminal is.
fn unplaced(s: &mut App, name: &str) -> rules::Flow {
    sample(s, "Beehives", "Juniper");
    let project = |id: &str, name: &str, workspace: Option<&str>| {
        let folder = format!("{BASE}/{id}");
        json!({"projectId": id, "name": name, "workspaceId": workspace, "roots": [folder],
            "rootRecords": [{"root": folder, "approval": {"state": "approved"}}]})
    };
    let list = json!({
        "workspaces": [
            {"workspaceId": "community", "name": "Community garden", "root": null},
            {"workspaceId": "tools", "name": "Garden tools", "root": null},
        ],
        "projects": [
            project("plant-swap", "plant-swap", Some("community")),
            project("watering", "watering", Some("community")),
            project("tool-shed", "tool-shed", Some("tools")),
            project("meadow", name, None),
        ],
    });
    s.data.projects.registry =
        Some(serde_json::from_value(list).expect("the registry with meadow in no workspace"));
    rules::Flow::asking_workspace("meadow", name)
}

/// Which workspace meadow goes into, with a word typed that two workspaces
/// hold and none is called.
fn which_workspace(s: &mut App) {
    let flow = unplaced(s, "meadow");
    scene_list(s, Flow::standing(flow), "Garden");
}

/// The same question for a project whose name runs long.
fn which_workspace_long(s: &mut App) {
    let flow = unplaced(s, &long("meadow"));
    scene_list(s, Flow::standing(flow), &long("Garden"));
}

/// meadow's form, once a listed workspace was picked for it.
fn hire_moved(s: &mut App) {
    let mut flow = unplaced(s, "meadow");
    flow.enter_hire_into(
        Space::Listed {
            id: "community".into(),
            name: "Community garden".into(),
        },
        "",
    );
    form(s, flow);
}

/// meadow's form, once a workspace to make was named for it.
fn hire_moved_new(s: &mut App) {
    let mut flow = unplaced(s, "meadow");
    flow.enter_hire_into(
        Space::New {
            name: "Garden".into(),
        },
        "Garden",
    );
    form(s, flow);
}
