//! What removed projects left on this computer, reached with the keyboard:
//! their fold at the end of the menu, their page with its memories and its
//! notes, and what happens when a project goes or comes back meanwhile.

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

use alfonso_core::{
    magic_context::{
        dispatch::HOLD,
        memories::WORDS_NOTE,
        place::{Destination, Tab},
    },
    wire::Op,
};
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

use super::{
    CHOOSE, FIND, Runs, focus, key, open_tab, project, projects, tab_to, until, view,
    window_replies,
};
use crate::{
    screen_tests::{click, labelled, rect_of},
    shown::Shown,
    source::magic_context as source,
    state::App,
};

const FOLD: &str = "mc-removed-projects";
const ATLAS: &str = "pj-atlas";
const SITE: &str = "0f3a9c1e-old-website";
const RAFFLE: &str = "cafe0123-raffle";
const DELETE_ALL: &str = "mc-delete-all";
const CONFIRM_DELETE: &str = "mc-hold-delete-all";
const COMPUTER: &str = "0123456789abcdef0123456789abcdef";
const COUNTS: &str = "Deletes 7 memories, 2 observations and 2 notes for good on this computer only, not on other computers.";
const VERSION: &str = "f73c728615d6830488a89317fbca09c2761b4474d282b1ebc348808288a794b5";
const DIGEST: &str = "ffb22b32f3953988bed4f31a368c8f4a09741f25c63ac2f8100e43a0932a8bd8";
const NEXT_DIGEST: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

macro_rules! delete_sample {
    ($name:literal) => {
        include_str!(concat!(
            "../../../fixtures/mc-user-commands-leftovers-delete-v1/",
            $name,
            ".json"
        ))
    };
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Delete {
    Applied,
    Started,
    Lost,
    Declined,
    Exists,
    Expired,
    /// All that is left is shared with other computers.
    OnlyShared,
}
/// 3 November 2023, eleven days before the sample's now.
const REMOVED_AT: i64 = 1_699_000_000_000;

/// The memories, by number and status, and the notes that Magic Context keeps
/// of one project.
#[derive(Clone, Default)]
struct Kept {
    memories: Vec<(u64, &'static str)>,
    notes: Vec<(u64, &'static str)>,
    changed_at: i64,
}

/// The two services behind the place: the projects that exist, what is kept
/// of each, and the names of the removed ones.
struct World {
    existing: Vec<(&'static str, &'static str)>,
    /// Whether the list of existing projects can be read.
    lists_existing: bool,
    kept: BTreeMap<&'static str, Kept>,
    /// Whether Magic Context knows the list of its projects.
    lists_kept: bool,
    /// The rows of `project.removed`, in the shape of its recorded reply. None
    /// stands for an older version, which refuses the operation.
    names: Option<Value>,
    asked: Vec<Op>,
    delete: Option<Delete>,
    reviews: usize,
    request_id: Option<String>,
    status_ids: Vec<String>,
    finished: bool,
}

type Shared = Arc<Mutex<World>>;

fn world() -> World {
    World {
        existing: vec![(ATLAS, "Atlas"), ("pj-notes", "Field notes")],
        lists_existing: true,
        kept: BTreeMap::from([
            (
                ATLAS,
                Kept {
                    memories: vec![(2, "active")],
                    notes: vec![],
                    changed_at: 30,
                },
            ),
            (
                SITE,
                Kept {
                    memories: vec![(71, "active"), (72, "permanent"), (73, "archived")],
                    notes: vec![(9, "active")],
                    changed_at: 20,
                },
            ),
            (
                RAFFLE,
                Kept {
                    memories: vec![],
                    notes: vec![(1, "active"), (2, "active")],
                    changed_at: 10,
                },
            ),
        ]),
        lists_kept: true,
        names: Some(json!([
            {"project_id": SITE, "name": "Old website", "removed_at_ms": REMOVED_AT},
            {"project_id": RAFFLE, "name": "Raffle 2023", "removed_at_ms": REMOVED_AT},
        ])),
        asked: Vec::new(),
        delete: None,
        reviews: 0,
        request_id: None,
        status_ids: Vec::new(),
        finished: false,
    }
}

fn read(op: Op, fields: Value) -> Vec<u8> {
    let mut result = json!({"schema": 1, "op": op.name(), "as_of_ms": 1_700_000_000_000_i64});
    result
        .as_object_mut()
        .unwrap()
        .extend(fields.as_object().unwrap().clone());
    serde_json::to_vec(&json!({"result": result})).unwrap()
}

fn refusal() -> Vec<u8> {
    br#"{"error":{"code":"unknown_method","message":"no such operation"}}"#.to_vec()
}

fn memory(owner: &str, id: u64, status: &str) -> Value {
    let page: Value = serde_json::from_str(include_str!(
        "../../../fixtures/mc-app-read-samples-v26/memories-page.json"
    ))
    .unwrap();
    let mut row = page["response"]["result"]["memories"][0].clone();
    row["id"] = id.into();
    row["owner"] = owner.into();
    row["status"] = status.into();
    row["category"] = "project:rules".into();
    row["content"] = format!("Memory {id} of a project that went").into();
    row
}

fn note(id: u64, status: &str) -> Value {
    let at = 1_699_000_000_000 + id as i64;
    json!({
        "id": id, "type": "session", "status": status,
        "content": format!("Note {id}\n\nIts second paragraph."),
        "created_at": at, "updated_at": at,
    })
}

impl World {
    fn with_delete(delete: Delete) -> Self {
        Self {
            delete: Some(delete),
            ..world()
        }
    }

    fn deletion(&mut self, op: Op, params: &Value) -> Option<Vec<u8>> {
        let delete = self.delete?;
        let envelope = |body: &str| format!(r#"{{"result":{body}}}"#).into_bytes();
        let command = params["id"] == "project_leftovers_delete";
        Some(match op {
            Op::OccipitalCommandsList if params["subject"]["project_id"] == SITE => {
                let mut list: Value =
                    serde_json::from_slice(&source::recorded_call(op, params)?).unwrap();
                list["result"]["commands"]
                    .as_array_mut()
                    .unwrap()
                    .push(source::leftovers_declaration());
                list.to_string().into_bytes()
            }
            Op::NodeSelf => envelope(&json!({"box_id": COMPUTER}).to_string()),
            Op::McProjectRemovalReview if params["project_id"] == SITE => {
                self.reviews += 1;
                let sample =
                    include_str!("../../../fixtures/mc-project-removal-v2/review-sharing-on.json");
                if delete == Delete::OnlyShared {
                    let mut review: Value = serde_json::from_str(sample).unwrap();
                    let groups = review["result"]["groups"].as_array_mut().unwrap();
                    groups.retain(|group| group["scope"] != "this_computer");
                    assert!(!groups.is_empty());
                    review.to_string().into_bytes()
                } else if delete != Delete::Expired || self.reviews == 1 {
                    sample.as_bytes().to_vec()
                } else {
                    let mut review: Value = serde_json::from_str(sample).unwrap();
                    review["result"]["review_digest"] = NEXT_DIGEST.into();
                    review["result"]["groups"][1]["counts"]["memories"] = 8.into();
                    review.to_string().into_bytes()
                }
            }
            Op::OccipitalCommandsPreview if command => {
                assert_eq!(
                    params["subject"],
                    json!({"kind":"project", "project_id": SITE})
                );
                assert_eq!(params["args"]["groups"], "memories_local,notes");
                match delete {
                    Delete::Exists => {
                        self.existing.push((SITE, "Old website"));
                        envelope(delete_sample!("preview-project-exists"))
                    }
                    Delete::Expired if self.reviews == 1 => {
                        assert_eq!(params["args"]["review_digest"], DIGEST);
                        envelope(delete_sample!("preview-review-expired"))
                    }
                    Delete::Expired => {
                        assert_eq!(params["args"]["review_digest"], NEXT_DIGEST);
                        envelope(
                            &delete_sample!("preview")
                                .replace("Deletes 7", "Deletes 8")
                                .replace(VERSION, "new-preview-version"),
                        )
                    }
                    _ => {
                        assert_eq!(params["args"]["review_digest"], DIGEST);
                        envelope(delete_sample!("preview"))
                    }
                }
            }
            Op::OccipitalCommandsRun if command => {
                assert_eq!(params["subject"]["project_id"], SITE);
                assert_eq!(
                    params["args"],
                    json!({"review_digest": DIGEST, "groups": "memories_local,notes"})
                );
                assert_eq!(params["preview_version"], VERSION);
                assert!(self.request_id.is_none(), "never send a second run");
                self.request_id = Some(params["request_id"].as_str().unwrap().into());
                match delete {
                    Delete::Applied => {
                        self.kept.remove(SITE);
                        self.finished = true;
                        envelope(delete_sample!("run-applied"))
                    }
                    Delete::Started => envelope(delete_sample!("run-started")),
                    Delete::Lost => Vec::new(),
                    Delete::Declined => envelope(delete_sample!("run-declined")),
                    _ => panic!("a refused preview cannot be run"),
                }
            }
            Op::McProjectRemovalStatus => {
                let id = params["removal_id"].as_str().unwrap();
                assert_eq!(Some(id), self.request_id.as_deref());
                self.status_ids.push(id.into());
                if self.finished {
                    envelope(&json!({"computer": COMPUTER, "removal_id": id, "receipt": "known", "groups": [
                        {"group":"memories_local", "scope":"this_computer", "status":"done", "deleted":9, "kept_changed": usize::from(delete == Delete::Started)},
                        {"group":"notes", "scope":"this_computer", "status":"done", "deleted":2, "kept_changed":0}
                    ]}).to_string())
                } else {
                    envelope(&json!({"computer": COMPUTER, "removal_id": id, "receipt": "known", "groups": [
                        {"group":"memories_local", "scope":"this_computer", "status":"done", "deleted":9, "kept_changed":0},
                        {"group":"notes", "scope":"this_computer", "status":"pending"}
                    ]}).to_string())
                }
            }
            _ => return None,
        })
    }

    fn counts(&self, project: &str) -> [usize; 3] {
        let kept = &self.kept[project];
        let of = |status| kept.memories.iter().filter(|(_, is)| *is == status).count();
        [of("active"), of("permanent"), of("archived")]
    }

    fn answer(&mut self, op: Op, params: &Value) -> Option<Vec<u8>> {
        if let Some(reply) = self.deletion(op, params) {
            return Some(reply);
        }
        let owner = |name: &str| {
            let id = params[name].as_str()?;
            let (id, _) = self.kept.get_key_value(id)?;
            (*id != ATLAS).then_some(*id)
        };
        Some(match op {
            Op::McProjectsList | Op::ProjectRemoved => {
                self.asked.push(op);
                match (op, &self.names) {
                    (Op::McProjectsList, _) if self.lists_kept => {
                        let mut rows: Vec<_> = self.kept.iter().collect();
                        rows.sort_by_key(|(_, kept)| -kept.changed_at);
                        let rows: Vec<_> = rows
                            .into_iter()
                            .map(|(id, kept)| {
                                let [active, permanent, archived] = self.counts(id);
                                json!({
                                    "project": id, "notes": kept.notes.len(),
                                    "changed_at": kept.changed_at,
                                    "memories": {
                                        "active": active, "permanent": permanent,
                                        "archived": archived,
                                    },
                                })
                            })
                            .collect();
                        read(op, json!({"projects": rows}))
                    }
                    (Op::ProjectRemoved, Some(names)) => {
                        serde_json::to_vec(&json!({"result": {"projects": names}})).unwrap()
                    }
                    _ => refusal(),
                }
            }
            Op::McMemoriesStats if owner("owner").is_some() => {
                let id = owner("owner")?;
                let [active, permanent, archived] = self.counts(id);
                let total = active + permanent + archived;
                let kinds = match total {
                    0 => json!({}),
                    _ => json!({"project:rules": {
                        "active": active, "permanent": permanent, "archived": archived,
                    }}),
                };
                read(
                    op,
                    json!({"level": "project", "owner": id, "total": total, "by_category": kinds}),
                )
            }
            Op::McMemoriesPage if owner("owner").is_some() => {
                let id = owner("owner")?;
                let live = params["status"] == "live";
                let rows: Vec<_> = self.kept[id]
                    .memories
                    .iter()
                    .filter(|(_, status)| (*status != "archived") == live)
                    .map(|(number, status)| memory(id, *number, status))
                    .collect();
                read(
                    op,
                    json!({"level": "project", "owner": id, "memories": rows}),
                )
            }
            Op::McMemoriesGet if params["id"].as_u64() > Some(70) => {
                let number = params["id"].as_u64()?;
                let (id, status) = self.kept.iter().find_map(|(id, kept)| {
                    let row = kept.memories.iter().find(|(row, _)| *row == number)?;
                    Some((*id, row.1))
                })?;
                let mut row = memory(id, number, status);
                row["merged_from"] = json!([]);
                row["superseded_by"] = Value::Null;
                row["history"] = json!([]);
                read(op, json!({"memory": row}))
            }
            Op::McNotesPage => {
                assert!(params.get("session").is_none(), "the notes of every chat");
                let mut rows = self.kept.get(params["project"].as_str()?)?.notes.clone();
                rows.sort_by_key(|(id, _)| std::cmp::Reverse(*id));
                let rows: Vec<_> = rows
                    .into_iter()
                    .map(|(id, status)| note(id, status))
                    .collect();
                read(op, json!({"notes": rows}))
            }
            Op::OccipitalCommandsRun => {
                let id = params["subject"]["project_id"].as_str()?;
                let numbers: Vec<u64> = params["args"]["ids"]
                    .as_str()?
                    .split(',')
                    .map(|id| id.parse().unwrap())
                    .collect();
                let kept = self.kept.get_mut(id)?;
                match params["id"].as_str()? {
                    "project_memory_delete" => {
                        kept.memories.retain(|(id, _)| !numbers.contains(id));
                    }
                    "note_delete" => kept.notes.retain(|(id, _)| !numbers.contains(id)),
                    "note_dismiss" => {
                        for note in &mut kept.notes {
                            if numbers.contains(&note.0) {
                                note.1 = "dismissed";
                            }
                        }
                    }
                    other => panic!("nobody pressed {other}"),
                }
                br#"{"result":{"outcome":"applied","facts":[]}}"#.to_vec()
            }
            _ => return source::recorded_call(op, params),
        })
    }

    fn asked(&self, op: Op) -> usize {
        self.asked.iter().filter(|asked| **asked == op).count()
    }
}

/// The window on the Memories place, with `world` behind it.
fn place(world: World) -> (Runtime<App>, Shared, Runs) {
    let world = Arc::new(Mutex::new(world));
    let of_place = world.clone();
    let (mut rt, runs) =
        window_replies(move |op, params| of_place.lock().unwrap().answer(op, params));
    let of_projects = world.clone();
    rt.update(move |s, _| {
        s.data.projects.calls = Some(Arc::new(move |request| {
            let world = of_projects.lock().unwrap();
            if request.op() != Op::ProjectsEnumerate || !world.lists_existing {
                return Ok(refusal());
            }
            let rows: Vec<_> = world
                .existing
                .iter()
                .map(|(id, name)| json!({"projectId": id, "name": name}))
                .collect();
            let list = json!({"result": {"projects": rows, "workspaces": []}});
            Ok(serde_json::to_vec(&list).unwrap())
        }));
    });
    look_again(&mut rt);
    (rt, world, runs)
}

/// Has the list of existing projects read once more, as after a change to it.
fn look_again(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        Shown::quiet(&mut s.data.projects).outdated = true;
        s.wake_for_poll();
    });
}

fn shown(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

fn some_frames(rt: &mut Runtime<App>) {
    for _ in 0..40 {
        rt.frame(1. / 60.);
    }
}

/// Opens the menu, types `words`, and opens what Return finds.
fn choose(rt: &mut Runtime<App>, words: &str, id: &str) {
    projects(rt);
    until(rt, |rt| rect_of(rt, FOLD).is_some());
    key(rt, Key::Text(words.into()));
    let row = format!("mc-removed-{id}");
    until(rt, |rt| {
        view(&rt.state).project_cursor.as_deref() == Some(row.as_str())
    });
    key(rt, Key::Enter);
    until(rt, |rt| {
        view(&rt.state).project() == Some(id) && focus(rt).as_deref() == Some(CHOOSE)
    });
}

/// Holds Return on the control `on` for the whole of a hold.
fn hold(rt: &mut Runtime<App>, on: &str) {
    until(rt, |rt| {
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some(on) && e.focusable)
    });
    tab_to(rt, on);
    let enter = KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    };
    rt.key(enter.clone());
    for _ in 0..(HOLD.as_secs_f32() * 60.).ceil() as usize + 10 {
        rt.frame(1. / 60.);
    }
    rt.key_up(enter);
}

#[test]
fn the_menus_last_line_unfolds_the_removed_projects_and_the_arrows_open_one() {
    let (mut rt, world, _) = place(world());
    projects(&mut rt);
    until(&mut rt, |rt| shown(rt, "2 removed projects"));
    {
        let world = world.lock().unwrap();
        assert_eq!(world.asked(Op::McProjectsList), 1);
        assert_eq!(world.asked(Op::ProjectRemoved), 1);
    }
    for _ in 0..8 {
        if view(&rt.state).project_cursor.as_deref() == Some(FOLD) {
            break;
        }
        key(&mut rt, Key::Down);
    }
    assert_eq!(view(&rt.state).project_cursor.as_deref(), Some(FOLD));
    assert!(!shown(&rt, "Old website"), "folded at first");
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| {
        shown(rt, "Old website") && shown(rt, "Raffle 2023") && shown(rt, "2 notes")
    });
    assert_eq!(focus(&rt).as_deref(), Some(FIND));
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| {
        shown(
            rt,
            "Removed project · 2 live · 1 archived · 1 note · removed on 3 Nov",
        )
    });
    assert!(shown(&rt, "Old website"));
    assert!(rect_of(&rt, "mc-tab-Notes").is_some());
    for tab in ["Simulator", "Dreamer"] {
        assert!(rect_of(&rt, &format!("mc-tab-{tab}")).is_none(), "{tab}");
    }

    until(&mut rt, |rt| rect_of(rt, "mc-memory-71").is_some());
    tab_to(&mut rt, "mc-memory-71");
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| {
        shown(rt, "No Fonso reads these any more.")
            && shown(rt, "Archive can be undone. Delete is permanent.")
    });
    assert!(!shown(&rt, WORDS_NOTE));

    // Back in the menu the fold is as it was left, on the project shown.
    projects(&mut rt);
    let row = format!("mc-removed-{SITE}");
    assert_eq!(
        view(&rt.state).project_cursor.as_deref(),
        Some(row.as_str())
    );
    key(&mut rt, Key::Up);
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| rect_of(rt, &row).is_none());
    assert_eq!(
        world.lock().unwrap().asked.len(),
        2,
        "an open place asks for the lists once"
    );
}

#[test]
fn a_search_finds_a_removed_project_by_its_name_and_by_its_id() {
    let (mut rt, _, _) = place(world());
    choose(&mut rt, "old WEB", SITE);
    assert!(
        !view(&rt.state).show_removed,
        "the fold itself stays closed"
    );
    projects(&mut rt);
    until(&mut rt, |rt| rect_of(rt, FOLD).is_some());
    assert_eq!(
        view(&rt.state).project_cursor.as_deref(),
        Some(FOLD),
        "the shown project is under the closed line"
    );
    key(&mut rt, Key::Escape);
    choose(&mut rt, "0123-raf", RAFFLE);
}

/// The last note deleted, nothing of the project is left: its page gives way
/// to the first project and its row is gone.
#[test]
fn the_notes_of_a_removed_project_are_read_dismissed_and_deleted() {
    let (mut rt, world, runs) = place(world());
    choose(&mut rt, "raffle", RAFFLE);
    assert_eq!(view(&rt.state).tab, Tab::Notes, "it left notes alone");
    until(&mut rt, |rt| rect_of(rt, "mc-note-2").is_some());
    open_tab(&mut rt, "Memories");
    until(&mut rt, |rt| shown(rt, "No memories"));
    open_tab(&mut rt, "Notes");
    tab_to(&mut rt, "mc-note-2");
    key(&mut rt, Key::Down);
    until(&mut rt, |rt| focus(rt).as_deref() == Some("mc-note-1"));
    key(&mut rt, Key::Up);
    until(&mut rt, |rt| focus(rt).as_deref() == Some("mc-note-2"));
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| {
        shown(rt, "Its second paragraph.")
            && rt
                .elements()
                .iter()
                .any(|e| e.key.as_deref() == Some("mc-note-dismiss") && e.focusable)
    });
    tab_to(&mut rt, "mc-note-dismiss");
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| {
        shown(rt, "Session note · Dismissed") && rect_of(rt, "mc-note-dismiss").is_none()
    });

    let before = world.lock().unwrap().asked(Op::McProjectsList);
    hold(&mut rt, "mc-note-delete");
    until(&mut rt, |rt| {
        rect_of(rt, "mc-note-2").is_none()
            && view(&rt.state).notes.open == Some(1)
            && focus(rt).as_deref() == Some("mc-note-1")
    });
    until(&mut rt, |_| {
        world.lock().unwrap().asked(Op::McProjectsList) > before
    });
    until(&mut rt, |rt| {
        shown(
            rt,
            "Removed project · 0 live · 0 archived · 1 note · removed on 3 Nov",
        )
    });
    hold(&mut rt, "mc-note-delete");
    until(&mut rt, |rt| {
        view(&rt.state).destination == Destination::Project(ATLAS.into())
            && focus(rt).as_deref() == Some(CHOOSE)
    });
    assert_eq!(view(&rt.state).tab, Tab::Memories);
    let ids: Vec<_> = runs.borrow().iter().map(|run| run["id"].clone()).collect();
    assert_eq!(ids, ["note_dismiss", "note_delete", "note_delete"]);
    projects(&mut rt);
    until(&mut rt, |rt| shown(rt, "1 removed project"));
}

/// Its memories go with the page's own delete, and the head and the menu
/// count again.
#[test]
fn a_deleted_memory_of_a_removed_project_is_counted_out() {
    let (mut rt, _, runs) = place(world());
    choose(&mut rt, "old web", SITE);
    until(&mut rt, |rt| rect_of(rt, "mc-memory-71").is_some());
    tab_to(&mut rt, "mc-memory-71");
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| rect_of(rt, "mc-says").is_some());
    hold(&mut rt, "mc-detail-Hold to delete");
    until(&mut rt, |rt| {
        shown(
            rt,
            "Removed project · 1 live · 1 archived · 1 note · removed on 3 Nov",
        )
    });
    assert_eq!(runs.borrow().len(), 1);
    assert_eq!(runs.borrow()[0]["subject"]["project_id"], SITE);
}

#[test]
fn leftovers_confirmation_uses_the_recorded_effect_and_requires_a_hold() {
    let (mut rt, _, runs) = place(World::with_delete(Delete::Applied));
    project(&mut rt);
    assert!(
        rect_of(&rt, DELETE_ALL).is_none(),
        "a project that exists has none"
    );
    choose(&mut rt, "old web", SITE);
    ask_delete(&mut rt, COUNTS);
    assert!(shown(
        &rt,
        "What this project shares with your other computers stays."
    ));
    let confirm = labelled(&rt, "Hold to delete all").expect("the question's hold");
    click(&mut rt, confirm);
    some_frames(&mut rt);
    assert!(rt.state.windows.first().dialog.is_some());
    assert!(runs.borrow().is_empty());
    assert_eq!(view(&rt.state).project(), Some(SITE));
}

/// With nothing to delete, a hold would do nothing and say nothing.
#[test]
fn leftovers_with_only_shared_memories_offer_nothing_to_hold() {
    let (mut rt, _, runs) = place(World::with_delete(Delete::OnlyShared));
    choose(&mut rt, "old web", SITE);
    until(&mut rt, |rt| rect_of(rt, DELETE_ALL).is_some());
    tab_to(&mut rt, DELETE_ALL);
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| shown(rt, "Nothing to delete"));
    assert!(shown(
        &rt,
        "There’s nothing on this computer to delete from this page."
    ));
    assert!(shown(
        &rt,
        "What this project shares with your other computers stays."
    ));
    assert!(labelled(&rt, "Hold to delete all").is_none());
    assert!(labelled(&rt, "Cancel").is_none());
    let close = rect_of(&rt, "question-cancel").expect("a way out");
    click(&mut rt, close);
    until(&mut rt, |rt| rt.state.windows.first().dialog.is_none());
    assert!(runs.borrow().is_empty());
    assert_eq!(view(&rt.state).project(), Some(SITE));
}

fn ask_delete(rt: &mut Runtime<App>, counts: &str) {
    until(rt, |rt| rect_of(rt, DELETE_ALL).is_some());
    tab_to(rt, DELETE_ALL);
    key(rt, Key::Enter);
    until(rt, |rt| {
        shown(rt, "Delete everything Old website left on this computer?") && shown(rt, counts)
    });
}

#[test]
fn leftovers_applied_opens_the_first_project_when_nothing_is_left() {
    let (mut rt, _, runs) = place(World::with_delete(Delete::Applied));
    choose(&mut rt, "old web", SITE);
    ask_delete(&mut rt, COUNTS);
    hold(&mut rt, CONFIRM_DELETE);
    until(&mut rt, |rt| view(&rt.state).project() == Some(ATLAS));
    assert_eq!(runs.borrow().len(), 1);
    projects(&mut rt);
    until(&mut rt, |rt| shown(rt, "1 removed project"));
}

#[test]
fn leftovers_declined_stays_on_the_project_without_polling_or_resending() {
    let (mut rt, world, runs) = place(World::with_delete(Delete::Declined));
    choose(&mut rt, "old web", SITE);
    ask_delete(&mut rt, COUNTS);
    hold(&mut rt, CONFIRM_DELETE);
    until(&mut rt, |rt| rect_of(rt, DELETE_ALL).is_some());
    assert_eq!(view(&rt.state).project(), Some(SITE));
    assert_eq!(runs.borrow().len(), 1);
    assert!(world.lock().unwrap().status_ids.is_empty());
}

#[test]
fn leftovers_project_exists_refreshes_the_lists_and_sends_nothing() {
    let (mut rt, world, runs) = place(World::with_delete(Delete::Exists));
    choose(&mut rt, "old web", SITE);
    until(&mut rt, |rt| {
        shown(rt, "This project is back, so nothing was deleted.")
            && rect_of(rt, "mc-tab-Simulator").is_some()
    });
    assert!(rect_of(&rt, DELETE_ALL).is_none());
    assert!(world.lock().unwrap().asked(Op::ProjectRemoved) >= 2);
    assert!(runs.borrow().is_empty());
}

#[test]
fn leftovers_review_expired_reads_again_and_shows_the_new_counts_without_running() {
    let (mut rt, world, runs) = place(World::with_delete(Delete::Expired));
    choose(&mut rt, "old web", SITE);
    ask_delete(&mut rt, &COUNTS.replace("Deletes 7", "Deletes 8"));
    assert!(!shown(&rt, COUNTS));
    assert_eq!(world.lock().unwrap().reviews, 2);
    assert!(runs.borrow().is_empty());
}

#[test]
fn leftovers_started_follows_the_same_receipt_after_the_window_reopens() {
    let (mut rt, world, runs) = place(World::with_delete(Delete::Started));
    rt.update(crate::windows::new_window);
    let other = rt
        .state
        .windows
        .ids()
        .into_iter()
        .find(|id| *id != rt.state.windows.first_id())
        .unwrap();
    let other_key = rt.state.windows.key(other).to_owned();
    let first = rt.state.windows.first_id();
    choose(&mut rt, "old web", SITE);
    ask_delete(&mut rt, COUNTS);
    hold(&mut rt, CONFIRM_DELETE);
    until(&mut rt, |rt| {
        shown(rt, "Deleting…") && !world.lock().unwrap().status_ids.is_empty()
    });
    rt.update(crate::placement::close_or_quit);
    assert!(!rt.state.windows.has(first));
    rt.set_window_key(Some(other_key.as_str()));
    rt.update(crate::windows::new_window);
    rt.set_window_key(None);
    rt.update(|s, tx| {
        s.change_magic(tx.window_key(), |view, pages| {
            view.select(Destination::Project(SITE.into()), pages)
        });
        s.wake_for_poll();
    });
    until(&mut rt, |rt| shown(rt, "Deleting…"));
    {
        let mut world = world.lock().unwrap();
        world.finished = true;
        world.kept.get_mut(SITE).unwrap().memories.truncate(1);
        world.kept.get_mut(SITE).unwrap().notes.clear();
    }
    until(&mut rt, |rt| {
        shown(rt, "1 item was kept because it changed after you looked.")
    });
    assert!(!shown(&rt, "Deleting…"));
    assert_eq!(runs.borrow().len(), 1);
    assert!(world.lock().unwrap().status_ids.len() >= 2);
}

#[test]
fn leftovers_lost_answer_reads_the_receipt_instead_of_resending() {
    let (mut rt, world, runs) = place(World::with_delete(Delete::Lost));
    choose(&mut rt, "old web", SITE);
    ask_delete(&mut rt, COUNTS);
    hold(&mut rt, CONFIRM_DELETE);
    until(&mut rt, |_| !world.lock().unwrap().status_ids.is_empty());
    {
        let mut world = world.lock().unwrap();
        world.finished = true;
        world.kept.remove(SITE);
    }
    until(&mut rt, |rt| view(&rt.state).project() == Some(ATLAS));
    assert_eq!(runs.borrow().len(), 1);
}

#[test]
fn leftovers_older_declaration_has_no_delete_all() {
    let (mut rt, world, _) = place(world());
    choose(&mut rt, "old web", SITE);
    some_frames(&mut rt);
    assert!(rect_of(&rt, "mc-tab-Notes").is_some());
    assert!(rect_of(&rt, DELETE_ALL).is_none());
    assert_eq!(world.lock().unwrap().reviews, 0);
}

#[test]
fn a_project_removed_and_added_again_changes_its_open_page() {
    let (mut rt, world, _) = place(world());
    project(&mut rt);
    open_tab(&mut rt, "Simulator");
    until(&mut rt, |_| {
        world.lock().unwrap().asked(Op::ProjectRemoved) == 1
    });
    {
        let mut world = world.lock().unwrap();
        world.existing.retain(|(id, _)| *id != ATLAS);
        let names = world.names.as_mut().unwrap().as_array_mut().unwrap();
        names.push(json!({"project_id": ATLAS, "name": "Atlas", "removed_at_ms": REMOVED_AT}));
    }
    look_again(&mut rt);
    until(&mut rt, |rt| rect_of(rt, "mc-tab-Notes").is_some());
    assert!(shown(&rt, "Atlas"), "its name never goes");
    assert_eq!(view(&rt.state).tab, Tab::Memories);
    assert!(rect_of(&rt, "mc-tab-Simulator").is_none());
    until(&mut rt, |rt| {
        rt.elements().iter().any(|e| {
            e.text
                .as_deref()
                .is_some_and(|text| text.ends_with("removed on 3 Nov"))
        })
    });
    {
        let world = world.lock().unwrap();
        assert_eq!(world.asked(Op::McProjectsList), 2);
        assert_eq!(world.asked(Op::ProjectRemoved), 2);
    }

    open_tab(&mut rt, "Notes");
    until(&mut rt, |rt| shown(rt, "No notes"));
    world.lock().unwrap().existing.push((ATLAS, "Atlas"));
    look_again(&mut rt);
    until(&mut rt, |rt| {
        rect_of(rt, "mc-tab-Simulator").is_some() && rect_of(rt, "mc-tab-Notes").is_none()
    });
    assert_eq!(view(&rt.state).tab, Tab::Memories);
}

#[test]
fn a_failed_list_of_existing_projects_calls_none_removed() {
    let mut held = world();
    held.lists_existing = false;
    let (mut rt, world, _) = place(held);
    projects(&mut rt);
    until(&mut rt, |rt| {
        rt.state.data.projects.failed && world.lock().unwrap().asked.len() == 2
    });
    some_frames(&mut rt);
    assert!(rect_of(&rt, FOLD).is_none());
}

#[test]
fn older_versions_show_no_names_or_nothing() {
    let mut held = world();
    held.names = None;
    let (mut rt, _, _) = place(held);
    choose(&mut rt, SITE, SITE);
    until(&mut rt, |rt| {
        shown(rt, "Removed project") && shown(rt, "0f3a9c1e · 2 live · 1 archived · 1 note")
    });

    let mut held = world();
    held.lists_kept = false;
    let (mut rt, world, _) = place(held);
    projects(&mut rt);
    until(&mut rt, |_| world.lock().unwrap().asked.len() == 2);
    some_frames(&mut rt);
    assert!(rect_of(&rt, FOLD).is_none());
}
