//! A local server's side in the Catalog and the change of its sandbox,
//! without a window. The adapter's list and the overview's rows are the
//! recorded ones, or made from them. The settings reads and plans are written
//! here in the recorded shapes, because no recording holds this module's.

use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::super::choices::RUNS_AS_YOU;
use super::super::form::{DIDNT_START_OUTSIDE, OUTSIDE};
use super::*;
use crate::wire::mcp_adapter::decode_list;
use crate::wire::mcp_adapter::stand_ins::{choice, with_choices, with_status};
use crate::wire::settings::{decode_plan, decode_show};

use Access::{FoldersInternet, FoldersOffline, Full};

mod change;
mod recorded;
mod removal;

const NOTES: &str = "/home/ada/Notes";
const GENERATION: u64 = 12;

// What the reads answer.

fn recorded_list() -> Value {
    serde_json::from_slice(fixture_bytes!("connectors-local-mcp-v1/list.json")).unwrap()
}

fn list_of(body: &Value) -> List {
    decode_list(&serde_json::to_vec(body).unwrap()).unwrap()
}

/// The recorded list with the server `notes` in this sandbox.
fn list_with(access: Access, folders: &[&str]) -> List {
    let mut list = recorded_list();
    assert_eq!(list["rows"][1]["id"], "mcp:notes");
    list["rows"][1]["access"] = json!({ "effective": access.word(), "folders": folders });
    list_of(&list)
}

/// An entry as a person could have written it: with members this app never
/// writes, a plain variable and a kept key.
fn entry_with(access: Access, folders: &[&str]) -> Value {
    let mut entry = json!({
        "command": "notes-index",
        "args": ["--local"],
        "env": {
            "LANG": { "value": "C" },
            "TOKEN": { "credential_ref": { "vault_ref": "apikey:mcp-env-notes:TOKEN" } },
        },
        "access": access.word(),
        "cwd": NOTES,
        "idle_ttl_ms": 60_000,
    });
    if !folders.is_empty() {
        entry["folders"] = json!(folders);
    }
    entry
}

fn without(entry: &Value, member: &str) -> Value {
    let mut entry = entry.clone();
    entry.as_object_mut().unwrap().shift_remove(member).unwrap();
    entry
}

fn with(entry: &Value, member: &str, value: Value) -> Value {
    let mut entry = entry.clone();
    entry[member] = value;
    entry
}

/// The adapter's settings: the entry of `notes` beside another server's.
#[derive(Clone)]
struct Held {
    generation: u64,
    stamped: bool,
    pending: Option<&'static str>,
    own: Option<Value>,
    effective: Option<Value>,
}

impl Held {
    fn new(entry: &Value) -> Self {
        Self {
            generation: GENERATION,
            stamped: true,
            pending: None,
            own: Some(entry.clone()),
            effective: Some(entry.clone()),
        }
    }

    fn show(&self) -> Show {
        let servers = |notes: &Option<Value>| {
            let mut servers = json!({ "issue-tracker": { "command": "tracker" } });
            if let Some(notes) = notes {
                servers["notes"] = notes.clone();
            }
            servers
        };
        let mut body = json!({
            "base_generation": self.generation,
            "effective": { "servers": servers(&self.effective) },
            "layers": [
                { "document": { "servers": {} }, "layer": "default" },
                { "document": { "servers": servers(&self.own) }, "layer": "user" },
            ],
            "module_id": "mcp-stdio-adapter",
            "op": "config.show",
            "sources": {},
            "stamped": self.stamped,
        });
        if let Some(pending) = self.pending {
            body["pending_plan"] = json!(pending);
        }
        decode_show(&serde_json::to_vec(&body).unwrap()).unwrap()
    }
}

/// The overview's row of the server `server`, from the recorded one.
fn overview_row(server: &str) -> Connection {
    let overview: Value =
        serde_json::from_slice(fixture_bytes!("connections-local-mcp-v1.2/overview.json")).unwrap();
    let mut row = overview["connections"][0].clone();
    assert_eq!(row["kind"], "local");
    row["server"] = json!(server);
    row["plugin"] = json!(format!("@local/plugin-{server}"));
    row["connection_id"] = json!(format!("plugin-added__{server}"));
    serde_json::from_value(row).unwrap()
}

fn read_list(sides: &mut Sides, list: Option<&List>) {
    let asked = sides.ask_list();
    sides.list_answered(asked, list);
}

fn read_settings(sides: &mut Sides, show: Option<&Show>) {
    let asked = sides.ask_settings();
    sides.settings_answered(asked, show);
}

/// Both reads answered on the first link.
fn sides(list: &List, held: &Held) -> Sides {
    let mut sides = Sides::default();
    assert_eq!(sides.link_changed(Some(1)), None);
    read_list(&mut sides, Some(list));
    read_settings(&mut sides, Some(&held.show()));
    sides
}

/// The side of the server `notes`, with nothing wrong in the overview.
fn side_of<'a>(sides: &'a Sides, row: &'a Connection) -> Side<'a> {
    sides.side(row, true, None).expect("a local server's side")
}

fn button(sides: &Sides) -> Option<Button> {
    side_of(sides, &overview_row("notes")).change
}

const ENABLED: Option<Button> = Some(Button {
    label: "Change sandbox\u{2026}",
    enabled: true,
});
const DISABLED: Option<Button> = Some(Button {
    label: "Change sandbox\u{2026}",
    enabled: false,
});

/// Opens the dialog of `notes` over the entry `held` has.
fn open(sides: &mut Sides, held: &Held) {
    let Some(Request::ReadSettings(asked)) = sides.open("notes") else {
        panic!("Change sandbox… reads the settings");
    };
    assert!(sides.sandbox().is_none(), "the page waits for that read");
    assert!(sides.settings_answered(asked, Some(&held.show())));
}

/// The dialog open over `notes` in this sandbox, in the settings and the
/// adapter alike.
fn opened_with(held: &Held) -> Sides {
    let entry = held.own.as_ref().unwrap();
    let access = entry
        .get("access")
        .map_or(Full, |word| Access::of(word.as_str().unwrap()).unwrap());
    let folders: Vec<&str> = entry
        .get("folders")
        .and_then(Value::as_array)
        .map(|folders| folders.iter().map(|one| one.as_str().unwrap()).collect())
        .unwrap_or_default();
    let mut sides = sides(&list_with(access, &folders), held);
    open(&mut sides, held);
    sides
}

fn opened(access: Access, folders: &[&str]) -> Sides {
    opened_with(&Held::new(&entry_with(access, folders)))
}

/// The person picks `access` with exactly `folders` and presses Done.
fn pick(sides: &mut Sides, access: Access, folders: &[&str]) {
    let mut sandbox = sides.sandbox().expect("the page is filled").clone();
    while sandbox.remove_folder(0) {}
    for folder in folders {
        assert!(sandbox.add_folder(folder), "{folder}");
    }
    sandbox.choose(access, sides.offered());
    assert_eq!(sandbox.picked(), Some(access));
    sides.set_sandbox(sandbox);
}

/// Presses Apply and restart, and gives the press's number.
fn press(sides: &mut Sides) -> u64 {
    let approval = sides.approval().expect("Apply and restart can be pressed");
    match sides.press(&approval) {
        Some(Request::Plan { press, .. }) => press,
        other => panic!("one plan is asked for, not {other:?}"),
    }
}

// Plans.

fn shown_value(value: &Value) -> Value {
    json!({ "kind": "value", "value": value })
}

/// One changed setting as a plan lists it.
fn changed(path: &str, old: &Value, new: &Value) -> Value {
    json!({
        "apply": "live",
        "module_id": "mcp-stdio-adapter",
        "new": shown_value(new),
        "new_source": "user",
        "old": shown_value(old),
        "old_source": "user",
        "path": path,
        "project_id": null,
        "reasons": [],
    })
}

fn plan_view(rows: &[Value], members: &Value) -> PlanView {
    let mut view = json!({
        "base_revision": GENERATION,
        "digest": DIGEST,
        "plan": { "changeset": { "apply_plan": {}, "fields": rows } },
        "unstamped": false,
    });
    for (member, value) in members.as_object().unwrap() {
        view[member] = value.clone();
    }
    let body = json!({ "op": "config.plan", "view": view });
    decode_plan(&serde_json::to_vec(&body).unwrap()).unwrap()
}

const DIGEST: &str = "sha256:0e8281514a79a17b1c5ba25ab5523918224d10b117051e0f710a0c1f61fcae85";

/// The plan that turns the internet on or off.
fn internet_plan(from: Access, to: Access, members: &Value) -> PlanView {
    let access = changed(
        "/servers/notes/access",
        &json!(from.word()),
        &json!(to.word()),
    );
    plan_view(&[access], members)
}

fn applies(requests: &[Request]) -> usize {
    requests
        .iter()
        .filter(|request| matches!(request, Request::Apply { .. }))
        .count()
}

/// A press for turning the internet on, with its plan being applied.
fn applying(held: &Held) -> (Sides, u64) {
    let mut sides = opened_with(held);
    pick(&mut sides, FoldersInternet, &[NOTES]);
    let press = press(&mut sides);
    let plan = internet_plan(
        FoldersOffline,
        FoldersInternet,
        &json!({ "unstamped": !held.stamped }),
    );
    assert_eq!(
        sides.planned(press, Planned::Plans(vec![plan])),
        [Request::Apply {
            press,
            digest: DIGEST.into()
        }]
    );
    (sides, press)
}

fn offline() -> Held {
    Held::new(&entry_with(FoldersOffline, &[NOTES]))
}

/// The entry of [`offline`] once the internet is on.
fn online_entry() -> Value {
    json!({
        "command": "notes-index",
        "args": ["--local"],
        "env": {
            "LANG": { "value": "C" },
            "TOKEN": { "credential_ref": { "vault_ref": "apikey:mcp-env-notes:TOKEN" } },
        },
        "access": "folders_internet",
        "cwd": NOTES,
        "idle_ttl_ms": 60_000,
        "folders": [NOTES],
    })
}

// What the side shows.

/// The recorded rows of `notes` and `issue-tracker`, whose servers have the
/// same name in the overview.
#[test]
fn a_side_is_its_own_servers_row_never_one_of_the_same_name() {
    let mut sides = Sides::default();
    read_list(&mut sides, Some(&list_of(&recorded_list())));
    let notes = overview_row("notes");
    let tracker = overview_row("issue-tracker");
    assert_eq!(notes.name, tracker.name);

    let side = side_of(&sides, &notes);
    let Shown::Current(current) = side.sandbox else {
        panic!("{:?}", side.sandbox);
    };
    assert_eq!(current.access, FoldersInternet);
    assert_eq!(
        current.folders,
        ["/Users/sam/Projects/notes", "/Users/sam/Projects/journal"]
    );
    assert_eq!(current.working_folder, Some("/Users/sam/Projects/notes"));
    assert!(current.in_force);
    assert_eq!(side.status, Some("Starts when a Fonso uses it"));

    let side = side_of(&sides, &tracker);
    let Shown::Current(current) = side.sandbox else {
        panic!("{:?}", side.sandbox);
    };
    assert_eq!((current.access, current.folders), (Full, &[][..]));
    assert_eq!(side.status, Some("Running"));

    // A name that is another server's slug finds nothing of that server.
    let mut named = overview_row("files");
    named.name = Some("notes".into());
    assert_eq!(side_of(&sides, &named).sandbox, Shown::Unread);
}

#[test]
fn a_row_that_is_missing_repeated_or_unreadable_shows_no_sandbox() {
    assert_eq!(UNREAD, "Couldn\u{2019}t read this server\u{2019}s sandbox.");
    let row = overview_row("notes");
    let mut missing = recorded_list();
    missing["rows"].as_array_mut().unwrap().remove(1);
    let mut repeated = recorded_list();
    let again = repeated["rows"][1].clone();
    repeated["rows"].as_array_mut().unwrap().push(again);
    let mut unreadable = recorded_list();
    unreadable["rows"][1]["access"]["folders"] = json!("everywhere");
    let mut unknown = recorded_list();
    unknown["rows"][1]["access"]["effective"] = json!("folders_tuesday");

    for (what, list) in [
        ("missing", Some(missing)),
        ("repeated", Some(repeated)),
        ("unreadable", Some(unreadable)),
        ("a sandbox this app doesn't know", Some(unknown)),
        ("a failed read", None),
    ] {
        let list = list.map(|list| list_of(&list));
        let mut sides = Sides::default();
        assert_eq!(side_of(&sides, &row).sandbox, Shown::Reading);
        // The settings and an earlier read of the list both name a sandbox.
        let held = Held::new(&entry_with(FoldersInternet, &[NOTES]));
        sides.link_changed(Some(1));
        read_settings(&mut sides, Some(&held.show()));
        read_list(&mut sides, Some(&list_with(FoldersInternet, &[NOTES])));
        assert!(matches!(side_of(&sides, &row).sandbox, Shown::Current(_)));
        assert_eq!(button(&sides), ENABLED);

        read_list(&mut sides, list.as_ref());
        let side = side_of(&sides, &row);
        assert_eq!(side.sandbox, Shown::Unread, "{what}");
        assert_eq!(side.status, None, "{what}");
        assert_eq!(side.change, DISABLED, "{what}");
        assert_eq!(sides.open("notes"), None, "{what}");
    }
}

#[test]
fn an_answer_to_an_older_read_or_from_another_link_counts_for_nothing() {
    let row = overview_row("notes");
    let mut sides = Sides::default();
    sides.link_changed(Some(1));
    let older = sides.ask_list();
    let newer = sides.ask_list();
    assert!(sides.list_answered(newer, Some(&list_with(FoldersOffline, &[NOTES]))));
    assert!(!sides.list_answered(older, Some(&list_with(Full, &[]))));
    let Shown::Current(current) = side_of(&sides, &row).sandbox else {
        panic!("a sandbox");
    };
    assert_eq!(current.access, FoldersOffline);

    let late = sides.ask_list();
    let late_settings = sides.ask_settings();
    sides.link_changed(Some(2));
    assert_eq!(side_of(&sides, &row).sandbox, Shown::Reading);
    assert!(!sides.list_answered(late, Some(&list_with(Full, &[]))));
    assert!(!sides.settings_answered(late_settings, Some(&offline().show())));
    assert_eq!(side_of(&sides, &row).sandbox, Shown::Reading);
    assert_eq!(sides.settings_reading(), Reading::Waiting);
}

/// Once no window shows a side, nothing tells of a change any more: what was
/// read counts for nothing by the time one shows again.
#[test]
fn what_was_read_counts_for_nothing_once_no_side_was_in_sight() {
    let held = Held::new(&entry_with(FoldersOffline, &[NOTES]));
    let mut sides = sides(&list_with(FoldersOffline, &[NOTES]), &held);
    let row = overview_row("notes");
    let late = sides.ask_list();
    sides.out_of_sight();
    assert_eq!(side_of(&sides, &row).sandbox, Shown::Reading);
    assert!(!sides.list_answered(late, Some(&list_with(Full, &[]))));
    assert_eq!(sides.open("notes"), None);
    read_list(&mut sides, Some(&list_with(FoldersOffline, &[NOTES])));
    read_settings(&mut sides, Some(&held.show()));
    assert!(matches!(side_of(&sides, &row).sandbox, Shown::Current(_)));
    open(&mut sides, &held);
}

/// Settings' Safety level page waits from the plan until the last answer,
/// also once the dialog is closed.
#[test]
fn a_change_is_busy_until_its_last_answer() {
    let held = offline();
    let mut sides = opened_with(&held);
    pick(&mut sides, FoldersInternet, &[NOTES]);
    assert!(!sides.busy(), "a review changes nothing");
    let number = press(&mut sides);
    assert!(sides.busy());
    sides.close();
    assert!(sides.busy(), "the plan is still out");
    sides.planned(number, Planned::Lost);
    assert!(!sides.busy());
    assert_eq!(Blocked::LevelChanging.words(), Some(LEVEL_CHANGING));
}

#[test]
fn only_a_local_server_on_this_computer_has_a_side() {
    let sides = sides(&list_with(FoldersOffline, &[NOTES]), &offline());
    let local = overview_row("notes");
    assert!(sides.side(&local, true, None).is_some());
    assert!(sides.side(&local, false, None).is_none(), "paired computer");
    let mut remote = local.clone();
    remote.kind = None;
    assert!(sides.side(&remote, true, None).is_none());
    let mut unnamed = local;
    unnamed.server = None;
    assert!(sides.side(&unnamed, true, None).is_none());
}

fn side_in(
    state: &str,
    reason: Option<&str>,
    row: &Connection,
) -> (Option<&'static str>, Vec<String>) {
    let mut sides = Sides::default();
    read_list(
        &mut sides,
        Some(&decode_list(&with_status(state, reason)).unwrap()),
    );
    let side = side_of(&sides, row);
    assert_eq!(side.retry, !side.problems.is_empty());
    (
        side.status,
        side.problems.into_iter().map(|one| one.words).collect(),
    )
}

#[test]
fn every_state_has_its_line() {
    let row = overview_row("notes");
    for (state, line) in [
        ("disabled", Some("Off")),
        ("ready", Some("Starts when a Fonso uses it")),
        ("starting", Some("Starting\u{2026}")),
        ("running", Some("Running")),
        ("hibernating", None),
    ] {
        assert_eq!(side_in(state, None, &row), (line, vec![]), "{state}");
    }
    for state in ["failed", "refused"] {
        assert_eq!(
            side_in(state, None, &row),
            (None, vec!["The server didn\u{2019}t start.".to_owned()]),
            "{state}"
        );
    }
}

#[test]
fn every_reason_a_server_didnt_start_for_has_its_sentence() {
    let row = overview_row("notes");
    let sandbox = "This computer can\u{2019}t use this server\u{2019}s sandbox right now, so the server didn\u{2019}t start.";
    for (reason, sentence) in [
        (
            "cwd_outside_folders",
            "The server didn\u{2019}t start. Its working folder is outside the folders it can write to.",
        ),
        (
            "launcher_missing",
            "A part of CortexKit that this sandbox needs is missing. Update CortexKit, then try again.",
        ),
        ("access_unavailable", sandbox),
        ("sandbox_failed", sandbox),
        (
            "exec",
            "The program wasn\u{2019}t found, or this computer can\u{2019}t run it.",
        ),
        (
            "initialize_timeout",
            "The program started but didn\u{2019}t answer in time.",
        ),
        (
            "credential_resolution",
            "This server couldn\u{2019}t read a saved key.",
        ),
        ("early_exit", "The program stopped right after it started."),
        ("moon_phase", "The server didn\u{2019}t start."),
    ] {
        for state in ["failed", "refused"] {
            assert_eq!(
                side_in(state, Some(reason), &row),
                (None, vec![sentence.to_owned()]),
                "{state} {reason}"
            );
        }
        // The reason of a server that runs again isn't a failure.
        assert_eq!(
            side_in("running", Some(reason), &row),
            (Some("Running"), vec![])
        );
    }
}

/// The recorded refused server: its sandbox is only what was asked for.
#[test]
fn a_refused_servers_sandbox_isnt_in_force() {
    let mut sides = Sides::default();
    read_list(&mut sides, Some(&list_of(&recorded_list())));
    let row = overview_row("scratchpad");
    let side = side_of(&sides, &row);
    assert_eq!(side.problems[0].words, DIDNT_START_OUTSIDE);
    assert_eq!(side.change.unwrap().label, "Review sandbox\u{2026}");
    let Shown::Current(current) = side.sandbox else {
        panic!("the saved sandbox shows");
    };
    assert_eq!(current.access, FoldersOffline);
    assert_eq!(current.working_folder, Some("/Users/sam/Projects/scratch"));
    assert!(!current.in_force);
}

/// One recorded overview row after a failed start, for the server `notes`.
fn start_error(which: &str) -> Connection {
    let errors: Value = serde_json::from_slice(fixture_bytes!(
        "connections-local-mcp-v1.2/start-errors.json"
    ))
    .unwrap();
    let mut row = errors[which].clone();
    row["server"] = json!("notes");
    serde_json::from_value(row).unwrap()
}

#[test]
fn what_service_connections_says_of_a_failed_start_comes_first() {
    let mut key = start_error("credential_unavailable");
    let named = "This server couldn\u{2019}t read the saved key for FILES_TOKEN.".to_owned();
    // The adapter's general words for the same failure add nothing.
    assert_eq!(
        side_in("failed", Some("credential_resolution"), &key),
        (None, vec![named.clone()])
    );
    assert_eq!(
        side_in("failed", Some("early_exit"), &key).1,
        [
            named.clone(),
            "The program stopped right after it started.".into()
        ]
    );
    // The two are read apart, so one can be ahead of the other.
    assert_eq!(
        side_in("ready", None, &key),
        (Some("Starts when a Fonso uses it"), vec![named])
    );
    key.env_var = None;
    assert_eq!(
        side_in("failed", Some("credential_resolution"), &key).1,
        ["This server couldn\u{2019}t read a saved key."]
    );
    // Its other codes are the adapter's to say.
    for other in ["start_failed", "server_disabled", "entry_removed"] {
        let row = start_error(other);
        assert!(row.start_error.is_some());
        assert_eq!(side_in("ready", None, &row).1, [""; 0], "{other}");
    }
}

/// The recorded rows and tools of a server whose program changed.
#[test]
fn only_a_changed_program_leads_to_the_review_of_its_tools() {
    let rehold: Value =
        serde_json::from_slice(fixture_bytes!("connections-local-mcp-v1.2/rehold.json")).unwrap();
    let row = |which: &str| -> Connection {
        let mut row = rehold[which].clone();
        row["server"] = json!("notes");
        serde_json::from_value(row).unwrap()
    };
    let tools = |which: &str| {
        let body = serde_json::to_vec(&rehold[which]).unwrap();
        tools::list_reply(Ok(body)).unwrap()
    };
    let mut sides = sides(&list_with(FoldersOffline, &[NOTES]), &offline());
    let words = "This server\u{2019}s tools wait for your review because its settings changed.";

    let changed = row("row_after");
    let held = tools("tools_after");
    let side = sides.side(&changed, true, Some(&held)).unwrap();
    assert_eq!(
        side.problems,
        [Problem {
            words: words.into(),
            review_tools: true
        }]
    );
    // Refused before anything was listed: there is nothing to review.
    for tools in [None, Some(&tools("tools_before"))] {
        let side = sides.side(&changed, true, tools).unwrap();
        assert_eq!(side.problems[0].words, words);
        assert!(!side.problems[0].review_tools);
    }

    // The sandbox changes and Service Connections reports nothing: its tools
    // are as they were, even with some held for another reason.
    let same = row("row_after_approval");
    let online = Held::new(&entry_with(FoldersInternet, &[NOTES]));
    read_settings(&mut sides, Some(&online.show()));
    read_list(&mut sides, Some(&list_with(FoldersInternet, &[NOTES])));
    let side = sides.side(&same, true, Some(&held)).unwrap();
    assert_eq!(side.problems, []);
    assert!(!side.retry);
}

/// A computer without any sandbox, as recorded, and one that offers them.
#[test]
fn a_computer_without_a_sandbox_offers_nothing_to_change() {
    let body: Value =
        serde_json::from_slice(fixture_bytes!("connectors-local-mcp-v1/list-windows.json"))
            .unwrap();
    let mut list = body.clone();
    list["rows"][0]["id"] = json!("mcp:notes");
    list["rows"].as_array_mut().unwrap().truncate(1);
    list["rows"][0]["access"] = json!({ "effective": "full", "folders": [] });
    list["rows"][0]["status"] = json!({ "state": "ready" });
    let full = Held::new(&entry_with(Full, &[]));
    let mut there = sides(&list_of(&list), &full);
    let row = overview_row("notes");
    let side = side_of(&there, &row);
    assert_eq!(side.change, None);
    let Shown::Current(current) = side.sandbox else {
        panic!("a sandbox");
    };
    assert_eq!((current.access, current.notice), (Full, Some(RUNS_AS_YOU)));
    assert_eq!(there.open("notes"), None);

    // A limited sandbox saved there can still be given up.
    list["rows"][0]["access"] = json!({ "effective": "folders_offline", "folders": [NOTES] });
    list["rows"][0]["status"] = json!({ "state": "refused", "reason": "access_unavailable" });
    let mut there = sides(&list_of(&list), &offline());
    assert_eq!(button(&there).map(|one| one.enabled), Some(true));
    open(&mut there, &offline());
    pick(&mut there, Full, &[NOTES]);
    assert!(there.approval().is_ok());

    let here = sides(&list_with(Full, &[]), &full);
    assert_eq!(button(&here), ENABLED);
}

// The settings beside the adapter's row.

#[test]
fn while_the_settings_hold_another_sandbox_the_adapters_stays_and_nothing_can_be_changed() {
    let row = overview_row("notes");
    let adapter = list_with(FoldersOffline, &[NOTES]);
    for (what, entry) in [
        ("access", Some(entry_with(FoldersInternet, &[NOTES]))),
        ("folders", Some(entry_with(FoldersOffline, &["/home/ada"]))),
        ("no folders", Some(entry_with(FoldersOffline, &[]))),
        // No sandbox is named, which means none at all.
        (
            "no access",
            Some(without(&entry_with(FoldersOffline, &[NOTES]), "access")),
        ),
        ("no entry", None),
    ] {
        let mut held = offline();
        held.own.clone_from(&entry);
        held.effective = entry;
        let mut sides = sides(&adapter, &held);
        let side = side_of(&sides, &row);
        let Shown::Current(current) = &side.sandbox else {
            panic!("{what}");
        };
        assert_eq!(current.access, FoldersOffline, "{what}");
        assert_eq!(current.folders, [NOTES], "{what}");
        // Settings without the server say so, whatever sandbox it runs in.
        let note = if held.own.is_some() {
            Note::NotLoaded
        } else {
            Note::Missing
        };
        assert_eq!(side.notes, [note], "{what}");
        assert_eq!(side.change, DISABLED, "{what}");
        assert_eq!(sides.open("notes"), None, "{what}");

        // The adapter's next list agrees.
        if let Some(entry) = &held.own {
            let access = entry
                .get("access")
                .map_or("full", |one| one.as_str().unwrap());
            let mut list = recorded_list();
            list["rows"][1]["access"] = json!({
                "effective": access,
                "folders": entry.get("folders").cloned().unwrap_or(json!([])),
            });
            read_list(&mut sides, Some(&list_of(&list)));
            assert_eq!(side_of(&sides, &row).notes, [], "{what}");
            assert_eq!(button(&sides), ENABLED, "{what}");
        }
    }
    assert_eq!(
        Note::NotLoaded.words(),
        "This server hasn\u{2019}t loaded its latest sandbox yet."
    );
}

#[test]
fn folders_left_in_an_entry_without_a_sandbox_are_no_difference() {
    let held = Held::new(&entry_with(Full, &[NOTES]));
    let sides = sides(&list_with(Full, &[]), &held);
    assert_eq!(side_of(&sides, &overview_row("notes")).notes, []);
    assert_eq!(button(&sides), ENABLED);
}

/// An entry this app can't show whole is never opened: a change would have
/// to drop what the person wasn't shown.
#[test]
fn an_entry_that_cant_be_shown_whole_cant_be_changed() {
    let entry = entry_with(FoldersOffline, &[NOTES]);
    let own = |entry: Value| {
        let mut held = offline();
        held.own = Some(entry);
        held
    };
    let dotted = "/home/ada/Notes/../Mail";
    for (what, held) in [
        ("program", Held::new(&without(&entry, "command"))),
        ("arguments", Held::new(&with(&entry, "args", json!([1])))),
        ("working folder", Held::new(&with(&entry, "cwd", json!(7)))),
        ("sandbox", Held::new(&with(&entry, "access", json!("cage")))),
        (
            "a folder with ..",
            Held::new(&with(&entry, "folders", json!([dotted]))),
        ),
        ("layers that differ", own(entry_with(Full, &[]))),
        (
            "not the person's own",
            Held {
                own: None,
                ..offline()
            },
        ),
    ] {
        let list = if what == "a folder with .." {
            list_with(FoldersOffline, &[dotted])
        } else {
            list_with(FoldersOffline, &[NOTES])
        };
        let sides = sides(&list, &held);
        let side = side_of(&sides, &overview_row("notes")).notes;
        assert_eq!(side, [Note::SettingsUnread], "{what}");
        assert_eq!(button(&sides), DISABLED, "{what}");
    }

    // Nor are settings that couldn't be read, or aren't the adapter's own.
    let own = offline().show();
    for show in [
        None,
        Some(Show {
            module_id: "plexus".into(),
            ..own.clone()
        }),
        Some(Show {
            project_id: Some("A".into()),
            ..own.clone()
        }),
        Some(Show {
            through: Some("default".into()),
            ..own
        }),
    ] {
        let mut sides = sides(&list_with(FoldersOffline, &[NOTES]), &offline());
        read_settings(&mut sides, show.as_ref());
        let row = overview_row("notes");
        assert_eq!(side_of(&sides, &row).notes, [Note::SettingsUnread]);
        assert_eq!(button(&sides), DISABLED);
    }
}

#[test]
fn a_change_made_outside_the_app_is_said_to_wait_beside_the_sandbox_in_use() {
    let held = Held {
        pending: Some("sha256:55"),
        ..offline()
    };
    let mut sides = sides(&list_with(FoldersOffline, &[NOTES]), &held);
    let row = overview_row("notes");
    let side = side_of(&sides, &row);
    assert_eq!(side.notes, [Note::Pending]);
    assert_eq!(
        side.notes[0].words(),
        "A change to the local servers\u{2019} settings is waiting for approval."
    );
    let Shown::Current(current) = &side.sandbox else {
        panic!("the adapter's row still shows");
    };
    assert_eq!(current.access, FoldersOffline);
    // Without the mark nothing is said to wait.
    read_settings(&mut sides, Some(&offline().show()));
    assert_eq!(side_of(&sides, &row).notes, []);
}

// The dialog's pick.

#[test]
fn the_page_opens_over_the_entry_a_fresh_read_finds() {
    let mut sides = sides(&list_with(FoldersOffline, &[NOTES]), &offline());
    // A read already out when the button is pressed doesn't count.
    let before = sides.ask_settings();
    let Some(Request::ReadSettings(asked)) = sides.open("notes") else {
        panic!("the settings are read");
    };
    assert!(!sides.settings_answered(before, Some(&offline().show())));
    assert_eq!(sides.sandbox(), None);
    assert_eq!(sides.review().err(), Some(Blocked::Reading));

    // It fails: the page says so, and Try again reads once more.
    assert!(sides.settings_answered(asked, None));
    assert_eq!(sides.review().err(), Some(Blocked::SettingsUnread));
    assert_eq!(
        Blocked::SettingsUnread.words(),
        Some("Couldn\u{2019}t read this server\u{2019}s settings.")
    );

    // By now the entry has two folders, which the adapter has loaded.
    let two = [NOTES, "/srv/shared"];
    read_list(&mut sides, Some(&list_with(FoldersOffline, &two)));
    let held = Held {
        generation: 14,
        ..Held::new(&entry_with(FoldersOffline, &two))
    };
    read_settings(&mut sides, Some(&held.show()));
    let sandbox = sides.sandbox().expect("the page is filled");
    assert_eq!(sandbox.picked(), Some(FoldersOffline));
    assert_eq!(sandbox.folders(), two);

    // A later read changes nothing the person picked.
    pick(&mut sides, FoldersInternet, &two);
    read_settings(&mut sides, Some(&held.show()));
    assert_eq!(sides.sandbox().unwrap().picked(), Some(FoldersInternet));
}

/// Old sandbox, new sandbox, and what the change comes to.
#[test]
fn a_change_that_allows_anything_more_is_never_called_a_narrowing() {
    use Direction::{Change, Narrow};
    let inner = "/home/ada/Notes/2026";
    let other = "/srv/shared";
    for (from, to, direction) in [
        (
            (Full, &[][..]),
            (FoldersInternet, &[NOTES][..]),
            Some(Narrow),
        ),
        ((Full, &[]), (FoldersOffline, &[NOTES, other]), Some(Narrow)),
        (
            (FoldersInternet, &[NOTES]),
            (FoldersOffline, &[NOTES]),
            Some(Narrow),
        ),
        (
            (FoldersInternet, &[NOTES]),
            (FoldersInternet, &[inner]),
            Some(Narrow),
        ),
        (
            (FoldersInternet, &[NOTES, other]),
            (FoldersOffline, &[NOTES]),
            Some(Narrow),
        ),
        (
            (FoldersOffline, &[NOTES]),
            (FoldersOffline, &[]),
            Some(Narrow),
        ),
        (
            (FoldersOffline, &[NOTES]),
            (FoldersOffline, &[NOTES, inner]),
            Some(Narrow),
        ),
        (
            (FoldersOffline, &[NOTES]),
            (FoldersInternet, &[NOTES]),
            Some(Change),
        ),
        (
            (FoldersOffline, &[NOTES]),
            (FoldersOffline, &[NOTES, other]),
            Some(Change),
        ),
        (
            (FoldersOffline, &[inner]),
            (FoldersOffline, &[NOTES]),
            Some(Change),
        ),
        ((FoldersOffline, &[NOTES]), (Full, &[NOTES]), Some(Change)),
        ((FoldersInternet, &[]), (Full, &[]), Some(Change)),
        // Mixed: one thing taken away, another added.
        (
            (FoldersInternet, &[NOTES]),
            (FoldersOffline, &[other]),
            Some(Change),
        ),
        (
            (FoldersOffline, &[NOTES, other]),
            (FoldersInternet, &[NOTES]),
            Some(Change),
        ),
        (
            (FoldersOffline, &[NOTES]),
            (FoldersOffline, &["/home/ada/Notes2"]),
            Some(Change),
        ),
        // No change, whatever the order or the spelling.
        (
            (FoldersOffline, &[NOTES]),
            (FoldersOffline, &["/home/ada/Notes/"]),
            None,
        ),
        (
            (FoldersOffline, &[NOTES, other]),
            (FoldersOffline, &[other, NOTES]),
            None,
        ),
        ((Full, &[]), (Full, &[NOTES]), None),
    ] {
        // Without a working folder, which has rules of its own.
        let held = Held::new(&without(&entry_with(from.0, from.1), "cwd"));
        let mut sides = opened_with(&held);
        assert_eq!(sides.review().err(), Some(Blocked::Unchanged), "{from:?}");
        pick(&mut sides, to.0, to.1);
        assert_eq!(
            sides.review().map(|review| review.direction()).ok(),
            direction,
            "{from:?} to {to:?}"
        );
        assert_eq!(sides.approval().is_ok(), direction.is_some());
    }
    assert_eq!(Blocked::Unchanged.words(), None);
}

#[test]
fn a_working_folder_outside_the_sandbox_stops_the_change_until_a_folder_holds_it() {
    let stopped = |sides: &Sides| {
        assert_eq!(sides.review().err(), Some(Blocked::WorkingFolderOutside));
        assert_eq!(sides.approval().err(), Some(Blocked::WorkingFolderOutside));
    };
    assert_eq!(Blocked::WorkingFolderOutside.words(), Some(OUTSIDE));

    // From no sandbox to one without a folder.
    let mut sides = opened(Full, &[]);
    pick(&mut sides, FoldersInternet, &[]);
    stopped(&sides);
    pick(&mut sides, FoldersInternet, &["/srv/shared"]);
    stopped(&sides);
    pick(&mut sides, FoldersInternet, &["/srv/shared", "/home/ada"]);
    assert!(sides.approval().is_ok());

    // Taking away the folder that holds it.
    let mut sides = opened(FoldersOffline, &["/srv/shared", NOTES]);
    pick(&mut sides, FoldersOffline, &["/srv/shared"]);
    stopped(&sides);
    pick(&mut sides, FoldersOffline, &[]);
    stopped(&sides);
    pick(&mut sides, Full, &[]);
    assert!(sides.approval().is_ok());

    // A server the adapter already refuses for it says so from the start.
    let sides = opened(FoldersOffline, &["/srv/shared"]);
    stopped(&sides);
}

#[test]
fn a_sandbox_this_computer_doesnt_offer_stays_picked_and_holds_the_press_back() {
    let offering = |internet| {
        let mut list: Value = serde_json::from_slice(&with_choices(Some(json!([
            choice("folders_internet", internet),
            choice("folders_offline", None),
            choice("full", None),
        ]))))
        .unwrap();
        list["rows"][1]["access"] = json!({ "effective": "folders_offline", "folders": [NOTES] });
        list_of(&list)
    };
    let mut sides = opened(FoldersOffline, &[NOTES]);
    pick(&mut sides, FoldersInternet, &[NOTES]);
    let approval = sides.approval().unwrap();
    read_list(
        &mut sides,
        Some(&offering(Some(Some("bubblewrap_missing")))),
    );
    let words = "Install bubblewrap on this computer to use this sandbox.";
    assert_eq!(
        sides.review().err(),
        Some(Blocked::SandboxUnavailable(words))
    );
    assert_eq!(sides.sandbox().unwrap().picked(), Some(FoldersInternet));
    assert_eq!(sides.press(&approval), None);

    // Choices that are missing never mean anything is offered.
    let mut missing: Value = serde_json::from_slice(&with_choices(None)).unwrap();
    missing["rows"][1]["access"] = json!({ "effective": "folders_offline", "folders": [NOTES] });
    read_list(&mut sides, Some(&list_of(&missing)));
    assert_eq!(sides.review().err(), Some(Blocked::SandboxesUnchecked));

    // It is offered again, and then not any more once the plan is asked for.
    read_list(&mut sides, Some(&offering(None)));
    let press = press(&mut sides);
    read_list(&mut sides, Some(&offering(Some(None))));
    let plan = internet_plan(FoldersOffline, FoldersInternet, &json!({}));
    assert_eq!(
        sides.planned(press, Planned::Plans(vec![plan])),
        [Request::Discard(DIGEST.into())]
    );
    assert_eq!((sides.progress(), sides.said()), (Progress::Idle, None));
    assert!(matches!(
        sides.review().err(),
        Some(Blocked::SandboxUnavailable(_))
    ));
}

// What one press approves and asks for.

fn set(path: &str, value: Value) -> Edit {
    Edit {
        action: EditAction::Set(value),
        ..remove(path)
    }
}

fn remove(path: &str) -> Edit {
    Edit {
        module_id: "mcp-stdio-adapter".into(),
        layer: "user".into(),
        path: path.into(),
        workspace_id: None,
        project_id: None,
        action: EditAction::Remove,
    }
}

/// Presses and gives the edits asked for, with the entry they come to.
fn asked_edits(sides: &mut Sides) -> (Vec<Edit>, Value) {
    let approval = sides.approval().unwrap();
    let Some(Request::Plan { bases, edits, .. }) = sides.press(&approval) else {
        panic!("one plan is asked for");
    };
    assert_eq!(
        bases,
        BTreeMap::from([("mcp-stdio-adapter".to_owned(), GENERATION)])
    );
    (edits, Value::Object(approval.review.own_after))
}

#[test]
fn a_change_edits_the_sandbox_and_its_folders_and_nothing_else() {
    let access = "/servers/notes/access";
    let folders = "/servers/notes/folders";

    // To no sandbox: the folders go.
    let mut sides = opened(FoldersOffline, &[NOTES]);
    pick(&mut sides, Full, &[NOTES]);
    assert_eq!(
        asked_edits(&mut sides),
        (
            vec![set(access, json!("full")), remove(folders)],
            json!({
                "command": "notes-index",
                "args": ["--local"],
                "env": {
                    "LANG": { "value": "C" },
                    "TOKEN": { "credential_ref": { "vault_ref": "apikey:mcp-env-notes:TOKEN" } },
                },
                "access": "full",
                "cwd": NOTES,
                "idle_ttl_ms": 60_000,
            })
        )
    );
    // There are none to take away from an entry without them.
    let bare = Held::new(&without(&entry_with(FoldersOffline, &[]), "cwd"));
    let mut sides = opened_with(&bare);
    pick(&mut sides, Full, &[]);
    assert_eq!(asked_edits(&mut sides).0, [set(access, json!("full"))]);

    // To a limited one with folders, from an entry that names no sandbox.
    let held = Held::new(&without(&entry_with(Full, &[]), "access"));
    let mut sides = opened_with(&held);
    pick(&mut sides, FoldersInternet, &[NOTES]);
    assert_eq!(
        asked_edits(&mut sides),
        (
            vec![
                set(access, json!("folders_internet")),
                set(folders, json!([NOTES]))
            ],
            online_entry()
        )
    );
    // The sandbox itself stays: only its folders are set.
    let mut sides = opened(FoldersInternet, &[NOTES]);
    pick(&mut sides, FoldersInternet, &[NOTES, "/srv/shared"]);
    let (edits, after) = asked_edits(&mut sides);
    assert_eq!(edits, [set(folders, json!([NOTES, "/srv/shared"]))]);
    assert_eq!(
        after,
        with(&online_entry(), "folders", json!([NOTES, "/srv/shared"]))
    );

    // To a limited one with no folder, which needs no working folder.
    let entry = without(&entry_with(FoldersInternet, &[NOTES]), "cwd");
    let mut sides = opened_with(&Held::new(&entry));
    pick(&mut sides, FoldersOffline, &[]);
    assert_eq!(
        asked_edits(&mut sides),
        (
            vec![set(access, json!("folders_offline")), remove(folders)],
            json!({
                "command": "notes-index",
                "args": ["--local"],
                "env": {
                    "LANG": { "value": "C" },
                    "TOKEN": { "credential_ref": { "vault_ref": "apikey:mcp-env-notes:TOKEN" } },
                },
                "access": "folders_offline",
                "idle_ttl_ms": 60_000,
            })
        )
    );
}

#[test]
fn an_approval_names_the_whole_entry_its_generation_and_the_new_sandbox() {
    let approval_of = |held: &Held, access, folders: &[&str]| {
        let mut sides = opened_with(held);
        pick(&mut sides, access, folders);
        sides.approval().unwrap()
    };
    let held = offline();
    let operation = approval_of(&held, FoldersInternet, &[NOTES]).operation;
    assert_eq!(operation.kind, "config.plan");
    assert_eq!(operation.target, "mcp-stdio-adapter/servers/notes");

    let entry = held.own.clone().unwrap();
    let mut others = vec![
        // The same entry in a later generation.
        approval_of(
            &Held {
                generation: GENERATION + 1,
                ..held.clone()
            },
            FoldersInternet,
            &[NOTES],
        ),
        approval_of(&held, Full, &[]),
        approval_of(&held, FoldersInternet, &[NOTES, "/srv/shared"]),
    ];
    // Any other member, those the pages never show included.
    for (member, value) in [
        ("command", json!("notes-index2")),
        ("args", json!(["--local", ""])),
        ("env", json!({})),
        ("cwd", json!("/home/ada/Notes/2026")),
        ("idle_ttl_ms", json!(60_001)),
        ("disabled", json!(true)),
    ] {
        let held = Held::new(&with(&entry, member, value));
        others.push(approval_of(&held, FoldersInternet, &[NOTES]));
    }
    for other in &others {
        assert_ne!(other.operation, operation);
    }
    // The order the members come in is no difference.
    let mut turned = serde_json::Map::new();
    for (member, value) in entry.as_object().unwrap().iter().rev() {
        turned.insert(member.clone(), value.clone());
    }
    let held = Held::new(&Value::Object(turned));
    assert_eq!(
        approval_of(&held, FoldersInternet, &[NOTES]).operation,
        operation
    );
}

#[test]
fn an_approval_is_for_its_own_opening_link_and_values_alone() {
    let ready = || {
        let mut sides = opened(FoldersOffline, &[NOTES]);
        pick(&mut sides, FoldersInternet, &[NOTES]);
        let approval = sides.approval().unwrap();
        (sides, approval)
    };
    let (mut sides, approval) = ready();
    pick(&mut sides, Full, &[]);
    assert_eq!(sides.press(&approval), None, "another pick");

    let (mut sides, approval) = ready();
    let later = Held {
        generation: GENERATION + 1,
        ..offline()
    };
    read_settings(&mut sides, Some(&later.show()));
    assert_eq!(sides.press(&approval), None, "another generation");

    let (mut sides, approval) = ready();
    sides.moved();
    assert_eq!(sides.press(&approval), None, "another opening");
    let moved = sides.approval().expect("the pick moved along");
    assert_eq!(moved.operation, approval.operation);

    let (mut sides, approval) = ready();
    assert_eq!(sides.link_changed(Some(2)), None);
    assert_eq!(sides.press(&approval), None, "another link");
    read_list(&mut sides, Some(&list_with(FoldersOffline, &[NOTES])));
    read_settings(&mut sides, Some(&offline().show()));
    assert_eq!(sides.press(&approval), None, "even with the same values");
    assert!(sides.approval().is_ok());

    let (mut sides, approval) = ready();
    assert!(sides.press(&approval).is_some());
    assert_eq!(sides.press(&approval), None, "a second time");
    assert_eq!(sides.approval().err(), Some(Blocked::Busy));
}

/// The server's page and the pages that change its sandbox call running
/// without one what the form called it, by the same arguments.
#[test]
fn a_containers_server_is_called_isolated_on_its_page_too() {
    let run = |args: &[&str], access| {
        let entry = with(
            &entry_with(access, &[]),
            "command",
            json!("/usr/bin/docker"),
        );
        Held::new(&with(&entry, "args", json!(args)))
    };
    let shown = |args: &[&str], access| {
        let mut row = overview_row("notes");
        row.command = Some("/usr/bin/docker".into());
        row.args = args.iter().map(|arg| (*arg).to_owned()).collect();
        let sides = sides(&list_with(access, &[]), &run(args, access));
        let Shown::Current(current) = side_of(&sides, &row).sandbox else {
            panic!("the sandbox is known");
        };
        (current.title, current.notice)
    };
    let apart: &[&str] = &["run", "-i", "--rm", "notes"];
    let opened_up: &[&str] = &["run", "-i", "-v", "/:/host", "notes"];
    let gateway: &[&str] = &["mcp", "gateway", "run"];
    let without = "No sandbox \u{b7} runs as you";
    for (args, title, notice) in [
        (
            apart,
            "Isolated (Docker)",
            "Docker keeps this server apart from your computer.",
        ),
        (
            opened_up,
            without,
            "This Docker command gives the server access to parts of your computer.",
        ),
        (
            gateway,
            without,
            "The program can read and change files and use the internet with your permissions.",
        ),
    ] {
        assert_eq!(shown(args, Full), (title, Some(notice)), "{args:?}");
        assert_eq!(
            shown(args, FoldersInternet),
            ("Write to selected folders \u{b7} internet on", None)
        );
    }

    let restarts = |args: &[&str]| {
        let mut sides = opened_with(&run(args, FoldersInternet));
        pick(&mut sides, Full, &[]);
        let review = sides.review().unwrap();
        assert_eq!(review.container(), sides.container());
        assert!(review.container().is_some());
        let note = review.note("Studio");
        note.strip_prefix(
            "This computer asks you to verify it\u{2019}s you. The server will then restart",
        )
        .expect("what the press does")
        .to_owned()
    };
    // "Without a sandbox" would contradict "Isolated" above it, and only there.
    assert_eq!(restarts(apart), ".");
    assert_eq!(restarts(opened_up), " without a sandbox.");
    assert_eq!(restarts(gateway), " without a sandbox.");
    assert_eq!(opened(Full, &[]).container(), None);
}

#[test]
fn the_review_says_what_applying_does_and_promises_no_question_it_cant_know_of() {
    let note = |held: &Held, access, folders: &[&str]| {
        let mut sides = opened_with(held);
        pick(&mut sides, access, folders);
        sides.review().unwrap().note("Studio")
    };
    let on = offline();
    let off = Held {
        stamped: false,
        ..offline()
    };
    assert_eq!(
        note(&on, FoldersInternet, &[NOTES]),
        "This computer asks you to verify it\u{2019}s you. The server will then restart with internet access on."
    );
    assert_eq!(
        note(&off, FoldersInternet, &[NOTES]),
        "The server will restart with internet access on."
    );
    assert_eq!(
        note(&on, Full, &[]),
        "This computer asks you to verify it\u{2019}s you. The server will then restart without a sandbox."
    );
    assert_eq!(
        note(&on, FoldersInternet, &[NOTES, "/srv/shared"]),
        "This computer asks you to verify it\u{2019}s you. The server will then restart with the new sandbox."
    );
    let mut online = Held::new(&online_entry());
    for stamped in [true, false] {
        online.stamped = stamped;
        assert_eq!(
            note(&online, FoldersOffline, &[NOTES]),
            "This turns off internet access and restarts the server on Studio."
        );
        assert_eq!(
            note(
                &online,
                FoldersInternet,
                &["/home/ada/Notes", "/home/ada/Notes/2026"]
            ),
            "This limits what the program can do and restarts the server on Studio."
        );
    }

    let mut sides = opened_with(&on);
    pick(&mut sides, FoldersInternet, &[NOTES]);
    let review = sides.review().unwrap();
    assert_eq!(review.program(), "notes-index --local");
    assert_eq!(review.working_folder(), Some(NOTES));
    assert_eq!(review.current(), FoldersOffline);
    assert_eq!(review.proposed(), FoldersInternet);
    assert_eq!(review.folders(), [NOTES]);
}

/// Whether this computer asks is told by the plan alone, once it is back.
#[test]
fn the_waiting_page_says_this_computer_asks_exactly_when_the_plan_does() {
    let asking = Some("Waiting for you to verify it\u{2019}s you\u{2026}");
    let quiet = Some("Applying\u{2026}");
    let online = Held::new(&online_entry());
    for (held, to, members, words) in [
        // Narrowing changes: one asks and one doesn't.
        (&online, FoldersOffline, json!({}), asking),
        (
            &online,
            FoldersOffline,
            json!({ "tightening_only": true }),
            quiet,
        ),
        (&online, FoldersOffline, json!({ "unstamped": true }), quiet),
        (&offline(), FoldersInternet, json!({}), asking),
        (
            &offline(),
            FoldersInternet,
            json!({ "unstamped": true }),
            quiet,
        ),
    ] {
        let mut sides = opened_with(held);
        let from = sides.sandbox().unwrap().picked().unwrap();
        pick(&mut sides, to, &[NOTES]);
        assert_eq!(sides.progress(), Progress::Idle);
        assert_eq!(sides.progress().words(), None);
        let press = press(&mut sides);
        assert_eq!(sides.progress().words(), quiet, "nobody knows yet");
        let plan = internet_plan(from, to, &members);
        let requests = sides.planned(press, Planned::Plans(vec![plan]));
        assert_eq!(applies(&requests), 1, "{to:?} {members}");
        assert_eq!(sides.progress().words(), words, "{to:?} {members}");
    }
}

// The plan check.

fn hidden(mut row: Value, side: &str) -> Value {
    row[side] = json!({ "kind": "redacted" });
    row
}

fn of(mut row: Value, member: &str, value: Value) -> Value {
    row[member] = value;
    row
}

/// From the internet off with one folder to the internet on with two.
#[test]
fn a_plan_goes_only_when_it_makes_exactly_the_reviewed_entry() {
    let shared = "/srv/shared";
    let access = || {
        changed(
            "/servers/notes/access",
            &json!("folders_offline"),
            &json!("folders_internet"),
        )
    };
    let folders = || {
        changed(
            "/servers/notes/folders",
            &json!([NOTES]),
            &json!([NOTES, shared]),
        )
    };
    let whole = |after: &Value| {
        changed(
            "/servers/notes",
            &entry_with(FoldersOffline, &[NOTES]),
            after,
        )
    };
    let after = with(&online_entry(), "folders", json!([NOTES, shared]));
    let try_plans = |plans: Vec<PlanView>| {
        let mut sides = opened(FoldersOffline, &[NOTES]);
        pick(&mut sides, FoldersInternet, &[NOTES, shared]);
        let press = press(&mut sides);
        let requests = sides.planned(press, Planned::Plans(plans));
        (requests, sides)
    };

    for (what, rows) in [
        ("member by member", vec![access(), folders()]),
        ("in the other order", vec![folders(), access()]),
        ("the entry as one", vec![whole(&after)]),
    ] {
        let (requests, _) = try_plans(vec![plan_view(&rows, &json!({}))]);
        assert_eq!(applies(&requests), 1, "{what}");
        assert_eq!(requests.len(), 1, "{what}");
    }

    let refusal = json!([{
        "code": "value_invalid", "message": "no", "module_id": "mcp-stdio-adapter",
        "path": "/servers/notes/folders",
    }]);
    let command = changed(
        "/servers/notes/command",
        &json!("notes-index"),
        &json!("sh"),
    );
    for (what, rows, members) in [
        ("nothing", vec![], json!({})),
        ("half of it", vec![access()], json!({})),
        (
            "another value",
            vec![
                access(),
                changed("/servers/notes/folders", &json!([NOTES]), &json!(["/"])),
            ],
            json!({}),
        ),
        (
            "from another value",
            vec![
                access(),
                changed(
                    "/servers/notes/folders",
                    &json!(["/etc"]),
                    &json!([NOTES, shared]),
                ),
            ],
            json!({}),
        ),
        (
            "another member",
            vec![access(), folders(), command],
            json!({}),
        ),
        (
            "another server",
            vec![
                access(),
                folders(),
                changed(
                    "/servers/notes-2/access",
                    &json!("folders_offline"),
                    &json!("full"),
                ),
            ],
            json!({}),
        ),
        (
            "every server",
            vec![
                access(),
                folders(),
                changed("/servers", &json!({}), &json!({})),
            ],
            json!({}),
        ),
        (
            "part of a member",
            vec![
                access(),
                folders(),
                changed("/servers/notes/env/LANG", &json!({}), &json!({})),
            ],
            json!({}),
        ),
        (
            "a change twice",
            vec![access(), folders(), access()],
            json!({}),
        ),
        (
            "another module",
            vec![access(), of(folders(), "module_id", json!("plexus"))],
            json!({}),
        ),
        (
            "a project",
            vec![access(), of(folders(), "project_id", json!("A"))],
            json!({}),
        ),
        (
            "a hidden new value",
            vec![access(), hidden(folders(), "new")],
            json!({}),
        ),
        (
            "a hidden old value",
            vec![access(), hidden(folders(), "old")],
            json!({}),
        ),
        (
            "a hidden value beside it",
            vec![
                access(),
                folders(),
                hidden(changed("/servers/notes/env", &json!({}), &json!({})), "new"),
            ],
            json!({}),
        ),
        (
            "another entry as one",
            vec![whole(&with(&after, "command", json!("sh")))],
            json!({}),
        ),
        (
            "a refusal",
            vec![access(), folders()],
            json!({ "refusals": refusal }),
        ),
        // It allows more, so this computer must ask.
        (
            "called a tightening",
            vec![access(), folders()],
            json!({ "tightening_only": true }),
        ),
    ] {
        let (requests, sides) = try_plans(vec![plan_view(&rows, &members)]);
        assert_eq!(requests, [Request::Discard(DIGEST.into())], "{what}");
        assert_eq!(sides.progress(), Progress::Idle, "{what}");
        let said = if what == "a refusal" {
            Said::PlanRefused
        } else {
            Said::Mismatch
        };
        assert_eq!(sides.said(), Some(&said), "{what}");
        // The pick is kept, and another press is the person's to make.
        assert!(sides.approval().is_ok(), "{what}");
    }

    // One press makes one plan.
    let plan = plan_view(&[access(), folders()], &json!({}));
    let (requests, _) = try_plans(vec![plan.clone(), plan]);
    assert_eq!(applies(&requests), 0);

    // Where changes need no approval, a tightening has nothing to skip.
    let members = json!({ "tightening_only": true, "unstamped": true });
    let (requests, _) = try_plans(vec![plan_view(&[access(), folders()], &members)]);
    assert_eq!(applies(&requests), 1);
}

/// A member taken out of the entry reads as null, or as what leaving it out
/// means.
#[test]
fn a_plan_may_show_folders_taken_away_as_null_or_as_none() {
    for gone in [json!(null), json!([])] {
        let mut sides = opened(FoldersOffline, &[NOTES]);
        pick(&mut sides, Full, &[]);
        let press = press(&mut sides);
        let plan = plan_view(
            &[
                changed(
                    "/servers/notes/access",
                    &json!("folders_offline"),
                    &json!("full"),
                ),
                changed("/servers/notes/folders", &json!([NOTES]), &gone),
            ],
            &json!({}),
        );
        let requests = sides.planned(press, Planned::Plans(vec![plan]));
        assert_eq!(applies(&requests), 1, "{gone}");
    }
    // And one that was left out before starts from either.
    for before in [json!(null), json!("full")] {
        let held = Held::new(&without(&entry_with(Full, &[]), "access"));
        let mut sides = opened_with(&held);
        pick(&mut sides, FoldersInternet, &[NOTES]);
        let press = press(&mut sides);
        let plan = plan_view(
            &[
                changed("/servers/notes/access", &before, &json!("folders_internet")),
                changed("/servers/notes/folders", &json!(null), &json!([NOTES])),
            ],
            &json!({}),
        );
        let requests = sides.planned(press, Planned::Plans(vec![plan]));
        assert_eq!(applies(&requests), 1, "{before}");
    }
}

#[test]
fn an_entry_that_changes_while_the_press_is_held_is_never_applied_to() {
    let other = Held {
        generation: GENERATION + 1,
        ..Held::new(&with(
            &entry_with(FoldersOffline, &[NOTES]),
            "command",
            json!("other"),
        ))
    };
    let plan = || internet_plan(FoldersOffline, FoldersInternet, &json!({}));

    // Before the press: it approves an entry that is gone.
    let mut sides = opened(FoldersOffline, &[NOTES]);
    pick(&mut sides, FoldersInternet, &[NOTES]);
    let approval = sides.approval().unwrap();
    read_settings(&mut sides, Some(&other.show()));
    assert_eq!(sides.press(&approval), None);

    // While its plan is made: this app hears of it first.
    let mut sides = opened(FoldersOffline, &[NOTES]);
    pick(&mut sides, FoldersInternet, &[NOTES]);
    let number = press(&mut sides);
    read_settings(&mut sides, Some(&other.show()));
    assert_eq!(
        sides.planned(number, Planned::Plans(vec![plan()])),
        [Request::Discard(DIGEST.into())]
    );
    assert_eq!(sides.said(), Some(&Said::SettingsChanged));
    // The next press names the entry as it is now.
    let again = sides.approval().unwrap();
    assert!(again.operation.choice.contains("\"other\""));

    // Subconscious hears of it first: nothing is planned again by itself.
    let mut sides = opened(FoldersOffline, &[NOTES]);
    pick(&mut sides, FoldersInternet, &[NOTES]);
    let number = press(&mut sides);
    let requests = sides.planned(number, Planned::Changed);
    assert!(
        matches!(requests[..], [Request::ReadSettings(_)]),
        "{requests:?}"
    );
    assert_eq!(
        sides.said().unwrap().words(),
        "The settings changed while you were reviewing. Your changes are kept; review them again."
    );

    // And while the plan is applied.
    let (mut sides, number) = applying(&offline());
    let requests = sides.applied(number, Answer::Changed);
    assert!(
        matches!(&requests[..], [Request::Discard(plan), Request::ReadSettings(_)] if plan == DIGEST),
        "{requests:?}"
    );
    assert_eq!(sides.said(), Some(&Said::SettingsChanged));
}

// How a press ends.

#[test]
fn a_press_sends_one_plan_and_one_apply_and_nothing_before_or_after() {
    let (mut sides, number) = applying(&offline());
    assert!(sides.held("notes"));
    // A plan's answer that came twice changes nothing.
    let plan = internet_plan(FoldersOffline, FoldersInternet, &json!({}));
    assert_eq!(sides.planned(number, Planned::Plans(vec![plan])), []);
    let requests = sides.applied(number, Answer::Applied(13));
    assert!(
        matches!(requests[..], [Request::ReadSettings(_)]),
        "{requests:?}"
    );
    assert_eq!(sides.progress(), Progress::Saved);
    assert!(!sides.held("notes"));
    assert_eq!(sides.applied(number, Answer::Lost), []);
    assert_eq!(sides.check_again(), None);
}

#[test]
fn a_declined_or_failed_change_keeps_the_pick() {
    let two = [NOTES, "/srv/shared"];
    for (answer, words) in [
        (
            Answer::Declined,
            "Nothing changed. Verifying it\u{2019}s you didn\u{2019}t complete.",
        ),
        (Answer::Failed("No room.".into()), "No room."),
    ] {
        let mut sides = opened(FoldersInternet, &two);
        pick(&mut sides, FoldersOffline, &two);
        let number = press(&mut sides);
        let plan = internet_plan(FoldersInternet, FoldersOffline, &json!({}));
        assert_eq!(
            applies(&sides.planned(number, Planned::Plans(vec![plan]))),
            1
        );
        assert_eq!(
            sides.applied(number, answer),
            [Request::Discard(DIGEST.into())]
        );
        assert_eq!(sides.progress(), Progress::Idle);
        assert_eq!(sides.said().unwrap().words(), words);
        assert_eq!(sides.sandbox().unwrap().folders(), two);
        assert_eq!(sides.sandbox().unwrap().picked(), Some(FoldersOffline));
        assert!(sides.approval().is_ok());
    }
    let mut sides = opened(FoldersOffline, &[NOTES]);
    pick(&mut sides, FoldersInternet, &[NOTES]);
    let number = press(&mut sides);
    assert_eq!(sides.planned(number, Planned::Failed("No.".into())), []);
    assert_eq!(sides.said(), Some(&Said::Refused("No.".into())));
}

#[test]
fn a_lost_plan_means_nothing_was_changed() {
    let mut sides = opened(FoldersOffline, &[NOTES]);
    pick(&mut sides, FoldersInternet, &[NOTES]);
    let number = press(&mut sides);
    assert_eq!(sides.planned(number, Planned::Lost), []);
    assert_eq!(sides.said(), Some(&Said::NotChanged));
    assert!(sides.approval().is_ok());

    // So does a link that changes meanwhile, and the old one's answer is
    // passed over.
    let mut sides = opened(FoldersOffline, &[NOTES]);
    pick(&mut sides, FoldersInternet, &[NOTES]);
    let number = press(&mut sides);
    assert_eq!(sides.link_changed(Some(2)), None);
    assert_eq!(sides.said(), Some(&Said::NotChanged));
    let plan = internet_plan(FoldersOffline, FoldersInternet, &json!({}));
    assert!(sides.held("notes"), "until the call ends");
    assert_eq!(sides.planned(number, Planned::Plans(vec![plan])), []);
    assert!(!sides.held("notes"));
    assert_eq!(sides.said(), Some(&Said::NotChanged));
}

/// Loses the answer to the apply of `press`, whose plan waits no more: the
/// read of the settings that tells what became of it.
fn lost(sides: &mut Sides, press: u64) -> u64 {
    let requests = sides.applied(press, Answer::Lost);
    let [Request::FindPlan { check, .. }] = requests[..] else {
        panic!("the plan is asked for first, not {requests:?}");
    };
    let Some(Request::Settle { check }) = sides.plan_found(check, Found::Gone) else {
        panic!("one read settles it");
    };
    check
}

/// This computer's prompt can still be open when the answer is lost, on the
/// same link. Settings that don't hold the change yet prove nothing then.
#[test]
fn a_change_that_still_waits_after_a_lost_answer_is_never_called_unmade() {
    let (mut sides, number) = applying(&offline());
    let requests = sides.applied(number, Answer::Lost);
    let [Request::FindPlan { check, ref digest }] = requests[..] else {
        panic!("the plan is asked for first, not {requests:?}");
    };
    assert_eq!(digest, DIGEST);
    assert_eq!(sides.plan_found(check, Found::Waits), None);
    assert_eq!(sides.progress(), Progress::Waiting);
    assert_eq!(sides.said(), None);
    assert_eq!(sides.approval().err(), Some(Blocked::Busy));
}

#[test]
fn after_a_lost_apply_only_the_whole_entry_says_it_was_saved() {
    use Progress::{Idle, Saved, Unknown};
    let online = online_entry();
    let layers = |own: &Value, effective: &Value| Held {
        own: Some(own.clone()),
        effective: Some(effective.clone()),
        generation: GENERATION + 1,
        ..offline()
    };
    let before = entry_with(FoldersOffline, &[NOTES]);
    for (what, held, progress) in [
        ("the whole entry", Some(layers(&online, &online)), Saved),
        ("the entry as it was", Some(offline()), Idle),
        (
            "only the person's own",
            Some(layers(&online, &before)),
            Unknown,
        ),
        ("only in effect", Some(layers(&before, &online)), Unknown),
        (
            "other folders",
            Some(Held::new(&with(&online, "folders", json!(["/"])))),
            Unknown,
        ),
        (
            "another program",
            Some(Held::new(&with(&online, "command", json!("sh")))),
            Unknown,
        ),
        (
            "no entry",
            Some(Held {
                own: None,
                effective: None,
                ..offline()
            }),
            Unknown,
        ),
        ("a failed read", None, Unknown),
    ] {
        let (mut sides, number) = applying(&offline());
        let check = lost(&mut sides, number);
        assert_eq!(sides.progress(), Progress::Checking);
        assert_eq!(sides.approval().err(), Some(Blocked::Busy));
        let show = held.map(|held| held.show());
        assert!(sides.settled(check, show.as_ref()), "{what}");
        assert_eq!(sides.progress(), progress, "{what}");
        assert!(!sides.settled(check, show.as_ref()), "answered once");
        match progress {
            Saved => assert_eq!(sides.check_again(), None),
            Idle => {
                assert_eq!(sides.said(), Some(&Said::NotChanged), "{what}");
                assert!(sides.approval().is_ok());
            }
            // Check again reads once more, and a press is still held back.
            _ => {
                assert_eq!(
                    sides.progress().words(),
                    Some("Couldn\u{2019}t tell whether the sandbox was changed.")
                );
                let Some(Request::Settle { check: again }) = sides.check_again() else {
                    panic!("{what}: another read");
                };
                assert_ne!(again, check);
                assert_eq!(sides.approval().ok(), None);
                assert!(sides.settled(again, Some(&layers(&online, &online).show())));
                assert_eq!(sides.progress(), Saved, "{what}");
            }
        }
    }
}

#[test]
fn folders_written_out_as_none_are_the_same_as_folders_taken_away() {
    let held = Held::new(&without(&entry_with(FoldersOffline, &[NOTES]), "cwd"));
    let mut sides = opened_with(&held);
    pick(&mut sides, FoldersOffline, &[]);
    let number = press(&mut sides);
    let plan = plan_view(
        &[changed(
            "/servers/notes/folders",
            &json!([NOTES]),
            &json!(null),
        )],
        &json!({}),
    );
    assert_eq!(
        applies(&sides.planned(number, Planned::Plans(vec![plan]))),
        1
    );
    let check = lost(&mut sides, number);
    let after = without(held.own.as_ref().unwrap(), "folders");
    let found = Held {
        effective: Some(with(&after, "folders", json!([]))),
        ..Held::new(&after)
    };
    assert!(sides.settled(check, Some(&found.show())));
    assert_eq!(sides.progress(), Progress::Saved);
}

/// The app's own change that still waits is told by its plan, which the app
/// knows by the digest it keeps.
#[test]
fn after_a_link_change_the_plan_itself_says_whether_the_change_still_waits() {
    let (mut sides, number) = applying(&offline());
    // The link goes: there is nothing to read on until another is there.
    assert_eq!(sides.link_changed(None), None);
    assert_eq!(sides.progress(), Progress::Checking);
    let Some(Request::FindPlan { check, digest }) = sides.link_changed(Some(2)) else {
        panic!("the plan is asked for");
    };
    assert_eq!(digest, DIGEST);
    // The old link's answer counts for nothing.
    assert_eq!(sides.applied(number, Answer::Applied(13)), []);
    assert_eq!(sides.progress(), Progress::Checking);

    assert_eq!(sides.plan_found(check, Found::Waits), None);
    assert_eq!(sides.progress(), Progress::Waiting);
    assert_eq!(
        sides.progress().words(),
        Some("A change to the local servers\u{2019} settings is waiting for approval.")
    );
    assert_eq!(sides.approval().ok(), None);

    // A read that fails can't tell, and Check again asks for the plan again.
    let Some(Request::FindPlan { check, .. }) = sides.check_again() else {
        panic!("the plan is asked for");
    };
    assert_eq!(sides.plan_found(check, Found::Failed), None);
    assert_eq!(sides.progress(), Progress::Unknown);
    let Some(Request::FindPlan { check, .. }) = sides.check_again() else {
        panic!("the plan is asked for");
    };

    // It is gone: applied or dropped, which one settings read tells.
    let Some(Request::Settle { check: settle }) = sides.plan_found(check, Found::Gone) else {
        panic!("the settings are read once");
    };
    assert_eq!(sides.plan_found(check, Found::Gone), None, "answered once");

    // The link changes again before that answers.
    let Some(Request::FindPlan { check, .. }) = sides.link_changed(Some(3)) else {
        panic!("the plan is asked for");
    };
    let saved = Held::new(&online_entry()).show();
    assert!(!sides.settled(settle, Some(&saved)));
    let Some(Request::Settle { check: settle }) = sides.plan_found(check, Found::Gone) else {
        panic!("the settings are read once");
    };
    assert!(sides.settled(settle, Some(&saved)));
    assert_eq!(sides.progress(), Progress::Saved);

    // Started again, the app says nothing of any change.
    let fresh = self::sides(&list_with(FoldersOffline, &[NOTES]), &offline());
    assert_eq!(fresh.progress(), Progress::Idle);
    assert_eq!((fresh.server(), fresh.said()), (None, None));
    assert_eq!(side_of(&fresh, &overview_row("notes")).notes, []);
}

#[test]
fn a_plan_that_is_gone_is_told_from_one_that_couldnt_be_read() {
    let refused = |code: &str| {
        CallError::Module(serde_json::from_value(json!({ "code": code, "message": "no" })).unwrap())
    };
    assert_eq!(found(Ok(())), Found::Waits);
    assert_eq!(found(Err(&refused("unknown_plan"))), Found::Gone);
    assert_eq!(found(Err(&refused("plan_unknown"))), Found::Gone);
    assert_eq!(found(Err(&refused("owner_required"))), Found::Failed);
}

#[test]
fn closing_stops_what_isnt_sent_yet_and_the_server_waits_for_what_is() {
    // While the plan is made: it is dropped.
    let mut sides = opened(FoldersOffline, &[NOTES]);
    pick(&mut sides, FoldersInternet, &[NOTES]);
    let number = press(&mut sides);
    sides.close();
    assert!(sides.held("notes"));
    // Another opening, in this window or another, can't press meanwhile.
    open(&mut sides, &offline());
    assert_eq!(sides.sandbox().unwrap().picked(), Some(FoldersOffline));
    pick(&mut sides, Full, &[]);
    assert_eq!(sides.approval().err(), Some(Blocked::Busy));
    let plan = internet_plan(FoldersOffline, FoldersInternet, &json!({}));
    assert_eq!(
        sides.planned(number, Planned::Plans(vec![plan])),
        [Request::Discard(DIGEST.into())]
    );
    assert_eq!((sides.progress(), sides.said()), (Progress::Idle, None));
    assert!(sides.approval().is_ok());

    // While it is applied: its late answer says nothing in the new opening.
    for answer in [Answer::Applied(13), Answer::Lost, Answer::Declined] {
        let (mut sides, number) = applying(&offline());
        sides.close();
        open(&mut sides, &offline());
        pick(&mut sides, Full, &[]);
        assert_eq!(sides.approval().err(), Some(Blocked::Busy));
        let requests = sides.applied(number, answer.clone());
        assert_eq!(applies(&requests), 0);
        assert!(
            !requests
                .iter()
                .any(|request| matches!(request, Request::Settle { .. } | Request::Plan { .. })),
            "{answer:?}: {requests:?}"
        );
        assert_eq!((sides.progress(), sides.said()), (Progress::Idle, None));
        assert_eq!(sides.sandbox().unwrap().picked(), Some(Full));
        assert!(!sides.held("notes"));
    }

    // The dialog moves to another window: the press stays behind.
    let mut sides = opened(FoldersOffline, &[NOTES]);
    pick(&mut sides, FoldersInternet, &[NOTES]);
    let number = press(&mut sides);
    sides.moved();
    assert_eq!(sides.approval().err(), Some(Blocked::Busy));
    let plan = internet_plan(FoldersOffline, FoldersInternet, &json!({}));
    assert_eq!(
        sides.planned(number, Planned::Plans(vec![plan])),
        [Request::Discard(DIGEST.into())]
    );
    assert_eq!(sides.sandbox().unwrap().picked(), Some(FoldersInternet));
}

/// Without a daemon link there is nothing to press on.
#[test]
fn nothing_is_pressed_without_a_link() {
    let mut sides = Sides::default();
    read_list(&mut sides, Some(&list_with(FoldersOffline, &[NOTES])));
    read_settings(&mut sides, Some(&offline().show()));
    assert_eq!(button(&sides), DISABLED);
    assert_eq!(sides.open("notes"), None);
}

/// Both buttons beside a failed start: Retry only reads the tool list, and
/// Review sandbox… only opens the page.
#[test]
fn neither_button_beside_a_failed_start_changes_the_sandbox() {
    let row = overview_row("notes");
    let (_, _, body) = retry(&row);
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap(),
        json!({
            "method": "connections.tools",
            "params": { "connection_id": "plugin-added__notes" },
        })
    );

    let mut list: Value =
        serde_json::from_slice(&with_status("refused", Some("cwd_outside_folders"))).unwrap();
    list["rows"][1]["access"] = json!({ "effective": "folders_offline", "folders": [] });
    let held = Held::new(&entry_with(FoldersOffline, &[]));
    let mut sides = sides(&list_of(&list), &held);
    let side = side_of(&sides, &row);
    assert!(side.retry);
    assert_eq!(
        side.change,
        Some(Button {
            label: "Review sandbox\u{2026}",
            enabled: true
        })
    );
    open(&mut sides, &held);
    let sandbox = sides.sandbox().unwrap();
    assert_eq!(
        (sandbox.picked(), sandbox.folders()),
        (Some(FoldersOffline), &[][..])
    );
    assert!(!sides.held("notes"));
    assert_eq!(sides.review().err(), Some(Blocked::WorkingFolderOutside));
}

#[test]
fn a_plan_that_says_nothing_to_approve_or_leaves_a_part_out_is_not_applied() {
    let mut control = opened(FoldersOffline, &[NOTES]);
    pick(&mut control, FoldersInternet, &[NOTES]);
    let control_press = press(&mut control);
    let control_plan = internet_plan(FoldersOffline, FoldersInternet, &json!({}));
    assert_eq!(
        applies(&control.planned(control_press, Planned::Plans(vec![control_plan]))),
        1
    );

    for kind in ["nothing_to_approve", "waiting_modules"] {
        let mut sides = opened(FoldersOffline, &[NOTES]);
        pick(&mut sides, FoldersInternet, &[NOTES]);
        let number = press(&mut sides);
        let mut plan = internet_plan(FoldersOffline, FoldersInternet, &json!({}));
        if kind == "nothing_to_approve" {
            plan.nothing_to_approve = true;
        } else {
            plan.waiting_modules = vec![crate::wire::settings::WaitingModule {
                module_id: "occipital".into(),
                state: "off".into(),
                message: "Chat Views is off, so its changed settings wait until it runs again."
                    .into(),
            }]
            .into();
        }
        let requests = sides.planned(number, Planned::Plans(vec![plan]));
        assert_eq!(applies(&requests), 0, "{kind}: {requests:?}");
        assert_eq!(requests, [Request::Discard(DIGEST.into())], "{kind}");
        assert_eq!(sides.said(), Some(&Said::Mismatch), "{kind}");
    }
}
