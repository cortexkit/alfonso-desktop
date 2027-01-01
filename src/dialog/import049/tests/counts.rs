//! How much each project has left to bring, in a window: when it is asked
//! for, and what its answer changes on a page that is already open.

use alfonso_core::panes::import049::memories::UNCOUNTED;

use super::super::scenes::{mixed_chats, with_memories};
use super::memories::{DONE, about, focused, key, run};
use super::*;

/// The recorded reply `name`, whole.
macro_rules! reply {
    ($name:literal) => {
        include_str!(concat!(
            "../../../../fixtures/mc-import-projects-v2/projects.",
            $name,
            "reply.json"
        ))
    };
}

type Reply = Arc<Mutex<Result<String, &'static str>>>;

/// The chats' page with the projects the pictures have, and a Magic Context
/// that answers the read as `reply` says, but isn't known to serve it yet.
fn sheet(first: Result<String, &'static str>) -> (Runtime<App>, Sent, Reply) {
    let (mut rt, sent) = window(Stage::Chats, None, Watch::Unknown);
    let reply: Reply = Arc::new(Mutex::new(first));
    let (says, asked) = (reply.clone(), sent.clone());
    rt.update(move |s, _| {
        let chats = mixed_chats(s.fleet_model().now);
        with_memories(s, Stage::Chats, chats, None);
        Shown::quiet(&mut s.data.harness_programs).sent = Some(Vec::new());
        Shown::quiet(&mut s.data.import049).calls = Some(Arc::new(move |op, params| {
            asked.lock().unwrap().push((op, params.clone()));
            if op != Op::McImportProjects {
                return answer(op, params, &Watch::Run(run(DONE)));
            }
            says.lock()
                .unwrap()
                .clone()
                .map(String::into_bytes)
                .map_err(|code| {
                    let refusal = json!({"code": code, "message": "no"});
                    CallError::Module(serde_json::from_value(refusal).unwrap())
                })
        }));
    });
    settle(&mut rt, 4);
    (rt, sent, reply)
}

fn serve(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        Shown::apply(&mut s.data.import049, |held| {
            held.countable();
            true
        })
    });
    settle(rt, 6);
}

fn asked(sent: &Sent) -> usize {
    let asked = sent_of(sent, Op::McImportProjects);
    assert!(asked.iter().all(|params| *params == json!({})));
    asked.len()
}

fn projects(rt: &Runtime<App>) -> Option<usize> {
    let held = &rt.state.data.import049;
    held.projects.as_ref().map(|read| read.projects.len())
}

fn spoken(rt: &Runtime<App>, words: &str) -> usize {
    (0..24)
        .filter(|at| label_of(rt, &chat_key(*at)).is_some_and(|label| label.contains(words)))
        .count()
}

/// Not before the catalog names the operation, once when the sheet opens,
/// and once after an import ended, whose numbers replace the old ones.
#[test]
fn the_numbers_are_read_at_the_opening_and_after_an_import() {
    let (mut rt, sent, reply) = sheet(Ok(reply!("without_folder.").into()));
    assert_eq!(asked(&sent), 0, "an older Magic Context isn't asked");
    assert_eq!(spoken(&rt, UNCOUNTED), 2);
    serve(&mut rt);
    assert_eq!(asked(&sent), 1);
    assert_eq!(projects(&rt), Some(2));
    let gone = "46 memories and notes belong to projects whose folder wasn’t found.";
    assert_eq!(drawn(&rt, gone), 1);
    assert_eq!(
        spoken(&rt, "812 memories, 14 notes"),
        1,
        "a group of its own"
    );
    settle(&mut rt, 10);
    assert_eq!(asked(&sent), 1, "once");

    *reply.lock().unwrap() = Ok(reply!("empty.").into());
    rt.update(|s, _| {
        let sheet = opened_mut(s, crate::state::FIRST).unwrap();
        sheet.run = Some(recorded_import());
        sheet.stage = Stage::Import;
    });
    settle(&mut rt, 10);
    assert_eq!(asked(&sent), 2);
    assert_eq!(projects(&rt), Some(0));
    settle(&mut rt, 10);
    assert_eq!(asked(&sent), 2, "once");
}

/// A read that fails, and one of a list this app can't read, leave the page
/// as it stands, without a word.
#[test]
fn a_failed_read_leaves_the_page_as_it_is() {
    for reply in [Err("not_permitted"), Ok("{\"result\": {}}".to_owned())] {
        let (mut rt, sent, _) = sheet(reply);
        let texts = |rt: &Runtime<App>| -> Vec<_> {
            rt.elements().into_iter().filter_map(|e| e.text).collect()
        };
        let before = texts(&rt);
        serve(&mut rt);
        settle(&mut rt, 10);
        assert_eq!(asked(&sent), 1);
        assert_eq!(texts(&rt), before);
    }
}

/// The numbers come into the line that stands there, and a row they take
/// away moves neither the keyboard to another chat nor a tick.
#[test]
fn the_numbers_move_nothing_the_person_holds() {
    let read = |rows: &[(&str, u64, u64)]| {
        let rows: Vec<Value> = rows
            .iter()
            .map(|(name, memories, notes)| {
                let folder = super::super::scenes::folder(name);
                json!({"folder": folder, "folders": [folder], "memories": memories,
                    "notes": notes, "last_used_ms": 1})
            })
            .collect();
        let mut reply: Value = serde_json::from_str(reply!("")).unwrap();
        reply["result"]["projects"] = rows.into();
        Ok(reply.to_string())
    };
    // The recipes have nothing left: their row goes, and their chat stays.
    let (mut rt, _, _) = sheet(read(&[("billing-api", 812, 14), ("field-notes", 5, 0)]));
    let label = |rt: &Runtime<App>, at: usize| label_of(rt, &chat_key(at)).unwrap_or_default();
    let at = (0..9)
        .find(|at| label(&rt, *at).contains("Weekly menu, not picked"))
        .unwrap();
    rt.update(move |_, tx| crate::ui::focus(tx, chat_key(at)));
    settle(&mut rt, 3);
    let first = rect_of(&rt, &chat_key(0)).unwrap();
    serve(&mut rt);
    assert_eq!(rect_of(&rt, &chat_key(0)), Some(first));
    assert_eq!(spoken(&rt, "5 memories"), 1);
    assert_eq!(spoken(&rt, UNCOUNTED), 0);
    assert_eq!(focused(&rt), Some(chat_key(at - 1)));
    assert!(label(&rt, at - 1).contains("Weekly menu, not picked"));
    key(&mut rt, Key::Text(" ".into()));
    assert!(label(&rt, at - 1).contains("Weekly menu, picked"));
    assert_eq!(
        about(&rt),
        "2 chats picked in 2 projects, and the memories of 1 more"
    );
}

/// A project set up for its memories alone that has nothing left to bring by
/// a newer answer takes the person back to the list.
#[test]
fn a_project_no_longer_listed_leaves_its_page() {
    let (mut rt, _, reply) = sheet(Ok(reply!("").into()));
    serve(&mut rt);
    press(&mut rt, SELECT_ALL);
    press(&mut rt, NEXT);
    rt.update(|s, _| {
        let sheet = opened_mut(s, crate::state::FIRST).unwrap();
        assert!(sheet.setup.projects.iter().any(|one| one.alone()));
        sheet.stage = Stage::Review;
    });
    settle(&mut rt, 3);
    *reply.lock().unwrap() = Ok(reply!("empty.").into());
    rt.update(|s, _| {
        Shown::apply(&mut s.data.import049, |held| {
            held.recount();
            true
        })
    });
    settle(&mut rt, 10);
    assert_eq!(stage(&rt.state), Some(Stage::Chats));
}
