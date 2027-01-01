//! The import sheet in a window with no daemon: a test stands in for the
//! modules and records what the sheet sends.

use std::sync::{Arc, Mutex};

use alfonso_core::gate::Gate;
use alfonso_core::panes::import049::Stage;
use alfonso_core::wire::Op;
use rune::{KeyEvent, Runtime};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::scenes::{
    ADA, ada, chat_named, head_done_run, head_running_run, invalid_tag_run, name_conflict_run,
    named, prepare, recorded_import,
};
use super::*;
use crate::screen_tests::{click, is_new_id, rect_of, settle, window_of};

mod counts;
mod looks;
mod lost_retry;
mod memories;
mod model;
mod persona_catalog;
mod places;
mod programs;
mod reconnect;
mod retry_model_offer;
mod setup_offer;
mod walk;

type Sent = Arc<Mutex<Vec<(Op, Value)>>>;

/// How the stand-in answers the run's watch.
#[derive(Clone)]
enum Watch {
    Run(Value),
    Unknown,
}

/// The first reply Prefrontal gave in one of its recorded samples.
fn recorded(sample: &str) -> Value {
    let sample: Value = serde_json::from_str(sample).expect("a recorded sample");
    sample["replies"][0].clone()
}

const TOO_MANY: &str =
    include_str!("../../../fixtures/import-run-app-v1/start-too-many-chats.json");
const SCAN_ANEW: &[u8] = include_bytes!("../../../fixtures/mc-import-scan-v4/scan.reply.json");
const START: &str = include_str!("../../../fixtures/import-run-app-v1/start-accepted.json");
const LIST: &str = include_str!("../../../fixtures/import-run-app-v1/list.json");
const RETRY: &str = include_str!("../../../fixtures/import-run-app-v1/retry-accepted.json");
const STATUS_UNKNOWN: &str =
    include_str!("../../../fixtures/import-run-app-v1/status-import-not-found.json");
const WATCH_UNKNOWN: &str =
    include_str!("../../../fixtures/import-run-app-v1/watch-import-not-found.json");
const WATCH: &str = include_str!("../../../fixtures/import-run-app-v1/watch-row-changes.json");

fn refused(sample: &str) -> Result<Vec<u8>, CallError> {
    Err(CallError::Module(
        serde_json::from_value(recorded(sample)).expect("a recorded refusal"),
    ))
}

/// The registry's answer to several projects at once, which refuses those
/// `stops` names, each with its code.
fn together(params: &Value, stops: &[(&str, &str)]) -> Value {
    let spaces = params["newWorkspaces"].as_array().unwrap().iter().map(
        |one| json!({"status": "created", "workspaceId": one["workspaceId"], "name": one["name"]}),
    );
    let projects = params["projects"].as_array().unwrap().iter().map(|one| {
        match stops.iter().find(|(name, _)| one["name"] == *name) {
            Some((name, code)) => json!({"status": "refused", "name": name,
                "error": {"code": code, "message": "not worded for people"}}),
            None => json!({"status": "registered", "project": {
                "projectId": one["projectId"], "name": one["name"], "roots": one["roots"],
                "folderApprovals": null, "generation": 2, "noop": false}}),
        }
    });
    json!({"result": {
        "workspaces": spaces.collect::<Vec<_>>(), "projects": projects.collect::<Vec<_>>(),
    }})
}

fn answer(op: Op, params: &Value, watch: &Watch) -> Result<Vec<u8>, CallError> {
    let reply = match op {
        Op::RoutingHeadChoices => json!({"result": {
            "catalog_version": "2", "runner_module": params["runner_module"],
            "models": [{"provider":"openai", "model":"gpt-6-luna", "service_tiers":["standard"]}]
        }}),
        Op::ProjectRegister => json!({"result": {
            "projectId": params["projectId"], "name": params["name"], "roots": params["roots"],
            "folderApprovals": null, "generation": 2, "noop": false}}),
        Op::ProjectRegisterMany => together(params, &[]),
        // Prefrontal's recorded replies to the start, the list, a read of
        // the run, Try again and the watch; unary ones wrapped as they come
        // live, the watch's frames bare.
        Op::CoreImportStart => json!({"result": recorded(START)}),
        Op::CoreImportList => json!({"result": recorded(LIST)}),
        // A scan that can't be read keeps the one the window already holds.
        Op::McImportScan => {
            return Err(CallError::Module(
                serde_json::from_value(json!({"code": "caller_forbidden", "message": "no"}))
                    .unwrap(),
            ));
        }
        // The recorded accepted retry, answering for the row asked about
        // with the replacements it was given.
        Op::CoreImportRetry => {
            let mut reply = recorded(RETRY);
            reply["row"]["rowId"] = params["rowId"].clone();
            if let Some(name) = params.get("name") {
                reply["row"]["name"] = name.clone();
            }
            if let Some(tag) = params.get("tag") {
                reply["row"]["tag"] = tag.clone();
            }
            json!({"result": reply})
        }
        Op::CoreImportStatus => match watch {
            Watch::Run(run) => json!({"result": {"import": run}}),
            Watch::Unknown => return refused(STATUS_UNKNOWN),
        },
        // The recorded watch's first frame, carrying the run.
        Op::CoreImportWatch => match watch {
            Watch::Run(run) => {
                let mut frame = recorded(WATCH);
                frame["import"] = run.clone();
                frame
            }
            Watch::Unknown => return refused(WATCH_UNKNOWN),
        },
        other => panic!("unexpected call: {}", other.name()),
    };
    Ok(reply.to_string().into_bytes())
}

/// A window with the sheet open at `stage`, its gate settled, and a stand-in
/// for the modules that records each call.
fn window(stage: Stage, run: Option<Value>, watch: Watch) -> (Runtime<App>, Sent) {
    window_following(stage, run, Arc::new(Mutex::new(watch)))
}

/// The same, with the run's status and watch answering as `watch` says at
/// each call, so a test can change what they say.
fn window_following(
    stage: Stage,
    run: Option<Value>,
    watch: Arc<Mutex<Watch>>,
) -> (Runtime<App>, Sent) {
    let mut rt = window_of((1440., 1000.));
    let sent = Sent::default();
    let recorded = sent.clone();
    rt.update(move |s, _| {
        prepare(s, stage, run);
        named(s);
        if let Some(opened) = opened_mut(s, crate::state::FIRST) {
            opened.key = || "k".into();
        }
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        let calls: source::Calls = Arc::new(move |op, params| {
            recorded.lock().unwrap().push((op, params.clone()));
            let watch = watch.lock().unwrap().clone();
            answer(op, params, &watch)
        });
        Shown::quiet(&mut s.data.import049).calls = Some(calls);
    });
    settle(&mut rt, 4);
    crate::gate::take_authorized();
    (rt, sent)
}

fn sent_of(sent: &Sent, op: Op) -> Vec<Value> {
    sent.lock()
        .unwrap()
        .iter()
        .filter(|(one, _)| *one == op)
        .map(|(_, params)| params.clone())
        .collect()
}

fn stopped_copy(again: bool) -> Value {
    let mut run = name_conflict_run();
    run["state"] = json!("stopped");
    let row = &mut run["rows"][2];
    row["stopped"] = json!({"code":"invalid_params","retryable":again});
    row["agentId"] = json!("agent-created");
    row["step"] = json!("code_history");
    for (i, step) in row["steps"].as_array_mut().unwrap().iter_mut().enumerate() {
        step["state"] = json!(match i {
            0..=3 => "done",
            4 => "failed",
            _ => "pending",
        });
    }
    run
}

#[test]
fn resume_after_restart_reads_the_original_run_before_the_one_retry() {
    let run = stopped_copy(true);
    let (mut rt, sent) = window(Stage::Found, None, Watch::Run(run.clone()));
    rt.update(move |s, _| {
        s.data.import049.scan = None;
        s.data.import049.scanning = true;
        s.data.import049.runs = Some(vec![serde_json::from_value(run).unwrap()]);
    });
    settle(&mut rt, 4);
    assert!(
        offered(&rt.state),
        "the stopped import must be reachable before a scan"
    );
    let button = format!("import049-resume-{}", recorded_import());
    press(&mut rt, &button);
    assert_eq!(
        sent_of(&sent, Op::CoreImportStatus),
        [json!({"importId":recorded_import()})]
    );
    assert!(sent_of(&sent, Op::CoreImportStart).is_empty());
    assert!(sent_of(&sent, Op::CoreImportRetry).is_empty());
    assert!(sent_of(&sent, Op::ProjectRegister).is_empty());
    assert_eq!(stage(&rt.state), Some(Stage::Import));
    let opened = opened(&rt.state, crate::state::FIRST).unwrap();
    assert_eq!(opened.projects["pj-billing-api"], "billing-api");
    let held = rt.state.data.import049.run(&recorded_import()).unwrap();
    assert_eq!(held.rows[2].agent_id.as_deref(), Some("agent-created"));
    assert_eq!(held.rows[2].failed(), Some("code_history"));
    press(&mut rt, &row_button_key("r-hook"));
    assert_eq!(
        sent_of(&sent, Op::CoreImportRetry),
        [json!({"importId":recorded_import(),"rowId":"r-hook"})]
    );
    assert!(sent_of(&sent, Op::CoreImportStart).is_empty());
    assert!(sent_of(&sent, Op::ProjectRegister).is_empty());
}

#[test]
fn reopening_after_a_service_update_revives_only_retryable_stops() {
    let old = stopped_copy(false);
    let (mut rt, sent) = window(Stage::Import, Some(old.clone()), Watch::Run(old.clone()));
    assert!(rect_of(&rt, &row_button_key("r-hook")).is_none());
    let calls = sent.clone();
    rt.update(move |s, _| {
        let mut other = old.clone();
        other["importId"] = json!("final-failure");
        let mut done = recorded(LIST)["imports"][0].clone();
        done["importId"] = json!("already-done");
        Shown::quiet(&mut s.data.import049).calls = Some(Arc::new(move |op, params| {
            calls.lock().unwrap().push((op, params.clone()));
            if op == Op::CoreImportList {
                return Ok(
                    json!({"result":{"imports":[other,done,stopped_copy(true)]}})
                        .to_string()
                        .into_bytes(),
                );
            }
            answer(op, params, &Watch::Run(stopped_copy(true)))
        }));
    });
    let before = sent_of(&sent, Op::CoreImportList).len();
    reopen(&mut rt);
    assert_eq!(stage(&rt.state), Some(Stage::Found));
    assert_eq!(sent_of(&sent, Op::CoreImportList).len(), before + 1);
    assert!(rect_of(&rt, "import049-resume-final-failure").is_none());
    assert!(rect_of(&rt, "import049-resume-already-done").is_none());
    let key = format!("import049-resume-{}", recorded_import());
    assert!(rect_of(&rt, &key).is_some());
    rt.update(move |_, tx| crate::ui::focus(tx, key.clone()));
    settle(&mut rt, 3);
    rt.key(KeyEvent::from(Key::Enter));
    settle(&mut rt, 4);
    assert!(rect_of(&rt, &row_button_key("r-hook")).is_some());
    assert_eq!(
        sent_of(&sent, Op::CoreImportStatus),
        [json!({"importId":recorded_import()})]
    );
    assert!(sent_of(&sent, Op::CoreImportRetry).is_empty());
    assert!(sent_of(&sent, Op::CoreImportStart).is_empty());
}

#[test]
fn resume_never_offers_a_retry_from_a_stale_list_alone() {
    let mut other = stopped_copy(true);
    other["importId"] = json!("another-import");
    for (watch, expected) in [
        (Watch::Unknown, Stage::Found),
        (Watch::Run(other), Stage::Found),
        (Watch::Run(stopped_copy(false)), Stage::Import),
    ] {
        let (mut rt, sent) = window(Stage::Found, None, watch);
        rt.update(|s, _| {
            s.data.import049.runs = Some(vec![serde_json::from_value(stopped_copy(true)).unwrap()])
        });
        settle(&mut rt, 3);
        press(&mut rt, &format!("import049-resume-{}", recorded_import()));
        assert_eq!(stage(&rt.state), Some(expected));
        assert_eq!(sent_of(&sent, Op::CoreImportStatus).len(), 1);
        assert!(rect_of(&rt, &row_button_key("r-hook")).is_none());
        rt.update(|s, tx| {
            if let Some(press) =
                opened(s, tx.window_key()).and_then(|sheet| retry_model::press(s, sheet, "r-hook"))
            {
                press.send(s, tx);
            }
        });
        settle(&mut rt, 3);
        assert!(sent_of(&sent, Op::CoreImportStart).is_empty());
        assert!(sent_of(&sent, Op::CoreImportRetry).is_empty());
    }
}

fn press(rt: &mut Runtime<App>, key: &str) {
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("control {key} is missing"));
    click(rt, rect);
    settle(rt, 4);
}

fn until(rt: &mut Runtime<App>, what: &str, ready: impl Fn(&App) -> bool) {
    for _ in 0..120 {
        if ready(&rt.state) {
            return;
        }
        rt.frame(0.05);
    }
    panic!("never reached: {what}");
}

fn refused_after_register(new_workspace: bool, refusal: &'static str) -> (Runtime<App>, Sent) {
    let (mut rt, sent) = window(Stage::Review, None, Watch::Unknown);
    let log = sent.clone();
    rt.update(move |s, _| {
        if new_workspace {
            let sheet = opened_mut(s, crate::state::FIRST).unwrap();
            sheet.setup.make_workspace(1);
            let key = sheet.setup.projects[1].key.clone();
            sheet.setup.name_workspace(&key, "Studio".into());
        }
        let held = Shown::quiet(&mut s.data.import049);
        held.calls = Some(Arc::new(move |op, params| {
            log.lock().unwrap().push((op, params.clone()));
            if op == Op::ProjectAssignWorkspace {
                return Ok(json!({"result": {"projectId": params["projectId"],
                    "workspaceId": params["workspaceId"], "generation":3,"noop":false}})
                .to_string()
                .into_bytes());
            }
            if op == Op::CoreImportStart {
                return refused(refusal);
            }
            answer(op, params, &Watch::Unknown)
        }));
    });
    press(&mut rt, IMPORT);
    until(&mut rt, "the refused review", |s| {
        opened(s, crate::state::FIRST).is_some_and(|sheet| {
            sheet.stage == Stage::Review
                && sheet
                    .launching
                    .as_ref()
                    .is_some_and(|attempt| attempt.failure.is_some())
        })
    });
    (rt, sent)
}

/// The projects and workspaces an import registered stand on the Projects
/// page after it, also when its start was refused: the list is read again
/// once the import answered, and not before.
#[test]
fn an_import_has_the_list_of_projects_read_again_even_when_its_start_is_refused() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    for refuses in [false, true] {
        let (mut rt, sent) = window(Stage::Review, None, Watch::Run(name_conflict_run()));
        let listed = Arc::new(AtomicUsize::new(0));
        let (count, log) = (listed.clone(), sent.clone());
        rt.update(move |s, _| {
            let list = json!({"result": super::scenes::registry()}).to_string();
            s.data.projects.calls = Some(Arc::new(move |request| {
                if request.op() != Op::ProjectsEnumerate {
                    return Err(CallError::NotSent("only the list is asked for".into()));
                }
                count.fetch_add(1, Ordering::SeqCst);
                Ok(list.clone().into_bytes())
            }));
            if refuses {
                Shown::quiet(&mut s.data.import049).calls = Some(Arc::new(move |op, params| {
                    log.lock().unwrap().push((op, params.clone()));
                    if op == Op::CoreImportStart {
                        return refused(include_str!(
                            "../../../fixtures/import-run-app-v1/start-too-many-chats.json"
                        ));
                    }
                    answer(op, params, &Watch::Unknown)
                }));
            }
        });
        settle(&mut rt, 5);
        assert_eq!(listed.load(Ordering::SeqCst), 0, "nothing changed yet");
        press(&mut rt, IMPORT);
        assert_eq!(sent_of(&sent, Op::ProjectRegister).len(), 1);
        assert_eq!(sent_of(&sent, Op::CoreImportStart).len(), 1);
        settle(&mut rt, 10);
        assert_eq!(listed.load(Ordering::SeqCst), 1, "refused: {refuses}");
    }
}

/// Without the list of projects Import is off and says so. Once the list is
/// there, a folder that is a project already goes into it, with the names and
/// the head the person gave its chats, and one press imports everything.
#[test]
fn import_waits_for_the_list_of_projects_and_then_goes_with_every_choice_kept() {
    let (mut rt, sent) = window(Stage::Review, None, Watch::Run(name_conflict_run()));
    let mut head = None;
    let hook = |project: &setup::Project| {
        let hook = project.alfonsos.iter().find(|one| one.name == "Hook")?;
        Some(hook.chat.clone())
    };
    rt.update(|s, _| {
        super::scenes::unlist(s);
        let sheet = opened_mut(s, crate::state::FIRST).unwrap();
        let mut pages = sheet.setup.projects.iter_mut();
        let billing = pages.find(|page| hook(page).is_some()).unwrap();
        assert!(matches!(billing.key, GroupKey::Folder(_)));
        billing.head = hook(billing);
        head = billing.head.clone();
    });
    settle(&mut rt, 4);
    let note = |rt: &Runtime<App>| words_of(rt, "import049-foot-note");
    let unread = alfonso_core::panes::projects::LIST_UNREAD;
    assert_eq!(note(&rt).as_deref(), Some(unread));
    press(&mut rt, IMPORT);
    assert!(sent_of(&sent, Op::CoreImportStart).is_empty());
    assert!(sent_of(&sent, Op::ProjectRegister).is_empty());
    rt.update(|s, _| {
        let sheet = opened(s, crate::state::FIRST).unwrap();
        assert!(sheet.launching.is_none(), "nothing is kept for later");
        s.data.projects.registry = Some(serde_json::from_value(super::scenes::registry()).unwrap());
        s.data.projects.failed = false;
    });
    settle(&mut rt, 4);
    assert_eq!(note(&rt), None);
    let sheet = opened(&rt.state, crate::state::FIRST).unwrap();
    assert_eq!(sheet.stage, Stage::Review);
    let mut pages = sheet.setup.projects.iter();
    let billing = pages.find(|page| hook(page).is_some()).unwrap();
    assert_eq!(billing.key, GroupKey::Project("pj-billing-api".into()));
    assert_eq!(billing.workspace, Workspace::Existing("wk-acme".into()));
    assert_eq!(billing.head, head);
    for at in 0..2 {
        let card = format!("import049-review-{at}");
        assert!(rect_of(&rt, &card).is_some(), "{card}");
    }
    // A second click soon after the first would read as a double click.
    rt.frame(1.);
    press(&mut rt, IMPORT);
    let starts = sent_of(&sent, Op::CoreImportStart);
    assert_eq!(starts.len(), 1);
    let projects = starts[0]["projects"].as_array().unwrap();
    assert_eq!(projects.len(), 2);
    let billing = projects
        .iter()
        .find(|one| one["projectId"] == "pj-billing-api")
        .expect("billing-api");
    assert_eq!(billing["head"]["name"], "Hook");
    assert_eq!(sent_of(&sent, Op::ProjectRegister).len(), 1);
}

/// Another window may refresh Projects between the refusal and the retry.
/// The folder we registered is now a project, not a missing review card.
#[test]
fn a_registered_folder_stays_in_the_review_when_projects_refreshes() {
    let (mut rt, sent) = refused_after_register(true, TOO_MANY);
    let projects = sent_of(&sent, Op::ProjectRegister);
    assert_eq!(projects.len(), 1);
    let mut added = projects[0].clone();
    let assignments = sent_of(&sent, Op::ProjectAssignWorkspace);
    assert_eq!(assignments.len(), 1);
    let studio = assignments[0]["workspaceId"].clone();
    assert!(is_new_id(&studio, "wk-studio"));
    added["workspaceId"] = studio.clone();
    rt.update(move |s, _| {
        let registry = s.data.projects.registry.as_mut().unwrap();
        registry
            .projects
            .as_mut()
            .unwrap()
            .push(serde_json::from_value(added).unwrap());
        registry.workspaces.as_mut().unwrap().push(
            serde_json::from_value(json!({
                "workspaceId": studio, "name": "Studio"
            }))
            .unwrap(),
        );
        opened_mut(s, crate::state::FIRST).unwrap().key = || "other-key".into();
    });
    settle(&mut rt, 5);
    assert!(
        rect_of(&rt, "import049-review-1").is_some(),
        "field-notes disappeared"
    );
    assert!(
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.text.as_deref() == Some("Notes"))
    );
    rt.update(|_, tx| crate::ui::focus(tx, IMPORT));
    settle(&mut rt, 2);
    rt.key(KeyEvent::from(rune::Key::Enter));
    settle(&mut rt, 4);
    let starts = sent_of(&sent, Op::CoreImportStart);
    assert_eq!(starts.len(), 2);
    assert!(
        starts[0] == starts[1],
        "a refresh alone must not change the import"
    );
    assert_eq!(sent_of(&sent, Op::ProjectRegister).len(), 1);
    assert_eq!(sent_of(&sent, Op::ProjectAssignWorkspace).len(), 1);
}

/// A refused start leaves the sheet on Review. Back can change what the
/// next press should send, even after a project was already registered.
#[test]
fn a_corrected_import_cannot_send_the_previous_selection() {
    let (mut rt, sent) = refused_after_register(false, TOO_MANY);
    let at =
        |s: &App, stage| opened(s, crate::state::FIRST).is_some_and(|sheet| sheet.stage == stage);
    let first = sent_of(&sent, Op::CoreImportStart);
    assert_eq!(first.len(), 1);
    assert_eq!(first[0]["projects"][0]["hires"][0]["name"], "Hook");
    for next in [Stage::Project(1), Stage::Project(0), Stage::Chats] {
        press(&mut rt, BACK);
        until(&mut rt, "the previous page", |s| at(s, next));
    }
    rt.update(|s, tx| {
        opened_mut(s, crate::state::FIRST).unwrap().key = || "new-key".into();
        crate::ui::focus(tx, chat_key(1));
    });
    settle(&mut rt, 3);
    rt.key(KeyEvent::from(rune::Key::Text(" ".into())));
    settle(&mut rt, 3);
    for next in [Stage::Project(0), Stage::Project(1), Stage::Review] {
        press(&mut rt, NEXT);
        until(&mut rt, "the revised page", |s| at(s, next));
    }
    let shown = |name| {
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.text.as_deref() == Some(name))
    };
    assert!(!shown("Hook"));
    assert!(shown("Load"));
    assert_eq!(sent_of(&sent, Op::CoreImportStart).len(), 1);
    press(&mut rt, IMPORT);
    let starts = sent_of(&sent, Op::CoreImportStart);
    assert_eq!(starts.len(), 2);
    let hires = starts[1]["projects"][0]["hires"].as_array().unwrap();
    let names = hires
        .iter()
        .map(|one| one["name"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(names, ["Load"]);
    assert_ne!(starts[0]["requestKey"], starts[1]["requestKey"]);
    assert_eq!(
        sent_of(&sent, Op::ProjectRegister).len(),
        1,
        "field-notes was already registered"
    );
}

/// One press on Import registers the new project, then starts the import,
/// each once; the sheet then shows the run. Nothing goes before the press,
/// and nothing again by itself.
#[test]
fn import_is_one_press_that_registers_the_new_project_then_starts() {
    let (mut rt, sent) = window(Stage::Review, None, Watch::Run(name_conflict_run()));
    assert!(sent_of(&sent, Op::CoreImportStart).is_empty());
    assert!(sent_of(&sent, Op::ProjectRegister).is_empty());
    press(&mut rt, IMPORT);
    let order: Vec<Op> = sent
        .lock()
        .unwrap()
        .iter()
        .map(|(op, _)| *op)
        .filter(|op| matches!(op, Op::ProjectRegister | Op::CoreImportStart))
        .collect();
    assert_eq!(order, vec![Op::ProjectRegister, Op::CoreImportStart]);
    let register = &sent_of(&sent, Op::ProjectRegister)[0];
    assert_eq!(register["workspaceId"], "wk-personal");
    assert_eq!(register["name"], "field-notes");
    let start = &sent_of(&sent, Op::CoreImportStart)[0];
    let projects = start["projects"].as_array().unwrap();
    assert_eq!(projects[0]["projectId"], "pj-billing-api");
    assert_eq!(projects[0]["head"]["name"], "Ledger");
    assert_eq!(projects[0]["head"]["tag"], "LEDGER");
    assert_eq!(projects[1]["head"]["name"], "Notes");
    // Each pick names an absolute folder, and an avatar of a type an
    // import takes with exactly that type's genome length and picker version.
    let mut picks = 0;
    for project in projects {
        let hires = project["hires"].as_array().unwrap();
        for pick in std::iter::once(&project["head"]).chain(hires) {
            picks += 1;
            let folder = pick["folder"].as_str().expect("a folder");
            assert!(std::path::Path::new(folder).is_absolute(), "{folder}");
            let kind = pick["avatar"]["type"].as_str().expect("an avatar type");
            let picker = crate::creatures::avatar_kind(kind).expect("a picker type");
            assert_eq!(pick["avatar"]["version"], picker.current_version);
            let genome = pick["avatar"]["genome"].as_str().expect("a genome");
            assert_eq!(genome.len(), 32_768, "{kind}");
            assert!(
                genome
                    .bytes()
                    .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
            );
        }
    }
    assert_eq!(picks, 5);
    let import = recorded_import();
    until(&mut rt, "the sheet shows the run", |s| {
        opened(s, crate::state::FIRST).is_some_and(|opened| {
            opened.run.as_deref() == Some(import.as_str()) && opened.stage == Stage::Import
        })
    });
    for _ in 0..40 {
        rt.frame(0.05);
    }
    assert_eq!(sent_of(&sent, Op::CoreImportStart).len(), 1);
    assert_eq!(sent_of(&sent, Op::ProjectRegister).len(), 1);

    // A window drawn for a picture imports nothing.
    let (mut rt, sent) = window(Stage::Review, None, Watch::Run(name_conflict_run()));
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    press(&mut rt, IMPORT);
    assert!(sent_of(&sent, Op::CoreImportStart).is_empty());
    assert!(sent_of(&sent, Op::ProjectRegister).is_empty());
}

/// A row whose name was taken offers both replacements and sends them once.
#[test]
fn try_again_sends_the_rows_retry_with_both_replacements_once() {
    let run = name_conflict_run();
    let (mut rt, sent) = window(Stage::Import, Some(run.clone()), Watch::Run(run));
    rt.update(|s, _| {
        if let Some(opened) = opened_mut(s, crate::state::FIRST) {
            opened.run = Some(recorded_import());
            opened
                .renames
                .insert("r-hook".into(), TextEdit::new("Hookline"));
            opened
                .retags
                .insert("r-hook".into(), TextEdit::new("HOOKLINE"));
        }
    });
    settle(&mut rt, 4);
    assert!(rect_of(&rt, &rename_key("r-hook")).is_some());
    assert!(rect_of(&rt, &retag_key("r-hook")).is_some());
    assert!(sent_of(&sent, Op::CoreImportRetry).is_empty());
    press(&mut rt, &row_button_key("r-hook"));
    assert_eq!(
        sent_of(&sent, Op::CoreImportRetry),
        vec![
            json!({"importId": recorded_import(), "rowId": "r-hook", "name": "Hookline", "tag": "HOOKLINE"})
        ]
    );
    for _ in 0..40 {
        rt.frame(0.05);
    }
    assert_eq!(sent_of(&sent, Op::CoreImportRetry).len(), 1);
}

#[test]
fn an_invalid_tag_only_draws_and_sends_a_tag_replacement() {
    let run = invalid_tag_run();
    let (mut rt, sent) = window(Stage::Import, Some(run.clone()), Watch::Run(run));
    rt.update(|s, _| {
        let opened = opened_mut(s, crate::state::FIRST).expect("import sheet");
        opened.run = Some(recorded_import());
        opened
            .renames
            .insert("r-hook".into(), TextEdit::new("Stale Name"));
        opened
            .retags
            .insert("r-hook".into(), TextEdit::new("NEW-TAG"));
    });
    settle(&mut rt, 4);
    assert!(rect_of(&rt, &rename_key("r-hook")).is_none());
    assert!(rect_of(&rt, &retag_key("r-hook")).is_some());
    press(&mut rt, &row_button_key("r-hook"));
    assert_eq!(
        sent_of(&sent, Op::CoreImportRetry),
        vec![json!({
            "importId": recorded_import(), "rowId": "r-hook", "tag": "NEW-TAG"
        })]
    );
}

/// A name field of the sheet stands taller than its line, and draws its
/// words in the middle of its box, not at its top.
#[test]
fn a_name_sits_in_the_middle_of_its_box() {
    let run = name_conflict_run();
    let (mut rt, _) = window(Stage::Import, Some(run.clone()), Watch::Run(run));
    rt.update(|s, _| {
        if let Some(opened) = opened_mut(s, crate::state::FIRST) {
            opened.run = Some(recorded_import());
        }
    });
    settle(&mut rt, 4);
    crate::screen_tests::assert_line_in_the_middle(&rt, &rename_key("r-hook"));
}

/// The run's watch stops when Prefrontal says it doesn't know the run: a
/// refusal ends the following, and the watch isn't opened again and again.
#[test]
fn a_watch_refused_for_an_unknown_run_is_not_opened_again() {
    let run = name_conflict_run();
    let (mut rt, sent) = window(Stage::Import, Some(run), Watch::Unknown);
    rt.update(|s, _| {
        if let Some(opened) = opened_mut(s, crate::state::FIRST) {
            opened.run = Some(recorded_import());
        }
    });
    for _ in 0..40 {
        rt.frame(0.05);
    }
    assert_eq!(sent_of(&sent, Op::CoreImportWatch).len(), 1);
}

/// Every new avatar the sheet makes is one an import takes: a type it
/// knows, with exactly the genome length that type takes.
#[test]
fn every_new_avatar_is_one_an_import_takes() {
    let mut offered = std::collections::BTreeSet::new();
    for seed in (0..=u8::MAX).map(Some).chain([None]) {
        let avatar = super::art::random(seed).expect("an avatar");
        assert!(
            avatar.importable(),
            "{} with {} bytes",
            avatar.kind,
            avatar.genome.len()
        );
        let kind = crate::creatures::avatar_kind(&avatar.kind).expect("a current creature type");
        assert_eq!(avatar.version, Some(kind.current_version));
        if seed.is_some() {
            offered.insert(kind.wire);
        }
    }
    assert_eq!(
        offered,
        ::avatar::types().iter().map(|kind| kind.wire).collect()
    );
}

/// Retry refusals use the app's words for known codes, and the same fallback
/// for an unknown code and no answer.
#[test]
fn a_refused_try_again_says_why_in_its_row() {
    use alfonso_core::wire::import_run::{RetryFailure, retry_reply};
    let refused = retry_reply(refused(include_str!(
        "../../../fixtures/import-run-app-v1/retry-row-not-retryable.json"
    )))
    .expect_err("a recorded refusal");
    assert_eq!(
        rows::retry_words(&refused),
        "That row stopped for a reason trying again can’t fix."
    );
    assert_eq!(
        rows::retry_words(&RetryFailure::Unanswered),
        "Try again didn’t go through. Try again in a moment."
    );
    for (code, expected) in [
        ("import_not_found", "This import couldn’t be found."),
        ("row_not_found", "This chat isn’t in the import any more."),
        (
            "name_not_allowed",
            "You can’t change the name for this retry.",
        ),
        (
            "tag_not_allowed",
            "You can’t change the tag for this retry.",
        ),
        (
            "unknown",
            "Try again didn’t go through. Try again in a moment.",
        ),
    ] {
        let refusal = RetryFailure::Refused {
            code: code.into(),
            message: "backend refusal".into(),
            cannot_ask: false,
        };
        assert_eq!(rows::retry_words(&refusal), expected);
    }
}

/// On the chats' page the arrows move through the chats that can come and
/// Space picks or unpicks the one the keyboard is on.
#[test]
fn partial_scan_warns_and_still_opens_the_picker_with_only_eligible_chats_selected() {
    use alfonso_core::wire::mc_import;

    let (mut rt, sent) = window(Stage::Found, None, Watch::Unknown);
    let opening_reads = sent.lock().unwrap().clone();
    assert!(
        opening_reads
            .iter()
            .all(|(op, _)| matches!(op, Op::CoreImportList | Op::McImportScan))
    );
    rt.update(|s, _| {
        let mut scan = mc_import::page(include_bytes!(
            "../../../fixtures/mc-import-v1/scan.reply.json"
        ))
        .unwrap()
        .scan;
        scan.listings.thalamus = mc_import::Listing::Unavailable;
        scan.opencode1_chats = None;
        opened_mut(s, crate::state::FIRST)
            .unwrap()
            .picks
            .seed(&scan);
        s.data.import049.scan = Some(Ok(scan));
    });
    settle(&mut rt, 4);
    assert_eq!(drawn(&rt, "2 chats"), 2);
    assert_eq!(
        drawn(&rt, "Some chats may be missing. Scan again to check."),
        2
    );
    press(&mut rt, NEXT);
    assert_eq!(stage(&rt.state), Some(Stage::Chats));
    let scan = rt
        .state
        .data
        .import049
        .scan
        .as_ref()
        .unwrap()
        .as_ref()
        .unwrap();
    let picks = &opened(&rt.state, crate::state::FIRST).unwrap().picks;
    assert_eq!(
        scan.chats
            .iter()
            .filter(|chat| picks.picked(chat))
            .map(|chat| chat.session.as_str())
            .collect::<Vec<_>>(),
        ["ses_legacy_example"]
    );
    assert_eq!(*sent.lock().unwrap(), opening_reads);
}

#[test]
fn the_chats_are_picked_from_the_keyboard() {
    let (mut rt, _) = window(Stage::Chats, None, Watch::Run(name_conflict_run()));
    let first = chat_named(&rt.state, "Billing API: invoices and retries");
    let second = chat_named(&rt.state, "Stripe webhooks rewrite");
    let picked = |s: &App, chat: &alfonso_core::panes::import049::ChatRef| {
        let scan = s.data.import049.scan.clone().and_then(Result::ok).unwrap();
        let one = scan
            .chats
            .iter()
            .find(|one| alfonso_core::panes::import049::chats::key(one) == *chat)
            .unwrap()
            .clone();
        opened(s, crate::state::FIRST).unwrap().picks.picked(&one)
    };
    assert!(picked(&rt.state, &first) && picked(&rt.state, &second));
    rt.update(|_, tx| crate::ui::focus(tx, chat_key(0)));
    settle(&mut rt, 3);
    rt.key(KeyEvent::from(rune::Key::Down));
    settle(&mut rt, 3);
    rt.key(KeyEvent::from(rune::Key::Text(" ".into())));
    settle(&mut rt, 3);
    assert!(picked(&rt.state, &first), "the first chat stays as it was");
    assert!(
        !picked(&rt.state, &second),
        "Space unpicked the second chat"
    );
    rt.key(KeyEvent::from(rune::Key::Text(" ".into())));
    settle(&mut rt, 3);
    assert!(picked(&rt.state, &second), "Space picked it again");
}

#[test]
fn the_attachment_stop_is_visible_and_spoken_without_requesting_a_retry() {
    for (sample, result, retry) in [
        (
            include_str!("../../../fixtures/import-run-app-v1/status-media-prepare-refused.json"),
            "No Fonso was created.",
            true,
        ),
        (
            include_str!("../../../fixtures/import-run-app-v1/status-media-install-refused.json"),
            "The Fonso was created and will stay.",
            false,
        ),
    ] {
        let run = recorded(sample)["import"].clone();
        let id = run["rows"][1]["rowId"].as_str().unwrap().to_owned();
        let (mut rt, sent) = window(Stage::Import, Some(run.clone()), Watch::Run(run));
        let reason = format!("This chat has an attachment this version can’t import. {result}");
        for size in [(980., 640.), (1280., 800.), (1728., 1080.)] {
            rt.set_viewport(size, 1.);
            settle(&mut rt, 4);
            let label = label_of(&rt, &row_key(&id)).unwrap();
            assert!(label.ends_with(&reason), "{label}");
            assert_eq!(rect_of(&rt, &row_button_key(&id)).is_some(), retry);
            let line = rect_of(&rt, &row_key(&id)).unwrap();
            let text = rt
                .elements()
                .into_iter()
                .find(|e| !e.exiting && e.text.as_deref() == Some(&reason))
                .unwrap()
                .rect;
            assert!(text[0] >= line[0] && text[0] + text[2] <= line[0] + line[2] + 1.);
            assert!(text[1] >= line[1] && text[1] + text[3] <= line[1] + line[3] + 1.);
            assert!(
                text[3] < 24.,
                "the result has the whole width, also of the smallest window: {text:?}"
            );
        }
        assert!(sent_of(&sent, Op::CoreImportRetry).is_empty());
        assert!(sent_of(&sent, Op::CoreImportStart).is_empty());
    }
}

#[test]
fn bulk_picks_include_offscreen_chats_but_never_disabled_ones() {
    let (mut rt, sent) = window(Stage::Chats, None, Watch::Run(name_conflict_run()));
    rt.update(|s, _| {
        let scan = s.data.import049.scan.as_mut().unwrap().as_mut().unwrap();
        let sample = scan.chats[0].clone();
        for i in 0..176 {
            let mut chat = sample.clone();
            chat.session = format!("extra-{i}");
            chat.folder = format!("/sample/folder-{}", i % 54);
            scan.chats.push(chat);
        }
        let scan = scan.clone();
        opened_mut(s, crate::state::FIRST)
            .unwrap()
            .picks
            .seed(&scan);
    });
    settle(&mut rt, 4);
    let disabled = |rt: &Runtime<App>, k: &str| {
        rt.elements()
            .iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(k))
            .unwrap()
            .disabled
    };
    let check = |rt: &Runtime<App>, n: usize| {
        let scan = rt
            .state
            .data
            .import049
            .scan
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap();
        let picks = &opened(&rt.state, crate::state::FIRST).unwrap().picks;
        assert_eq!(scan.chats.iter().filter(|c| picks.picked(c)).count(), n);
        assert_eq!(scan.chats.iter().filter(|c| !c.importable).count(), 2);
        assert!(scan.chats.iter().all(|c| c.importable || !picks.picked(c)));
        assert_eq!(disabled(rt, NEXT), n == 0);
        assert_eq!(disabled(rt, DESELECT_ALL), n == 0);
        assert_eq!(disabled(rt, SELECT_ALL), n == 182);
    };
    check(&rt, 181);
    let opening_reads = sent.lock().unwrap().clone();
    assert!(
        opening_reads
            .iter()
            .all(|(op, _)| matches!(op, Op::CoreImportList | Op::McImportScan)),
        "{opening_reads:?}"
    );
    assert!(rect_of(&rt, &chat_key(180)).is_none());
    press(&mut rt, DESELECT_ALL);
    check(&rt, 0);
    assert_eq!(
        words_of(&rt, "import049-about").as_deref(),
        Some(chats::NONE_PICKED)
    );
    rt.key(KeyEvent::from(Key::Enter));
    settle(&mut rt, 4);
    check(&rt, 182);
    rt.key(KeyEvent::from(Key::Text(" ".into())));
    settle(&mut rt, 4);
    check(&rt, 0);
    press(&mut rt, &chat_key(0));
    check(&rt, 1);
    assert!(crate::gate::take_authorized().is_empty());
    assert_eq!(
        *sent.lock().unwrap(),
        opening_reads,
        "picking chats must send nothing"
    );
}

/// Closing the sheet keeps its picks in the window: opening it again finds
/// them.
#[test]
fn closing_the_sheet_keeps_its_picks() {
    let (mut rt, _) = window(Stage::Chats, None, Watch::Run(name_conflict_run()));
    let first = chat_named(&rt.state, "Billing API: invoices and retries");
    rt.update(|s, tx| {
        toggle(s, &first, tx);
        s.close_dialog(crate::state::FIRST);
    });
    settle(&mut rt, 3);
    assert!(opened(&rt.state, crate::state::FIRST).is_none());
    rt.update(open);
    settle(&mut rt, 3);
    let sheet = opened(&rt.state, crate::state::FIRST).expect("the sheet again");
    assert_eq!(sheet.stage, Stage::Chats);
    let scan = rt
        .state
        .data
        .import049
        .scan
        .clone()
        .and_then(Result::ok)
        .unwrap();
    let billing = scan
        .chats
        .iter()
        .find(|one| alfonso_core::panes::import049::chats::key(one) == first)
        .unwrap();
    assert!(!sheet.picks.picked(billing));
}

/// Every new Alfonso's creature on the sheet, by the chat it continues.
fn creatures(s: &App) -> Vec<(ChatRef, NewAvatar)> {
    opened(s, crate::state::FIRST)
        .map(|opened| {
            opened
                .setup
                .projects
                .iter()
                .flat_map(|project| &project.alfonsos)
                .map(|one| (one.chat.clone(), one.avatar.clone()))
                .collect()
        })
        .unwrap_or_default()
}

/// The first card can sit just above the foot. Opening its picker must bring
/// both rows of creatures and the buttons into view, not just move focus.
#[test]
fn opening_a_creature_picker_reveals_its_tiles_and_buttons() {
    for size in [(980., 640.), (1440., 900.)] {
        let mut rt = window_of(size);
        rt.update(|s, _| prepare(s, Stage::Project(0), None));
        settle(&mut rt, 4);
        press(&mut rt, &avatar::change_key(0));
        let viewport = rect_of(&rt, "dialog-content").unwrap();
        for key in [avatar::KEYS.tile(0), avatar::KEYS.use_it.to_owned()] {
            let rect = rect_of(&rt, &key).unwrap_or_else(|| panic!("missing {key}"));
            assert!(
                rect[1] >= viewport[1] && rect[1] + rect[3] <= viewport[1] + viewport[3],
                "{size:?}: {key} {rect:?} outside {viewport:?}"
            );
        }
    }
}

/// Change… on an Alfonso's card opens the creature picker an Alfonso's
/// details change its avatar with, under the card. Next waits while it is
/// open; Use this avatar puts the candidate on that card alone and sends
/// nothing, and Import sends it.
#[test]
fn a_creature_picked_on_a_card_is_the_one_imported() {
    let (mut rt, sent) = window(Stage::Project(0), None, Watch::Run(name_conflict_run()));
    let before = creatures(&rt.state);
    press(&mut rt, &avatar::change_key(0));
    until(&mut rt, "the picker open", |s| {
        avatar::choosing(s, crate::state::FIRST).is_some()
    });
    settle(&mut rt, 2);
    let kinds = &crate::creatures::AVATAR_KINDS;
    let at = kinds
        .iter()
        .position(|kind| kind.wire != before[0].1.kind && kind.wire != "creature.wild")
        .unwrap();
    press(&mut rt, &avatar::KEYS.tile(at));
    press(&mut rt, avatar::KEYS.randomize);
    // Next waits for Use or Cancel.
    press(&mut rt, NEXT);
    assert_eq!(
        opened(&rt.state, crate::state::FIRST).map(|opened| opened.stage),
        Some(Stage::Project(0))
    );
    press(&mut rt, avatar::KEYS.use_it);
    assert!(avatar::choosing(&rt.state, crate::state::FIRST).is_none());
    let after = creatures(&rt.state);
    let changed: Vec<_> = before
        .iter()
        .zip(&after)
        .filter(|(was, now)| was != now)
        .map(|(_, now)| now.clone())
        .collect();
    assert_eq!(changed.len(), 1, "Use changed one card's creature");
    let (chat, picked) = &changed[0];
    assert_eq!(picked.kind, kinds[at].wire);
    assert_eq!(picked.version, Some(kinds[at].current_version));
    assert!(picked.importable());
    assert!(sent_of(&sent, Op::CoreImportStart).is_empty());
    rt.update(|s, _| {
        if let Some(opened) = opened_mut(s, crate::state::FIRST) {
            opened.stage = Stage::Review;
        }
    });
    settle(&mut rt, 2);
    press(&mut rt, IMPORT);
    let start = &sent_of(&sent, Op::CoreImportStart)[0];
    let picks: Vec<&Value> = start["projects"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|project| {
            std::iter::once(&project["head"]).chain(project["hires"].as_array().unwrap())
        })
        .collect();
    assert!(
        picks
            .iter()
            .any(|pick| pick["chat"]["session"] == chat.session && pick["avatar"] == picked.wire()),
        "the import sends the creature picked on the card"
    );
}

fn stage(s: &App) -> Option<Stage> {
    opened(s, crate::state::FIRST).map(|opened| opened.stage)
}

/// The words drawn by the element with `key`, if it is drawn.
fn words_of(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
        .and_then(|element| element.text)
}

/// What a screen reader says for the element with `key`, if it is drawn.
fn label_of(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
        .and_then(|element| element.label)
}

/// How many elements draw exactly `words`.
fn drawn(rt: &Runtime<App>, words: &str) -> usize {
    rt.elements()
        .into_iter()
        .filter(|element| element.text.as_deref() == Some(words) && !element.exiting)
        .count()
}

/// billing-api gains a head, Ada, after its page was given another
/// workspace. From then on its page shows Ada and billing-api's own
/// workspace as facts, with no choice of either, through Back and Set up
/// the projects again. The one press on Import registers only the new
/// project and moves none, and sends billing-api's chats in the order its
/// page lists them, beside field-notes' head and hire.
#[test]
fn a_project_with_a_head_keeps_its_workspace_and_imports_every_chat_under_it() {
    let (mut rt, sent) = window(Stage::Chats, None, Watch::Run(head_running_run()));
    press(&mut rt, NEXT);
    until(&mut rt, "billing-api's page", |s| {
        stage(s) == Some(Stage::Project(0))
    });
    assert!(rect_of(&rt, WORKSPACE).is_some(), "with no head, a menu");
    assert!(
        rect_of(&rt, &head_key(0)).is_some(),
        "with no head, a choice"
    );
    rt.update(|s, _| {
        change_project(s, crate::state::FIRST, 0, |project| {
            project.workspace = Workspace::Existing("wk-personal".into());
            true
        });
    });
    // The fleet now lists Ada as billing-api's head.
    rt.update(|s, _| {
        s.data.fleet.agents.insert(ADA.into(), ada());
    });
    settle(&mut rt, 4);
    let facts = |rt: &Runtime<App>| {
        (
            words_of(rt, "import049-workspace-kept"),
            words_of(rt, "import049-head-existing"),
            rect_of(rt, WORKSPACE).is_none(),
            rect_of(rt, &head_key(0)).is_none(),
            drawn(rt, "Reports to Ada"),
        )
    };
    let shown = (
        Some("Acme".to_owned()),
        Some("Ada".to_owned()),
        true,
        true,
        3,
    );
    assert_eq!(facts(&rt), shown);
    press(&mut rt, BACK);
    until(&mut rt, "the chats", |s| stage(s) == Some(Stage::Chats));
    press(&mut rt, NEXT);
    until(&mut rt, "billing-api's page again", |s| {
        stage(s) == Some(Stage::Project(0))
    });
    assert_eq!(facts(&rt), shown, "after Back and on again");
    press(&mut rt, NEXT);
    until(&mut rt, "field-notes' page", |s| {
        stage(s) == Some(Stage::Project(1))
    });
    press(&mut rt, NEXT);
    until(&mut rt, "the review", |s| stage(s) == Some(Stage::Review));
    assert_eq!(
        drawn(
            &rt,
            "New Fonsos report to whoever heads the project at import. If it has no head then, Ledger takes that role."
        ),
        1
    );
    assert!(sent_of(&sent, Op::CoreImportStart).is_empty());
    press(&mut rt, IMPORT);
    assert!(
        sent_of(&sent, Op::ProjectAssignWorkspace).is_empty(),
        "billing-api stays in Acme"
    );
    let registered = sent_of(&sent, Op::ProjectRegister);
    assert_eq!(registered.len(), 1);
    assert_eq!(registered[0]["name"], "field-notes");
    let start = &sent_of(&sent, Op::CoreImportStart)[0];
    let picks: Vec<(String, Vec<String>)> = start["projects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|project| {
            let name = |pick: &Value| pick["name"].as_str().unwrap().to_owned();
            (
                name(&project["head"]),
                project["hires"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(name)
                    .collect(),
            )
        })
        .collect();
    assert_eq!(start["projects"][0]["projectId"], "pj-billing-api");
    assert_eq!(
        picks,
        vec![
            (
                "Ledger".to_owned(),
                vec!["Hook".to_owned(), "Load".to_owned()]
            ),
            ("Notes".to_owned(), vec!["Sync".to_owned()]),
        ]
    );
}

/// The sheet showing the run, read from the status reply through the app's
/// own reader, with Ada heading billing-api in the fleet.
fn following_under_ada() -> (Runtime<App>, Sent, Arc<Mutex<Watch>>) {
    let watch = Arc::new(Mutex::new(Watch::Run(head_running_run())));
    let (mut rt, sent) = window_following(Stage::Import, None, watch.clone());
    rt.update(|s, _| {
        s.data.fleet.agents.insert(ADA.into(), ada());
        let opened = opened_mut(s, crate::state::FIRST).expect("the sheet");
        opened.run = Some(recorded_import());
        opened.projects = [
            ("pj-billing-api".to_owned(), "billing-api".to_owned()),
            ("pj-field-notes".to_owned(), "field-notes".to_owned()),
        ]
        .into();
    });
    (rt, sent, watch)
}

/// Closes the sheet and opens it again, which follows its run anew: a read
/// of it, then its watch.
fn reopen(rt: &mut Runtime<App>) {
    press(rt, CLOSE);
    assert!(opened(&rt.state, crate::state::FIRST).is_none());
    rt.update(open);
    settle(rt, 4);
}

/// Where Import stood the next page has Close, and a double click is one
/// press on Import: the page that says how the import goes stays.
#[test]
fn a_double_click_on_import_leaves_the_page_that_follows_open() {
    let (mut rt, sent) = window(Stage::Review, None, Watch::Run(name_conflict_run()));
    let import = rect_of(&rt, IMPORT).expect("Import");
    click(&mut rt, import);
    settle(&mut rt, 4);
    assert_eq!(stage(&rt.state), Some(Stage::Import));
    let close = rect_of(&rt, CLOSE).expect("Close");
    let middle = [import[0] + import[2] / 2., import[1] + import[3] / 2.];
    assert!(
        (close[0]..close[0] + close[2]).contains(&middle[0])
            && (close[1]..close[1] + close[3]).contains(&middle[1]),
        "Close stands elsewhere: {close:?}, Import stood at {import:?}"
    );
    click(&mut rt, import);
    settle(&mut rt, 4);
    assert_eq!(stage(&rt.state), Some(Stage::Import), "still open");
    assert_eq!(sent_of(&sent, Op::CoreImportStart).len(), 1);

    rt.update(|s, _| s.gate_clock += 1.);
    press(&mut rt, CLOSE);
    assert!(opened(&rt.state, crate::state::FIRST).is_none());
}

/// Somebody who first tried one chat comes back for the rest: once an import
/// is finished and its sheet was closed, the next opening starts at the first
/// step. One that finished while its sheet was away shows what came of it
/// first, and one that goes on is shown again as often as it is opened.
#[test]
fn a_finished_import_that_was_seen_gives_way_to_the_next() {
    let going = name_conflict_run();
    let mut done = recorded(LIST)["imports"][0].clone();
    done["importId"] = json!(recorded_import());
    assert_eq!(done["state"], "done");
    let watch = Arc::new(Mutex::new(Watch::Run(going.clone())));
    let (mut rt, sent) = window_following(Stage::Import, Some(going), watch.clone());
    scan_changes(&mut rt);
    let before = rt.state.data.import049.scan.clone();
    reopen(&mut rt);
    assert_eq!(stage(&rt.state), Some(Stage::Import), "it goes on");
    // Each visit reads whether anything is left, this one included.
    let earlier = sent_of(&sent, Op::McImportScan).len();

    press(&mut rt, CLOSE);
    *watch.lock().unwrap() = Watch::Run(done);
    rt.update(open);
    settle(&mut rt, 4);
    until(&mut rt, "the finished import", |s| {
        s.data
            .import049
            .run(&recorded_import())
            .is_some_and(|run| run.state.ended())
    });
    assert_eq!(stage(&rt.state), Some(Stage::Import), "what came of it");

    // The chats that came with it aren't offered again.
    until(&mut rt, "the chats read anew", |s| {
        let held = &s.data.import049;
        !held.scanning && held.fresh_scan() != before.as_ref()
    });
    reopen(&mut rt);
    assert_eq!(stage(&rt.state), Some(Stage::Found), "the next import");
    assert!(sent_of(&sent, Op::McImportScan).len() > earlier);
    assert_ne!(rt.state.data.import049.scan, before);
    let sheet = opened(&rt.state, crate::state::FIRST).unwrap();
    assert!(sheet.run.is_none());
    assert!(sent_of(&sent, Op::CoreImportStart).is_empty());
}

/// Answers a scan with another one than the first, everything else as before.
fn scan_changes(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        let held = Shown::quiet(&mut s.data.import049);
        let others = held.calls.take().unwrap();
        held.calls = Some(Arc::new(move |op, params| {
            let answered = others(op, params);
            match op {
                Op::McImportScan => Ok(SCAN_ANEW.into()),
                _ => answered,
            }
        }));
    });
}

/// The chat of a row that stopped after its Fonso was made has come, so it
/// isn't offered once more.
#[test]
fn a_chat_whose_import_stopped_after_its_fonso_was_made_is_not_offered_again() {
    let going = name_conflict_run();
    let watch = Arc::new(Mutex::new(Watch::Run(going.clone())));
    let (mut rt, sent) = window_following(Stage::Import, Some(going), watch.clone());
    scan_changes(&mut rt);
    let before = rt.state.data.import049.scan.clone();
    reopen(&mut rt);
    let earlier = sent_of(&sent, Op::McImportScan).len();
    *watch.lock().unwrap() = Watch::Run(stopped_copy(true));
    reopen(&mut rt);
    until(&mut rt, "the stopped import", |s| {
        s.data
            .import049
            .run(&recorded_import())
            .is_some_and(|run| run.state.ended())
    });
    until(&mut rt, "the chats read anew", |s| {
        let held = &s.data.import049;
        !held.scanning && held.fresh_scan().is_some() && held.fresh_scan() != before.as_ref()
    });
    assert!(sent_of(&sent, Op::McImportScan).len() > earlier);
}

/// A chat that came meanwhile stays refused however often Import is pressed,
/// so the review offers the scan in its place, and one press gets there.
#[test]
fn a_start_refused_for_a_chat_that_came_meanwhile_leads_to_a_new_scan() {
    let (mut rt, sent) = refused_after_register(
        false,
        include_str!("../../../fixtures/import-run-app-v1/start-chat-already-imported.json"),
    );
    assert!(rect_of(&rt, IMPORT).is_none(), "the same start again");
    settle(&mut rt, 4);
    let texts: Vec<_> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    assert!(
        texts
            .iter()
            .any(|text| text == "A chat you picked was imported meanwhile."),
        "{texts:?}"
    );
    let earlier = sent_of(&sent, Op::McImportScan).len();
    press(&mut rt, SCAN);
    assert_eq!(stage(&rt.state), Some(Stage::Found));
    assert_eq!(sent_of(&sent, Op::McImportScan).len(), earlier + 1);
    assert_eq!(sent_of(&sent, Op::CoreImportStart).len(), 1);
    let sheet = opened(&rt.state, crate::state::FIRST).unwrap();
    let attempt = sheet.launching.as_ref().unwrap();
    assert!(attempt.failure.is_none(), "Import can be pressed again");
}

/// A sign-in made while the import was put away can give OpenCode models.
/// Its previous empty answer must not outlive the visit that saw it.
#[test]
fn returning_to_import_checks_only_missing_model_choices_once() {
    let reopen = |rt: &mut Runtime<App>| {
        press(rt, crate::dialog::CLOSE_BUTTON);
        assert!(opened(&rt.state, crate::state::FIRST).is_none());
        rt.update(open);
        settle(rt, 4);
    };
    for (old, return_to_sheet) in [
        (Listing::EMPTY, true),
        (Listing::Failed("Offline".into()), false),
    ] {
        let (mut rt, sent) = window(Stage::Project(0), None, Watch::Run(name_conflict_run()));
        let before = opened(&rt.state, crate::state::FIRST)
            .unwrap()
            .picks
            .clone();
        rt.update(move |s, _| {
            s.data.import049.models.insert("opencode2".into(), old);
        });
        settle(&mut rt, 4);
        assert!(sent_of(&sent, Op::RoutingHeadChoices).is_empty());
        if return_to_sheet {
            reopen(&mut rt);
        } else {
            press(&mut rt, BACK);
            assert_eq!(stage(&rt.state), Some(Stage::Chats));
            press(&mut rt, NEXT);
        }
        settle(&mut rt, 6);
        let expected = json!({"runner_module":"thalamus-harness","harness":"opencode2"});
        assert_eq!(
            sent_of(&sent, Op::RoutingHeadChoices),
            std::slice::from_ref(&expected)
        );
        let sheet = opened(&rt.state, crate::state::FIRST).unwrap();
        assert_eq!(sheet.picks, before);
        assert_eq!(sheet.stage, Stage::Project(0));
        let head = &sheet.setup.projects[0].alfonsos[0];
        assert_eq!(head.name, "Ledger");
        assert_eq!(
            setup::model(&rt.state.data.import049.models, head)
                .unwrap()
                .model,
            "gpt-6-luna"
        );
        assert!(rect_of(&rt, &model_key(0)).is_some());
        reopen(&mut rt);
        assert_eq!(sent_of(&sent, Op::RoutingHeadChoices), [expected]);
        assert!(sent_of(&sent, Op::CoreImportStart).is_empty());
        assert!(crate::gate::take_authorized().is_empty());
    }
}

fn says(rt: &mut Runtime<App>, row: &str, label: &str) {
    let key = row_key(row);
    for _ in 0..120 {
        if label_of(rt, &key).as_deref() == Some(label) {
            return;
        }
        rt.frame(0.05);
    }
    panic!(
        "{row} never said {label:?}; it says {:?}",
        label_of(rt, &key)
    );
}

/// Each hire names its supervisor by the agent id the run's replies give:
/// Ada while she heads billing-api; the head that took her place once the
/// watch says so, or only \"Hire\" while the fleet doesn't name that id; a
/// planned head turned hire follows too. A hire whose supervisor was
/// retired before it was made names her by the name seen earlier in the
/// import, with no Try again, and Return on it sends nothing.
#[test]
fn the_run_names_each_supervisor_by_id_and_stops_a_hire_whose_head_was_retired() {
    let (mut rt, sent, watch) = following_under_ada();
    says(
        &mut rt,
        "r-ledger",
        "Ledger, Reports to Ada, Bringing its Legacy Magic Context history",
    );
    says(&mut rt, "r-load", "Load, Reports to Ada, Waits its turn");
    says(
        &mut rt,
        "r-notes",
        "Notes, Head, Waits for the project’s knowledge",
    );
    says(&mut rt, "r-sync", "Sync, Reports to Notes, Waits for Notes");
    assert_eq!(
        sent_of(&sent, Op::CoreImportStatus).len(),
        1,
        "the run came from one read"
    );

    // Bea took Ada's place; Hook names a head the fleet doesn't list yet;
    // field-notes gained a head, so its planned head became a hire.
    let mut changed = head_running_run();
    changed["rows"][1]["supervisorAgentId"] = json!("agent-bea");
    changed["rows"][2]["supervisorAgentId"] = json!("agent-cy");
    changed["rows"][5]["role"] = json!("hire");
    changed["rows"][5]["supervisorAgentId"] = json!("agent-bea");
    *watch.lock().unwrap() = Watch::Run(changed);
    rt.update(|s, _| {
        let mut bea = ada();
        bea.agent_id = "agent-bea".into();
        bea.display_name = "Bea".into();
        s.data.fleet.agents.insert("agent-bea".into(), bea);
    });
    reopen(&mut rt);
    says(
        &mut rt,
        "r-ledger",
        "Ledger, Reports to Bea, Bringing its Legacy Magic Context history",
    );
    says(&mut rt, "r-hook", "Hook, Hire, Checking the chat");
    says(
        &mut rt,
        "r-notes",
        "Notes, Reports to Bea, Waits for the project’s knowledge",
    );
    says(&mut rt, "r-sync", "Sync, Hire, Waits for Notes");

    // Ada was retired before Load was made, and the fleet dropped her.
    *watch.lock().unwrap() = Watch::Run(head_done_run());
    rt.update(|s, _| {
        s.data.fleet.agents.remove(ADA);
    });
    reopen(&mut rt);
    says(
        &mut rt,
        "r-load",
        "Load, Ada was retired. Import this chat again.",
    );
    says(
        &mut rt,
        "r-ledger",
        "Ledger, Hire, Ready \u{b7} its chat continues here",
    );
    assert_eq!(
        words_of(&rt, "import049-run-line").as_deref(),
        Some("4 of 5 Fonsos are ready \u{b7} 1 couldn’t come")
    );
    assert!(
        rect_of(&rt, &row_button_key("r-load")).is_none(),
        "no Try again"
    );
    rt.update(|_, tx| crate::ui::focus(tx, row_key("r-load")));
    settle(&mut rt, 3);
    rt.key(KeyEvent::from(rune::Key::Enter));
    for _ in 0..20 {
        rt.frame(0.05);
    }
    assert!(sent_of(&sent, Op::CoreImportRetry).is_empty());
    assert!(opened(&rt.state, crate::state::FIRST).is_some());
}

/// The last name seen for a supervisor is kept only for the run a sheet
/// follows. With no run followed nothing is looked at. The followed run is
/// read as `Held::run` gives it, so its watch wins over an older copy in
/// the list that names another head. A name stays after the fleet drops it,
/// through closing and opening the sheet on the same run, and names kept
/// for a run no longer held go.
#[test]
fn supervisor_names_are_kept_only_for_the_followed_run() {
    use alfonso_core::wire::import_run::Run;
    let mut rt = window_of((1440., 1000.));
    let import = recorded_import();
    rt.update(move |s, _| {
        let mut old = ada();
        old.agent_id = "agent-old".into();
        old.display_name = "Olga".into();
        s.data.fleet.agents.insert(ADA.into(), ada());
        s.data.fleet.agents.insert("agent-old".into(), old);
        let mut stale = head_running_run();
        for at in [1, 2, 3] {
            stale["rows"][at]["supervisorAgentId"] = json!("agent-old");
        }
        let stale: Run = serde_json::from_value(stale).unwrap();
        let fresh: Run = serde_json::from_value(head_running_run()).unwrap();
        let held = Shown::quiet(&mut s.data.import049);
        held.runs = Some(vec![stale]);
        held.supervisors.insert(
            "import-gone".into(),
            [("agent-x".to_owned(), "Xan".to_owned())].into(),
        );
        let follow = |id: &str| source::Wanted {
            follow: Some(id.to_owned()),
            ..source::Wanted::default()
        };

        source::poll(s, source::Wanted::default());
        assert_eq!(
            s.data.import049.supervisors.keys().collect::<Vec<_>>(),
            vec!["import-gone"],
            "no run followed, nothing looked at"
        );

        Shown::quiet(&mut s.data.import049).followed.run = Some(fresh);
        source::poll(s, follow(&import));
        let kept = |s: &App| s.data.import049.supervisors.get(&import).cloned();
        assert_eq!(
            kept(s),
            Some([(ADA.to_owned(), "Ada".to_owned())].into()),
            "the watched run, not the list's older copy"
        );
        assert!(
            !s.data.import049.supervisors.contains_key("import-gone"),
            "names for a run no longer held go"
        );

        // Ada is retired and the fleet drops her; the sheet closes and opens
        // again on the same run.
        s.data.fleet.agents.remove(ADA);
        source::poll(s, source::Wanted::default());
        source::poll(s, follow(&import));
        assert_eq!(kept(s), Some([(ADA.to_owned(), "Ada".to_owned())].into()));
    });
}
