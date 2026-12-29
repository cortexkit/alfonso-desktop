//! The Catalog's side of a program on this computer that CortexKit installed,
//! and the change of its sandbox, in a settled window. The adapter of local
//! programs and Service Connections are played by the stand-in of the other
//! tests and the settings by `reads::Calls`, so every read and write that
//! leaves the window is counted. The adapter's list and the program's tools
//! are the recorded ones, or made from them.

use alfonso_core::panes::catalog::add_server::stdio::side::{self as rules, Found, Progress};
use alfonso_core::panes::catalog::{Chip, Pick};
use alfonso_core::panes::connections::tools as tool_rules;
use alfonso_core::panes::plan_change::APPLYING;
use alfonso_core::panes::settings::safety::{self, Answer};
use alfonso_core::panes::settings::words as settings_words;
use alfonso_core::wire::mcp_adapter::stand_ins::with_status;

use super::super::super::server_scenes as scenes;
use super::super::holds::{B, in_b};
use super::pages::{SIZES, every_dialog_fits, within};
use super::*;
use crate::dialog::one_holder;
use crate::panes::catalog::side::program::{
    accept_key, box_key, cancel_key, change_key, check_key, confirm_key, remove_key, retry_key,
    sandbox_again_key, settings_again_key, settings_key, tools_key,
};
use crate::source::connections::add_server::stdio::side as source;

mod accepting;
mod changing;
mod removing;
mod settling;

const ID: &str = "plugin-added__notes";
const JOURNAL: &str = "/Users/sam/Projects/journal";
const FOLDER: &str = "/Users/sam/Projects/notes";
const GENERATION: u64 = 12;
const TOOLS: &str = "connections.tools";
const REHOLD: &str = include_str!("../../../../../fixtures/connections-local-mcp-v1.6/rehold.json");
const ERRORS: &str =
    include_str!("../../../../../fixtures/connections-local-mcp-v1.6/start-errors.json");

/// The overview with the recorded program's row under the server `notes`,
/// with the members of `more`.
fn overview_with(more: &Value) -> Result<Vec<u8>, CallError> {
    let mut body: Value = serde_json::from_str(super::super::local::LOCAL).unwrap();
    let row = &mut body["connections"][0];
    for (member, value) in [
        ("connection_id", json!(ID)),
        ("plugin", json!("@local/plugin-notes")),
        ("server", json!("notes")),
        ("name", json!("Notes index")),
        ("command", json!("notes-index")),
        ("args", json!(["--local"])),
    ] {
        row[member] = value;
    }
    for (member, value) in more.as_object().unwrap() {
        row[member] = value.clone();
    }
    // Another state of the overview has another digest.
    body["digest"] = json!(format!("sha256:{:064x}", more.to_string().len()));
    self::body(body)
}

/// The recorded list with the server `notes` in this sandbox.
fn list_with(access: &str, folders: &[&str]) -> Vec<u8> {
    let mut list: Value = serde_json::from_slice(RECORDED).unwrap();
    assert_eq!(list["rows"][1]["id"], "mcp:notes");
    list["rows"][1]["access"] =
        json!({ "effective": access, "folders": folders, "working_folder": FOLDER });
    serde_json::to_vec(&list).unwrap()
}

/// The settings entry of `notes`, with a member this app never writes.
fn entry(access: &str, folders: &[&str]) -> Value {
    let mut entry = json!({
        "command": "notes-index",
        "args": ["--local"],
        "env": { "TOKEN": { "credential_ref": { "vault_ref": "apikey:mcp-env-notes:TOKEN" } } },
        "access": access,
        "cwd": FOLDER,
        "idle_ttl_ms": 60_000,
    });
    if !folders.is_empty() {
        entry["folders"] = json!(folders);
    }
    entry
}

/// The adapter's settings at `generation` holding `entry`, with the members
/// of `more`.
fn settings(generation: u64, entry: &Value, more: &Value) -> Show {
    let servers = json!({ "issue-tracker": { "command": "tracker" }, "notes": entry });
    let mut body = json!({
        "base_generation": generation,
        "effective": { "servers": servers },
        "layers": [{ "document": { "servers": servers }, "layer": "user" }],
        "module_id": "mcp-stdio-adapter",
        "op": "config.show",
        "sources": {},
        "stamped": true,
    });
    for (member, value) in more.as_object().unwrap() {
        body[member] = value.clone();
    }
    decode_show(&serde_json::to_vec(&body).unwrap()).unwrap()
}

/// The entry the recorded list's row stands for: the internet on, and both
/// folders.
fn online() -> Value {
    entry("folders_internet", &[FOLDER, JOURNAL])
}

fn answer_show(rt: &mut Runtime<App>, show: Option<Show>) {
    let mut show = Some(show);
    rt.update(|s, _| source::answer_settings_for_test(s, show.take().unwrap()));
    settle(rt);
}

/// The recorded tools of `case`.
fn tools_of(case: &str) -> Result<Vec<u8>, CallError> {
    let recorded: Value = serde_json::from_str(REHOLD).unwrap();
    body(recorded[case].clone())
}

/// A window on the side of the installed program, with the overview's row
/// holding `row` answered and nothing else.
fn picked(row: &Value) -> Runtime<App> {
    let mut rt = program_window();
    rt.update(|s, _| {
        let (_, scene) = crate::scene_table::picture_scenes()
            .iter()
            .find(|(name, _)| *name == "catalog-mcp-servers")
            .expect("the Catalog's picture");
        scene(s);
        let catalog = &mut s.windows.first_mut().panes.catalog;
        catalog.chip = Chip::McpServers;
        catalog.pick = Some(Pick::LocalServer(ID.into()));
    });
    settle(&mut rt);
    answer(&mut rt, "connections.overview", overview_with(row));
    rt
}

/// The same with every read answered: the recorded list, `show` and the
/// tools as they were before the program changed.
fn side_with(list: &[u8], show: Show) -> Runtime<App> {
    let mut rt = picked(&json!({}));
    answer(&mut rt, TOOLS, tools_of("tools_before"));
    answer_list(&mut rt, list);
    answer_show(&mut rt, Some(show));
    rt
}

fn side() -> Runtime<App> {
    side_with(RECORDED, settings(GENERATION, &online(), &json!({})))
}

/// The number of the pane that shows the side.
fn pane(rt: &Runtime<App>) -> u64 {
    rt.state
        .shown_panes(crate::state::FIRST)
        .into_iter()
        .find(|(_, component)| *component == crate::views::Component::Package)
        .expect("the side shows")
        .0
}

/// How often the list, the settings and the program's tools were read.
fn read(rt: &Runtime<App>) -> [usize; 3] {
    [lists(), asked(rt, "config.show"), count(TOOLS)]
}

/// The adapter's watch says once more that its list changed.
fn event(rt: &mut Runtime<App>) {
    rt.update(|s, _| reads::changed_for_test(s));
    settle(rt);
}

/// Answers the read of the list numbered `nth` among those that wait.
fn answer_nth_list(rt: &mut Runtime<App>, nth: usize, list: &[u8]) {
    let mut reply = Some(Ok(list.to_vec()));
    rt.update(|s, _| {
        let reply = reply.take().unwrap();
        assert!(crate::source::connections::answer_nth_held_for_test(
            s, LIST, nth, reply
        ));
    });
    settle(rt);
}

/// Nothing was asked of the settings but reads, and Service Connections was
/// asked for nothing but its overview, the tools and the rules.
fn nothing_written(rt: &Runtime<App>) {
    assert!(settings_calls(rt).is_empty(), "{:?}", settings_calls(rt));
    let other = SENT.with_borrow(|sent| {
        sent.iter()
            .filter(|body| {
                !["connections.overview", TOOLS, "policies.list"]
                    .contains(&body["method"].as_str().unwrap_or(""))
                    && body["op"] != "connectors.list"
            })
            .count()
    });
    assert_eq!(other, 0);
    assert!(VAULT.with_borrow(Vec::is_empty));
}

fn on(rt: &Runtime<App>, key: &str) -> bool {
    element(rt, key).is_some_and(|e| e.focusable && !e.disabled)
}

/// Change sandbox… pressed and its read answered: the page over the online
/// entry, in settings with the members of `more`.
fn open_change(more: &Value) -> Runtime<App> {
    let mut rt = side_with(RECORDED, settings(GENERATION, &online(), more));
    let button = change_key(pane(&rt));
    press(&mut rt, &button);
    settle(&mut rt);
    answer_show(&mut rt, Some(settings(GENERATION, &online(), more)));
    assert!(on(&rt, &keys::sandbox(Access::Full)));
    rt
}

/// Opens the dialog again over the online entry.
fn reopen(rt: &mut Runtime<App>) {
    let button = change_key(pane(rt));
    press(rt, &button);
    settle(rt);
    answer_show(rt, Some(settings(GENERATION, &online(), &json!({}))));
}

/// The review of turning the internet off.
fn on_review() -> Runtime<App> {
    let mut rt = open_change(&json!({}));
    press(&mut rt, &keys::sandbox(Access::FoldersOffline));
    press(&mut rt, keys::SANDBOX_DONE);
    settle(&mut rt);
    assert!(on(&rt, keys::APPLY_SANDBOX));
    rt
}

/// The same with Apply and restart pressed, and its plan asked for.
fn pressed() -> Runtime<App> {
    let mut rt = on_review();
    press(&mut rt, keys::APPLY_SANDBOX);
    settle(&mut rt);
    assert_eq!(sent_so_far(&rt), writes(0, 1, 0, 0));
    rt
}

/// The same with the plan, which has the members of `more`, being applied.
fn applying(more: &Value) -> Runtime<App> {
    let mut rt = pressed();
    let plan = plan_of(&rt, &online(), more);
    answer_sandbox_plan(&mut rt, Planned::Plans(vec![plan]));
    assert_eq!(sent_so_far(&rt), writes(0, 1, 1, 0));
    rt
}

/// The sandbox picked in the open change.
fn picked_access(rt: &Runtime<App>) -> Option<Access> {
    source::sides(&rt.state).sandbox()?.picked()
}

type Bases = std::collections::BTreeMap<String, u64>;

/// The last plan asked for: the generation it is against, and each edit's
/// path with the value it sets, or none where it removes.
fn edits_asked(rt: &Runtime<App>) -> (Bases, Vec<(String, Option<Value>)>) {
    let (bases, edits) = settings_calls(rt)
        .into_iter()
        .rev()
        .find_map(|call| match call {
            Settings::UndoPlan { bases, edits, .. } => Some((bases, edits)),
            _ => None,
        })
        .expect("a plan was asked for");
    let edits = edits
        .into_iter()
        .map(|edit| {
            assert_eq!(edit.module_id, "mcp-stdio-adapter");
            assert_eq!(edit.project_id, None);
            let value = match edit.action {
                EditAction::Set(value) => Some(value),
                EditAction::Remove => None,
            };
            (edit.path, value)
        })
        .collect();
    (bases, edits)
}

/// The plan Subconscious would make of the last edits asked for, over
/// `before`, with the members of `more`: a row for each member that changes.
fn plan_of(rt: &Runtime<App>, before: &Value, more: &Value) -> PlanView {
    let value = |value: &Value| json!({ "kind": "value", "value": value });
    let rows: Vec<Value> = edits_asked(rt)
        .1
        .into_iter()
        .filter_map(|(path, new)| {
            let member = path.rsplit('/').next().unwrap();
            let old = before.get(member).cloned().unwrap_or_default();
            let new = new.unwrap_or_default();
            (old != new).then(|| {
                json!({
                    "apply": "live", "module_id": "mcp-stdio-adapter", "new": value(&new),
                    "new_source": "user", "old": value(&old), "old_source": "user",
                    "path": path, "project_id": null, "reasons": [],
                })
            })
        })
        .collect();
    let mut view = json!({
        "base_revision": GENERATION,
        "digest": PLAN,
        "plan": { "changeset": { "apply_plan": {}, "fields": rows } },
        "unstamped": false,
    });
    for (member, value) in more.as_object().unwrap() {
        view[member] = value.clone();
    }
    let reply = json!({ "op": "config.plan", "view": view });
    decode_plan(&serde_json::to_vec(&reply).unwrap()).unwrap()
}

/// Hands `give` the last call of the press that `find` finds, as Settings'
/// driver does its answer.
fn hand<T>(
    rt: &mut Runtime<App>,
    find: impl Fn(Settings) -> Option<T>,
    give: impl FnOnce(&mut App, T),
) {
    let call = settings_calls(rt)
        .into_iter()
        .rev()
        .find_map(find)
        .expect("the call was made");
    let mut both = Some((give, call));
    rt.update(|s, _| {
        let (give, call) = both.take().unwrap();
        give(s, call);
        s.wake_for_poll();
    });
    settle(rt);
}

fn answer_sandbox_plan(rt: &mut Runtime<App>, answer: Planned) {
    hand(
        rt,
        |call| match call {
            Settings::UndoPlan { press, .. } => Some(press),
            _ => None,
        },
        |s, press| source::planned(&mut s.data, press, answer),
    );
}

fn answer_sandbox_apply(rt: &mut Runtime<App>, answer: Answer) {
    hand(
        rt,
        |call| match call {
            Settings::Apply { press, digest } => {
                assert_eq!(digest, PLAN);
                Some(press)
            }
            _ => None,
        },
        |s, press| source::applied(&mut s.data, press, answer),
    );
}

/// Answers the read of the settings that tells what became of a lost apply.
fn answer_settling(rt: &mut Runtime<App>, show: Option<Show>) {
    let shows = match show {
        Some(show) => Ok([("mcp-stdio-adapter".to_owned(), show)].into()),
        None => Err("no answer".to_owned()),
    };
    hand(
        rt,
        |call| match call {
            Settings::Shows { serial, modules } => {
                assert_eq!(modules, ["mcp-stdio-adapter"]);
                Some(serial)
            }
            _ => None,
        },
        |s, check| source::settled(&mut s.data, check, shows),
    );
}

/// Answers the read of the change's own plan.
fn find(rt: &mut Runtime<App>, found: Found) {
    rt.update(|s, _| source::answer_plan_get_for_test(s, found));
    settle(rt);
}

const ONLINE: &str = "Write to selected folders \u{b7} internet on";
const OFFLINE: &str = "Write to selected folders \u{b7} internet off";

#[test]
fn a_ready_program_waits_for_its_first_tool_list_before_claiming_it_is_idle() {
    let mut rt = picked(&json!({}));
    answer_list(&mut rt, RECORDED);
    answer_show(&mut rt, Some(settings(GENERATION, &online(), &json!({}))));
    assert_eq!(read(&rt), [1, 1, 1]);
    assert!(shows(&rt, ONLINE));
    assert!(!shows(&rt, "Tools on this computer"));
    assert!(
        !shows(&rt, "Starts when a Fonso uses it"),
        "the tools call is still out"
    );
    assert!(shows(&rt, "Checking for tools…"));
    answer(&mut rt, TOOLS, tools_of("tools_before"));
    assert!(shows(&rt, "Starts when a Fonso uses it"));
    assert!(shows(&rt, "Read note"));
    assert!(!shows(&rt, "Checking for tools…"));
    assert_eq!(read(&rt), [1, 1, 1]);
    nothing_written(&rt);
}

#[test]
fn the_side_shows_the_adapters_own_row() {
    let mut rt = picked(&json!({}));
    assert_eq!(read(&rt), [1, 1, 1], "each is read once");
    assert_eq!(asked(&rt, "connectors.watch"), 0, "not known to be served");
    assert!(
        shows(&rt, rules::READING),
        "nothing is said before it answers"
    );
    assert!(!shows(&rt, ONLINE));
    answer(&mut rt, TOOLS, tools_of("tools_before"));
    answer_list(&mut rt, RECORDED);
    assert_eq!(asked(&rt, "connectors.watch"), 1);
    answer_show(&mut rt, Some(settings(GENERATION, &online(), &json!({}))));
    for words in [
        "Notes index",
        "notes-index --local",
        "Starts when a Fonso uses it",
        ONLINE,
        "Everything except keys, logins and CortexKit\u{2019}s data.",
        &format!("{FOLDER}, {JOURNAL}, its temporary folder and its package cache."),
        "Tools on this computer",
        "Read note",
    ] {
        assert!(shows(&rt, words), "{words}");
    }
    let change = element(&rt, &change_key(pane(&rt))).unwrap();
    assert_eq!(change.label.as_deref(), Some(rules::CHANGE));
    assert!(change.focusable && !change.disabled);
    assert!(element(&rt, &retry_key(pane(&rt))).is_none());
    assert_eq!(read(&rt), [1, 1, 1], "an answer asks for nothing more");
    nothing_written(&rt);
}

#[test]
fn each_event_of_the_watch_reads_the_list_again_and_only_the_newest_answer_counts() {
    let mut rt = side();
    event(&mut rt);
    assert_eq!(read(&rt), [2, 2, 1]);
    assert!(shows(&rt, ONLINE), "it stays until the newer read answers");
    event(&mut rt);
    assert_eq!(read(&rt), [3, 3, 1]);
    // The older of the two answers after the newer one was sent.
    answer_nth_list(&mut rt, 0, &list_with("full", &[]));
    assert!(shows(&rt, ONLINE), "an older read changes nothing");
    answer_nth_list(&mut rt, 0, &list_with("folders_offline", &[FOLDER]));
    assert!(shows(&rt, OFFLINE));
    assert_eq!(read(&rt), [3, 3, 1]);

    // Another event, whose list comes back only after the link changed.
    event(&mut rt);
    assert_eq!(read(&rt), [4, 4, 1]);
    relink(&mut rt, Some(2));
    assert_eq!(read(&rt)[..2], [5, 5], "both are read on the new link");
    assert!(shows(&rt, rules::READING), "nothing of the old link shows");
    answer_nth_list(&mut rt, 0, &list_with("full", &[]));
    assert!(
        shows(&rt, rules::READING),
        "the old link's answer is dropped"
    );
    answer_nth_list(&mut rt, 0, RECORDED);
    assert!(shows(&rt, ONLINE));

    // Without a link nothing is read, and nothing is said to be current.
    relink(&mut rt, None);
    assert_eq!(read(&rt)[..2], [5, 5]);
    assert!(!shows(&rt, ONLINE));
    assert!(!on(&rt, &change_key(pane(&rt))));
    nothing_written(&rt);
}

#[test]
fn a_missing_repeated_or_unreadable_row_shows_no_sandbox_and_try_again_reads_once_more() {
    let list: Value = serde_json::from_slice(RECORDED).unwrap();
    let mut missing = list.clone();
    missing["rows"].as_array_mut().unwrap().remove(1);
    let mut repeated = list.clone();
    let twice = list["rows"][1].clone();
    repeated["rows"].as_array_mut().unwrap().push(twice);
    let mut unreadable = list.clone();
    unreadable["rows"][1]["access"] = json!("full");
    for (by, body) in [
        (By::Pointer, Some(missing)),
        (By::Keyboard, Some(repeated)),
        (By::Pointer, Some(unreadable)),
        (By::Keyboard, None),
    ] {
        let mut rt = picked(&json!({}));
        match &body {
            Some(body) => answer_list(&mut rt, &serde_json::to_vec(body).unwrap()),
            None => answer(&mut rt, LIST, lost()),
        }
        answer_show(&mut rt, Some(settings(GENERATION, &online(), &json!({}))));
        assert!(shows(&rt, rules::UNREAD), "{body:?}");
        for never in [ONLINE, OFFLINE, "No sandbox \u{b7} runs as you"] {
            assert!(!shows(&rt, never), "{body:?}: {never}");
        }
        assert!(!on(&rt, &change_key(pane(&rt))));
        let before = read(&rt);
        let button = sandbox_again_key(pane(&rt));
        by.press(&mut rt, &button);
        settle(&mut rt);
        assert_eq!(read(&rt), [before[0] + 1, before[1], before[2]], "{by:?}");
        answer_list(&mut rt, RECORDED);
        assert!(shows(&rt, ONLINE), "{by:?}");
        nothing_written(&rt);
    }
}

#[test]
fn a_failed_start_says_why_and_retry_asks_for_the_tools_once_more() {
    for by in [By::Pointer, By::Keyboard] {
        let refused = with_status("refused", Some("cwd_outside_folders"));
        let mut rt = side_with(&refused, settings(GENERATION, &online(), &json!({})));
        let pane = pane(&rt);
        assert!(shows(
            &rt,
            "The server didn\u{2019}t start. Its working folder is outside the folders it can write to."
        ));
        let folder = rt
            .elements()
            .into_iter()
            .any(|e| e.label.as_deref() == Some(&format!("Working folder: {FOLDER}")));
        assert!(folder, "the folder is named beside it");
        let change = element(&rt, &change_key(pane)).unwrap();
        assert_eq!(change.label.as_deref(), Some(rules::REVIEW));

        // The tools were read well before, and are asked for all the same.
        assert_eq!(read(&rt), [1, 1, 1]);
        by.press(&mut rt, &retry_key(pane));
        settle(&mut rt);
        assert_eq!(read(&rt), [1, 1, 2], "{by:?}");
        by.press(&mut rt, &retry_key(pane));
        settle(&mut rt);
        assert_eq!(read(&rt), [1, 1, 2], "{by:?}: one read at a time");
        answer(&mut rt, TOOLS, tools_of("tools_before"));
        by.press(&mut rt, &retry_key(pane));
        settle(&mut rt);
        assert_eq!(read(&rt), [1, 1, 3], "{by:?}: a fresh press asks again");
        nothing_written(&rt);

        // The other button only opens the page.
        by.press(&mut rt, &change_key(pane));
        wait(&mut rt, "the dialog opens", |rt| opened(rt).is_some());
        settle(&mut rt);
        nothing_written(&rt);
    }
}

#[test]
fn a_computer_without_a_sandbox_offers_nothing_to_change() {
    let mut list: Value = serde_json::from_slice(NO_SANDBOX).unwrap();
    list["rows"][1]["access"] = json!({ "effective": "full", "folders": [] });
    list["rows"][1]["status"] = json!({ "state": "running" });
    let show = settings(GENERATION, &entry("full", &[]), &json!({}));
    let rt = side_with(&serde_json::to_vec(&list).unwrap(), show);
    for words in [
        "Running",
        "No sandbox \u{b7} runs as you",
        choices::RUNS_AS_YOU,
    ] {
        assert!(shows(&rt, words), "{words}");
    }
    assert!(element(&rt, &change_key(pane(&rt))).is_none());
    nothing_written(&rt);
}

#[test]
fn while_the_settings_hold_another_sandbox_the_adapters_stays_and_change_waits() {
    let mut rt = side_with(
        RECORDED,
        settings(GENERATION, &entry("full", &[]), &json!({})),
    );
    assert!(shows(&rt, ONLINE), "the adapter's row is the current one");
    assert!(shows(&rt, rules::NOT_LOADED));
    assert!(!on(&rt, &change_key(pane(&rt))));
    let press_at = rect_of(&rt, &change_key(pane(&rt))).unwrap();
    click(&mut rt, press_at);
    settle(&mut rt);
    assert!(opened(&rt).is_none(), "a disabled button opens nothing");

    event(&mut rt);
    answer_list(&mut rt, &list_with("full", &[]));
    answer_show(
        &mut rt,
        Some(settings(GENERATION, &entry("full", &[]), &json!({}))),
    );
    assert!(!shows(&rt, rules::NOT_LOADED));
    assert!(shows(&rt, "No sandbox \u{b7} runs as you"));
    assert!(on(&rt, &change_key(pane(&rt))));
    nothing_written(&rt);
}

#[test]
fn a_change_made_outside_the_app_is_said_to_wait_as_soon_as_the_settings_say_so() {
    let mut rt = side();
    let before = read(&rt);
    rt.update(|s, _| {
        source::settings_changed(&mut s.data, Some("another-module"));
        s.wake_for_poll();
    });
    settle(&mut rt);
    assert_eq!(read(&rt), before, "another module's settings");
    rt.update(|s, _| {
        source::settings_changed(&mut s.data, Some("mcp-stdio-adapter"));
        s.wake_for_poll();
    });
    settle(&mut rt);
    assert_eq!(read(&rt), [before[0], before[1] + 1, before[2]]);
    answer_show(
        &mut rt,
        Some(settings(
            GENERATION,
            &online(),
            &json!({ "pending_plan": PLAN }),
        )),
    );
    assert!(shows(&rt, rules::PENDING));
    assert!(
        shows(&rt, ONLINE),
        "the adapter's row is still the current one"
    );
    nothing_written(&rt);
}

#[test]
fn settings_that_cant_be_read_are_said_and_read_again_at_try_again() {
    let mut rt = picked(&json!({}));
    answer_list(&mut rt, RECORDED);
    answer_show(&mut rt, None);
    assert!(shows(&rt, ONLINE));
    assert!(shows(&rt, rules::SETTINGS_UNREAD));
    assert!(!on(&rt, &change_key(pane(&rt))));
    let before = read(&rt);
    let button = settings_again_key(pane(&rt));
    press(&mut rt, &button);
    settle(&mut rt);
    assert_eq!(read(&rt), [before[0], before[1] + 1, before[2]]);
    answer_show(&mut rt, Some(settings(GENERATION, &online(), &json!({}))));
    assert!(!shows(&rt, rules::SETTINGS_UNREAD));
    assert!(on(&rt, &change_key(pane(&rt))));
}

#[test]
fn the_tools_wait_for_a_review_only_when_the_program_changed_and_some_are_held() {
    // A sandbox change alone says nothing of the tools.
    let mut rt = side();
    event(&mut rt);
    answer_list(&mut rt, &list_with("folders_offline", &[FOLDER]));
    assert!(!shows(&rt, rules::TOOLS_WAIT));
    drop(rt);

    let changed = json!({ "state": "degraded", "start_error": "server_changed" });
    for by in [By::Pointer, By::Keyboard] {
        let mut rt = picked(&changed);
        answer_list(&mut rt, RECORDED);
        answer_show(&mut rt, Some(settings(GENERATION, &online(), &json!({}))));
        let pane = pane(&rt);
        assert!(shows(&rt, rules::TOOLS_WAIT));
        assert!(
            element(&rt, &tools_key(pane)).is_none(),
            "no tool is known to be held"
        );
        // Two held tools are reviewed together.
        answer(&mut rt, TOOLS, tools_of("tools_after"));
        assert!(on(&rt, &tools_key(pane)));
        by.press(&mut rt, &tools_key(pane));
        settle(&mut rt);
        assert!(
            crate::dialog::approve_tools::top(&rt.state, crate::state::FIRST).is_some(),
            "{by:?}"
        );
        nothing_written(&rt);
        drop(rt);

        // One is reviewed in its own row, whatever the search hid.
        let mut rt = picked(&changed);
        answer_list(&mut rt, RECORDED);
        answer_show(&mut rt, Some(settings(GENERATION, &online(), &json!({}))));
        answer(&mut rt, TOOLS, tools_of("tools_after_approval"));
        type_into(&mut rt, &format!("catalog-{pane}-tools-search"), "nothing");
        by.press(&mut rt, &tools_key(pane));
        settle(&mut rt);
        assert!(shows(&rt, "Approve this version of Read note?"), "{by:?}");
        assert!(shows(&rt, tool_rules::APPROVE));
        nothing_written(&rt);
        drop(rt);

        // None held: the sentence stands alone.
        let mut rt = picked(&changed);
        answer(&mut rt, TOOLS, tools_of("tools_before"));
        assert!(shows(&rt, rules::TOOLS_WAIT));
        assert!(element(&rt, &tools_key(pane)).is_none(), "{by:?}");
    }
}

#[test]
fn a_saved_key_that_couldnt_be_read_is_named_by_its_variable() {
    let errors: Value = serde_json::from_str(ERRORS).unwrap();
    let recorded = &errors["credential_unavailable"];
    let mut rt = picked(&json!({
        "state": recorded["state"],
        "start_error": recorded["start_error"],
        "env_var": recorded["env_var"],
    }));
    answer_list(
        &mut rt,
        &with_status("failed", Some("credential_resolution")),
    );
    assert!(shows(
        &rt,
        "This server couldn\u{2019}t read the saved key for FILES_TOKEN."
    ));
    assert!(!shows(&rt, rules::KEY_UNREAD), "said once");
}

/// Out of sight nothing is read, and what was read before counts for
/// nothing once the side shows again.
#[test]
fn nothing_is_read_out_of_sight_and_the_side_starts_over_when_it_shows_again() {
    let mut rt = side();
    let before = read(&rt);
    rt.update(|s, _| {
        s.windows.first_mut().panes.catalog.pick =
            Some(Pick::NotInstalled(super::super::local::NOTES.into()));
    });
    settle(&mut rt);
    assert!(!Shown::peek(&rt.state.program_reads).watching());
    rt.update(|s, _| {
        source::settings_changed(&mut s.data, None);
        s.wake_for_poll();
    });
    event(&mut rt);
    assert_eq!(read(&rt), before);
    rt.update(|s, _| {
        s.windows.first_mut().panes.catalog.pick = Some(Pick::LocalServer(ID.into()));
    });
    settle(&mut rt);
    assert_eq!(read(&rt)[..2], [before[0] + 1, before[1] + 1]);
    assert!(shows(&rt, rules::READING) && !shows(&rt, ONLINE));
    answer_list(&mut rt, &list_with("folders_offline", &[FOLDER]));
    assert!(shows(&rt, OFFLINE));
}

/// A server at an address has none of this: nothing asks the adapter for it.
#[test]
fn a_server_at_an_address_reads_nothing_of_the_adapter() {
    let mut rt = program_window();
    rt.update(|s, _| {
        let (_, scene) = crate::scene_table::picture_scenes()
            .iter()
            .find(|(name, _)| *name == "catalog-mcp-servers-address")
            .expect("the picture of a server at an address");
        scene(s);
    });
    settle(&mut rt);
    assert_eq!((lists(), asked(&rt, "config.show")), (0, 0));
    assert!(!shows(&rt, rules::HEADING.to_uppercase().as_str()));
}

/// The pictures of the dialog and of the side fit, and every control has a
/// spoken name. Tab reaches each control of the dialog, and each on the side.
#[test]
fn every_picture_fits_and_the_keyboard_reaches_every_control() {
    // Which of the two a picture is shows without drawing it.
    let mut told = window_of((980., 640.));
    let (dialogs, sides): (Vec<crate::Scene>, Vec<crate::Scene>) =
        scenes::SCENES.iter().copied().partition(|(_, scene)| {
            told.update(|s, _| {
                *s.windows.first_mut().dialog = None;
                scene(s);
            });
            opened(&told).is_some()
        });
    assert!(dialogs.len() >= 8 && sides.len() >= 8);
    every_dialog_fits(&dialogs, &SIZES);
    for (name, scene) in sides {
        for size in SIZES {
            let mut rt = window_of(size);
            rt.update(|s, _| {
                scene(s);
                if size == SIZES[2] {
                    crate::pane_alone(s, crate::views::Component::Package);
                }
            });
            settle(&mut rt);
            side_fits(&mut rt, name, size);
        }
    }
}

/// The side drawn in `rt` fits its pane, with a name on every control. Tab
/// goes through those of the two pictures that have the most.
fn side_fits(rt: &mut Runtime<App>, name: &str, size: (f32, f32)) {
    let all = rt.elements();
    let side = all
        .iter()
        .position(|e| {
            e.key.as_deref().is_some_and(|key| {
                key.starts_with("catalog-") && key.contains("-program-plugin-added__")
            })
        })
        .unwrap_or_else(|| panic!("{name} at {size:?}: the side is drawn"));
    let [x, _, w, _] = all[side].rect;
    let mut left = std::collections::BTreeSet::new();
    for (at, e) in all.iter().enumerate() {
        if e.exiting || !within(&all, at, side) {
            continue;
        }
        let [start, _, wide, _] = e.rect;
        assert!(
            start >= x - 0.5 && start + wide <= x + w + 0.5,
            "{name} at {size:?}: wider than the side: {:?} {:?}",
            e.key,
            e.text
        );
        if e.focusable {
            assert!(
                e.label.as_ref().is_some_and(|label| !label.is_empty()),
                "{name}: a control with no spoken name: {:?}",
                e.key
            );
            // Only the program's own buttons: the tools' are theirs.
            left.extend(e.key.clone().filter(|key| key.contains("-program-")));
        }
    }
    if ![
        "catalog-mcp-program-refused",
        "catalog-mcp-program-changed",
        "catalog-mcp-program-remove",
        "catalog-mcp-program-accept-rules",
    ]
    .contains(&name)
    {
        return;
    }
    assert!(left.len() >= 2, "{name} at {size:?}: {left:?}");
    let pane = crate::holder::pane_key(pane(rt));
    rt.update(move |_, tx| crate::ui::focus(tx, pane));
    settle(rt);
    for _ in 0..12 {
        if left.is_empty() {
            return;
        }
        key(rt, Key::Tab);
        settle(rt);
        if let Some(e) = rt.elements().into_iter().find(|e| !e.exiting && e.focused)
            && let Some(key) = &e.key
            && left.remove(key)
        {
            let [_, _, wide, high] = e.visible;
            assert!(wide > 0. && high > 0., "{name}: {key} is out of sight");
        }
    }
    panic!("{name} at {size:?}: Tab never reaches {left:?}");
}
