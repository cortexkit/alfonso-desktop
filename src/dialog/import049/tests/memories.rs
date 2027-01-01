//! Projects that come with their memories and notes and no chat, in a window:
//! the way from the first page to the run's end by mouse and by keyboard,
//! with one start.

use alfonso_core::magic_context::place::{Destination, Tab};
use alfonso_core::wire::harness_programs::status;

use super::super::scenes::{OPENCODE_NOT_OFFERED, opencode_only, with_memories};
use super::*;
use crate::source::harness_programs::Held as ProgramsHeld;

const STOPPED: &str =
    include_str!("../../../../fixtures/import-run-app-v1/status-knowledge-only-stopped.json");
pub(super) const DONE: &str =
    include_str!("../../../../fixtures/import-run-app-v1/status-knowledge-only-done.json");
const RUNNING: &str =
    include_str!("../../../../fixtures/import-run-app-v1/status-knowledge-only-running.json");

const BILLING: &str = "r-billing";
const NOTES: &str = "r-notes";

/// The recorded run `sample`, once for each of the two projects.
pub(super) fn run(sample: &str) -> Value {
    let mut run = recorded(sample)["import"].clone();
    let row = run["rows"][0].clone();
    run["importId"] = json!(recorded_import());
    run["rows"] = [(BILLING, "pj-billing-api"), (NOTES, "pj-field-notes")]
        .map(|(id, project)| {
            let mut row = row.clone();
            row["rowId"] = json!(id);
            row["projectId"] = json!(project);
            row
        })
        .to_vec()
        .into();
    run
}

/// The sheet on its first page, with nothing but OpenCode chats, which can't
/// come, in two projects: billing-api in Acme, and a folder that is none yet.
fn sheet(watch: Value) -> (Runtime<App>, Sent) {
    let (mut rt, sent) = window(Stage::Found, None, Watch::Run(watch));
    rt.update(|s, _| {
        let chats = opencode_only(s);
        with_memories(s, Stage::Found, chats, None);
        Shown::quiet(&mut s.data.harness_programs).sent = Some(Vec::new());
        let sheet = opened_mut(s, crate::state::FIRST).unwrap();
        sheet.picks = Picks::default();
        sheet.setup = Setup::default();
        sheet.key = || "k".into();
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    settle(&mut rt, 4);
    crate::gate::take_authorized();
    sent.lock().unwrap().clear();
    (rt, sent)
}

pub(super) fn about(rt: &Runtime<App>) -> String {
    words_of(rt, "import049-about").unwrap()
}

pub(super) fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting)
        .and_then(|e| e.key)
}

pub(super) fn key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent::from(key));
    settle(rt, 4);
}

/// Return on `control`, after Tab or the arrows brought the keyboard there.
fn enter(rt: &mut Runtime<App>, control: &str) {
    let to = control.to_owned();
    rt.update(move |_, tx| crate::ui::focus(tx, to));
    settle(rt, 3);
    assert_eq!(focused(rt).as_deref(), Some(control));
    key(rt, Key::Enter);
}

fn workspace(rt: &Runtime<App>, at: usize) -> Workspace {
    opened(&rt.state, crate::state::FIRST)
        .unwrap()
        .setup
        .projects[at]
        .workspace
        .clone()
}

/// After the press on Import: the new folder was registered and the import
/// started, once each, under one operation that names both projects alone.
fn started_once(rt: &mut Runtime<App>, sent: &Sent) {
    until(rt, "the run", |s| {
        opened(s, crate::state::FIRST).is_some_and(|sheet| sheet.run.is_some())
    });
    settle(rt, 6);
    let registered = sent_of(sent, Op::ProjectRegister);
    assert_eq!(registered.len(), 1);
    let notes = &registered[0]["projectId"];
    assert!(is_new_id(notes, "pj-field-notes"));
    let projects = json!([{"projectId": "pj-billing-api"}, {"projectId": notes}]);
    let starts = sent_of(sent, Op::CoreImportStart);
    assert_eq!(starts.len(), 1);
    assert_eq!(starts[0]["projects"], projects);
    assert_eq!(registered[0]["workspaceId"], "wk-personal");
    let allowed = crate::gate::take_authorized();
    assert_eq!(allowed.len(), 1, "one press, one operation");
    let named: Vec<Value> = allowed[0]
        .choice
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(named.len(), 2, "nothing is installed for them");
    assert_eq!(named[1]["params"]["projects"], projects);
}

/// The run goes on to `next`, as its watch says.
fn goes_on(rt: &mut Runtime<App>, next: Value) {
    rt.update(move |s, _| {
        let next = serde_json::from_value(next).unwrap();
        s.data.import049.followed.take(next);
    });
    settle(rt, 4);
}

#[test]
fn memories_alone_go_the_whole_way_by_mouse() {
    let (mut rt, sent) = sheet(run(RUNNING));
    assert_eq!(
        drawn(
            &rt,
            "Subagent chats are never offered. Projects without a chat you bring are left as they are, unless you tick their memories."
        ),
        1
    );
    press(&mut rt, NEXT);
    assert_eq!(about(&rt), "The memories of 2 projects picked");
    assert_eq!(drawn(&rt, "Memories and notes"), 2);
    assert!(
        label_of(&rt, &chat_key(0))
            .unwrap()
            .contains("What its agents remembered there, and its indexed commits.")
    );
    assert!(
        rect_of(&rt, "import049-remembered").is_none(),
        "they don't have to stay in Magic Context"
    );
    press(&mut rt, &chat_key(0));
    assert_eq!(about(&rt), "The memories of 1 project picked");
    press(&mut rt, &chat_key(0));

    press(&mut rt, NEXT);
    assert_eq!(stage(&rt.state), Some(Stage::Project(0)));
    for gone in [head_key(0), name_key(0), model_key(0)] {
        assert!(rect_of(&rt, &gone).is_none(), "{gone}");
    }
    assert_eq!(drawn(&rt, setup::HEAD), 0);
    assert_eq!(drawn(&rt, setup::ALONE_LATER), 1);
    press(&mut rt, NEXT);
    assert_eq!(stage(&rt.state), Some(Stage::Project(1)));
    assert_eq!(
        workspace(&rt, 1),
        Workspace::Existing("wk-acme".into()),
        "it starts with the one of the page before"
    );
    assert_eq!(words_of(&rt, "import049-foot-note"), None);
    rt.update(|s, tx| super::super::draw::open_workspaces(s, 1, tx));
    settle(&mut rt, 4);
    let personal = rt
        .elements()
        .into_iter()
        // The page behind the sheet lists that workspace, too.
        .rfind(|e| !e.exiting && e.text.as_deref() == Some("Personal"))
        .expect("Personal in the menu")
        .rect;
    click(&mut rt, personal);
    settle(&mut rt, 4);
    assert_eq!(workspace(&rt, 1), Workspace::Existing("wk-personal".into()));
    press(&mut rt, NEXT);
    assert_eq!(stage(&rt.state), Some(Stage::Review));
    assert_eq!(drawn(&rt, "Memories and notes only"), 2);
    assert_eq!(drawn(&rt, "Import the memories of 2 projects"), 1);
    assert!(sent_of(&sent, Op::CoreImportStart).is_empty());

    press(&mut rt, IMPORT);
    started_once(&mut rt, &sent);
    says(&mut rt, NOTES, "Knowledge, Waits its turn");
    // Of the second project the run says nothing, as an older one would.
    let mut done = run(DONE);
    let notes = done["rows"][1].as_object_mut().unwrap();
    notes.remove("brought").expect("the recorded counts");
    goes_on(&mut rt, done);
    assert_eq!(
        words_of(&rt, "import049-run-line").as_deref(),
        Some("Both projects are done")
    );
    says(
        &mut rt,
        BILLING,
        "Knowledge, 812 memories and 14 notes are here now.",
    );
    says(
        &mut rt,
        NOTES,
        "Knowledge, Its memories and notes are here.",
    );
    press(&mut rt, &row_button_key(BILLING));
    assert!(opened(&rt.state, crate::state::FIRST).is_none());
    let magic = &rt.state.windows.get(crate::state::FIRST).magic;
    assert_eq!(
        magic.destination,
        Destination::Project("pj-billing-api".into())
    );
    assert_eq!(magic.tab, Tab::Memories);
    assert_eq!(sent_of(&sent, Op::CoreImportStart).len(), 1);
}

#[test]
fn memories_alone_go_the_whole_way_by_keyboard() {
    let (mut rt, sent) = sheet(run(RUNNING));
    enter(&mut rt, NEXT);
    assert_eq!(focused(&rt), Some(chat_key(0)), "the first project's row");
    let space = || Key::Text(" ".into());
    key(&mut rt, space());
    assert_eq!(about(&rt), "The memories of 1 project picked");
    assert_eq!(focused(&rt), Some(chat_key(0)));
    key(&mut rt, space());
    assert_eq!(about(&rt), "The memories of 2 projects picked");
    key(&mut rt, Key::Down);
    assert_eq!(
        focused(&rt),
        Some(chat_key(1)),
        "the first chat can still be read when it can’t be picked"
    );

    enter(&mut rt, NEXT);
    assert_eq!(focused(&rt).as_deref(), Some(WORKSPACE));
    enter(&mut rt, NEXT);
    assert_eq!(stage(&rt.state), Some(Stage::Project(1)));
    assert_eq!(focused(&rt).as_deref(), Some(WORKSPACE));
    key(&mut rt, Key::Enter);
    // The menu opens on Acme, and Personal is next.
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Enter);
    assert_eq!(workspace(&rt, 1), Workspace::Existing("wk-personal".into()));
    enter(&mut rt, NEXT);
    assert_eq!(focused(&rt).as_deref(), Some(IMPORT));
    key(&mut rt, Key::Enter);
    started_once(&mut rt, &sent);

    goes_on(&mut rt, run(DONE));
    key(&mut rt, Key::Down);
    assert_eq!(focused(&rt), Some(row_key(BILLING)));
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Enter);
    assert!(opened(&rt.state, crate::state::FIRST).is_none());
    assert_eq!(
        rt.state.windows.get(crate::state::FIRST).magic.destination,
        Destination::Project("pj-field-notes".into())
    );
    assert_eq!(sent_of(&sent, Op::CoreImportStart).len(), 1);
}

#[test]
fn a_stopped_project_says_so_and_offers_nothing_that_cant_help() {
    let (mut rt, _) = sheet(run(STOPPED));
    rt.update(|s, _| {
        let run = serde_json::from_value(run(STOPPED)).unwrap();
        s.data.import049.followed.take(run);
        let sheet = opened_mut(s, crate::state::FIRST).unwrap();
        sheet.run = Some(recorded_import());
        sheet.stage = Stage::Import;
    });
    settle(&mut rt, 6);
    says(
        &mut rt,
        NOTES,
        "Knowledge, Couldn’t bring its memories and notes. Alfonso couldn’t explain why the import stopped. See the Alfonso log for details.",
    );
    assert!(rect_of(&rt, &row_button_key(NOTES)).is_none());
    assert_eq!(
        words_of(&rt, "import049-run-line").as_deref(),
        Some("0 of 2 projects are done \u{b7} 2 couldn’t come")
    );
}

/// While a chat of the project is picked its memories come along: the row
/// stays in the keyboard's way, and neither Space nor a click changes it.
#[test]
fn a_picked_chat_brings_the_memories_along() {
    let (mut rt, _) = window(Stage::Chats, None, Watch::Unknown);
    assert_eq!(drawn(&rt, "Memories and notes"), 0, "not offered");
    let before = about(&rt);
    rt.update(|s, _| s.data.import049.memories_alone = true);
    settle(&mut rt, 4);
    assert_eq!(about(&rt), before);
    assert_eq!(drawn(&rt, "Memories and notes"), 2);
    press(&mut rt, &chat_key(0));
    rt.update(|_, tx| crate::ui::focus(tx, chat_key(0)));
    settle(&mut rt, 3);
    key(&mut rt, Key::Text(" ".into()));
    assert_eq!(about(&rt), before);
    assert_eq!(
        label_of(&rt, &chat_key(0)).as_deref(),
        Some("Memories and notes, billing-api, picked. Come with its chats")
    );
    // Its chats go one by one; the keyboard stays where it is.
    for at in [1, 2, 3] {
        rt.update(move |_, tx| crate::ui::focus(tx, chat_key(at)));
        settle(&mut rt, 3);
        key(&mut rt, Key::Text(" ".into()));
        assert_eq!(focused(&rt), Some(chat_key(at)));
    }
    assert_eq!(about(&rt), "2 chats picked in 1 project");
    press(&mut rt, &chat_key(0));
    assert_eq!(
        about(&rt),
        "2 chats picked in 1 project, and the memories of 1 more"
    );
    press(&mut rt, SELECT_ALL);
    press(&mut rt, DESELECT_ALL);
    assert_eq!(about(&rt), chats::NONE_PICKED);
}

/// The programs turn out to be missing only on Review: billing-api stays for
/// its memories, and field-notes, whose memories came with an earlier chat,
/// goes.
#[test]
fn review_keeps_a_project_whose_chats_left_for_its_memories() {
    let (mut rt, sent) = window(Stage::Review, None, Watch::Unknown);
    rt.update(|s, _| {
        let held = Shown::quiet(&mut s.data.harness_programs);
        *held = ProgramsHeld::default();
        held.sent = Some(Vec::new());
        held.programs = alfonso_core::wire::harness_programs::Programs::shown(
            status(OPENCODE_NOT_OFFERED).unwrap(),
        );
        s.data.import049.memories_alone = true;
    });
    settle(&mut rt, 6);
    assert_eq!(drawn(&rt, "Memories and notes only"), 1);
    assert_eq!(drawn(&rt, "Import the memories of 1 project"), 1);
    assert!(rect_of(&rt, "import049-remembered").is_none());
    press(&mut rt, IMPORT);
    let starts = sent_of(&sent, Op::CoreImportStart);
    assert_eq!(starts.len(), 1);
    assert_eq!(
        starts[0]["projects"],
        json!([{"projectId": "pj-billing-api"}])
    );
}

/// A refusal that names a project without a chat stands on its card, once.
#[test]
fn a_refused_project_says_so_on_its_card() {
    let (mut rt, _) = sheet(run(RUNNING));
    rt.update(|s, _| {
        let chats = opencode_only(s);
        with_memories(s, Stage::Review, chats, None);
        Shown::quiet(&mut s.data.harness_programs).sent = Some(Vec::new());
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        Shown::quiet(&mut s.data.import049).calls = Some(Arc::new(|op, params| {
            if op == Op::CoreImportStart {
                return Err(CallError::Module(
                    serde_json::from_value(json!({
                        "code": "project_not_found", "message": "not worded for people",
                        "detail": {"projectId": "pj-billing-api"}
                    }))
                    .unwrap(),
                ));
            }
            answer(op, params, &Watch::Unknown)
        }));
    });
    settle(&mut rt, 4);
    press(&mut rt, IMPORT);
    settle(&mut rt, 6);
    assert_eq!(stage(&rt.state), Some(Stage::Review));
    assert_eq!(drawn(&rt, "This project no longer exists."), 1);
    let card = rect_of(&rt, "import049-review-0").unwrap();
    let said = rect_of(&rt, "import049-refused").unwrap();
    assert!(said[1] > card[1] && said[1] + said[3] < card[1] + card[3]);
    assert!(rect_of(&rt, "import049-foot-note").is_none());
}
