use alfonso_core::wire::{
    decode,
    projects::{self as wire_projects, ApprovalState, Failure, Listing, Pack, PackRead, PackState},
};
use cortexkit_agent_identity::{AgentFleetIdentityReply, Presence};
use serde_json::{Value, json};

use super::*;

pub(super) const CK: &str = "ck";
pub(super) const MC: &str = "mc";
pub(super) const NOTES: &str = "notes";
const BASE: &str = "~/Work/Projects";

pub(crate) const GITHUB_CONNECTION_SCENES: &[crate::Scene] = &[
    ("projects-github-connect", |s| {
        github_connection(s, Connection::NotConnected, Reason::NoSignIn)
    }),
    ("projects-github-choose", |s| {
        github_connection(
            s,
            Connection::Connected {
                repositories: 12,
                by_other: false,
            },
            Reason::NotReadable,
        )
    }),
    ("projects-github-watch", |s| {
        github(
            s,
            Connection::Connected {
                repositories: 12,
                by_other: false,
            },
            Coverage::Covered.into(),
        )
    }),
    ("projects-github-several", |s| {
        let both = vec!["bakery-orders".into(), "shop-signs".into()];
        github_connection(
            s,
            Connection::Connected {
                repositories: 12,
                by_other: false,
            },
            Reason::SeveralProjects(both),
        )
    }),
    ("projects-github-shared", |s| {
        covered(s, &["bakery-orders", "shop-signs"], None)
    }),
    ("projects-github-renamed", |s| {
        covered(s, &[], Some("ada-example/bread-orders"))
    }),
    // Everything at once, with names as long as GitHub takes them.
    ("projects-github-renamed-long", |s| {
        let now = format!(
            "{}/{}",
            "a-bakery-with-a-long-name-on-github-2026",
            "orders-for-bread-and-cakes-".repeat(3)
        );
        let all = ["bakery-orders", "shop-signs", "trail-maps", "home-energy"];
        covered(s, &all, Some(&now))
    }),
];

use alfonso_core::sign_ins::connect_github::State as Connection;
use alfonso_core::wire::connections::coverage::{Coverage, Known, Reason};

fn github_connection(s: &mut App, state: Connection, reason: Reason) {
    github(s, state, Coverage::NotCovered(reason).into());
}

/// The page of a project whose repository the connection brings: the Fonsos of
/// `projects` hear about it, and it's called `now` on GitHub.
fn covered(s: &mut App, projects: &[&str], now: Option<&str>) {
    let connected = Connection::Connected {
        repositories: 12,
        by_other: false,
    };
    let known = Known {
        coverage: Coverage::Covered,
        projects: projects.iter().map(|&id| id.into()).collect(),
        current_name: now.map(str::to_owned),
    };
    github(s, connected, known);
}

fn github(s: &mut App, state: Connection, known: Known) {
    s.windows.scene_mut().gate.look_only();
    scene(s, "cards");
    let held = &mut s.data.github_connection;
    held.state = state;
    held.coverage
        .insert("ada-example/bakery-orders".into(), known);
}

pub(crate) fn scene(s: &mut App, scene: &str) {
    s.show_view_keyed(rules::TITLE);
    if let Some(query) = scene.strip_prefix("cards") {
        return cards(s, query.strip_prefix('-').filter(|query| !query.is_empty()));
    }
    let long = scene == "long" || scene.starts_with("pack-long") || scene.ends_with("-long");
    // "many" gives the workspace as many projects as a real one has, so a
    // picture shows how its list runs on past the first screen.
    let extra = if scene == "many" { 30 } else { 0 };
    let mut listing = listing(long, scene == "refused", extra);
    if matches!(scene, "missing-folder" | "missing-list" | "replaced-folder") {
        let projects = listing.projects.as_mut().expect("sample projects");
        projects.retain(|project| matches!(project.id(), Some(MC | NOTES)));
        let notes = projects
            .iter_mut()
            .find(|row| row.id() == Some(NOTES))
            .expect("sample Field Notes");
        notes.workspace_id = Some(CK.into());
        let record = &mut notes.root_records.as_mut().expect("sample roots")[0];
        record.identity = Some(if scene == "replaced-folder" {
            record.registration_epoch = Some("sample-epoch".into());
            wire_projects::RootIdentity::Replaced
        } else {
            wire_projects::RootIdentity::Unverifiable
        });
    }
    let fleet = identities(s, long);
    repositories(s, &fleet, &listing);
    report_to_heads(s, &fleet);
    s.data.fleet.replace(fleet);
    for (id, domain, name, state) in [
        (
            MC,
            Some("@cortexkit/domain-software"),
            Some("@cortexkit/memory-swe"),
            PackState::Set,
        ),
        (NOTES, None, None, PackState::Unset),
    ] {
        let facts = &mut s.data.projects.facts;
        facts.domains.insert(
            id.into(),
            domain.map(|domain| {
                if long {
                    long_text(domain)
                } else {
                    domain.into()
                }
            }),
        );
        facts.packs.insert(
            id.into(),
            PackRead {
                project_id: id.into(),
                state,
                local: name.map(|_| true),
                status: None,
                pack: name.map(|name| Pack {
                    name: if long { long_text(name) } else { name.into() },
                    version: "1.1.0".into(),
                }),
            },
        );
    }
    // field-notes has no domain, so it uses the pack bundled for projects
    // with none, as the preview of a clear names it.
    s.data.projects.facts.defaults.insert(
        NOTES.into(),
        serde_json::from_value(json!({"state":"chosen","name":"@cortexkit/memory-swe","version":"1.0.0","selected_by":"bundled_default"}))
            .expect("storyboard default"),
    );
    s.data.projects.registry = Some(listing.clone());
    // The scene's form is the Projects pane's, in the scene's one window.
    let window = s.windows.first_id();
    let pane = s
        .shown_panes(window)
        .into_iter()
        .find(|(_, component)| *component == crate::views::Component::Projects)
        .map_or(0, |(pane, _)| pane);
    let own = &mut *s.windows.scene_mut().panes.projects;
    own.cursor = match scene {
        "workspace" | "many" | "adding" | "folder-menu" => Some(Pick::Workspace(CK.into())),
        "none" => Some(Pick::Unplaced),
        "unapproved" | "refused" | "missing-folder" | "replaced-folder" => {
            Some(Pick::Project(NOTES.into()))
        }
        "adding-workspace" | "narrow" | "missing-list" => None,
        _ => Some(Pick::Project(MC.into())),
    };
    own.opened = own.cursor.is_some();
    let state = &mut *s.panes.projects;
    match scene {
        "search" => {
            state.query = TextEdit::new("or");
            state.scene_focus = Some(SEARCH);
        }
        "renaming" | "renaming-long" => {
            let name = listing.project(MC).map(|row| row.name.clone());
            state.scene_focus = Some(super::changes::RENAME_FIELD);
            state.renaming = Some(Renaming {
                window,
                pane,
                project: MC.into(),
                name: TextEdit::new(name.unwrap_or_default()),
            });
        }
        "move-refused" => {
            // phrasebook's head can't go along to Web and docs, which
            // already has an Alfonso of that name.
            let head = s
                .data
                .fleet
                .agents
                .values()
                .find(|agent| agent.display_name == "Mae")
                .map(|agent| agent.agent_id.clone());
            let failure = Failure::NameConflict(wire_projects::NameClash {
                agent_id: head,
                holder_agent_id: None,
                workspace_id: Some("site".into()),
            });
            let words = super::changes::move_refused(s, &failure);
            s.panes.projects.feedback.insert(
                Target::Move(MC.into()),
                Feedback {
                    detail_agent: None,
                    words,
                    retry: None,
                    cannot_ask_first: None,
                },
            );
        }
        "supervisor-refused" => {
            let id = |name| {
                s.data
                    .fleet
                    .agents
                    .values()
                    .find(|row| row.display_name == name)
                    .expect("the sample fleet includes the head")
                    .agent_id
                    .clone()
            };
            let (head, lead) = (id("Mae"), id("Alma"));
            if let Some(agent) = s.model.agents.iter_mut().find(|agent| agent.id == head) {
                agent.project_supervisor = Some(lead);
            }
            let failure = Failure::SupervisorLinks(vec![head]);
            let words = super::changes::move_refused(s, &failure);
            let detail_agent = super::changes::first_move_head(s, &failure);
            s.panes.projects.feedback.insert(
                Target::Move(MC.into()),
                Feedback {
                    words,
                    detail_agent,
                    retry: None,
                    cannot_ask_first: None,
                },
            );
        }
        "adding" | "adding-workspace" => {
            let adding_workspace = scene == "adding-workspace";
            state.scene_focus = Some(if adding_workspace {
                forms::WORKSPACE_NAME
            } else {
                forms::PROJECT_NAME
            });
            state.form = Some(Form {
                window,
                pane,
                number: 1,
                read: 1,
                kind: if adding_workspace {
                    FormKind::Workspace
                } else {
                    FormKind::Project {
                        workspace: CK.into(),
                        name: "Bakehouse".into(),
                    }
                },
                workspace_name: TextEdit::new("Garden"),
                workspace_folder: None,
                project_name: TextEdit::new(if adding_workspace {
                    "planner"
                } else {
                    "shop-devices"
                }),
                project_folder: Some(if adding_workspace {
                    "~/Work/garden/planner".into()
                } else {
                    format!("{BASE}/shop-devices")
                }),
                no_folder: false,
                partly_added: false,
                new_workspace: None,
                // The scene's folder holds a Git repository, so the form
                // starts the project as Software engineering.
                git: Some(true),
                project_kind: None,
                place: super::paired::Place::Here,
                suggested: None,
                plan: None,
                review: 1,
                reviewed: 0,
                chosen_on: None,
                new: Default::default(),
            });
            s.data.projects.form_list = Some((1, Some(listing)));
        }
        "refused" => {
            for (path, code) in [
                ("~/Work/side/field-notes", "operator_declined"),
                ("~/Work/side/field-journal", "operator_presence_unavailable"),
            ] {
                state.feedback.insert(
                    Target::Approval(path.into()),
                    Feedback {
                        detail_agent: None,
                        words: Failure::Refusal(code.into()).words().into(),
                        retry: None,
                        cannot_ask_first: None,
                    },
                );
            }
        }
        _ => {}
    }
    if let Some(pack) = scene.strip_prefix("pack-") {
        pack_scene(s, pack, long);
    }
    // A menu stands open over the page, as a press on its button opens it.
    let menu = match scene {
        "more" | "more-long" => super::changes::more_menu(s, pane, MC),
        "folder-menu" => Some(super::changes::folder_menu(s, pane, CK)),
        _ => None,
    };
    if let Some(menu) = menu {
        *s.windows.get_mut(window).menu = Some(menu);
    }
}

pub(crate) fn removal_stop(s: &mut App, kind: &str) {
    use alfonso_core::panes::projects::removal::editor::Stop;

    scene(s, "project");
    if kind == "blocked-archived"
        && let Some(agent) = s.model.agents.iter_mut().find(|agent| agent.name == "Clio")
    {
        agent.place = Some(alfonso_core::model::Place {
            agent_id: agent.id.clone(),
            status: "archived".into(),
            holder_name: None,
            holder_box: None,
            archive_id: Some("scene-archive-clio".into()),
            archived_on: None,
            archived_on_name: Some("This computer".into()),
            stale: false,
            moving: None,
        });
    }
    let Some(pane) = super::visible(s, s.windows.first_id()) else {
        return;
    };
    let Some(project) = s
        .data
        .projects
        .registry
        .as_ref()
        .and_then(|list| list.project(MC))
        .cloned()
    else {
        return;
    };
    let stop = match kind {
        "one" => Stop::Unanswered(vec!["vm-scratch".into()]),
        "two" => Stop::Unanswered(vec!["vm-scratch".into(), "Studio".into()]),
        "refused" => Stop::ServiceRefused(vec!["vm-scratch".into()]),
        "blocked" | "blocked-archived" => Stop::Blocked {
            name: Some("Clio".into()),
            id: s
                .model
                .agents
                .iter()
                .find(|agent| agent.name == "Clio")
                .map(|agent| agent.id.clone()),
        },
        _ => unreachable!("unknown removal scene"),
    };
    removal::stopped_scene(s, pane, &project, stop);
}

/// A memory pack scene, named by the state its picture shows.
pub(crate) fn pack(s: &mut App, state: &str) {
    scene(s, &format!("pack-{state}"));
}

/// The sample list of projects, for the Catalog place's project picker.
pub(crate) fn fill_list(s: &mut App) {
    s.data.projects.registry = Some(listing(false, false, 0));
}

/// Sample pictures of the memory pack: phrasebook has a pack of its own, or
/// uses its domain's default, and the question before a change is open with the
/// answer each picture shows. The answers have the served preview's shape.
fn pack_scene(s: &mut App, scene: &str, long: bool) {
    if scene == "picker" {
        return picker_scene(s);
    }
    if scene == "picker-default" {
        picker_scene(s);
        if let Some(picker) = s.panes.projects.pack_picker.as_mut() {
            picker.picked = None;
            picker.default_picked = true;
        }
        return;
    }
    if let Some(kind) = scene.strip_prefix("handover-") {
        return handover_scene(s, kind);
    }
    // "long" draws the open question, and "long-changed" the row after the
    // change with its "Back to" button, both with long names.
    let scene = match scene {
        "long" => "confirm",
        other => other.strip_prefix("long-").unwrap_or(other),
    };
    let text = |value: &str| if long { long_text(value) } else { value.into() };
    let house = Pack {
        name: text("@acme/memory-house"),
        version: "2.0.1".into(),
    };
    let default = json!({"state":"chosen","name":text("@cortexkit/memory-swe"),"version":"1.0.0","selected_by":"domain_default"});
    let on_default = matches!(scene, "changed" | "default");
    let facts = &mut s.data.projects.facts;
    facts.packs.insert(
        MC.into(),
        PackRead {
            project_id: MC.into(),
            state: if on_default {
                PackState::Unset
            } else {
                PackState::Set
            },
            pack: (!on_default).then(|| house.clone()),
            local: (!on_default).then_some(true),
            status: None,
        },
    );
    if on_default {
        facts.defaults.insert(
            MC.into(),
            serde_json::from_value(default.clone()).expect("storyboard default"),
        );
    }
    let state = &mut *s.panes.projects;
    if scene == "changed" {
        state.had_packs.insert(MC.into(), house.clone());
    }
    let counted = match scene {
        "confirm" => json!({"affected":214,"default":default}),
        "none-left" => json!({"affected":0,"default":default}),
        // Entorhinal leaves the fallback out whenever the count is missing.
        "no-count" => json!({"count_unavailable":{"reason":"clear_not_counted"}}),
        "no-default" => json!({"affected":214,"default":{"state":"unresolved"}}),
        _ => return,
    };
    let mut reply = json!({"project_id":MC,"current_pack":{"name":house.name,"version":house.version},"target_pack":null});
    for (key, value) in counted.as_object().expect("an object") {
        reply[key] = value.clone();
    }
    let preview = wire_projects::pack_change(
        &serde_json::to_vec(&json!({ "result": reply })).expect("storyboard preview"),
    )
    .expect("storyboard preview");
    // The scene's question is the Projects pane's, in the scene's one window.
    let window = s.windows.first_id();
    let pane = s
        .shown_panes(window)
        .into_iter()
        .find(|(_, component)| *component == crate::views::Component::Projects)
        .map_or(0, |(pane, _)| pane);
    s.panes.projects.pack_question = Some(PackQuestion {
        window,
        pane,
        number: 1,
        project: MC.into(),
        offer: Offer::Default,
        had: Some(house),
        domain: s.data.projects.facts.domains.get(MC).cloned(),
        picked: None,
        asked: true,
        answer: Some(Some(preview)),
    });
}

/// The memory pack picker as a pack handed over from the Catalog place
/// opens it under phrasebook's pack row: `kind` "same" keeps the
/// project's software kind, which the pack serves; "other" makes it a
/// research project, and "none" a project with no kind.
fn handover_scene(s: &mut App, kind: &str) {
    crate::panes::catalog::scenes::fill(s);
    selected_monorepo(s);
    let domain = match kind {
        "same" => Some("@cortexkit/domain-software"),
        "other" => Some("@cortexkit/domain-research"),
        _ => None,
    };
    s.data
        .projects
        .facts
        .domains
        .insert(MC.into(), domain.map(str::to_owned));
    super::packs::handed_scene(s, MC, "@sam-example/memory-monorepo");
}

/// The memory pack picker open under phrasebook's pack row, with the
/// catalog's samples, and a pack from outside CortexKit picked: the one
/// the fleet selected with a verified manifest for software projects.
fn picker_scene(s: &mut App) {
    crate::panes::catalog::scenes::fill(s);
    let monorepo = selected_monorepo(s);
    let window = s.windows.first_id();
    let pane = s
        .shown_panes(window)
        .into_iter()
        .find(|(_, component)| *component == crate::views::Component::Projects)
        .map_or(0, |(pane, _)| pane);
    s.panes.projects.pack_picker = Some(PackPicker {
        window,
        pane,
        project: MC.into(),
        domain: Some(rules::SOFTWARE.into()),
        picked: Some(monorepo),
        other_kind: None,
        default_picked: false,
    });
}

/// The new project's form, its folder holding no Git repository, and the
/// review under an existing project's Kind row before its kind changes,
/// with each answer its preview can give.
pub(crate) const KIND_SCENES: &[crate::Scene] = &[
    ("projects-adding-no-git", |s| {
        scene(s, "adding");
        if let Some(form) = s.panes.projects.form.as_mut() {
            form.git = Some(false);
        }
    }),
    ("projects-kind-checking", |s| kind_review(s, "checking")),
    ("projects-kind-keep", |s| kind_review(s, "keep")),
    ("projects-kind-use", |s| kind_review(s, "use")),
    ("projects-kind-no-default", |s| kind_review(s, "no-default")),
    ("projects-kind-unchecked", |s| kind_review(s, "unchecked")),
    ("projects-kind-unreadable", |s| kind_review(s, "unreadable")),
    ("projects-kind-long", |s| kind_review(s, "long")),
];

/// Sample pictures of the kind review. phrasebook pins a pack of its own, so a
/// new kind keeps it; field-notes has none, so it takes the new kind's default,
/// or finds none. "long" gives the kinds and the pack long names.
fn kind_review(s: &mut App, state: &str) {
    use alfonso_core::panes::projects::kind_review::Outcome;
    let long = state == "long";
    scene(s, if long { "kind-long" } else { "kind" });
    let research = "@cortexkit/domain-research";
    let (project, new, outcome) = match state {
        "checking" => (MC, Some(research.to_owned()), None),
        "keep" => (
            MC,
            Some(research.to_owned()),
            Some(Outcome::Keeps("@cortexkit/memory-swe".into())),
        ),
        "use" => (
            NOTES,
            Some(rules::SOFTWARE.to_owned()),
            Some(Outcome::Uses {
                name: "@cortexkit/memory-swe".into(),
                affected: Some(214),
            }),
        ),
        "no-default" => (
            NOTES,
            Some(research.to_owned()),
            Some(Outcome::NoSingleDefault),
        ),
        "unchecked" => (NOTES, Some(research.to_owned()), Some(Outcome::Unknown)),
        "unreadable" => (MC, None, Some(Outcome::Unreadable)),
        _ => (
            MC,
            Some(long_text(research)),
            Some(Outcome::Keeps(long_text("@cortexkit/memory-swe"))),
        ),
    };
    s.windows.scene_mut().panes.projects.cursor = Some(Pick::Project(project.into()));
    super::kind::scene(s, project, new.as_deref(), outcome);
}

/// Adds to the scene's record of what is installed the fleet's selection
/// of `@sam-example/memory-monorepo`, with the verified manifest of a project
/// pack for software projects, and gives back that pack. The catalog's
/// own sample record predates the fleet's selections.
fn selected_monorepo(s: &mut App) -> Pack {
    let row = json!({"kind":"memory-profile","name":"@sam-example/memory-monorepo","version":"0.3.0",
        "publisher":{"scope":"@sam-example"},"used_by":{"agents":[],"projects":[],"computer":[]},
        "pinned":true,"here":"active","memory_profile":{"role":"project",
        "serves":[rules::SOFTWARE],"default_for":[],
        "summary":"For big repositories: each package has its own memories, so facts about one don’t bury another’s."}});
    let reply = json!({"result": {"packages": [row]}});
    let mut added = alfonso_core::wire::projects::kinds::installed_reply(
        &serde_json::to_vec(&reply).expect("the scene's row"),
    )
    .expect("the scene's row");
    if let Some(alfonso_core::wire::projects::kinds::Answer::Read(list)) =
        s.data.cloud_catalog.installed.as_mut()
    {
        list.append(&mut added);
    }
    Pack {
        name: "@sam-example/memory-monorepo".into(),
        version: "0.3.0".into(),
    }
}

/// Gives the sample's Alfonsos what Prefrontal's fleet rows say about their
/// projects: each is on GitHub under ada-example, by the project's name.
fn repositories(
    s: &mut App,
    fleet: &[cortexkit_agent_identity::FleetAgentIdentity],
    listing: &Listing,
) {
    for identity in fleet {
        let Presence::Present(project) = &identity.project else {
            continue;
        };
        let Some(name) = listing.project(&project.id).map(|row| row.name.clone()) else {
            continue;
        };
        if let Some(agent) = s
            .model
            .agents
            .iter_mut()
            .find(|agent| agent.id == identity.agent_id)
        {
            agent.reference_project = Some(alfonso_core::references::Project {
                id: project.id.clone(),
                name: Some(name.clone()),
                repository: Some(alfonso_core::references::Repository {
                    host: "github.com".into(),
                    owner: if name.starts_with("phrasebook") {
                        "robin-example"
                    } else {
                        "ada-example"
                    }
                    .into(),
                    name,
                }),
            });
        }
    }
}

/// One workspace's projects as cards, each led by the creature of its Alfonso,
/// with bakery-orders picked and in full beside them. A card names its
/// repository where the fleet row of its Alfonso gives one (trail-photos' gives
/// none, so it names its folder), shop-signs has no Alfonso, phrasebook has a
/// hire besides its head, and field-notes waits for a folder's approval. With a
/// `query`, the search holds it and the workspaces it finds nothing in fold
/// away.
fn cards(s: &mut App, query: Option<&str>) {
    const WORK: &str = "~/Work/Projects";
    let root = |path: &str, approved: bool| json!({"root": path, "approval": {"state": if approved { "approved" } else { "unapproved" }}});
    let project = |id: &str, workspace: Option<&str>, roots: Vec<Value>| {
        json!({"projectId": id, "name": id, "workspaceId": workspace,
            "roots": roots.iter().map(|one| &one["root"]).collect::<Vec<_>>(), "rootRecords": roots})
    };
    let own = |id: &str| project(id, Some(CK), vec![root(&format!("{WORK}/{id}"), true)]);
    let listing: Listing = serde_json::from_value(json!({
        "workspaces": [
            {"workspaceId": CK, "name": "bakehouse", "root": WORK, "approval": {"state": "approved"}},
            {"workspaceId": "site", "name": "Web and docs", "root": null},
            {"workspaceId": "side", "name": "Side projects", "root": "~/Work/side"},
        ],
        "projects": [
            own("word-search"),
            project("bakery-orders", Some(CK), vec![
                root(&format!("{WORK}/bakery-orders"), true),
                root(&format!("{WORK}/slip-printer"), true),
            ]),
            own("trail-app"),
            own("trail-maps"),
            own("trail-photos"),
            own("home-energy"),
            own("shop-signs"),
            project("phrasebook", Some(CK), vec![
                root(&format!("{WORK}/phrasebook"), true),
                root(&format!("{WORK}/phrasebook-docs"), true),
            ]),
            own("bakery-kitchen"),
            project("ada.example", Some("site"), vec![root("~/Work/site/ada.example", true)]),
            project("docs", Some("site"), vec![root("~/Work/site/docs", true)]),
            project("field-notes", Some("side"), vec![root("~/Work/side/field-notes", false)]),
            project("scratch-notes", None, vec![root("~/Work/scratch-notes", true)]),
        ],
    }))
    .expect("storyboard registry");
    let roster = [
        ("Alma", "workspace_head", None),
        ("Abel", "head", Some("word-search")),
        ("Clio", "head", Some("bakery-orders")),
        ("Colin", "head", Some("trail-app")),
        ("Conrad", "head", Some("trail-maps")),
        ("Theodore", "head", Some("trail-photos")),
        ("Celia", "head", Some("home-energy")),
        ("Mae", "head", Some("phrasebook")),
        ("Milo", "hiree", Some("phrasebook")),
        ("Stella", "head", Some("bakery-kitchen")),
    ];
    let rows: Vec<_> = roster
        .iter()
        .enumerate()
        .map(|(index, (name, role, project))| {
            let id = s
                .model
                .agents
                .iter()
                .find(|agent| agent.name == *name)
                .map_or_else(|| format!("agent_{index:016x}"), |agent| agent.id.clone());
            let mut row = json!({"agentId": id, "displayName": name, "tag": "", "labels": [],
                "role": role, "workspace": {"id": CK, "name": "bakehouse"}});
            if let Some(project) = project {
                row["project"] = json!({"id": project, "name": project, "canonicalRoot": WORK});
            }
            row
        })
        .collect();
    let reply: AgentFleetIdentityReply = decode(
        &serde_json::to_vec(&json!({"result": {"agents": rows, "generation": 1,
            "incarnation": "fixture", "logPosition": 0, "token": "fixture:1", "unchanged": false}}))
        .expect("storyboard identity"),
    )
    .expect("storyboard identity");
    let Presence::Present(fleet) = reply.agents else {
        unreachable!("storyboard fleet is complete")
    };
    repositories(s, &fleet, &listing);
    // trail-photos' fleet row names no repository, so its card names its folder.
    if let Some(agent) = s
        .model
        .agents
        .iter_mut()
        .find(|agent| agent.name == "Theodore")
    {
        agent.reference_project = None;
    }
    report_to_heads(s, &fleet);
    s.data.fleet.replace(fleet);
    let picked = "bakery-orders";
    let facts = &mut s.data.projects.facts;
    facts.domains.insert(picked.into(), None);
    facts.packs.insert(
        picked.into(),
        PackRead {
            project_id: picked.into(),
            state: PackState::Unset,
            local: None,
            status: None,
            pack: None,
        },
    );
    facts.defaults.insert(
        picked.into(),
        serde_json::from_value(json!({"state":"chosen","name":"@cortexkit/memory-swe","version":"1.1.0","selected_by":"bundled_default"}))
            .expect("storyboard default"),
    );
    s.data.projects.registry = Some(listing);
    let own = &mut *s.windows.scene_mut().panes.projects;
    own.cursor = Some(Pick::Project(picked.into()));
    own.opened = true;
    if let Some(query) = query {
        let state = &mut *s.panes.projects;
        state.query = TextEdit::new(query);
        state.scene_focus = Some(SEARCH);
    }
}

fn long_text(value: &str) -> String {
    format!("{value}{}", "-intercontinental-collaboration".repeat(7))
}

// The registry and identity shapes are the served replies. The sample pictures'
// names, folders, remotes and roster fill in the facts they show.
fn listing(long: bool, two_unapproved: bool, extra: usize) -> Listing {
    let text = |value: &str| if long { long_text(value) } else { value.into() };
    let project = |id: &str, name: &str, workspace: Option<&str>, roots: Vec<Value>| {
        json!({"projectId": id, "name":text(name), "workspaceId":workspace,
          "roots":roots.iter().map(|one| &one["root"]).collect::<Vec<_>>(), "rootRecords":roots})
    };
    let root = |path: &str, approved: bool, remote: Option<&str>| {
        let state = if approved {
            ApprovalState::Approved
        } else {
            ApprovalState::Unapproved
        };
        let state = if state == ApprovalState::Approved {
            "approved"
        } else {
            "unapproved"
        };
        json!({"root":text(path), "approval":{"state":state}, "remotes":remote.map(|remote| vec![json!({"url":text(remote)})]),
            "reason":(long && !approved).then(|| text("The system couldn’t find the folder at "))})
    };
    let mut notes = vec![root("~/Work/side/field-notes", false, None)];
    if two_unapproved {
        notes.push(root("~/Work/side/field-journal", false, None));
    }
    let mut projects = vec![
        project("desktop", "bakery-orders", Some(CK), vec![]),
        project("prefrontal", "trail-club", Some(CK), vec![]),
        project(
            MC,
            "phrasebook",
            Some(CK),
            vec![
                root(
                    &format!("{BASE}/phrasebook"),
                    true,
                    Some("github.com/ada-example/phrasebook"),
                ),
                root(
                    &format!("{BASE}/phrasebook-docs"),
                    !long,
                    Some("github.com/ada-example/phrasebook-docs"),
                ),
            ],
        ),
        project("subc", "bakery-kitchen", Some(CK), vec![]),
        project("avatar", "cake-photos", Some(CK), vec![]),
        project(
            "occi",
            "order-emails",
            Some(CK),
            vec![root(&format!("{BASE}/order-emails"), true, None)],
        ),
        project("web", "ada.example", Some("site"), vec![]),
        project("docs", "docs", Some("site"), vec![]),
        project(NOTES, "field-notes", Some("side"), notes),
        project("orw", "recipes", Some("side"), vec![]),
        project("scratch", "scratch-notes", None, vec![]),
        project("old", "old-prices", None, vec![]),
    ];
    projects.extend((1..=extra).map(|n| {
        project(
            &format!("extra-{n:02}"),
            &format!("tool-{n:02}"),
            Some(CK),
            vec![],
        )
    }));
    serde_json::from_value(json!({
        "workspaces":[
            {"workspaceId":CK,"name":text("Bakehouse"),"root":text(BASE),"approval":{"state":"approved"}},
            {"workspaceId":"site","name":text("Web and docs"),"root":null},
            {"workspaceId":"side","name":text("Side projects"),"root":null},
        ],
        "projects":projects,
    })).expect("storyboard registry")
}

/// Every hired Fonso reports to the head of its project.
fn report_to_heads(s: &mut App, fleet: &[cortexkit_agent_identity::FleetAgentIdentity]) {
    use cortexkit_agent_identity::FleetAgentRole::{Head, Hiree};
    let project = |row: &cortexkit_agent_identity::FleetAgentIdentity| match &row.project {
        Presence::Present(project) => Some(project.id.clone()),
        _ => None,
    };
    for hire in fleet.iter().filter(|row| row.role == Hiree) {
        let mut heads = fleet.iter().filter(|row| row.role == Head);
        let head = heads.find(|head| project(head) == project(hire));
        let mut agents = s.model.agents.iter_mut();
        if let Some(agent) = agents.find(|agent| agent.id == hire.agent_id) {
            agent.project_supervisor = head.map(|head| head.agent_id.clone());
        }
    }
}

fn identities(s: &App, long: bool) -> Vec<cortexkit_agent_identity::FleetAgentIdentity> {
    let agents: Vec<_> = [
        ("Alma", "Alma", "workspace_head", None),
        ("Clio", "Clio", "head", Some("desktop")),
        ("Almeda", "Almeda", "head", Some("prefrontal")),
        ("Alva", "DOCS", "hiree", Some("prefrontal")),
        ("Mae", "Mae", "head", Some(MC)),
        ("Maja", "Celia", "hiree", Some(MC)),
        ("Maeve", "Milo", "hiree", Some(MC)),
        ("Stella", "Stella", "head", Some("subc")),
        ("Ava", "Ava", "head", Some("avatar")),
        ("Olive", "Olive", "head", Some("occi")),
    ].into_iter().enumerate().map(|(index, (name, creature, role, project))| {
        let id = s.model.agents.iter().find(|agent| agent.name == creature)
            .map_or_else(|| format!("agent_{index:016x}"), |agent| agent.id.clone());
        let mut row = json!({"agentId":id,"displayName": if long { long_text(name) } else { name.into() }, "tag":"", "labels":[],"role":role,"workspace":{"id":CK,"name":"Bakehouse"}});
        if let Some(project) = project {
            row["project"] = json!({"id":project,"name":project,"canonicalRoot": BASE});
        }
        row
    }).collect();
    let reply: AgentFleetIdentityReply = decode(&serde_json::to_vec(&json!({"result":{"agents":agents,"generation":1,"incarnation":"fixture","logPosition":0,"token":"fixture:1","unchanged":false}})).unwrap()).expect("storyboard identity");
    let Presence::Present(agents) = reply.agents else {
        unreachable!("storyboard fleet is complete")
    };
    agents
}

/// The memory pack's change, step by step, registered in `scene_table.rs`.
pub(crate) const PACK_SCENES: &[crate::Scene] = &[
    ("projects-pack-set", |s| pack(s, "set")),
    ("projects-pack-confirm", |s| pack(s, "confirm")),
    ("projects-pack-none-left", |s| pack(s, "none-left")),
    ("projects-pack-no-count", |s| pack(s, "no-count")),
    ("projects-pack-no-default", |s| pack(s, "no-default")),
    ("projects-pack-changed", |s| pack(s, "changed")),
    ("projects-pack-default", |s| pack(s, "default")),
    ("projects-pack-long", |s| pack(s, "long")),
    ("projects-pack-long-changed", |s| pack(s, "long-changed")),
    ("projects-pack-picker", |s| pack(s, "picker")),
    ("projects-pack-picker-default", |s| {
        pack(s, "picker-default")
    }),
    // A memory pack handed over from the Catalog place: for a project of
    // its kind it is picked; for another kind, or none, the picker says so.
    ("projects-pack-handover-same", |s| pack(s, "handover-same")),
    ("projects-pack-handover-other", |s| {
        pack(s, "handover-other")
    }),
    ("projects-pack-handover-none", |s| pack(s, "handover-none")),
];
