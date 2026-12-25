//! Install MCP server · stdio in a settled window. The adapter of local
//! programs and Service Connections are played by the stand-in of the other
//! tests, the settings by `reads::Calls`; each records what it was asked and
//! answers when the test says so. The adapter's and the settings' replies are
//! recorded ones, or made from one where no recording shows the case.

use alfonso_core::panes::catalog::add_server::local::NAME_IN_USE;
use alfonso_core::panes::catalog::add_server::stdio::save;
use alfonso_core::panes::catalog::add_server::stdio::{choices, form, variables};
use alfonso_core::panes::settings::safety::{Answer, Planned, Request as Settings};
use alfonso_core::wire::mcp_adapter::Access;
use alfonso_core::wire::mcp_adapter::stand_ins::{choice, with_choices};
use alfonso_core::wire::settings::{EditAction, PlanView, Show, decode_plan, decode_show};
use rune::FileDialogKind;

use super::super::stdio::{Page as Stdio, Stdio as Program};
use super::*;
use crate::source::connections::add_server::stdio as reads;

mod installing;
mod keeping;
mod pages;
mod reading;
mod sandbox;
mod saving;
mod secrets;
mod server;
mod settling;

/// The adapter's list, as the stand-in names the request.
const LIST: &str = "mcp-stdio-adapter connectors.list";
const RECORDED: &[u8] = include_bytes!("../../../../fixtures/connectors-local-mcp-v1/list.json");
const NO_SANDBOX: &[u8] =
    include_bytes!("../../../../fixtures/connectors-local-mcp-v1/list-windows.json");
const NOTES: &str = "/home/ada/Notes";

/// How often the adapter's list was read so far.
fn lists() -> usize {
    SENT.with_borrow(|sent| {
        sent.iter()
            .filter(|body| body["op"] == "connectors.list")
            .count()
    })
}

/// How often the settings were asked `method` so far; `connectors.watch`
/// counts the adapter's watches opened.
fn asked(rt: &Runtime<App>, method: &str) -> usize {
    let calls = Shown::peek(&rt.state.program_reads).calls.as_ref();
    calls
        .expect("the stand-in is in place")
        .sent
        .iter()
        .filter(|sent| **sent == method)
        .count()
}

/// Every read so far: the list, the settings, the overview and the status.
fn counts(rt: &Runtime<App>) -> [usize; 4] {
    [
        lists(),
        asked(rt, "config.show"),
        count("connections.overview"),
        asked(rt, "config.status"),
    ]
}

/// Nothing but reads ever left the window.
fn only_read(rt: &Runtime<App>) {
    let [lists, _, overviews, _] = counts(rt);
    assert_eq!(
        SENT.with_borrow(Vec::len),
        lists + overviews,
        "something else than a read was sent"
    );
    assert!(VAULT.with_borrow(Vec::is_empty), "the vault was written to");
}

/// A window whose stand-ins answer the stdio pages' reads too.
fn program_window() -> Runtime<App> {
    let mut rt = window();
    rt.update(|s, _| {
        Shown::quiet(&mut s.program_reads).calls = Some(reads::Calls::default());
        s.settings_safety.calls = Some(Vec::new());
    });
    rt
}

/// The adapter's settings holding a server for each of `slugs`.
fn show_of(slugs: &[&str]) -> Show {
    show_with(
        slugs
            .iter()
            .map(|slug| {
                let server = json!({ "command": "tool", "access": "full" });
                ((*slug).to_owned(), server)
            })
            .collect(),
    )
}

/// The adapter's settings holding exactly `servers`.
fn show_with(servers: serde_json::Map<String, Value>) -> Show {
    let body = json!({
        "base_generation": 7,
        "effective": { "servers": servers },
        "layers": [{ "document": { "servers": servers }, "layer": "user" }],
        "module_id": "mcp-stdio-adapter",
        "op": "config.show",
        "sources": {},
        "stamped": true,
    });
    decode_show(&serde_json::to_vec(&body).unwrap()).unwrap()
}

fn answer_list(rt: &mut Runtime<App>, list: &[u8]) {
    answer(rt, LIST, Ok(list.to_vec()));
}

fn answer_settings(rt: &mut Runtime<App>, show: Option<Show>) {
    let mut show = Some(show);
    rt.update(|s, _| reads::answer_settings_for_test(s, show.take().unwrap()));
    settle(rt);
}

fn answer_status(rt: &mut Runtime<App>, state: Option<&str>) {
    rt.update(|s, _| reads::answer_status_for_test(s, state));
    settle(rt);
}

/// Answers each read of the opening: every sandbox offered, no server in the
/// settings, the recorded overview, and settings changes needing approval.
fn answer_all(rt: &mut Runtime<App>) {
    answer_list(rt, RECORDED);
    answer_settings(rt, Some(show_of(&[])));
    answer(rt, "connections.overview", overview(Vec::new()));
    answer_status(rt, Some("stamped"));
}

/// The daemon link becomes another one, or goes.
fn relink(rt: &mut Runtime<App>, link: Option<u64>) {
    rt.update(|s, _| {
        Shown::quiet(&mut s.data.connections).adding.link_for_test = link;
    });
    settle(rt);
}

/// A window on the empty stdio form, reached `by`, every read answered.
fn on_form(by: By) -> Runtime<App> {
    let mut rt = program_window();
    open(&mut rt);
    settle(&mut rt);
    answer_all(&mut rt);
    by.press(&mut rt, keys::STDIO);
    wait(&mut rt, "the form shows", |rt| {
        shown(rt) == Some(Stdio::Form) && rect_of(rt, keys::PROGRAM_NAME).is_some()
    });
    rt
}

/// The same with a name and a program that core lets be reviewed.
fn filled() -> Runtime<App> {
    let mut rt = on_form(By::Pointer);
    type_into(&mut rt, keys::PROGRAM_NAME, "Notes index");
    type_into(&mut rt, keys::PROGRAM, "notes-index");
    assert!(program(&rt).may_review());
    rt
}

/// The stdio side of the dialog on top in the first window.
fn program(rt: &Runtime<App>) -> &Program {
    &opened(rt).expect("the dialog is open").stdio
}

fn shown(rt: &Runtime<App>) -> Option<Stdio> {
    opened(rt)?.stdio.page()
}

/// The program every test here saves: its slug and the plan's digest.
const SLUG: &str = "notes-index";
const PLAN: &str = "sha256:1111111111111111111111111111111111111111111111111111111111111111";

/// Every write that left the window, and the reads a save makes, by kind.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Sent {
    creates: usize,
    plans: usize,
    applies: usize,
    discards: usize,
    /// The settings read after an apply without an answer.
    shows: usize,
    /// The reads of the plan after the link was lost.
    plan_gets: usize,
    installs: usize,
}

fn writes(creates: usize, plans: usize, applies: usize, discards: usize) -> Sent {
    Sent {
        creates,
        plans,
        applies,
        discards,
        ..Sent::default()
    }
}

/// Every call the Settings driver was handed, oldest first.
fn settings_calls(rt: &Runtime<App>) -> Vec<Settings> {
    rt.state.settings_safety.calls.clone().unwrap_or_default()
}

fn sent_so_far(rt: &Runtime<App>) -> Sent {
    let calls = settings_calls(rt);
    let count_of = |is: fn(&Settings) -> bool| calls.iter().filter(|call| is(call)).count();
    Sent {
        creates: count("apikey.create"),
        plans: count_of(|call| matches!(call, Settings::UndoPlan { .. })),
        applies: count_of(|call| matches!(call, Settings::Apply { .. })),
        discards: count_of(|call| matches!(call, Settings::Discard(_))),
        shows: count_of(|call| matches!(call, Settings::Shows { .. })),
        plan_gets: asked(rt, "config.plan_get"),
        installs: count("connections.add_mcp"),
    }
}

/// The one edit of the last plan asked for: its path and the entry it sets.
fn planned_edit(rt: &Runtime<App>) -> (String, Value) {
    let last = settings_calls(rt)
        .into_iter()
        .rev()
        .find_map(|call| match call {
            Settings::UndoPlan { edits, .. } => Some(edits),
            _ => None,
        })
        .expect("a plan was asked for");
    let [edit] = last.as_slice() else {
        panic!("one edit: {last:?}");
    };
    assert_eq!(edit.module_id, "mcp-stdio-adapter");
    assert_eq!(edit.project_id, None);
    match &edit.action {
        EditAction::Set(value) => (edit.path.clone(), value.clone()),
        EditAction::Remove => panic!("a new entry is set"),
    }
}

/// The record a plan shows in place of the vault reference `id`.
fn hidden(id: &str) -> Value {
    use sha2::Digest as _;
    let envelope =
        json!({ "domain": "subc-config/value", "value": { "vault_ref": id }, "version": 1 });
    let digest = sha2::Sha256::digest(serde_jcs::to_vec(&envelope).unwrap());
    json!({ "kind": "redacted", "digest": format!("sha256:{digest:x}"), "redacted": true })
}

/// The recorded edit plan, as Subconscious would make it for the new entry
/// `entry`: a row for each single value, a vault reference as its digest.
fn plan_for(entry: &Value) -> PlanView {
    fn rows(path: String, value: &Value, out: &mut Vec<Value>) {
        if let Some(object) = value.as_object()
            && !object.contains_key("vault_ref")
        {
            for (name, value) in object {
                rows(format!("{path}/{name}"), value, out);
            }
            return;
        }
        let new = match value.get("vault_ref").and_then(Value::as_str) {
            Some(id) => hidden(id),
            None => json!({ "kind": "value", "value": value }),
        };
        out.push(json!({
            "apply": "live", "module_id": "mcp-stdio-adapter", "new": new, "new_source": "user",
            "old": { "kind": "value", "value": null }, "old_source": "default",
            "path": path, "project_id": null, "reasons": [],
        }));
    }
    let sample: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/config-settings-v1/pending-edit-plan.json"
    ))
    .unwrap();
    let mut view = sample["reply"]["view"].clone();
    view["digest"] = json!(PLAN);
    let mut fields = Vec::new();
    rows(format!("/servers/{SLUG}"), entry, &mut fields);
    let changes = &mut view["plan"]["changeset"];
    changes["fields"] = json!(fields);
    changes["apply_plan"]["edit_plan"]["write_back"][0]["module_id"] = json!("mcp-stdio-adapter");
    let reply = json!({ "op": "config.plan", "view": view });
    decode_plan(&serde_json::to_vec(&reply).unwrap()).unwrap()
}

/// The plan of exactly the edit the last plan was asked for.
fn exact_plan(rt: &Runtime<App>) -> Planned {
    Planned::Plans(vec![plan_for(&planned_edit(rt).1)])
}

/// Answers the last plan asked for with `answer`, as Settings' driver does.
fn answer_plan(rt: &mut Runtime<App>, answer: Planned) {
    let press = settings_calls(rt)
        .into_iter()
        .rev()
        .find_map(|call| match call {
            Settings::UndoPlan { press, .. } => Some(press),
            _ => None,
        })
        .expect("a plan was asked for");
    let mut answer = Some(answer);
    rt.update(|s, _| {
        reads::planned(&mut s.data, press, answer.take().unwrap());
        s.wake_for_poll();
    });
    settle(rt);
}

/// Answers the last apply with `answer`.
fn answer_apply(rt: &mut Runtime<App>, answer: Answer) {
    let (press, digest) = settings_calls(rt)
        .into_iter()
        .rev()
        .find_map(|call| match call {
            Settings::Apply { press, digest } => Some((press, digest)),
            _ => None,
        })
        .expect("a plan was applied");
    assert_eq!(digest, PLAN);
    let mut answer = Some(answer);
    rt.update(|s, _| {
        reads::applied(&mut s.data, press, &digest, answer.take().unwrap());
        s.wake_for_poll();
    });
    settle(rt);
}

/// Answers the last read of the settings a lost apply asked for.
fn answer_lost_apply(rt: &mut Runtime<App>, show: Option<Show>) {
    let serial = settings_calls(rt)
        .into_iter()
        .rev()
        .find_map(|call| match call {
            Settings::Shows { serial, modules } => {
                assert_eq!(modules, ["mcp-stdio-adapter"]);
                Some(serial)
            }
            _ => None,
        })
        .expect("the settings were read");
    let mut shows = Some(match show {
        Some(show) => Ok([("mcp-stdio-adapter".to_owned(), show)].into()),
        None => Err("no answer".to_owned()),
    });
    rt.update(|s, _| {
        reads::shown(&mut s.data, serial, shows.take().unwrap());
        s.wake_for_poll();
    });
    settle(rt);
}

/// The adapter's settings holding exactly `entry` under the tests' slug.
fn show_entry(entry: &Value) -> Show {
    show_with([(SLUG.to_owned(), entry.clone())].into_iter().collect())
}

/// Continue on a form that may be reviewed.
fn to_review(rt: &mut Runtime<App>, by: By) {
    by.press(rt, keys::CONTINUE);
    wait(rt, "the review shows", |rt| {
        shown(rt) == Some(Stdio::Review) && rect_of(rt, keys::SAVE_PROGRAM).is_some()
    });
}

/// A window on the review of `notes-index`, with nothing sent but reads.
fn reviewed(by: By) -> Runtime<App> {
    let mut rt = filled();
    to_review(&mut rt, by);
    rt
}

/// The same with the variables `names`, each a secret.
fn reviewed_with_secrets(names: &[&str]) -> Runtime<App> {
    let mut rt = filled();
    add_secrets(&mut rt, names);
    to_review(&mut rt, By::Pointer);
    rt
}

/// Adds a secret variable for each of `names`, each with a value of its own
/// that starts with the sentinel.
fn add_secrets(rt: &mut Runtime<App>, names: &[&str]) {
    for name in names {
        press(rt, keys::ADD_VARIABLE);
        let id = program(rt).fields.last().unwrap().id;
        type_into(rt, &keys::variable_name(id), name);
        let value = format!("{SENTINEL}-{name}");
        paste_into(rt, &keys::variable_value(id, true), &value);
    }
    settle(rt);
}

/// The vault's id of the key it keeps for the variable `name`.
fn key_id(name: &str) -> String {
    format!("apikey:mcp-env-{SLUG}:{name}")
}

/// The vault kept the key of the variable `name`.
fn key_kept(name: &str) -> Result<Vec<u8>, CallError> {
    body(json!({ "result": { "id": key_id(name), "incarnation": INCARNATION } }))
}

/// The vault's list with a key for each of `names`.
fn vault_lists(names: &[&str]) -> Result<Vec<u8>, CallError> {
    let rows: Vec<Value> = names
        .iter()
        .map(|name| {
            json!({
                "groups": [], "id": key_id(name), "incarnation": INCARNATION, "kind": "api_key",
                "name": key_id(name), "permissions": [], "setup": [], "status": { "state": "ok" },
            })
        })
        .collect();
    body(json!({ "result": { "rows": rows } }))
}

/// What is said of the review's variable at `index`, under it.
fn said_of(rt: &Runtime<App>, index: usize) -> Option<String> {
    element(rt, &format!("add-server-review-variable-{index}-said")).and_then(|e| e.text)
}

/// Empties a field the way the person would, and tells its page.
fn retype(rt: &mut Runtime<App>, field: &str, text: &str) {
    let control = field.to_owned();
    rt.update(move |_, tx| crate::ui::focus(tx, control));
    rt.frame(0.);
    rt.key(KeyEvent {
        key: Key::Text("a".into()),
        mods: Mods {
            cmd: true,
            ctrl: !cfg!(target_os = "macos"),
            logo: cfg!(target_os = "macos"),
            ..Mods::default()
        },
    });
    rt.frame(0.);
    if text.is_empty() {
        key(rt, Key::Backspace);
    } else {
        key(rt, Key::Text(text.into()));
    }
}
