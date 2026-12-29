//! Pictures of two busy updates: a persona that brings many skills and
//! automations, some of which start on several long-named events, and a
//! Google plugin that moves to another address, changes its actions and asks
//! which of forty Fonsos may use it, three of whom already may. The names are
//! invented; each review is set into a recorded one, read through the live
//! decoder and checked by core's rules. Nothing is sent.

use alfonso_core::panes::catalog::review::Operation;
use alfonso_core::wire::cloud_catalog::browse;
use serde_json::{Value, json};

use super::{IN_USE, Then, open_change, permissions, reply};
use crate::state::App;

const SHARED: &str =
    include_str!("../../../../fixtures/catalog-review-v2/plugin-picks-packages.json");

/// The persona the first picture updates.
pub(crate) const PERSONA: &str = "@cortexkit/persona-software-head";
/// A skill it brings, which the Catalog's list has a title for.
pub(crate) const TITLED_SKILL: &str = "@cortexkit/skill-work-tool";
pub(crate) const SKILL_TITLE: &str = "Work tool";
/// A skill it brings that the Catalog's list has no title for.
pub(crate) const UNTITLED_SKILL: &str = "@cortexkit/skill-handover-notes";
/// The automation whose start takes several lines to say.
pub(crate) const LONG_FLOW: &str = "GitHub CI failure";
pub(crate) const LONG_RUNS: &str = "When Service Connections sends github ci job failed, or When \
                                    Service Connections sends github ci run completed";

/// The Fonsos the plugin's update is offered for, and how many may use the
/// plugin already.
pub(crate) const OFFERED: usize = 40;
pub(crate) const TICKED: [usize; 3] = [3, 5, 8];

fn publisher() -> Value {
    json!({"fingerprint": "13".repeat(32), "first_party": true, "scope": "@cortexkit"})
}

/// One automation of the persona: its package, title, start and purpose, and
/// whether the update brings it for the first time.
struct Flow {
    package: &'static str,
    title: &'static str,
    runs: &'static str,
    purpose: &'static str,
    new: bool,
}

const FLOWS: [Flow; 4] = [
    Flow {
        package: "@cortexkit/flow-github-ci-failure",
        title: LONG_FLOW,
        runs: LONG_RUNS,
        purpose: "Tells the Fonso when a check on GitHub fails, with the lines that say why.",
        new: false,
    },
    Flow {
        package: "@cortexkit/flow-board-tidy",
        title: "Board tidy",
        runs: "Every weekday at 9 a.m.",
        purpose: "Finds work that stands still and waits that are already over.",
        new: false,
    },
    Flow {
        package: "@cortexkit/flow-review-requests",
        title: "Review requests",
        runs: "When Service Connections sends github pull request review requested, or When \
               Service Connections sends github pull request ready for review, or Every weekday \
               at 8:30 a.m.",
        purpose: "Lists the changes that wait for a review.",
        new: true,
    },
    Flow {
        package: "@cortexkit/flow-release-notes",
        title: "Release notes",
        runs: "When you ask for it",
        purpose: "Writes the notes of a release from what was merged.",
        new: true,
    },
];

/// The skills: package, whether it is installed, updated or new, and the
/// title the Catalog's list gives it.
const SKILLS: [(&str, &str, Option<&str>); 6] = [
    (
        "@cortexkit/skill-board-usage",
        "present",
        Some("Board usage"),
    ),
    (
        "@cortexkit/skill-code-review",
        "updated",
        Some("Code review"),
    ),
    (UNTITLED_SKILL, "added", None),
    (
        "@cortexkit/skill-release-notes",
        "added",
        Some("Release notes"),
    ),
    (
        "@cortexkit/skill-software-head",
        "updated",
        Some("Leading a software project"),
    ),
    (TITLED_SKILL, "updated", Some(SKILL_TITLE)),
];

fn line(kind: &str, package: &str, status: &str) -> Value {
    let mut line = json!({
        "kind": kind,
        "name": package,
        "parents": if kind == "persona" { json!([]) } else { json!([PERSONA]) },
        "publisher": publisher(),
        "status": status,
        "summary": "",
        "version": "1.1.0",
    });
    if status == "updated" {
        line["from_version"] = json!("1.0.0");
    }
    line
}

fn flow_fact(at: usize, flow: &Flow) -> (Value, Value) {
    let source_ref = format!("<source-{}>", at + 1);
    let sha256 = format!("{at:x}").repeat(64);
    let mut fact = json!({
        "package": flow.package,
        "version": "1.1.0",
        "status": "added",
        "flow": {
            "title": flow.title,
            "purpose": flow.purpose,
            "runs": flow.runs,
            "explanation": flow.purpose,
            "can_read": ["Project board", "Pull requests and checks on GitHub"],
            "can_change": ["Messages to the Fonso that uses it"],
            "extra": [],
            "warnings": [],
            "source": {
                "bytes": 75, "language": "javascript", "sha256": sha256, "source_ref": source_ref,
            },
        },
    });
    if !flow.new {
        fact["flow"]["update"] = json!({
            "access": {"clears_values": false, "growth": [], "wider": false},
            "changes": null, "from_version": 1, "rows": [],
        });
    }
    let source = json!({
        "bytes": 75, "language": "javascript", "package": flow.package, "sha256": sha256,
        "source_ref": source_ref, "version": "1.1.0",
    });
    (fact, source)
}

/// The persona's update, over the scene's window.
pub(crate) fn persona(s: &mut App) {
    persona_with(s, |_| {});
}

pub(crate) fn update_tab(s: &mut App, details: bool) {
    update_notes(s, details, false);
}

pub(crate) fn update_notes(s: &mut App, details: bool, notes: bool) {
    const ID: &str = "@cortexkit/persona-swe-head";
    let mut review: Value = serde_json::from_slice(include_bytes!(
        "../../../../fixtures/persona-update-more-access-1225/review.json"
    ))
    .unwrap();
    let r = &mut review["result"];
    r["subject"]["version"] = json!("1.2.6");
    r["change"]["update"]["version"] = json!("1.2.6");
    for package in r["packages"].as_array_mut().unwrap() {
        if package["name"] == ID {
            package["version"] = json!("1.2.6");
            package["from_version"] = json!("1.2.5");
            if notes {
                package["changelog"] = json!({"source":"publisher","entries":[{"version":"1.2.6","changes":[
                    "Your project stays on the branch you were using when a Fonso starts work.",
                    "If the Fonso works on another branch, it names that branch in its reply."
                ]}],"earlier_missing":false});
            }
        } else {
            package["status"] = json!("present");
            package.as_object_mut().unwrap().remove("from_version");
        }
    }
    for fact in r["sections"][0]["facts"].as_array_mut().unwrap() {
        fact["status"] = json!("present");
        fact["flow"].as_object_mut().unwrap().remove("update");
    }
    r["sections"][1]["packages"] = json!([{"package":ID,"version":"1.2.6"}]);
    r["sections"][1]["text"] = json!("Software Head 1.2.6");
    r["update"] = json!({"package":ID,"rows":[{"package":ID,"from":{"archive_sha256":"88".repeat(32),"version":"1.2.5"},"to":{"archive_sha256":"99".repeat(32),"version":"1.2.6"}}],"truncated":false,"used_by":[],"used_by_total":0});
    if notes {
        let users:Vec<_>=s.model.agents.iter().take(4).map(|a|json!({"detach":"auto", "owner":"prefrontal", "package":ID,"user":{"id":a.id,"kind":"agent"}})).collect();
        r["update"]["used_by"] = json!(users);
        r["update"]["used_by_total"] = json!(4);
    }
    open_change(
        s,
        None,
        (Operation::Update, ID.into(), "1.2.6".into()),
        serde_json::to_vec(&review).unwrap(),
        Then::Read,
    );
    list(
        s,
        "persona",
        [("@cortexkit/persona-base", "Fonso base")].into_iter(),
    );
    list(
        s,
        "skill",
        [
            ("@cortexkit/skill-athena-consults", "Athena consults"),
            ("@cortexkit/skill-spec-campaigns", "Spec campaigns"),
            (TITLED_SKILL, SKILL_TITLE),
        ]
        .into_iter(),
    );
    if details
        && let Some(super::Dialog::CatalogReview(opened)) = s.windows.scene_mut().dialog.as_mut()
    {
        opened.details_tab = Some(opened.dialog.reviewed().unwrap().review().review_id.clone());
    }
}

/// The same, with its review changed by `edit` first.
pub(crate) fn persona_with(s: &mut App, edit: impl FnOnce(&mut Value)) {
    let mut review: Value =
        serde_json::from_slice(&reply(IN_USE, "app-prepare-two-users")).expect("a review");
    let result = &mut review["result"];
    let mut packages = vec![line("persona", PERSONA, "updated")];
    packages.extend(
        SKILLS
            .iter()
            .map(|(package, status, _)| line("skill", package, status)),
    );
    packages.extend(FLOWS.iter().map(|flow| {
        line(
            "flow",
            flow.package,
            if flow.new { "added" } else { "updated" },
        )
    }));
    let archives: Vec<Value> = packages
        .iter()
        .filter(|line| line["status"] == "updated")
        .enumerate()
        .map(|(at, line)| {
            json!({
                "package": line["name"],
                "from": {"version": "1.0.0", "archive_sha256": format!("{at:02x}").repeat(32)},
                "to": {"version": "1.1.0", "archive_sha256": format!("{:02x}", at + 32).repeat(32)},
            })
        })
        .collect();
    let (facts, sources): (Vec<Value>, Vec<Value>) = FLOWS
        .iter()
        .enumerate()
        .map(|(at, flow)| flow_fact(at, flow))
        .unzip();
    let covered: Vec<Value> = packages
        .iter()
        .filter(|line| line["kind"] != "flow")
        .map(|line| json!({"package": line["name"], "version": line["version"]}))
        .collect();
    result["change"] = json!({"update": {"name": PERSONA, "version": "1.1.0"}});
    result["subject"] = json!({
        "kind": "persona", "name": PERSONA, "version": "1.1.0", "title": "Software Head",
        "summary": "Leads a software project: plans what comes next and checks the work.",
    });
    result["packages"] = json!(packages);
    result["sections"] = json!([
        {"label": "Automations", "module_id": "basal", "facts": facts},
        {
            "label": "Personas, Skills (Agent Coordination)", "module_id": "prefrontal",
            "packages": covered,
            "text": "Updates the persona Software Head and its skills for this computer’s Fonsos.",
        },
    ]);
    result["sources"] = json!(sources);
    let agents: Vec<Value> = s
        .model
        .agents
        .iter()
        .take(2)
        .map(|agent| {
            json!({
                "detach": "auto", "owner": "prefrontal", "package": PERSONA,
                "user": {"id": agent.id, "kind": "agent"},
            })
        })
        .collect();
    result["update"] = json!({
        "package": PERSONA, "rows": archives, "truncated": false,
        "used_by_total": agents.len(), "used_by": agents,
    });
    edit(&mut review);
    let bytes = serde_json::to_vec(&review).expect("a review");
    open_change(
        s,
        None,
        (Operation::Update, PERSONA.into(), "1.1.0".into()),
        bytes,
        Then::Read,
    );
    let titled = SKILLS
        .iter()
        .filter_map(|(package, _, title)| Some((*package, (*title)?)));
    list(s, "skill", titled);
}

/// Adds packages to the Catalog's list the window holds, each with its title.
fn list<'a>(s: &mut App, kind: &str, titled: impl Iterator<Item = (&'a str, &'a str)>) {
    let rows: Vec<Value> = titled
        .map(|(package, title)| {
            json!({
                "name": package, "title": title, "kind": kind, "latest_version": "1.1.0",
                "summary": title, "first_party": true, "published_at": "2026-12-20T09:00:00Z",
            })
        })
        .collect();
    let body = json!({"schema": "ck-catalog-browse/v1", "packages": rows});
    let page = browse::decode(body.to_string().as_bytes()).expect("the scene's packages");
    s.data
        .cloud_catalog
        .packages
        .get_or_insert_default()
        .extend(page.packages);
}

/// [`OFFERED`] Fonsos to tick: the sample fleet's, then invented ones, by
/// name, as Service Connections lists them.
pub(crate) fn offered(s: &App) -> Vec<Value> {
    let mut options: Vec<(String, String)> = Vec::new();
    for agent in &s.model.agents {
        if options.len() < OFFERED && !options.iter().any(|(_, name)| *name == agent.name) {
            options.push((agent.id.clone(), agent.name.clone()));
        }
    }
    for at in options.len()..OFFERED {
        options.push((
            format!("agent_{:016}", at + 1000),
            format!("Sample {:02}", at + 1),
        ));
    }
    options.sort_by_key(|(_, name)| name.to_lowercase());
    options
        .into_iter()
        .map(|(id, label)| json!({"id": id, "label": label}))
        .collect()
}

/// The plugin's update: another address, a new, a changed and a removed
/// action, more permissions in the Google account, and the list of Fonsos.
pub(crate) fn plugin(s: &mut App) {
    let options = offered(s);
    let ticked: Vec<Value> = TICKED.iter().map(|at| options[*at]["id"].clone()).collect();
    let calendars = json!({
        "label": "See your list of calendars",
        "scope": "https://www.googleapis.com/auth/calendar.calendarlist.readonly",
    });
    let events = json!({
        "label": "See, change and delete events on all your calendars",
        "scope": "https://www.googleapis.com/auth/calendar.events",
    });
    let unnamed = json!({
        "label": null, "scope": "https://www.googleapis.com/auth/calendar.freebusy",
    });
    let action = |title: Option<&str>, risk: &str, ask_first: bool| {
        let mut action = json!({"ask_first": ask_first, "risk": risk, "targets": []});
        if let Some(title) = title {
            action["title"] = json!(title);
        }
        action
    };
    let fact = json!({
        "choices": [],
        "connector": {
            "name": "Google Calendar", "tools": "reviewed", "reads": 4, "writes": 3,
            "url": "https://calendar.example.com/v2/mcp",
            "scopes": [calendars, events, unnamed],
        },
        "needs": [{"provider": "google-workspace"}],
        "package": "@cortexkit/plugin-google-calendar",
        "version": "1.1.0",
        "warnings": [],
        "update": {
            "from_version": "1.0.0", "keeps_access": false,
            "added_scopes": [events, unnamed], "removed_scopes": [],
            "rows": [
                {
                    "label": "url", "change": "changed",
                    "before": "https://calendar.example.com/mcp",
                    "after": "https://calendar.example.com/v2/mcp",
                },
                {
                    "label": "delete_event", "change": "added",
                    "after": action(Some("Delete calendar event"), "destructive", true),
                },
                {
                    "label": "update_event", "change": "changed",
                    "before": action(Some("Change calendar event"), "write", false),
                    "after": action(Some("Change calendar event"), "write", true),
                },
                {
                    "label": "list_colors", "change": "removed",
                    "before": action(None, "read", false),
                },
            ],
        },
    });
    let (change, bytes) = permissions::review(fact);
    let mut review: Value = serde_json::from_slice(&bytes).expect("a review");
    let result = &mut review["result"];
    let package = change.1.clone();
    result["subject"]["title"] = json!("Google Calendar");
    result["subject"]["summary"] = json!("Find, add and change events in Google Calendar.");
    result["packages"][0]["summary"] = json!("Find, add and change events in Google Calendar.");
    result["picks"] = json!({"sections": [{
        "key": "alfonsos", "kind": "alfonso", "min": 0, "max": options.len(),
        "label": "Which Fonsos may use Google Calendar after this update? Access ends for \
                  anyone not picked.",
        "package": package, "version": "1.1.0", "preselected": ticked, "options": options,
    }]});
    let used: Vec<Value> = ticked
        .iter()
        .map(|id| {
            json!({
                "detach": "auto", "owner": "plexus", "package": package,
                "user": {"id": id, "kind": "agent"},
            })
        })
        .collect();
    result["update"]["used_by_total"] = json!(used.len());
    result["update"]["used_by"] = json!(used);
    let bytes = serde_json::to_vec(&review).expect("a review");
    open_change(s, None, change, bytes, Then::Read);
    crate::panes::sign_ins::connect_samples::workspace_row(s, false);
}

/// A skill that needs three plugins, with one list of Fonsos for all of
/// them: the recorded review, offering [`OFFERED`] Fonsos.
pub(crate) fn shared_list(s: &mut App) {
    let options = offered(s);
    let mut review: Value =
        serde_json::from_slice(&reply(SHARED, "phone-three-new-prepare")).expect("a review");
    let list = &mut review["result"]["picks"]["sections"][0];
    list["max"] = json!(options.len());
    list["options"] = json!(options);
    let bytes = serde_json::to_vec(&review).expect("a review");
    super::open_reply(
        s,
        None,
        SHARED,
        "phone-three-new-prepare",
        bytes,
        Then::Read,
    );
}
