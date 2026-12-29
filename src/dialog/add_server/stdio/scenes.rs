//! Pictures of Install MCP server · stdio over the Catalog: each state it
//! shows, and further pages and states. What the pages read comes from the
//! recorded replies of the adapter (`fixtures/connectors-local-mcp-v1`), of the
//! settings (`fixtures/config-settings-v1`) and of Service Connections
//! (`fixtures/connections-local-mcp-v1.2`). Nothing is sent from a picture, and
//! the one key in them is made up and drawn as dots.

use alfonso_core::panes::catalog::add_server::stdio::advanced::{Defaults, Field};
use alfonso_core::panes::connections::tools::shared::Stamp;
use alfonso_core::wire::connections::overview_and_targets;
use alfonso_core::wire::mcp_adapter::decode_list;
use alfonso_core::wire::settings::{Show, decode_show};
use serde_json::{Value, json};

use super::{Access, Page, Stdio};
use crate::dialog::Dialog;
use crate::dialog::add_server::Opened;
use crate::state::App;

mod saving;

use saving::{After, Until};

const LIST: &[u8] = include_bytes!("../../../../fixtures/connectors-local-mcp-v1/list.json");
const NO_SANDBOX: &[u8] =
    include_bytes!("../../../../fixtures/connectors-local-mcp-v1/list-windows.json");
const OVERVIEW: &[u8] =
    include_bytes!("../../../../fixtures/connections-local-mcp-v1.2/overview.json");
const STATUS: &[u8] =
    include_bytes!("../../../../fixtures/config-settings-v1/project-status-file-errors.json");

/// The folder the samples show.
const NOTES: &str = "/home/ada/Notes";
pub(crate) const SCENES: &[crate::Scene] = &[
    ("add-server-stdio", |s| show(s, empty())),
    ("add-server-stdio-filled", |s| {
        let mut stdio = filled();
        three(&mut stdio);
        show(s, stdio);
    }),
    ("add-server-stdio-advanced", |s| {
        let mut stdio = filled();
        stdio.form.advanced_mut().edit(Field::Deadline, "300");
        stdio.refill();
        stdio.advanced = true;
        show(s, stdio);
    }),
    ("add-server-stdio-errors", |s| show(s, problems())),
    ("add-server-stdio-reading", |s| {
        let mut stdio = Stdio::new(Defaults::default());
        named_as(&mut stdio);
        show(s, stdio);
    }),
    ("add-server-stdio-unread", |s| show(s, unread())),
    ("add-server-program-choices", |s| {
        show(s, sandbox(filled(), Some(Access::FoldersOffline)));
    }),
    ("add-server-program-no-folder", |s| {
        let mut stdio = named();
        read(&mut stdio, LIST);
        show(s, sandbox(stdio, None));
    }),
    ("add-server-program-full", |s| {
        show(s, sandbox(filled(), Some(Access::Full)));
    }),
    // A server that Docker starts, which no limited sandbox lets start: the
    // form, the page that picks the sandbox and the review.
    ("add-server-stdio-docker", |s| show(s, docker(RUN))),
    ("add-server-program-docker", |s| {
        show(s, sandbox(docker(RUN), None));
    }),
    ("add-server-program-review-docker", |s| {
        show(s, saving::review(docker(RUN)));
    }),
    // The same with a folder of the computer handed to the server.
    ("add-server-stdio-docker-opened", |s| {
        show(s, docker(RUN_WITH_FOLDER));
    }),
    ("add-server-program-docker-opened", |s| {
        show(s, sandbox(docker(RUN_WITH_FOLDER), None));
    }),
    ("add-server-program-review-docker-opened", |s| {
        show(s, saving::review(docker(RUN_WITH_FOLDER)));
    }),
    ("add-server-program-unavailable", |s| {
        let mut stdio = filled();
        read(&mut stdio, &offline_missing());
        show(s, sandbox(stdio, None));
    }),
    ("add-server-program-no-sandbox", |s| {
        show(s, without_sandbox());
    }),
    ("add-server-program-gone", |s| {
        // The sandbox picked stopped being offered while the form was open.
        let mut stdio = filled();
        read(&mut stdio, NO_SANDBOX);
        show(s, stdio);
    }),
    ("add-server-program-one-left", |s| {
        let mut stdio = filled();
        read(&mut stdio, NO_SANDBOX);
        show(s, sandbox(stdio, None));
    }),
    ("add-server-program-long", |s| show(s, long())),
    ("add-server-variables-off", |s| {
        let mut stdio = filled();
        three(&mut stdio);
        status(&mut stdio, "unstamped");
        show(s, stdio);
    }),
    ("add-server-variables-name", |s| {
        // The vault keeps names with `-gw-` in them for gateways.
        let mut stdio = filled();
        stdio.form.edit_name("Notes gw index");
        stdio.refill();
        three(&mut stdio);
        show(s, stdio);
    }),
    ("add-server-variables-many", |s| {
        let mut stdio = filled();
        settings(&mut stdio, &keys_in_use(32));
        three(&mut stdio);
        show(s, stdio);
    }),
    ("add-server-program-review", |s| {
        show(s, saving::review(filled()));
    }),
    ("add-server-program-review-variables", |s| {
        let mut stdio = filled();
        three(&mut stdio);
        show(s, saving::review(stdio));
    }),
    ("add-server-program-review-no-folder", |s| {
        let mut stdio = named();
        read(&mut stdio, LIST);
        show(s, saving::review(stdio));
    }),
    ("add-server-program-review-no-sandbox", |s| {
        show(s, saving::review(without_sandbox()));
    }),
    ("add-server-program-review-limits", |s| {
        let mut stdio = filled();
        stdio.form.advanced_mut().edit(Field::Deadline, "300");
        stdio.form.advanced_mut().set_remember(false);
        show(s, saving::review(stdio));
    }),
    ("add-server-program-review-asks-nothing", |s| {
        let mut stdio = filled();
        status(&mut stdio, "unstamped");
        show(s, saving::review(stdio));
    }),
    ("add-server-program-review-long", |s| {
        show(s, saving::review(long()));
    }),
    ("add-server-program-review-gone", |s| {
        let mut stdio = filled();
        three(&mut stdio);
        read(&mut stdio, NO_SANDBOX);
        let asked = stdio.ask_status();
        stdio.status_answered(|held| held.status_answered(asked, None));
        show(s, saving::review(stdio));
    }),
    ("add-server-program-asking", |s| {
        saving::pressed(s, filled(), Until::Asking);
    }),
    ("add-server-program-stopped", |s| {
        let mut stdio = filled();
        three(&mut stdio);
        saving::pressed(s, stdio, Until::Declined);
    }),
    ("add-server-program-unsure", |s| {
        saving::pressed(s, filled(), Until::Unsure);
    }),
    ("add-server-program-picks", |s| {
        saving::installing(s, filled(), After::Ready);
    }),
    ("add-server-program-loading", |s| {
        saving::installing(s, filled(), After::Waiting);
    }),
    ("add-server-program-not-loaded", |s| {
        saving::installing(s, filled(), After::NotLoaded);
    }),
    ("add-server-program-changed", |s| {
        saving::installing(s, filled(), After::Changed);
    }),
    ("add-server-program-too-old", |s| {
        saving::installing(s, filled(), After::TooOld);
    }),
    ("add-server-program-picks-long", |s| {
        saving::installing(s, long(), After::Ready);
    }),
];

fn show(s: &mut App, stdio: Stdio) {
    let (_, catalog) = crate::panes::catalog::connection_scenes::SCENES
        .iter()
        .find(|(name, _)| *name == "catalog-ok")
        .expect("the Catalog's picture");
    catalog(s);
    let mut opened = Opened::new(true, Defaults::default());
    opened.stdio = stdio;
    let window = s.windows.first_id();
    s.place_dialog(window, Dialog::AddServer(Box::new(opened)));
}

/// The adapter's settings holding `servers`.
fn settings_with(servers: &Value) -> Show {
    let body = json!({
        "base_generation": 1,
        "effective": { "servers": servers },
        "layers": [{ "document": { "servers": servers }, "layer": "user" }],
        "module_id": "mcp-stdio-adapter",
        "op": "config.show",
        "sources": {},
        "stamped": true,
    });
    decode_show(&serde_json::to_vec(&body).expect("settings encode")).expect("settings read")
}

fn settings(stdio: &mut Stdio, servers: &Value) {
    let asked = stdio.ask_settings();
    stdio
        .form
        .settings_answered(asked, Some(&settings_with(servers)));
}

/// The adapter's list as `list` holds it.
fn read(stdio: &mut Stdio, list: &[u8]) {
    let asked = stdio.ask_list();
    let list = decode_list(list).expect("a recorded list");
    stdio.list_answered(asked, Some(&list));
}

/// The recorded `config.status` in the state `state`.
fn status(stdio: &mut Stdio, state: &str) {
    let mut reply: Value = serde_json::from_slice(STATUS).expect("a recorded status");
    reply["reply"]["status"]["state"] = state.into();
    let asked = stdio.ask_status();
    stdio.status_answered(|held| {
        let status = serde_json::from_value(reply["reply"]["status"].take()).ok();
        held.status_answered(asked, status.as_ref())
    });
}

/// The recorded list on a computer that can't keep a program off the
/// internet for want of a helper program.
fn offline_missing() -> Vec<u8> {
    let mut list: Value = serde_json::from_slice(LIST).expect("a recorded list");
    for choice in list["access_choices"].as_array_mut().expect("choices") {
        if choice["access"] == "folders_offline" {
            choice["available"] = false.into();
            choice["reason"] = "bubblewrap_missing".into();
        }
    }
    serde_json::to_vec(&list).expect("a list encodes")
}

/// Servers whose variables name `count` different keys.
fn keys_in_use(count: usize) -> Value {
    let servers = (0..count).map(|index| {
        let reference = json!({ "vault_ref": format!("apikey:mcp-env-tool-{index}:TOKEN") });
        (
            format!("tool-{index}"),
            json!({ "command": "tool", "access": "full",
                "env": { "TOKEN": { "credential_ref": reference } } }),
        )
    });
    Value::Object(servers.collect())
}

/// The page with nothing filled in, once every read answered.
pub(in super::super) fn empty() -> Stdio {
    let mut stdio = Stdio::new(Defaults::default());
    names(&mut stdio);
    read(&mut stdio, LIST);
    stdio
}

/// The sample program filled in.
fn named_as(stdio: &mut Stdio) {
    stdio
        .form
        .fill("Notes index", "notes-index", &["--local".into()], NOTES);
    stdio.refill();
}

/// The same with every read but the sandboxes' answered, and no folder.
fn named() -> Stdio {
    let mut stdio = Stdio::new(Defaults::default());
    named_as(&mut stdio);
    names(&mut stdio);
    stdio
}

/// The names in use and whether secrets can be kept, as read.
fn names(stdio: &mut Stdio) {
    let sent = Stamp::default();
    let overview = overview_and_targets(Ok(OVERVIEW.to_vec())).expect("a recorded overview");
    stdio.form.overview_sent(sent);
    stdio.form.overview_answered(sent, Some(&overview.0));
    settings(stdio, &json!({}));
    status(stdio, "stamped");
}

/// The same with every sandbox offered and the pictures' folder picked.
fn filled() -> Stdio {
    let mut stdio = named();
    read(&mut stdio, LIST);
    folder(&mut stdio, NOTES);
    stdio
}

/// A server as its documentation gives it to Docker, which keeps it apart.
const RUN: &[&str] = &["run", "-i", "--rm", "ghcr.io/ada-example/notes-mcp"];
const RUN_WITH_FOLDER: &[&str] = &[
    "run",
    "-i",
    "--volume=/home/ada/Notes:/notes",
    "ghcr.io/ada-example/notes-mcp",
];

/// That server with every sandbox offered and none picked by the person.
fn docker(args: &[&str]) -> Stdio {
    let mut stdio = empty();
    let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
    stdio.form.fill("Notes index", "docker", &args, "");
    stdio.refill();
    stdio
}

fn folder(stdio: &mut Stdio, folder: &str) {
    let mut sandbox = stdio.form.sandbox().clone();
    sandbox.add_folder(folder);
    stdio.form.set_sandbox(sandbox);
}

/// The sandbox page, with `access` picked on it.
fn sandbox(mut stdio: Stdio, access: Option<Access>) -> Stdio {
    let mut sandbox = stdio.form.sandbox().clone();
    if let Some(access) = access {
        sandbox.choose(access, stdio.form.offered());
    }
    stdio.changing = Some(super::Changing {
        sandbox,
        typed: super::Typed::default(),
    });
    stdio.show(Page::Sandbox);
    stdio
}

/// A computer that offers no sandbox at all.
fn without_sandbox() -> Stdio {
    let mut stdio = named();
    stdio.form.edit_working_folder(r"C:\Users\Ada\Notes");
    stdio.refill();
    read(&mut stdio, NO_SANDBOX);
    stdio
}

/// Every read failed.
fn unread() -> Stdio {
    let mut stdio = filled();
    three(&mut stdio);
    let asked = stdio.ask_list();
    stdio.list_answered(asked, None);
    let asked = stdio.ask_settings();
    stdio.form.settings_answered(asked, None);
    let asked = stdio.ask_status();
    stdio.status_answered(|held| held.status_answered(asked, None));
    stdio
}

/// Continue pressed with each field wrong: a name in use, a command line for
/// a program, a folder outside the sandbox, a variable twice and one without
/// a value, and a limit of nothing.
fn problems() -> Stdio {
    let mut stdio = filled();
    settings(
        &mut stdio,
        &json!({ "notes-index": { "command": "notes-index", "access": "full" } }),
    );
    stdio.form.edit_program("npx -y notes-index");
    stdio.form.edit_working_folder("/home/ada/Notes2");
    stdio.form.advanced_mut().edit(Field::Idle, "0");
    add(&mut stdio, "NOTES_REGION", "eu-north", false);
    add(&mut stdio, "NOTES_REGION", "", false);
    add(&mut stdio, "NOTES_TOKEN", "", true);
    stdio.advanced = true;
    stdio.seen.tried = true;
    stdio
}

/// Long words wherever a name, a path or an argument goes.
fn long() -> Stdio {
    let path = "/home/ada/Projects/a-folder-with-a-rather-long-name/that-runs-on/past-the-edge-of-the-field/Notes";
    let mut stdio = named();
    stdio.form.fill(
        "A server name that runs on past the edge of a field in this form",
        &format!("{path}/bin/notes-index-with-a-long-name"),
        &["--local".into(), format!("--folder={path}"), String::new()],
        path,
    );
    stdio.refill();
    read(&mut stdio, LIST);
    folder(&mut stdio, path);
    folder(
        &mut stdio,
        "/home/ada/Projects/another-folder-with-a-rather-long-name",
    );
    for index in 1..=6 {
        let name = format!("NOTES_VARIABLE_WITH_A_RATHER_LONG_NAME_{index}");
        add(&mut stdio, &name, "example", false);
    }
    stdio
}

/// Three variables, one of them secret.
fn three(stdio: &mut Stdio) {
    add(stdio, "NOTES_TOKEN", "example-1234", true);
    add(stdio, "NOTES_REGION", "eu-north", false);
    add(stdio, "NOTES_LIMIT", "200", false);
}

/// One more variable, filled in as the person would.
fn add(stdio: &mut Stdio, name: &str, value: &str, secret: bool) {
    let row = stdio.variables.add();
    stdio.variables.edit_name(row, name);
    if !secret {
        drop(stdio.variables.set_secret(row, false));
        stdio.variables.edit_value(row, value);
    }
    let mut secrets: Vec<(super::RowId, String)> = stdio
        .fields
        .iter_mut()
        .filter(|fields| fields.secret)
        .map(|fields| (fields.row, std::mem::take(&mut fields.value.text)))
        .collect();
    if secret {
        secrets.push((row, value.to_owned()));
    }
    stdio.refill();
    for (row, text) in secrets {
        stdio.variables.key_edited(row, &text);
        if let Some(fields) = stdio.fields.iter_mut().find(|fields| fields.row == row) {
            fields.hold(true, text);
        }
    }
}
