//! Pictures of the History tab, from the recorded answers. The Fonsos in them
//! are given ids of the sample fleet, so that their creatures show.

use alfonso_core::wire::answer_history::held::{At, Standing};
use alfonso_core::wire::answer_history::{self as history, Page};
use alfonso_core::wire::health::ModuleNames;
use serde_json::{Value, json};

use super::super::scenes as lists;
use super::{Answers, Pick, delete, query_of, rules};
use crate::source::answer_history;
use crate::state::App;
use crate::views::Component;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("permission-history-you", you),
    ("permission-history-opened", opened),
    ("permission-history-program-input", |s| {
        program_input(s, "el_1")
    }),
    ("permission-history-always", always),
    ("permission-history-folder-choice", folder_choice),
    ("permission-history-everybody", everybody),
    ("permission-history-removed", removed),
    ("permission-history-members", members),
    ("permission-history-about-many", about_many),
    ("permission-history-computers", computers),
    ("permission-history-missing", missing),
    ("permission-history-unpaired-computer", unpaired_computer),
    ("permission-history-empty", empty),
    ("permission-history-reading", reading),
    ("permission-history-delete", delete_question),
    ("permission-history-delete-computers", delete_computers),
    ("permission-history-deleted", deleted),
    ("permission-history-narrow", narrow),
    ("permission-history-only", only_cedars),
    ("permission-history-only-none", only_marbles),
];

pub(super) const PANE: u64 = 2;
/// The clock of the recorded calls.
const NOW: i64 = 1_800_028_800_000;

const PAGES: &str = include_str!("../../../../fixtures/answer-history-v1.1/pages.json");
const MEMBERS: &str = include_str!("../../../../fixtures/answer-history-v1.1/members.json");
const REMOVED: &str = include_str!("../../../../fixtures/answer-history-v1.1/removed.json");
const DELETED: &str = include_str!("../../../../fixtures/answer-history-v1.1/deleted.json");
const EMPTY: &str = include_str!("../../../../fixtures/answer-history-v1.1/empty.json");

/// This computer's modules, with an Approvals that keeps a history or an
/// older one.
pub(crate) fn offer(s: &mut App, offered: bool) {
    let provides: &[&str] = if offered { &[history::CAPABILITY] } else { &[] };
    let catalog = json!({"op": "catalog.list", "generation": 1, "modules": [
        {"module_id": "cingulate", "nonce_verified": true, "ready": true, "roles": [],
         "control_ops": [],
         "capabilities": {"provides": provides, "requires": [], "must_never_reach": []}}
    ]});
    let catalog = serde_json::from_value(catalog).expect("the scenes' modules");
    s.data
        .apply_module_names(ModuleNames::from_catalog(&catalog));
}

/// The entries and names recorded as `story`, with the sample fleet's ids.
pub(super) fn recorded(s: &App, file: &str, story: &str) -> Value {
    let file = file
        .replace("agent-cedar", &s.model.agents[0].id)
        .replace("agent-marble", &s.model.agents[1].id);
    let file: Value = serde_json::from_str(&file).expect("a recorded file");
    let steps = file["steps"].as_array().expect("its steps");
    let mut steps = steps.iter().filter(|step| step["story"] == story);
    steps.next().expect("the story")["reply"]["result"].clone()
}

pub(super) fn page(result: &Value) -> Page {
    let body = json!({ "result": result }).to_string();
    history::page(body.as_bytes()).expect("a readable page").0
}

/// Everything the person answered, on one page.
fn answered(s: &App) -> Value {
    let mut all = recorded(s, PAGES, "first page");
    for story in ["next page", "last page"] {
        join(&mut all, recorded(s, PAGES, story));
    }
    all.as_object_mut().expect("a page").remove("next_before");
    all
}

/// Puts the answers of `more` into `all`, newest first.
fn join(all: &mut Value, more: Value) {
    let entries = all["entries"].as_array_mut().expect("entries");
    entries.extend(more["entries"].as_array().expect("entries").iter().cloned());
    entries.sort_by_key(|entry| std::cmp::Reverse(entry["answeredAtMs"].as_i64()));
    for (id, name) in more["names"].as_object().expect("names") {
        all["names"][id] = name.clone();
    }
}

/// The page with no history read yet, outside any Fonso's group.
pub(super) fn set_up(s: &mut App) {
    crate::pane_outside(s, Component::Permissions);
    s.pin_sample_time(NOW);
    s.model.agents[0].name = "Cedar".into();
    s.model.agents[1].name = "Marble".into();
    offer(s, true);
    s.data.permissions.inventory = Some(Default::default());
}

/// Shows the tab with what `computers` gave, and the answer `open` opened.
pub(super) fn show(
    s: &mut App,
    answers: Answers,
    open: Option<&str>,
    computers: Vec<(At, &str, Standing, Vec<Page>)>,
) {
    let mut pick = Pick {
        history: true,
        answers,
        ..Pick::default()
    };
    if let Some(open) = open {
        pick.open = computers.iter().find_map(|(at, _, _, pages)| {
            let mut entries = pages.iter().flat_map(|page| &page.entries);
            let entry = entries.find(|entry| entry.id == open)?;
            Some(rules::Key {
                computer: at.clone(),
                entry: entry.id.clone(),
                at_ms: entry.answered_at_ms,
            })
        });
    }
    answer_history::scene(&mut s.data, &query_of(&pick, None), computers);
    let state = &mut s.windows.scene_mut().panes.permissions.history;
    state.panes.insert(PANE, pick);
}

pub(super) const REACHED: Standing = Standing::Offered(1);

/// One computer, with one page.
fn one(s: &mut App, answers: Answers, open: Option<&str>, result: impl FnOnce(&App) -> Value) {
    if !s.sample() {
        return;
    }
    set_up(s);
    let page = page(&result(s));
    show(s, answers, open, vec![(None, "Desk", REACHED, vec![page])]);
}

fn you(s: &mut App) {
    one(s, Answers::You, None, answered);
}
fn opened(s: &mut App) {
    one(s, Answers::You, Some("el_7"), answered);
}

pub(super) fn program_input(s: &mut App, open: &str) {
    if s.sample() {
        s.pick_theme(alfonso_core::appearance::Theme::Light);
    }
    one(s, Answers::You, Some(open), |_| {
        use crate::panes::ask_dialog::program_input_scenes::routes;
        let routes = routes();
        let desktop = &routes["local-desktop"];
        let mut allowed = desktop["history"]["reply"]["result"].clone();
        join(
            &mut allowed,
            desktop["declineHistory"]["reply"]["result"].clone(),
        );
        allowed
    });
}
fn always(s: &mut App) {
    one(s, Answers::You, Some("acc_9"), answered);
}

fn folder_choice(s: &mut App) {
    one(s, Answers::You, Some("acc_7"), |s| {
        let recording: Value = serde_json::from_str(include_str!(
            "../../../../fixtures/folder-choice-v1/answers.json"
        ))
        .expect("the folder answer recording");
        let mut wider = recording["wider"]["history"]["reply"]["result"].clone();
        wider["entries"]
            .as_array_mut()
            .unwrap()
            .retain(|row| row["id"] == "acc_7");
        let mut ordinary = answered(s);
        ordinary["entries"]
            .as_array_mut()
            .unwrap()
            .retain(|row| row["id"] == "acc_9");
        join(&mut wider, ordinary);
        wider
    });
}

fn everybody(s: &mut App) {
    one(s, Answers::Everybody, None, |s| {
        let mut all = answered(s);
        join(&mut all, recorded(s, PAGES, "answered by a Fonso"));
        all
    });
}

fn removed(s: &mut App) {
    let open = Some("rm_1799838000000_3");
    one(s, Answers::You, open, |s| {
        recorded(s, REMOVED, "the removals")
    });
}

/// A permission for two Fonsos, and an answer that ticked parts of a list.
fn members(s: &mut App) {
    one(s, Answers::You, Some("el_3"), |s| {
        recorded(s, MEMBERS, "rarer members")
    });
}

/// Requests a service filed for 40 Fonsos, of which a row shows two and
/// counts the rest. The recorded answers name two at most, so this adds to
/// them.
fn about_many(s: &mut App) {
    one(s, Answers::You, None, |s| {
        let mut all = answered(s);
        let ids: Vec<Value> = s
            .model
            .agents
            .iter()
            .map(|agent| json!(agent.id))
            .chain((0..).map(|at| json!(format!("agent-{at}"))))
            .take(40)
            .collect();
        let entries = all["entries"].as_array_mut().expect("entries");
        for (at, count) in [(0, 40), (3, 2)] {
            entries[at]["subject"] = json!({"label": "Credential Vault"});
            entries[at]["about"] = json!(ids[..count]);
        }
        all
    });
}

/// This computer's answers and those on Studio.
fn two(s: &mut App, studio: Standing) {
    if !s.sample() {
        return;
    }
    set_up(s);
    let here = page(&answered(s));
    let there = match studio {
        Standing::Offered(_) => vec![page(&recorded(s, REMOVED, "the removals"))],
        _ => Vec::new(),
    };
    let mut computers = vec![
        (None, "Desk", REACHED, vec![here]),
        (Some("studio".into()), "Studio", studio, there),
    ];
    if studio == Standing::Unreachable {
        // One that is only too old says something else.
        let old = (Some("shed".into()), "Shed", Standing::Absent, Vec::new());
        computers.push(old);
    }
    show(s, Answers::You, None, computers);
}

fn computers(s: &mut App) {
    two(s, REACHED);
}
fn missing(s: &mut App) {
    two(s, Standing::Unreachable);
}

pub(in crate::panes::permissions) fn unpaired_computer(s: &mut App) {
    two(s, Standing::Unreachable);
    crate::panes::computers::desktop::scenes::one_app_pairing_missing(s);
}
fn empty(s: &mut App) {
    one(s, Answers::You, None, |s| {
        recorded(s, EMPTY, "nothing answered yet")
    });
}

fn reading(s: &mut App) {
    if !s.sample() {
        return;
    }
    set_up(s);
    let waiting = vec![(None, "Desk", Standing::Unknown, Vec::new())];
    show(s, Answers::You, None, waiting);
}

fn delete_question(s: &mut App) {
    if s.sample() {
        you(s);
        delete::scene(s, PANE, None);
    }
}
fn delete_computers(s: &mut App) {
    if s.sample() {
        computers(s);
        delete::scene(s, PANE, None);
    }
}
fn deleted(s: &mut App) {
    one(s, Answers::You, None, |s| {
        recorded(s, DELETED, "the list after deleting")
    });
}

/// Long words in every place a name or a title goes.
fn narrow(s: &mut App) {
    const LONG: &str = "used for accessibility and documentation reviews";
    if !s.sample() {
        return;
    }
    set_up(s);
    let mut all = answered(s);
    join(&mut all, recorded(s, PAGES, "answered by a Fonso"));
    for name in all["names"].as_object_mut().expect("names").values_mut() {
        *name = format!("{}, {LONG}", name.as_str().unwrap_or_default()).into();
    }
    for entry in all["entries"].as_array_mut().expect("entries") {
        if entry["subject"]["viaWorker"] == true {
            entry["subject"]["workerTitle"] = format!("Repair the parser {LONG}").into();
        }
        if entry["answeredBy"]["deviceName"].is_string() {
            entry["answeredBy"]["deviceName"] = format!("Phone {LONG}").into();
        }
    }
    let studio = page(&recorded(s, REMOVED, "the removals"));
    let studio_name = format!("Studio, {LONG}");
    let computers = vec![
        (None, "Desk", REACHED, vec![page(&all)]),
        (
            Some("studio".into()),
            studio_name.as_str(),
            REACHED,
            vec![studio],
        ),
    ];
    show(s, Answers::Everybody, Some("el_3"), computers);
}

/// "Allowed now" as an answer's button leaves it: the permissions of the
/// sample's Fonso `at` alone. Cedar and Mika hold some, Marble holds none.
fn only(s: &mut App, at: usize) {
    if !s.sample() {
        return;
    }
    you(s);
    let cedar = json!(s.model.agents[0].id).to_string();
    let list = lists::reply(lists::website(lists::both_applied())).to_string();
    let list = serde_json::from_str(&list.replace("\"Ada\"", &cedar)).expect("the list");
    lists::land(s, &list);
    let whose = rules::Whose {
        id: s.model.agents[at].id.clone(),
        name: s.model.agents[at].name.clone(),
    };
    let state = &mut s.windows.scene_mut().panes.permissions.history;
    let pick = state.panes.get_mut(&PANE).expect("the shown tab");
    pick.history = false;
    pick.fonso = Some(whose);
}

fn only_cedars(s: &mut App) {
    only(s, 0);
}
fn only_marbles(s: &mut App) {
    only(s, 1);
}
