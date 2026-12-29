//! Disconnected pictures of an installed package's parts on the Catalog
//! side: what uses it, its update and its removal. The scenes without the
//! `catalog-` prefix (`skill-used` , `persona-remove` , …) carry the names
//! of the reference pictures they are checked against, so a scene and its
//! picture can be found by one name.
//!
//! Every reply is one of Fonsos and Projects' pinned samples, read through
//! the live decoder. The samples name example packages, Alfonsos and
//! projects, so before decoding each reply's users are named as the scene's
//! own fleet and projects; nothing else in a reply changes. The catalog
//! list and the record of what is installed are the place's synthetic
//! story, and so is each update offered: the offer this computer's Fonsos
//! and Projects would make, read through its live decoder and projection
//! ([`offer`]).

use alfonso_core::panes::catalog::update::service::{DiscoveryStamp, Freshness, Projection};
use alfonso_core::panes::catalog::{Chip, Pick};
use alfonso_core::wire::Op;
use alfonso_core::wire::projects::catalog_remove::{self as removal, PlanAnswer};
use alfonso_core::wire::projects::catalog_uses as uses;
use alfonso_core::wire::projects::kinds::{self, Answer};
use alfonso_core::wire::projects::update_check;
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::Open;
use super::scenes::story;
use crate::state::App;

const USES: &str = include_str!("../../../fixtures/catalog-use-v1.1/served.json");
const FLEET_REMOVALS: &str = include_str!("../../../fixtures/catalog-remove-v1/fleet.json");
const PACK_REMOVALS: &str = include_str!("../../../fixtures/catalog-remove-v1/project-resets.json");

pub(crate) const SCENES: &[crate::Scene] = &[
    // A skill, flow or persona not installed: Install, and the line that
    // says where each is used from once installed.
    ("skill-new", |s| {
        story(s, Chip::All, Some(pick("@cortexkit/skill-flows")))
    }),
    ("skill-used", |s| {
        skill(s);
        used_by(s, "@cortexkit/skill-flows", &["Clio", "Alma"], "prefrontal");
    }),
    // An update this computer offers: "Review update…" on the side.
    ("skill-update", |s| {
        skill(s);
        used_by(s, "@cortexkit/skill-flows", &["Clio", "Alma"], "prefrontal");
    }),
    ("skill-remove", |s| {
        skill(s);
        plan(
            s,
            "@cortexkit/skill-flows",
            FLEET_REMOVALS,
            "preview_detach",
            &["Clio", "Alma"],
        );
    }),
    ("plugin-remove", |s| {
        const PLUGIN: &str = "@cortexkit/plugin-linear";
        super::connection_scenes::linear(s, "active", false);
        plan(
            s,
            PLUGIN,
            FLEET_REMOVALS,
            "preview_detach",
            &["Clio", "Alma"],
        );
    }),
    ("flow-new", |s| {
        story(s, Chip::All, Some(pick("@cortexkit/board-tidy")));
        installed(s, |rows| {
            rows.retain(|row| row["name"] != "@cortexkit/board-tidy")
        });
    }),
    ("persona-new", |s| {
        story(s, Chip::All, Some(pick("@cortexkit/persona-cto")))
    }),
    ("flow-used", |s| {
        story(s, Chip::All, Some(pick("@cortexkit/board-tidy")));
        installed(s, |rows| {
            set_version(rows, "@cortexkit/board-tidy", "1.1.0")
        });
        offer(s, "@cortexkit/board-tidy", "1.2.0");
        used_by(
            s,
            "@cortexkit/board-tidy",
            &["Clio", "Alma", "Mae"],
            "basal",
        );
    }),
    ("memory-remove", |s| {
        story(s, Chip::All, Some(pick("@sam-example/memory-monorepo")));
        crate::panes::projects::fill_list(s);
        installed(s, |rows| {
            add(
                rows,
                "@sam-example/memory-monorepo",
                "memory-profile",
                "0.3.0",
            )
        });
        pack_plan(s, "@sam-example/memory-monorepo", "preview_default_reset");
    }),
    // The packs it brought along go with it: three by name, one of them long,
    // and the button that names the rest.
    ("catalog-remove-along", |s| {
        const PACK: &str = "@sam-example/memory-monorepo";
        story(s, Chip::All, Some(pick(PACK)));
        crate::panes::projects::fill_list(s);
        installed(s, |rows| {
            // The story has the first of them already, without a title.
            rows.retain(|row| ALONG.iter().all(|(name, _)| row["name"] != *name));
            add(rows, PACK, "memory-profile", "0.3.0");
            for (name, title) in ALONG {
                add(rows, name, "memory-profile", "1.0.0");
                rows.last_mut().expect("the row just added")["title"] = title.into();
            }
        });
        let users = scene_users(s, None).into_iter().take(2).collect::<Vec<_>>();
        let result = reply(&record(PACK_REMOVALS, "preview_null_reset"), |body| {
            named_uses(&mut body["result"]["uses"], &users, "entorhinal", PACK);
            leaving(body, PACK);
            let leaving = body["result"]["leaving"].as_array_mut();
            leaving.expect("the plan's packages").extend(
                ALONG[1..]
                    .iter()
                    .map(|(name, _)| serde_json::json!({"name": name, "version": "1.0.0"})),
            );
        });
        open_plan(s, PACK, removal::preview_reply(result));
    }),
    ("persona-remove", |s| {
        story(s, Chip::All, Some(pick("@cortexkit/persona-cto")));
        installed(s, |rows| {
            add(rows, "@cortexkit/persona-cto", "persona", "1.0.0")
        });
        plan(
            s,
            "@cortexkit/persona-cto",
            FLEET_REMOVALS,
            "preview_detach",
            &["Alma", "Mae"],
        );
    }),
    // A kind of project's default pack can't be removed: only why.
    ("catalog-remove-blocked", |s| {
        story(s, Chip::All, Some(pick("@cortexkit/memory-swe")));
        crate::panes::projects::fill_list(s);
        pack_plan(s, "@cortexkit/memory-swe", "refusing_uses_only");
    }),
    // A plugin's update this computer offers: "Review update…" opens
    // the same review an install has.
    ("catalog-update-plugin", plugin),
    // Long names in every place a name goes: the package's, and the
    // Alfonsos' in what uses it and in the removal's words and button.
    ("catalog-used-long", |s| {
        skill(s);
        used_by(
            s,
            "@cortexkit/skill-flows",
            &["Clio", "Alma", "Mae"],
            "prefrontal",
        );
        long_names(s);
    }),
    ("catalog-remove-long", |s| {
        skill(s);
        plan(
            s,
            "@cortexkit/skill-flows",
            FLEET_REMOVALS,
            "preview_detach",
            &["Alma"],
        );
        long_names(s);
    }),
];

/// The picked package's name and the fleet's Alfonsos' names made long
/// enough to run past the side's width.
fn long_names(s: &mut App) {
    for agent in &mut s.model.agents {
        agent.name = format!("{}WithANameLongEnoughToRunPastTheSide", agent.name);
    }
    if let Some(package) = s
        .data
        .cloud_catalog
        .packages
        .iter_mut()
        .flatten()
        .find(|package| package.name == "@cortexkit/skill-flows")
    {
        package.name = "@cortexkit/skill-flows-with-a-name-long-enough-to-run-past-the-edge".into();
    }
    let long = "@cortexkit/skill-flows-with-a-name-long-enough-to-run-past-the-edge";
    s.windows.scene_mut().panes.catalog.pick = Some(pick(long));
    installed(s, |rows| {
        for row in rows
            .iter_mut()
            .filter(|row| row["name"] == "@cortexkit/skill-flows")
        {
            row["name"] = long.into();
        }
    });
    offer(s, long, "1.1.0");
    let held = &mut *s.data.cloud_catalog;
    if let Some(answer) = held.used_by.of("@cortexkit/skill-flows").cloned() {
        held.used_by.answered(long, answer);
    }
    if let Some(removing) = held
        .removals
        .of("@cortexkit/skill-flows")
        .and_then(|one| one.plan.clone())
    {
        held.removals.previewing(long);
        held.removals.planned(long, removing);
        s.windows.scene_mut().panes.catalog.open = Some(Open::Remove(long.into()));
    }
}

fn pick(name: &str) -> Pick {
    Pick::Package(name.into())
}

/// skill-flows picked, installed at 1.0.0, with 1.1.0 in the catalog and
/// offered by this computer.
fn skill(s: &mut App) {
    story(s, Chip::All, Some(pick("@cortexkit/skill-flows")));
    catalog_version(s, "@cortexkit/skill-flows", "1.1.0", "2026-12-06T09:00:00Z");
    installed(s, |rows| {
        add(rows, "@cortexkit/skill-flows", "skill", "1.0.0")
    });
    offer(s, "@cortexkit/skill-flows", "1.1.0");
}

/// plugin-notion picked, installed at 1.0.0, with 2.0.0 in the catalog and
/// offered by this computer, and the projects whose names its users take.
fn plugin(s: &mut App) {
    story(s, Chip::All, Some(pick("@cortexkit/plugin-notion")));
    crate::panes::projects::fill_list(s);
    catalog_version(
        s,
        "@cortexkit/plugin-notion",
        "2.0.0",
        "2026-12-06T09:00:00Z",
    );
    installed(s, |rows| {
        add(rows, "@cortexkit/plugin-notion", "plugin", "1.0.0")
    });
    offer(s, "@cortexkit/plugin-notion", "2.0.0");
}

pub(super) fn catalog_version(s: &mut App, name: &str, version: &str, published: &str) {
    if let Some(package) = s
        .data
        .cloud_catalog
        .packages
        .iter_mut()
        .flatten()
        .find(|package| package.name == name)
    {
        package.version = version.into();
        package.published_at = published.into();
    }
}

/// The record of what is installed, changed by `change` and read again
/// through the live decoder.
pub(crate) fn installed(s: &mut App, change: impl FnOnce(&mut Vec<Value>)) {
    let held = &mut *s.data.cloud_catalog;
    let Some(Answer::Read(list)) = &held.installed else {
        return;
    };
    // The scenes' lists hold only signed catalog packages.
    let mut rows: Vec<Value> = list
        .iter()
        .filter_map(|one| {
            let kinds::Origin::Catalog { publisher } = &one.origin else {
                return None;
            };
            Some(json!({
                "kind": one.kind, "name": one.name, "version": one.version,
                "publisher": {"scope": publisher.scope, "first_party": publisher.first_party()},
                "used_by": {"agents": one.used_by.agents, "projects": one.used_by.projects,
                    "computer": one.used_by.computer},
            }))
        })
        .collect();
    change(&mut rows);
    let reply = json!({"result": {"packages": rows}});
    let list = kinds::installed_reply(&serde_json::to_vec(&reply).expect("a sample record"))
        .expect("the sample record of what is installed");
    held.installed = Some(Answer::Read(list));
}

pub(super) fn add(rows: &mut Vec<Value>, name: &str, kind: &str, version: &str) {
    let scope = name.split('/').next().unwrap_or_default();
    rows.push(json!({
        "kind": kind, "name": name, "version": version,
        "publisher": {"scope": scope, "first_party": scope == "@cortexkit"},
        "used_by": {"agents": [], "projects": []},
    }));
}

/// This computer's Fonsos and Projects offering `version` of `name` , as
/// one current, complete check of what's installed projects it: the scene's
/// own row of `name` , pinned here, with the offer, read through the live
/// decoder. The scene names the version the service offers; nothing takes
/// it from the catalog list. Nothing is offered when the scene's record of
/// what is installed has no catalog row of `name` .
pub(crate) fn offer(s: &mut App, name: &str, version: &str) {
    let Some(Answer::Read(list)) = &s.data.cloud_catalog.installed else {
        return;
    };
    let Some((row, publisher)) = list.iter().find_map(|one| match &one.origin {
        kinds::Origin::Catalog { publisher } if one.name == name => Some((one, publisher)),
        _ => None,
    }) else {
        return;
    };
    let reply = json!({"result": {
        "packages": [{
            "kind": row.kind, "name": row.name, "version": row.version,
            "pinned": true, "selected": true, "here": "active",
            "publisher": {"scope": publisher.scope, "first_party": publisher.first_party()},
            "used_by": {"agents": [], "projects": []},
            "update": {"version": version},
        }],
        "updates": {"checked_at_ms": 1, "complete": true},
    }});
    let snapshot =
        update_check::installed_reply(&serde_json::to_vec(&reply).expect("a sample offer"))
            .expect("the sample offer reads");
    let stamp = DiscoveryStamp {
        generation: 1,
        target: "scene".into(),
        accepted_read: 1,
    };
    let offers = Projection::from_read(snapshot, stamp, Freshness::Current);
    crate::source::catalog_reads::stand_in_offers(s, |held| *held = Some(offers));
}

fn set_version(rows: &mut [Value], name: &str, version: &str) {
    for row in rows.iter_mut().filter(|row| row["name"] == name) {
        row["version"] = version.into();
    }
}

/// The sample record `case` of `file`.
fn record(file: &str, case: &str) -> Value {
    let records: Vec<Value> = serde_json::from_str(file).expect("the pinned samples read");
    records
        .into_iter()
        .find(|record| record["case"] == case)
        .unwrap_or_else(|| panic!("no sample {case}"))
}

/// A record's reply as the call returns it, its JSON changed by `change`.
fn reply(record: &Value, change: impl FnOnce(&mut Value)) -> Result<Vec<u8>, CallError> {
    if record["outcome"] == "error" {
        let mut error = match &record["error"] {
            Value::String(text) => serde_json::from_str(text).expect("the sample's refusal"),
            error => error.clone(),
        };
        change(&mut error);
        return Err(CallError::Module(
            serde_json::from_value(error).expect("the sample's refusal reads"),
        ));
    }
    let mut body: Value =
        serde_json::from_str(record["reply_bytes"].as_str().expect("the sample's reply"))
            .expect("the sample's reply reads");
    change(&mut body);
    Ok(serde_json::to_vec(&body).expect("a sample reply"))
}

/// The ids of the scene fleet's Alfonsos named `names`, in that order.
fn agents(s: &App, names: &[&str]) -> Vec<String> {
    names
        .iter()
        .filter_map(|name| {
            s.model
                .agents
                .iter()
                .find(|agent| agent.name == *name)
                .map(|agent| agent.id.clone())
        })
        .collect()
}

/// `rows`, uses in the samples' shape, made one per user in `users`, each
/// taking the first row's shape with its user, owner and package changed.
fn named_uses(rows: &mut Value, users: &[(String, &str)], owner: &str, package: &str) {
    let Some(template) = rows.as_array().and_then(|rows| rows.first()).cloned() else {
        return;
    };
    *rows = Value::Array(
        users
            .iter()
            .map(|(id, kind)| {
                let mut row = template.clone();
                row["user"] = json!({"kind": kind, "id": id});
                row["owner"] = owner.into();
                if row.get("package").is_some() {
                    row["package"] = package.into();
                }
                row
            })
            .collect(),
    );
}

/// What uses `package`: the sample's `used_by` reply, its users the fleet's
/// Alfonsos `names`, reported by `owner`.
pub(super) fn used_by(s: &mut App, package: &str, names: &[&str], owner: &str) {
    let users: Vec<(String, &str)> = agents(s, names)
        .into_iter()
        .map(|id| (id, "agent"))
        .collect();
    let result = reply(&record(USES, "read-from-peer"), |body| {
        body["result"]["package"] = package.into();
        named_uses(&mut body["result"]["users"], &users, owner, package);
    });
    let answer = kinds::answer(Op::CatalogUsedBy, result, uses::used_by_reply);
    s.data.cloud_catalog.used_by.answered(package, answer);
}

/// The removal of `package` open, its plan the sample `case` of `file`,
/// its uses the fleet's Alfonsos `names`.
fn plan(s: &mut App, package: &str, file: &str, case: &str, names: &[&str]) {
    let users: Vec<(String, &str)> = agents(s, names)
        .into_iter()
        .map(|id| (id, "agent"))
        .collect();
    let result = reply(&record(file, case), |body| {
        named_uses(&mut body["result"]["uses"], &users, "prefrontal", package);
        leaving(body, package);
    });
    open_plan(s, package, removal::preview_reply(result));
}

/// The packages that go along with the removal pictured, by name and title:
/// the first is the recorded plan's own.
const ALONG: [(&str, &str); 5] = [
    ("@cortexkit/memory-base", "Memory base"),
    (
        "@sam-example/memory-tickets",
        "Tickets, sprints and all a large team writes about its work",
    ),
    ("@sam-example/memory-people", "People"),
    ("@sam-example/memory-places", "Places"),
    ("@sam-example/memory-dates", "Dates"),
];

/// Has the plan in `body` remove `package` in place of the package the sample
/// was recorded with, and leave its dependencies as they are.
fn leaving(body: &mut Value, package: &str) {
    for one in body["result"]["leaving"]
        .as_array_mut()
        .into_iter()
        .flatten()
    {
        if RECORDED.iter().any(|name| one["name"] == *name) {
            one["name"] = package.into();
        }
    }
}

/// The packages the recorded removals remove.
const RECORDED: [&str; 2] = ["@example/fleet-persona", "@cortexkit/memory-old"];

/// The users a scene's removal names: the Alfonsos `names`, or the
/// scene's first three projects.
fn scene_users(s: &App, names: Option<&[&str]>) -> Vec<(String, &'static str)> {
    match names {
        Some(names) => agents(s, names)
            .into_iter()
            .map(|id| (id, "agent"))
            .collect(),
        None => crate::panes::projects::projects(s)
            .unwrap_or_default()
            .into_iter()
            .take(3)
            .map(|(id, _)| (id, "project"))
            .collect(),
    }
}

/// The removal of the memory pack `package` open, its plan the sample
/// `case`, its projects the scene's first two.
fn pack_plan(s: &mut App, package: &str, case: &str) {
    let users = scene_users(s, None).into_iter().take(2).collect::<Vec<_>>();
    let result = reply(&record(PACK_REMOVALS, case), |body| {
        let rows = if body.get("result").is_some() {
            &mut body["result"]["uses"]
        } else {
            &mut body["detail"]["users"]
        };
        // A kind of project's row keeps its kind; projects become the
        // scene's own.
        if rows[0]["user"]["kind"] == "project" {
            named_uses(rows, &users, "entorhinal", package);
        }
        if body.get("result").is_some() {
            leaving(body, package);
        }
        if let Some(resets) = body["result"]["project_resets"].as_array_mut() {
            for (reset, (id, _)) in resets.iter_mut().zip(&users) {
                reset["project"] = id.clone().into();
            }
        }
    });
    open_plan(s, package, removal::preview_reply(result));
}

fn open_plan(s: &mut App, package: &str, answer: PlanAnswer) {
    let held = &mut *s.data.cloud_catalog;
    held.removals.previewing(package);
    held.removals.planned(package, answer);
    s.windows.scene_mut().panes.catalog.open = Some(Open::Remove(package.into()));
}
