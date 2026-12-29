//! Pictures of the side of a program on this computer that CortexKit installed
//! as an MCP server, and of the change of its sandbox. The first five draw: a
//! running program, a change that allows it more, one that allows it less, one
//! that didn't start, and one on a computer that offers no sandbox. The rest
//! draw the other states.
//!
//! What the adapter says is its recorded list (`fixtures/
//! connectors-local-mcp-v1`), with the pictures' program in place of a recorded
//! one. The overview's row and the tools are the recorded ones of
//! `fixtures/connections-local-mcp-v1.6`, under its name. The settings and
//! plans are written here in the recorded shapes. Core's own presses bring each
//! state about, and nothing is sent.

use alfonso_core::panes::catalog::add_server::stdio::side::{Request, Sides};
use alfonso_core::panes::catalog::{Chip, Pick};
use alfonso_core::panes::settings::safety::{Answer, Planned};
use alfonso_core::wire::connection_rules::decode_policies;
use alfonso_core::wire::connections::Connection;
use alfonso_core::wire::connections::local_server::Answer as Answered;
use alfonso_core::wire::connections::overview_and_targets;
use alfonso_core::wire::connections::tools::list_reply;
use alfonso_core::wire::mcp_adapter::{Access, decode_list};
use alfonso_core::wire::plugin_access::listed;
use alfonso_core::wire::settings::{EditAction, Show, decode_plan, decode_show};
use serde_json::{Value, json};

use super::Opened;
use super::stdio::server::Server;
use crate::dialog::Dialog;
use crate::panes::catalog::tools;
use crate::source::connections::add_server::stdio::side::sides_mut;
use crate::state::App;

const LIST: &[u8] = include_bytes!("../../../fixtures/connectors-local-mcp-v1/list.json");
const NO_SANDBOX: &[u8] =
    include_bytes!("../../../fixtures/connectors-local-mcp-v1/list-windows.json");
const OVERVIEW: &[u8] =
    include_bytes!("../../../fixtures/connections-local-mcp-v1.6/overview.json");
const REHOLD: &[u8] = include_bytes!("../../../fixtures/connections-local-mcp-v1.6/rehold.json");

const SLUG: &str = "notes-index";
const ID: &str = "plugin-added__notes_index";
/// The folders the pictures' program writes to and starts in.
const NOTES: &str = "/home/ada/Notes";
const PROJECTS: &str = "/home/ada/Projects";
/// The daemon link a picture's reads and press are made on, though a picture
/// has none.
const LINK: u64 = 1;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("catalog-mcp-program", |s| {
        side(s, &Shown::default());
    }),
    ("catalog-mcp-program-reading", |s| {
        side(
            s,
            &Shown {
                state: ("ready", None),
                ..Shown::default()
            },
        );
        let target = tools::target(s, s.windows.first_id()).expect("the program lists its tools");
        let shared = &mut s.data.connection_tools.shared;
        shared.demand(&[]);
        shared.demand(&[target]);
        assert_eq!(shared.reads().len(), 1);
    }),
    ("catalog-mcp-program-change", |s| {
        let shown = Shown::default();
        side(s, &shown);
        change(s, &shown, Access::FoldersInternet, &[NOTES], Until::Review);
    }),
    ("catalog-mcp-program-narrow", |s| {
        let shown = Shown {
            access: Access::FoldersInternet,
            ..Shown::default()
        };
        side(s, &shown);
        change(s, &shown, Access::FoldersOffline, &[NOTES], Until::Review);
    }),
    ("catalog-mcp-program-refused", |s| side(s, &refused())),
    ("catalog-mcp-program-no-sandbox", |s| {
        side(
            s,
            &Shown {
                access: Access::Full,
                folders: &[],
                list: NO_SANDBOX,
                ..Shown::default()
            },
        );
    }),
    // The page that picks the sandbox, as it opens, and beside a server
    // whose working folder no picked folder holds.
    ("catalog-mcp-program-sandbox", |s| {
        let shown = Shown::default();
        side(s, &shown);
        change(s, &shown, shown.access, &[NOTES], Until::Picking);
    }),
    ("catalog-mcp-program-outside", |s| {
        let shown = refused();
        side(s, &shown);
        change(s, &shown, shown.access, &[NOTES], Until::Picking);
    }),
    ("catalog-mcp-program-to-full", |s| {
        let shown = Shown::default();
        side(s, &shown);
        change(s, &shown, Access::Full, &[NOTES], Until::Review);
    }),
    ("catalog-mcp-program-asking", |s| {
        let shown = Shown::default();
        side(s, &shown);
        change(s, &shown, Access::FoldersInternet, &[NOTES], Until::Asking);
    }),
    ("catalog-mcp-program-declined", |s| {
        let shown = Shown::default();
        side(s, &shown);
        change(
            s,
            &shown,
            Access::FoldersInternet,
            &[NOTES],
            Until::Declined,
        );
    }),
    ("catalog-mcp-program-unsure", |s| {
        let shown = Shown::default();
        side(s, &shown);
        change(s, &shown, Access::FoldersInternet, &[NOTES], Until::Unsure);
    }),
    ("catalog-mcp-program-without", |s| {
        side(
            s,
            &Shown {
                access: Access::Full,
                folders: &[],
                ..Shown::default()
            },
        );
    }),
    // A server that Docker keeps apart, and the page that picks its sandbox.
    ("catalog-mcp-program-docker", |s| side(s, &docker())),
    // One that its command gives a folder of the computer.
    ("catalog-mcp-program-docker-opened", |s| {
        let args = &["run", "-i", "-v", "/home/ada/Notes:/notes", "notes-mcp"];
        side(
            s,
            &Shown {
                program: ("docker", args),
                ..docker()
            },
        );
    }),
    ("catalog-mcp-program-docker-sandbox", |s| {
        let shown = docker();
        side(s, &shown);
        change(s, &shown, Access::Full, &[], Until::Picking);
    }),
    ("catalog-mcp-program-not-loaded", |s| {
        side(
            s,
            &Shown {
                saved: Some(Access::FoldersInternet),
                pending: true,
                ..Shown::default()
            },
        );
    }),
    ("catalog-mcp-program-unread", |s| {
        side(
            s,
            &Shown {
                unread: true,
                ..Shown::default()
            },
        );
    }),
    ("catalog-mcp-program-changed", |s| {
        side(
            s,
            &Shown {
                start_error: Some("server_changed"),
                ..Shown::default()
            },
        );
    }),
    ("catalog-mcp-program-key", |s| {
        side(
            s,
            &Shown {
                state: ("failed", Some("credential_resolution")),
                start_error: Some("credential_unavailable"),
                ..Shown::default()
            },
        );
    }),
    // The removal: its question, at the end of the page, and what is left
    // when the settings kept the entry.
    ("catalog-mcp-program-remove", |s| {
        side(
            s,
            &Shown {
                enabled: 5,
                ..Shown::default()
            },
        );
        ask_removal(s);
    }),
    ("catalog-mcp-program-entry-left", |s| {
        side(s, &Shown::default());
        ask_removal(s);
        remove_but_leave_the_entry(s);
    }),
    ("catalog-mcp-program-missing", |s| {
        side(
            s,
            &Shown {
                missing: true,
                start_error: Some("server_not_configured"),
                ..Shown::default()
            },
        );
    }),
    ("catalog-mcp-program-missing-remove", |s| {
        side(
            s,
            &Shown {
                missing: true,
                start_error: Some("server_not_configured"),
                ..Shown::default()
            },
        );
        ask_removal(s);
    }),
    // A program that waits to be accepted, in the form of the recorded rows
    // (`accept-change.json` beside the overview).
    ("catalog-mcp-program-accept", |s| {
        side(
            s,
            &changed(|| {
                json!({
                    "reviewed": {
                        "command": "python3",
                        "args": ["/home/ada/notes_server.py"],
                        "env_names": ["NOTES_DIR"],
                    },
                    "differs": ["command", "env"],
                })
            }),
        );
    }),
    ("catalog-mcp-program-accept-variables", |s| {
        side(
            s,
            &changed(|| {
                json!({
                    "reviewed": {
                        "command": "/usr/bin/python3",
                        "args": ["/home/ada/notes_server.py"],
                        "env_names": ["NOTES_DIR"],
                    },
                    "differs": ["env"],
                })
            }),
        );
    }),
    // With a rule that always allows one of its tools, which accepting ends.
    ("catalog-mcp-program-accept-rules", |s| {
        side(s, &changed(|| json!({ "differs": ["cwd"] })));
        always_allow_one(s);
    }),
    ("catalog-mcp-program-accept-reading", |s| {
        side(s, &changed(|| json!({})));
        accept(s);
    }),
    // Changed before Service Connections kept what was accepted.
    ("catalog-mcp-program-accept-unknown", |s| {
        side(s, &changed(|| json!({})));
    }),
    ("catalog-mcp-program-accept-long", |s| {
        side(
            s,
            &Shown {
                long: true,
                folders: &[LONG_FOLDER],
                ..changed(|| {
                    json!({
                        "reviewed": {
                            "command": "python33",
                            "args": [format!("{LONG_FOLDER}/server.py"), "--quiet"],
                        },
                        "differs": ["command", "args", "cwd"],
                    })
                })
            },
        );
    }),
    // Long words where a name, a program and a folder go.
    ("catalog-mcp-program-long", |s| {
        side(
            s,
            &Shown {
                long: true,
                state: ("failed", Some("cwd_outside_folders")),
                folders: &[LONG_FOLDER],
                start_error: Some("credential_unavailable"),
                ..Shown::default()
            },
        );
    }),
    ("catalog-mcp-program-change-long", |s| {
        let shown = Shown {
            long: true,
            folders: &[LONG_FOLDER],
            ..Shown::default()
        };
        side(s, &shown);
        change(
            s,
            &shown,
            Access::FoldersInternet,
            &[LONG_FOLDER, NOTES],
            Until::Review,
        );
    }),
];

const LONG_NAME: &str = "Notesindexwithanamelongenoughtorunpasttheedgeoftheside";
const LONG_FOLDER: &str =
    "/home/ada/Documents/a/very/long/path/to/theteamnotesfolderwhosenamehasnospacesatall";
const LONG_VARIABLE: &str = "NOTES_INDEX_TOKEN_WITH_A_NAME_LONG_ENOUGH_TO_RUN_PAST_THE_SIDE";

/// What a picture's program is like, as the adapter, the settings and the
/// overview say it.
struct Shown {
    /// The program and its arguments, unless it changed.
    program: (&'static str, &'static [&'static str]),
    access: Access,
    folders: &'static [&'static str],
    cwd: &'static str,
    /// The adapter's state, with its reason.
    state: (&'static str, Option<&'static str>),
    /// The sandbox in the settings, when it isn't the adapter's.
    saved: Option<Access>,
    /// Another app's change to the settings waits for approval.
    pending: bool,
    start_error: Option<&'static str>,
    /// What the overview says of a program that waits to be accepted.
    change: Option<fn() -> Value>,
    /// Neither the settings nor the adapter hold the program any more.
    missing: bool,
    /// How many Fonsos can use it.
    enabled: u64,
    /// Neither the adapter nor the settings could be read.
    unread: bool,
    long: bool,
    /// The recorded list with the sandboxes this computer offers.
    list: &'static [u8],
}

impl Default for Shown {
    fn default() -> Self {
        Self {
            program: ("notes-index", &["--local"]),
            access: Access::FoldersOffline,
            folders: &[NOTES],
            cwd: NOTES,
            state: ("running", None),
            saved: None,
            pending: false,
            start_error: None,
            change: None,
            missing: false,
            enabled: 2,
            unread: false,
            long: false,
            list: LIST,
        }
    }
}

/// A program that didn't start, because its working folder is outside the
/// folders it can write to.
fn refused() -> Shown {
    Shown {
        cwd: PROJECTS,
        state: ("refused", Some("cwd_outside_folders")),
        ..Shown::default()
    }
}

/// A server that Docker starts.
fn docker() -> Shown {
    Shown {
        program: (
            "docker",
            &["run", "-i", "--rm", "ghcr.io/ada-example/notes-mcp"],
        ),
        access: Access::Full,
        folders: &[],
        ..Shown::default()
    }
}

/// A program that changed as `change` says and waits to be accepted.
fn changed(change: fn() -> Value) -> Shown {
    Shown {
        start_error: Some("server_changed"),
        change: Some(change),
        ..Shown::default()
    }
}

/// The pictures' program as the overview lists it.
fn listed_row(s: &App) -> Connection {
    crate::panes::catalog::local_server(s, ID)
        .expect("the program is listed")
        .row()
        .clone()
}

fn always_allow_one(s: &mut App) {
    let row = listed_row(s);
    let rules = json!({ "policies": [], "rules": [{
        "id": "1", "action": "read_note", "effect": "allow",
        "holder": { "kind": "any_local" },
    }] });
    let rules = decode_policies(&serde_json::to_vec(&rules).expect("rules encode"))
        .expect("the rules read");
    let sides = sides_mut(s);
    let Some(Request::ReadRules { number, .. }) = sides.ask_rules(&row) else {
        unreachable!("the rules are read");
    };
    sides.rules_answered(number, Some(&rules));
}

/// Accept the change… pressed and accepted: its tools aren't read yet.
fn accept(s: &mut App) {
    let row = listed_row(s);
    let sides = sides_mut(s);
    let approval = sides.acceptance(&row).expect("nothing stops it");
    let Request::Accept { press, .. } = sides.press_acceptance(&approval) else {
        unreachable!("the press sends the acceptance");
    };
    sides.acceptance_answered(press, Answered::Done);
}

/// Remove… pressed, and every Fonso asked about answered: as many can use the
/// program as its page says.
fn ask_removal(s: &mut App) {
    let row = listed_row(s);
    let users = usize::try_from(row.enabled_for.unwrap_or_default()).unwrap_or_default();
    let agents: Vec<String> = s
        .model
        .agents
        .iter()
        .take(users)
        .map(|agent| agent.id.clone())
        .collect();
    let can_use = listed(
        &serde_json::to_vec(&json!({ "plugins": [{
            "package": "@local/plugin-notes-index",
            "state": "granted",
            "tag": "plugin:local.notes-index/v1",
            "title": "Notes index",
        }] }))
        .expect("a plugin list encodes"),
    )
    .expect("the plugin list reads");
    let sides = sides_mut(s);
    for read in sides.ask_removal(&row, agents).expect("it can be removed") {
        let Request::ReadUses { question, agent } = read else {
            unreachable!("only who can use it is read");
        };
        sides.uses_answered(question, &agent, Some(&can_use));
    }
    let window = s.windows.first_id();
    s.windows.get_mut(window).panes.catalog.open =
        Some(crate::panes::catalog::Open::RemoveServer(ID.into()));
}

/// Remove pressed: Service Connections removed the program, and the settings
/// couldn't be changed.
fn remove_but_leave_the_entry(s: &mut App) {
    let row = listed_row(s);
    let show = settings(&Shown::default());
    let sides = sides_mut(s);
    let approval = sides.removal_approval(&row).expect("nothing stops it");
    let Some(Request::Remove { press, .. }) = sides.press_removal(&approval) else {
        unreachable!("the press sends the removal");
    };
    let next = sides.removed(press, Answered::Done);
    let Some(Request::Settle { check }) = next.first() else {
        unreachable!("the settings are read");
    };
    let next = sides.removal_settled(*check, Some(&show));
    let Some(Request::Plan { press, .. }) = next.as_ref().and_then(|next| next.first()) else {
        unreachable!("the entry is planned out");
    };
    sides.planned(*press, Planned::Lost);
}

/// The folder the program starts in: beside a long folder that very one.
fn cwd(shown: &Shown) -> &'static str {
    if shown.long { LONG_FOLDER } else { shown.cwd }
}

/// The Catalog with the program picked.
fn side(s: &mut App, shown: &Shown) {
    let (_, catalog) = super::local_scenes::SCENES
        .iter()
        .find(|(name, _)| *name == "catalog-mcp-servers")
        .expect("the Catalog's picture of its servers");
    catalog(s);
    let body = serde_json::to_vec(&overview(shown)).expect("an overview encodes");
    let (overview, targets) = overview_and_targets(Ok(body)).expect("the pictures' overview reads");
    let digest = overview.digest.clone();
    s.data.connections.overview = Some(overview);
    s.data.connections.targets = targets;
    let window = s.windows.first_id();
    let catalog = &mut s.windows.get_mut(window).panes.catalog;
    catalog.chip = Chip::McpServers;
    catalog.pick = Some(Pick::LocalServer(ID.into()));
    hold_tools(s, shown, &digest);

    let sides = sides_mut(s);
    *sides = Sides::default();
    sides.link_changed(Some(LINK));
    let asked = sides.ask_list();
    let list = decode_list(&list(shown)).expect("the pictures' list reads");
    sides.list_answered(asked, (!shown.unread).then_some(&list));
    let asked = sides.ask_settings();
    sides.settings_answered(asked, (!shown.unread).then(|| settings(shown)).as_ref());
}

/// The recorded overview with its installed program under the pictures'
/// name.
fn overview(shown: &Shown) -> Value {
    let mut body: Value = serde_json::from_slice(OVERVIEW).expect("the recorded overview");
    let row = &mut body["connections"][0];
    row["connection_id"] = json!(ID);
    row["app_key"] = json!("added__notes_index");
    row["plugin"] = json!("@local/plugin-notes-index");
    row["server"] = json!(SLUG);
    row["name"] = json!(if shown.long { LONG_NAME } else { "Notes index" });
    row["command"] = json!(shown.program.0);
    row["args"] = json!(shown.program.1);
    row["enabled_for"] = json!(shown.enabled);
    if let Some(change) = shown.change {
        row["command"] = json!("/usr/bin/python3");
        row["args"] = if shown.long {
            json!([format!("{LONG_FOLDER}/server.py"), "--name", "two words"])
        } else {
            json!(["/home/ada/notes_server.py"])
        };
        row["change"] = change();
    }
    if let Some(error) = shown.start_error {
        row["state"] = json!("degraded");
        row["start_error"] = json!(error);
        row["env_var"] = json!(if shown.long {
            LONG_VARIABLE
        } else {
            "NOTES_TOKEN"
        });
    }
    body
}

/// The program's tools, as if the side's own read had answered: the recorded
/// two, both waiting for approval once the program changed.
fn hold_tools(s: &mut App, shown: &Shown, digest: &str) {
    let mut recorded: Value = serde_json::from_slice(REHOLD).expect("the recorded tools");
    let case = if shown.start_error == Some("server_changed") {
        "tools_after"
    } else {
        "tools_before"
    };
    // The adapter lists nothing for a program that waits to be accepted, or
    // that the settings don't hold.
    if shown.change.is_some() || shown.missing {
        recorded[case]["tools"] = json!([]);
        recorded[case]["listing"] = json!("failed");
    }
    let body = serde_json::to_vec(&recorded[case]).expect("a tool list encodes");
    let list = list_reply(Ok(body)).expect("the recorded tool list reads");
    let window = s.windows.first_id();
    let target = tools::target(s, window).expect("the program lists its tools");
    tools::show(s, window, Some(target.clone()));
    let shared = &mut s.data.connection_tools.shared;
    shared.demand(std::slice::from_ref(&target));
    let sent = shared.overview_sent();
    shared.overview_answered(sent, Some(digest));
    for (target, sent) in shared.reads() {
        shared.list_answered(&target, sent, Ok(list.clone()));
    }
}

/// The recorded list with the pictures' program in place of `notes`.
fn list(shown: &Shown) -> Vec<u8> {
    let mut list: Value = serde_json::from_slice(shown.list).expect("a recorded list");
    let rows = list["rows"].as_array_mut().expect("the recorded rows");
    let row = rows
        .iter_mut()
        .find(|row| row["id"] == "mcp:notes")
        .expect("the recorded program");
    let slug = if shown.missing { "another" } else { SLUG };
    row["id"] = json!(format!("mcp:{slug}"));
    row["name"] = json!(slug);
    row["settings"]["path"] = json!(format!("/servers/{slug}"));
    row["status"] = json!({ "state": shown.state.0 });
    if let Some(reason) = shown.state.1 {
        row["status"]["reason"] = json!(reason);
    }
    row["access"] = json!({
        "effective": shown.access.word(),
        "folders": shown.folders,
        "working_folder": cwd(shown),
    });
    serde_json::to_vec(&list).expect("a list encodes")
}

/// The adapter's settings holding the program.
fn settings(shown: &Shown) -> Show {
    let access = shown.saved.unwrap_or(shown.access);
    let mut entry = json!({
        "command": shown.program.0,
        "args": shown.program.1,
        "access": access.word(),
        "cwd": cwd(shown),
    });
    if !shown.folders.is_empty() {
        entry["folders"] = json!(shown.folders);
    }
    let servers = if shown.missing {
        json!({})
    } else {
        json!({ SLUG: entry })
    };
    let mut body = json!({
        "base_generation": 1,
        "effective": { "servers": servers },
        "layers": [{ "document": { "servers": servers }, "layer": "user" }],
        "module_id": "mcp-stdio-adapter",
        "op": "config.show",
        "sources": {},
        "stamped": true,
    });
    if shown.pending {
        body["pending_plan"] = json!(DIGEST);
    }
    decode_show(&serde_json::to_vec(&body).expect("settings encode")).expect("settings read")
}

const DIGEST: &str = "sha256:1111111111111111111111111111111111111111111111111111111111111111";

/// How far a picture's change goes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Until {
    /// The page that picks the sandbox.
    Picking,
    /// The review.
    Review,
    /// Pressed: this computer asks the person to confirm.
    Asking,
    /// The person declined.
    Declined,
    /// No answer to the apply came, and nothing tells.
    Unsure,
}

/// The dialog over the program's side, with `access` and `folders` picked.
fn change(s: &mut App, shown: &Shown, access: Access, folders: &[&str], until: Until) {
    let sides = sides_mut(s);
    let Some(Request::ReadSettings(asked)) = sides.open(SLUG) else {
        unreachable!("the program's sandbox can be changed");
    };
    sides.settings_answered(asked, Some(&settings(shown)));
    let mut sandbox = sides.sandbox().expect("the page is filled").clone();
    while sandbox.remove_folder(0) {}
    for folder in folders {
        sandbox.add_folder(folder);
    }
    sandbox.choose(access, sides.offered());
    sides.set_sandbox(sandbox);
    let mut server = Server::new(if shown.long { LONG_NAME } else { "Notes index" });
    if until != Until::Picking {
        server.review_for_scene(sides);
    }
    press(sides, shown, until);
    let mut opened = Opened::new(true, Default::default());
    opened.server = Some(server);
    let window = s.windows.first_id();
    s.place_dialog(window, Dialog::AddServer(Box::new(opened)));
}

/// Presses Apply and restart and answers it, up to `until`.
fn press(sides: &mut Sides, shown: &Shown, until: Until) {
    if matches!(until, Until::Picking | Until::Review) {
        return;
    }
    let approval = sides.approval().expect("nothing stops the press");
    let Some(Request::Plan { press, edits, .. }) = sides.press(&approval) else {
        unreachable!("the press asks for a plan");
    };
    let old = settings(shown);
    let rows: Vec<Value> = edits
        .iter()
        .filter_map(|edit| {
            let EditAction::Set(new) = &edit.action else {
                return None;
            };
            let held = old.effective.pointer(&edit.path).cloned();
            Some(json!({
                "apply": "live", "module_id": "mcp-stdio-adapter",
                "new": { "kind": "value", "value": new }, "new_source": "user",
                "old": { "kind": "value", "value": held }, "old_source": "user",
                "path": edit.path, "project_id": null, "reasons": [],
            }))
        })
        .collect();
    let reply = json!({ "op": "config.plan", "view": {
        "base_revision": 1,
        "digest": DIGEST,
        "plan": { "changeset": { "apply_plan": {}, "fields": rows } },
        "unstamped": false,
    }});
    let plan = decode_plan(&serde_json::to_vec(&reply).expect("a plan encodes"))
        .expect("the pictures' plan reads");
    sides.planned(press, Planned::Plans(vec![plan]));
    match until {
        Until::Declined => {
            sides.applied(press, Answer::Declined);
        }
        Until::Unsure => {
            let next = sides.applied(press, Answer::Lost);
            let Some(Request::FindPlan { check, .. }) = next.first() else {
                unreachable!("the plan is looked for");
            };
            sides.plan_found(
                *check,
                alfonso_core::panes::catalog::add_server::stdio::side::Found::Failed,
            );
        }
        _ => {}
    }
}
