//! New Alfonso driven through a window with the recorded replies of
//! Entorhinal's and Prefrontal's samples: the steps, Esc and Backspace
//! going back, and the one press on Hire that makes the workspace or the
//! project first and then hires, in that order, and nothing more.

use std::{cell::RefCell, collections::HashSet, rc::Rc};

use alfonso_core::gate::Gate;
use alfonso_core::panes::new_alfonso::{self as rules, KIND, Space, Spot, Step};
use alfonso_core::wire::Op;
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::scenes::{identities, registry};
use crate::dialog::Dialog;
use crate::dialog::hire::{self, scenes::sample};
use crate::screen_tests::{click, is_new_id, rect_of, settle, window_of};
use crate::state::{App, FIRST};

mod unplaced;

pub(crate) type Calls = Rc<RefCell<Vec<(Op, Value)>>>;

const CREATE: &str = include_str!("../../../../fixtures/projects-place-v1/create-workspace.json");
const WRITES: &str = include_str!("../../../../fixtures/projects-place-v1/project-writes.json");
const EXPLICIT_ID: &str =
    include_str!("../../../../fixtures/projects-place-v1/rootless-explicit-id.json");
const SHARING: &str = include_str!("../../../../fixtures/projects-place-v1/rootless-sharing.json");
const CONFIGURATION: &str =
    include_str!("../../../../fixtures/agent-configuration-v1.5/samples.json");

/// What Entorhinal's samples answered in `case`.
fn entorhinal(case: &str) -> Result<Vec<u8>, CallError> {
    let reply = [CREATE, WRITES, EXPLICIT_ID, SHARING]
        .into_iter()
        .flat_map(|file| serde_json::from_str::<Vec<Value>>(file).unwrap())
        .find(|record| record["case"] == case)
        .unwrap_or_else(|| panic!("no sample {case}"))["reply"]
        .clone();
    if reply.get("result").is_some() {
        Ok(serde_json::to_vec(&reply).unwrap())
    } else {
        Err(CallError::Module(serde_json::from_value(reply).unwrap()))
    }
}

/// The samples' answers: Entorhinal's registers and assignments with the
/// cases in `registers` and `assigns`, one per call in turn, and
/// Prefrontal's hire with the case `hired`.
pub(crate) struct Answers {
    pub(crate) registers: &'static [&'static str],
    pub(crate) assigns: &'static [&'static str],
    pub(crate) hired: &'static str,
}

pub(crate) fn reply(
    calls: &Calls,
    answers: &Answers,
    op: Op,
    params: Value,
) -> Result<Vec<u8>, CallError> {
    let mut seen = calls.borrow_mut();
    let count = seen.iter().filter(|(sent, _)| *sent == op).count();
    seen.push((op, params.clone()));
    let nth = |cases: &[&str]| cases[count.min(cases.len() - 1)].to_owned();
    let mut new_ids = crate::screen_tests::new_ids::NewIds::default();
    let reply = match op {
        Op::CoreAgentPersonaChoices => sample("persona-choices-before-hire")["reply"].clone(),
        Op::RoutingHeadChoices => json!({"result": {
            "catalog_version": "1",
            "runner_module": params["runner_module"],
            "models": [{"provider": "anthropic", "model": "claude-opus-4-7",
                "service_tiers": ["standard"]}],
        }}),
        Op::CoreAgentConfiguration => {
            let samples: Value = serde_json::from_str(CONFIGURATION).unwrap();
            samples["persona_defaults"]["reply"].clone()
        }
        Op::ProjectRegister => {
            let reply = entorhinal(&nth(answers.registers));
            return reply.map(|reply| new_ids.answer(&params, &reply));
        }
        Op::ProjectAssignWorkspace => {
            let reply = entorhinal(&nth(answers.assigns));
            return reply.map(|reply| new_ids.answer(&params, &reply));
        }
        Op::CoreAgentHire => sample(answers.hired)["reply"].clone(),
        other => panic!("unexpected call: {}", other.name()),
    };
    Ok(reply.to_string().into_bytes())
}

/// A settled window over the sample's Focus page, its registry and fleet
/// the pictures', answering with `answers`.
fn window(answers: Answers) -> (Runtime<App>, Calls) {
    let mut rt = window_of((1728., 1080.));
    let calls = Calls::default();
    let sent = calls.clone();
    rt.update(move |s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.data.projects.registry = Some(registry("Beehives"));
        let agents = identities(s, "Juniper");
        s.data.fleet.replace(agents);
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            reply(&sent, &answers, op, params)
        }));
    });
    settle(&mut rt, 3);
    crate::gate::take_authorized();
    (rt, calls)
}

fn made_and_hired() -> Answers {
    Answers {
        registers: &["register-first-project"],
        assigns: &["create-workspace-with-first-project"],
        hired: "hire-project-head",
    }
}

/// The writes sent so far, in order: what makes a place, and hires.
pub(crate) fn writes(calls: &Calls) -> Vec<Op> {
    calls
        .borrow()
        .iter()
        .map(|(op, _)| *op)
        .filter(|op| {
            matches!(
                op,
                Op::ProjectRegister | Op::ProjectAssignWorkspace | Op::CoreAgentHire
            )
        })
        .collect()
}

pub(crate) fn sent(calls: &Calls, op: Op) -> Vec<Value> {
    calls
        .borrow()
        .iter()
        .filter(|(sent, _)| *sent == op)
        .map(|(_, params)| params.clone())
        .collect()
}

fn key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 3);
}

fn type_text(rt: &mut Runtime<App>, words: &str) {
    key(rt, Key::Text(words.into()));
}

/// Frames until `ready` holds, at most a few seconds of them.
fn until(rt: &mut Runtime<App>, what: &str, ready: impl Fn(&App) -> bool) {
    for _ in 0..120 {
        if ready(&rt.state) {
            return;
        }
        rt.frame(0.05);
    }
    panic!("never reached: {what}");
}

/// The command list open in the window, when it is.
fn list(s: &App) -> Option<&super::Opened> {
    match s.windows.first().dialog.as_ref() {
        Some(Dialog::Commands(list)) => Some(list),
        _ => None,
    }
}

/// The hire form open in the window, when it is.
fn form(s: &App) -> Option<&hire::Opened> {
    match s.windows.first().dialog.as_ref() {
        Some(Dialog::Hire(form)) => Some(form),
        _ => None,
    }
}

/// Where the steps stand, in the list or in the form.
pub(crate) fn step(s: &App) -> Option<Step> {
    list(s)
        .and_then(|list| list.flow.as_deref())
        .or_else(|| form(s).and_then(|form| form.steps()))
        .map(|flow| flow.rules.step().clone())
}

fn typed(s: &App) -> Option<String> {
    list(s).map(|list| list.edit.text.clone())
}

/// ⌘K, a search for "New Alfonso", and Return: the workspace step.
fn start(rt: &mut Runtime<App>) {
    rt.update(|s, _| crate::panes::commands::open(s, FIRST));
    settle(rt, 3);
    type_text(rt, "New Fonso");
    key(rt, Key::Enter);
    assert_eq!(step(&rt.state), Some(Step::Workspace));
    assert_eq!(typed(&rt.state).as_deref(), Some(""));
}

#[test]
fn the_workspace_search_finds_names_without_typing_their_accents() {
    for (typed, name) in [("Zoe", "Zoë"), ("istanbul", "İstanbul")] {
        let (mut rt, _) = window(made_and_hired());
        rt.update(|s, _| s.data.projects.registry = Some(registry(name)));
        start(&mut rt);
        type_text(&mut rt, typed);
        key(&mut rt, Key::Enter);
        assert!(
            matches!(step(&rt.state), Some(Step::Project(Space::Listed { name: picked, .. })) if picked == name)
        );
    }
}

#[test]
fn the_new_place_field_and_its_choice_stop_at_the_same_name() {
    let (mut rt, _) = window(made_and_hired());
    start(&mut rt);
    let name = "Ä".repeat(100);
    type_text(&mut rt, &format!("{name}Z"));
    assert_eq!(typed(&rt.state).as_deref(), Some(name.as_str()));
    key(&mut rt, Key::Enter);
    assert_eq!(
        step(&rt.state),
        Some(Step::Project(Space::New { name: name.clone() }))
    );
    type_text(&mut rt, &format!("{name}Z"));
    assert_eq!(typed(&rt.state).as_deref(), Some(name.as_str()));
}

/// The folder picker's answer, `folder`, and the frames until the form
/// for the project it makes shows.
fn pick_folder(rt: &mut Runtime<App>, folder: &str) {
    rt.resolve_file_dialog(Some(std::path::PathBuf::from(folder)))
        .unwrap();
    until(rt, "the form for the new project", |s| {
        form(s).is_some_and(|form| form.ready())
    });
}

/// "New project from a folder\u{2026}" at the project step, found by typing and
/// picked by Return, which opens the folder picker.
fn from_folder(rt: &mut Runtime<App>) {
    type_text(rt, "from a folder");
    key(rt, Key::Enter);
}

fn press_hire(rt: &mut Runtime<App>) {
    let hire = rect_of(rt, hire::HIRE).expect("the form's Hire");
    click(rt, hire);
    settle(rt, 4);
}

#[test]
fn hire_shows_wizard_personas_in_its_first_frame_and_on_return() {
    let (mut rt, calls) = window(made_and_hired());
    start(&mut rt);
    type_text(&mut rt, "Beehives");
    key(&mut rt, Key::Enter);
    type_text(&mut rt, "web");
    // Nothing requested by Hire can supply the answer for its first frame.
    rt.update(|s, _| s.data.agent_dialogs.calls = None);
    for _ in 0..2 {
        rt.key(KeyEvent::from(Key::Enter));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while rect_of(&rt, hire::PURPOSE).is_none() {
            assert!(std::time::Instant::now() < deadline, "Hire did not open");
            rt.frame(0.);
        }
        assert!(
            rt.elements().iter().any(|e| !e.exiting
                && e.text.as_deref() == Some("A persona from the CortexKit catalog.")),
            "the first Hire frame did not show the persona answer"
        );
        key(&mut rt, Key::Escape);
    }
    assert_eq!(sent(&calls, Op::CoreAgentPersonaChoices).len(), 1);
}

#[test]
fn the_command_list_offers_new_alfonso_beside_new_page_and_new_window() {
    let (mut rt, _) = window(made_and_hired());
    rt.update(|s, _| crate::panes::commands::open(s, FIRST));
    settle(&mut rt, 3);
    type_text(&mut rt, "new");
    let list = list(&rt.state).expect("the command list");
    let create: Vec<&str> = list
        .lines
        .iter()
        .skip_while(|line| {
            !matches!(&line.content, super::super::Content::Heading(title) if title == "CREATE")
        })
        .skip(1)
        .map_while(|line| match &line.content {
            super::super::Content::Option { row, .. } => Some(row.label.as_str()),
            super::super::Content::Heading(_) => None,
        })
        .collect();
    assert_eq!(create[0], rules::START);
    assert!(create.contains(&"New page\u{2026}"), "{create:?}");
    assert!(
        !crate::windows::opens_windows() || create.contains(&"New window"),
        "{create:?}"
    );
}

#[test]
fn a_new_workspace_and_its_first_project_are_made_then_the_hire_under_one_press() {
    let (mut rt, calls) = window(made_and_hired());
    start(&mut rt);
    // A name no workspace has gives the row that makes it, which goes on
    // to its first project: here from a folder, by the picker its row opens.
    type_text(&mut rt, "Garden");
    key(&mut rt, Key::Enter);
    from_folder(&mut rt);
    pick_folder(&mut rt, "/fixture/planting");
    let flow = form(&rt.state).and_then(|form| form.steps()).unwrap();
    assert_eq!(
        flow.rules.crumbs(),
        [rules::CRUMB, "Garden (new)", "planting (new)"],
        "the crumbs name what the press on Hire makes"
    );
    type_text(&mut rt, "Plans the beds.");
    assert!(writes(&calls).is_empty(), "nothing is made before Hire");

    press_hire(&mut rt);
    assert_eq!(
        writes(&calls),
        [
            Op::ProjectRegister,
            Op::ProjectAssignWorkspace,
            Op::CoreAgentHire
        ],
        "the project, then the workspace made with it, then the hire"
    );
    let register = &sent(&calls, Op::ProjectRegister)[0];
    assert!(is_new_id(&register["projectId"], "pj-planting"));
    assert_eq!(register["roots"], json!(["/fixture/planting"]));
    let assign = &sent(&calls, Op::ProjectAssignWorkspace)[0];
    assert!(is_new_id(&assign["workspaceId"], "wk-garden"));
    assert_eq!(assign["workspaceName"], "Garden");
    let hired = &sent(&calls, Op::CoreAgentHire)[0];
    assert_eq!(hired["placement"]["project_id"], register["projectId"]);
    // The new project's folder, as the same press registers it.
    assert_eq!(hired["start_folder"], register["roots"][0]);
    // One press, one operation, naming every write in its order.
    let passed = crate::gate::take_authorized();
    assert_eq!(passed.len(), 1, "{passed:?}");
    assert_eq!(passed[0].kind, KIND);
    let choice = &passed[0].choice;
    let at = |method: &str| {
        choice
            .find(method)
            .unwrap_or_else(|| panic!("{method} is named"))
    };
    assert!(at("\"method\":\"register\"") < at("\"method\":\"assign_workspace\""));
    assert!(at("\"method\":\"assign_workspace\"") < at("\"purpose\":\"Plans the beds.\""));

    // The box closes on the new Alfonso's page.
    until(&mut rt, "the new Fonso's page", |s| {
        s.windows.first().dialog.is_none() && *s.windows.first().focus == "agent_00000002"
    });
    // Nothing goes again by itself.
    settle(&mut rt, 20);
    assert_eq!(writes(&calls).len(), 3);
}

#[test]
fn a_project_from_a_folder_in_a_listed_workspace_is_made_then_the_hire() {
    let (mut rt, calls) = window(Answers {
        registers: &["register-in-workspace"],
        assigns: &[],
        hired: "hire-project-head",
    });
    start(&mut rt);
    type_text(&mut rt, "Beehives");
    key(&mut rt, Key::Enter);
    assert_eq!(
        step(&rt.state),
        Some(Step::Project(Space::Listed {
            id: "beehives".into(),
            name: "Beehives".into()
        }))
    );
    type_text(&mut rt, "folder");
    key(&mut rt, Key::Enter);
    pick_folder(&mut rt, "/fixture/atlas");
    type_text(&mut rt, "Keeps the maps.");
    press_hire(&mut rt);
    assert_eq!(writes(&calls), [Op::ProjectRegister, Op::CoreAgentHire]);
    let register = &sent(&calls, Op::ProjectRegister)[0];
    assert!(is_new_id(&register["projectId"], "pj-atlas"));
    assert_eq!(register["workspaceId"], "beehives");
    let hired = &sent(&calls, Op::CoreAgentHire)[0];
    assert_eq!(hired["start_folder"], "/fixture/atlas");
    until(&mut rt, "the new Fonso's page", |s| {
        s.windows.first().dialog.is_none() && *s.windows.first().focus == "agent_00000002"
    });
}

/// Prefrontal may not know a project yet that the same press made. The hire
/// goes again under a key of its own each time, five times at most, and what is
/// said in the end is about the last of them.
#[test]
fn a_hire_into_a_new_project_waits_until_prefrontal_knows_it() {
    for refusals in [2, 9] {
        let answers = || Answers {
            registers: &["register-in-workspace"],
            assigns: &[],
            hired: "hire-project-head",
        };
        let (mut rt, calls) = window(answers());
        let seen = calls.clone();
        rt.update(move |s, _| {
            let mut left = refusals;
            s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
                let answer = reply(&seen, &answers(), op, params);
                if op != Op::CoreAgentHire || left == 0 {
                    return answer;
                }
                left -= 1;
                let refused = json!({"result": {"state": "refused", "code": "folder_missing"}});
                Ok(refused.to_string().into_bytes())
            }));
        });
        start(&mut rt);
        type_text(&mut rt, "Beehives");
        key(&mut rt, Key::Enter);
        type_text(&mut rt, "folder");
        key(&mut rt, Key::Enter);
        pick_folder(&mut rt, "/fixture/atlas");
        type_text(&mut rt, "Keeps the maps.");
        press_hire(&mut rt);
        let mut hires = sent(&calls, Op::CoreAgentHire);
        assert_eq!(hires.len(), 5.min(refusals + 1));
        let keys: HashSet<String> = hires
            .iter_mut()
            .map(|hire| hire["request_key"].take().as_str().unwrap().to_owned())
            .collect();
        assert_eq!(keys.len(), hires.len(), "each has a key of its own");
        assert!(
            hires.iter().all(|hire| *hire == hires[0]),
            "and nothing else"
        );
        assert_eq!(sent(&calls, Op::ProjectRegister).len(), 1);
        assert_eq!(crate::gate::take_authorized().len(), 1);
        if refusals == 2 {
            until(&mut rt, "the new Fonso's page", |s| {
                s.windows.first().dialog.is_none() && *s.windows.first().focus == "agent_00000002"
            });
            continue;
        }
        until(&mut rt, "the form back with why", |s| {
            form(s).is_some_and(|form| form.on_form() && form.refused().is_some())
        });
        // The next press only hires, since the project is there.
        press_hire(&mut rt);
        assert_eq!(sent(&calls, Op::ProjectRegister).len(), 1);
        assert_eq!(sent(&calls, Op::CoreAgentHire).len(), 6);
    }
}

/// A listed project with a head hires one more under it, starting in the
/// project's first folder, which the hire names.
#[test]
fn a_hire_into_a_listed_project_names_its_first_folder() {
    let (mut rt, calls) = window(made_and_hired());
    start(&mut rt);
    type_text(&mut rt, "Beehives");
    key(&mut rt, Key::Enter);
    type_text(&mut rt, "beehives-shop");
    key(&mut rt, Key::Enter);
    until(&mut rt, "the form for beehives-shop", |s| {
        form(s).is_some_and(|form| form.ready())
    });
    let first = match crate::dialog::hire::project_place(&rt.state, "beehives-shop")
        .expect("a listed project")
        .folders
    {
        alfonso_core::panes::hire::Folders::Listed(folders) => folders[0].clone(),
        other => panic!("beehives-shop's folders: {other:?}"),
    };
    assert!(
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.text.as_deref() == Some(first.as_str())),
        "the form shows where its chat starts"
    );
    type_text(&mut rt, "Keeps the API.");
    press_hire(&mut rt);
    assert_eq!(writes(&calls), [Op::CoreAgentHire]);
    let hired = &sent(&calls, Op::CoreAgentHire)[0];
    assert_eq!(
        hired["placement"],
        json!({"hire": true, "project_id": "beehives-shop"})
    );
    assert_eq!(hired["start_folder"], json!(first));
}

/// A new workspace's project step lists both ways to make its first project
/// and opens no picker by itself; a name typed there goes on to the form
/// for a project with no folder of that name.
#[test]
fn a_new_workspaces_first_project_can_have_no_folder_and_no_picker_opens() {
    let (mut rt, calls) = window(made_and_hired());
    start(&mut rt);
    type_text(&mut rt, "Home");
    key(&mut rt, Key::Enter);
    assert!(
        rt.resolve_file_dialog(Some(std::path::PathBuf::from("/fixture/home")))
            .is_err(),
        "a new workspace opened the folder picker by itself"
    );
    let rows: Vec<String> = list(&rt.state)
        .unwrap()
        .lines
        .iter()
        .filter_map(|line| match &line.content {
            super::super::Content::Option { row, .. } => Some(row.label.clone()),
            super::super::Content::Heading(_) => None,
        })
        .collect();
    assert_eq!(rows, [rules::FROM_FOLDER, rules::NO_FOLDER]);
    type_text(&mut rt, "Personal");
    key(&mut rt, Key::Enter);
    until(&mut rt, "the form for the new project", |s| {
        form(s).is_some_and(|form| form.ready())
    });
    assert_eq!(
        step(&rt.state),
        Some(Step::Hire(
            Space::New {
                name: "Home".into()
            },
            Spot::NewProject {
                name: "Personal".into(),
                folder: None
            }
        ))
    );
    assert!(writes(&calls).is_empty(), "nothing is made before Hire");
}

/// A name typed at a listed workspace's project step makes a project with
/// no folder: one press registers it with no roots, under the id the hire
/// then names, byte for byte as Entorhinal's sample of it, and hires.
#[test]
fn a_project_with_no_folder_is_made_then_the_hire() {
    let (mut rt, calls) = window(Answers {
        registers: &["create-rootless-with-explicit-id"],
        assigns: &[],
        hired: "hire-rootless-project-head",
    });
    start(&mut rt);
    type_text(&mut rt, "Beehives");
    key(&mut rt, Key::Enter);
    type_text(&mut rt, "Hiring plan");
    key(&mut rt, Key::Enter);
    until(&mut rt, "the form for the new project", |s| {
        form(s).is_some_and(|form| form.ready())
    });
    assert!(
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.text.as_deref() == Some("A private folder")),
        "the form names no folder of the project's"
    );
    type_text(&mut rt, "Keeps the hiring plan.");
    press_hire(&mut rt);
    assert_eq!(writes(&calls), [Op::ProjectRegister, Op::CoreAgentHire]);
    let register = &sent(&calls, Op::ProjectRegister)[0];
    assert!(is_new_id(&register["projectId"], "pj-hiring-plan"));
    assert_eq!(register["roots"], json!([]));
    assert_eq!(register["workspaceId"], "beehives");
    let hired = &sent(&calls, Op::CoreAgentHire)[0];
    assert_eq!(hired["placement"]["project_id"], register["projectId"]);
    assert_eq!(hired.get("start_folder"), None, "no folder to start in");
    let passed = crate::gate::take_authorized();
    assert_eq!(passed.len(), 1, "{passed:?}");
    assert_eq!(passed[0].kind, KIND);
}

/// A refusal of a project with no folder says what it is about in the
/// form's sentence, and nothing is hired.
#[test]
fn a_refused_project_with_no_folder_hires_nobody_and_says_why() {
    let (mut rt, calls) = window(Answers {
        registers: &["peer-does-not-advertise-rootless"],
        assigns: &[],
        hired: "hire-rootless-project-head",
    });
    start(&mut rt);
    type_text(&mut rt, "Beehives");
    key(&mut rt, Key::Enter);
    type_text(&mut rt, "Personal");
    key(&mut rt, Key::Enter);
    until(&mut rt, "the form for the new project", |s| {
        form(s).is_some_and(|form| form.ready())
    });
    type_text(&mut rt, "Keeps my calendar.");
    press_hire(&mut rt);
    until(&mut rt, "the form back with why", |s| {
        form(s).is_some_and(|form| form.on_form() && form.refused().is_some())
    });
    assert_eq!(
        form(&rt.state).and_then(|form| form.refused()),
        Some(
            "Personal wasn’t added. One of your computers runs an older CortexKit that \
             doesn\u{2019}t know projects without a folder. Update CortexKit there, then add \
             the project. No Fonso was hired."
        )
    );
    assert_eq!(writes(&calls), [Op::ProjectRegister]);
}

#[test]
fn new_fonso_setup_offer_keeps_the_purpose_and_does_not_hire_again() {
    use crate::dialog::setup::operator_prompt_scenes::{
        complete_on_open, service_ready, service_setup_required,
    };

    for reason in ["setup_required", "timeout"] {
        let (mut rt, calls) = window(made_and_hired());
        let log = calls.clone();
        rt.update(move |s, _| {
            service_setup_required(s);
            let mut answer = s.data.agent_dialogs.calls.take().unwrap();
            s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
                if op != Op::CoreAgentHire {
                    return answer(op, params);
                }
                log.borrow_mut().push((op, params));
                Err(CallError::Module(
                    serde_json::from_value(json!({
                        "code": "operator_presence_unavailable", "message": "could not confirm",
                        "detail": {"reason": reason}
                    }))
                    .unwrap(),
                ))
            }));
        });
        start(&mut rt);
        type_text(&mut rt, "Beehives");
        key(&mut rt, Key::Enter);
        type_text(&mut rt, "web");
        key(&mut rt, Key::Enter);
        until(&mut rt, "the hire form", |s| {
            form(s).is_some_and(|form| form.ready())
        });
        type_text(&mut rt, "Keeps the site up.");
        press_hire(&mut rt);
        until(&mut rt, "the refused hire", |s| {
            form(s).and_then(|form| form.refused()).is_some()
        });
        let button = "hire-setup-operator-prompt";
        assert_eq!(writes(&calls), [Op::CoreAgentHire]);
        if reason == "timeout" {
            assert!(rect_of(&rt, button).is_none());
            continue;
        }
        rt.update(|s, _| complete_on_open(s));
        let rect = rect_of(&rt, button).expect("the shared Set up button");
        click(&mut rt, rect);
        until(&mut rt, "setup over the hire", |s| {
            matches!(&*s.windows.first().dialog, Some(Dialog::Setup(_)))
        });
        for _ in 0..60 {
            if rect_of(&rt, "setup-close").is_some() {
                break;
            }
            rt.frame(1. / 60.);
        }
        let close = rect_of(&rt, "setup-close").expect("setup can close");
        click(&mut rt, close);
        until(&mut rt, "back at the hire", |s| form(s).is_some());
        assert_eq!(
            form(&rt.state).unwrap().purpose_text(),
            "Keeps the site up."
        );
        assert!(rect_of(&rt, button).is_some());
        rt.update(|s, _| service_ready(s));
        until(&mut rt, "the refusal cleared", |s| {
            form(s).is_some_and(|form| form.refused().is_none())
        });
        assert!(rect_of(&rt, button).is_none());
        assert_eq!(writes(&calls), [Op::CoreAgentHire]);
    }
}

#[test]
fn a_write_that_fails_in_the_middle_hires_nobody_and_says_what_was_made() {
    let (mut rt, calls) = window(Answers {
        registers: &["register-first-project"],
        assigns: &["assign-name-taken", "create-workspace-with-first-project"],
        hired: "hire-project-head",
    });
    start(&mut rt);
    type_text(&mut rt, "Garden");
    key(&mut rt, Key::Enter);
    from_folder(&mut rt);
    pick_folder(&mut rt, "/fixture/planting");
    type_text(&mut rt, "Plans the beds.");
    press_hire(&mut rt);
    assert_eq!(
        writes(&calls),
        [Op::ProjectRegister, Op::ProjectAssignWorkspace],
        "a failed write sends no hire"
    );
    until(&mut rt, "the form back with why", |s| {
        form(s).is_some_and(|form| form.on_form())
    });
    assert_eq!(
        form(&rt.state).and_then(|form| form.refused()),
        Some(
            "planting was added, but workspace Garden wasn’t created. A Fonso’s name is \
             already in use in that workspace. No Fonso was hired."
        )
    );
    crate::gate::take_authorized();
    // The next press makes only what is left, under the same key, then
    // hires.
    press_hire(&mut rt);
    assert_eq!(
        writes(&calls),
        [
            Op::ProjectRegister,
            Op::ProjectAssignWorkspace,
            Op::ProjectAssignWorkspace,
            Op::CoreAgentHire
        ]
    );
    let assigns = sent(&calls, Op::ProjectAssignWorkspace);
    assert_eq!(assigns[0], assigns[1], "the same write, under its key");
    let passed = crate::gate::take_authorized();
    assert_eq!(passed.len(), 1);
    assert!(!passed[0].choice.contains("\"method\":\"register\""));
    until(&mut rt, "the new Fonso's page", |s| {
        s.windows.first().dialog.is_none() && *s.windows.first().focus == "agent_00000002"
    });
}

#[test]
fn esc_in_the_form_goes_back_to_the_projects_and_keeps_what_was_typed() {
    let (mut rt, calls) = window(made_and_hired());
    start(&mut rt);
    type_text(&mut rt, "Beehives");
    key(&mut rt, Key::Enter);
    type_text(&mut rt, "web");
    key(&mut rt, Key::Enter);
    until(&mut rt, "beehives-web's form", |s| {
        form(s).is_some_and(|form| form.ready())
    });
    assert_eq!(
        step(&rt.state),
        Some(Step::Hire(
            Space::Listed {
                id: "beehives".into(),
                name: "Beehives".into()
            },
            Spot::Project {
                id: "beehives-web".into(),
                name: "beehives-web".into()
            }
        ))
    );
    type_text(&mut rt, "Keeps the site up.");

    // Esc in the form: back to Beehives' projects, as they were searched.
    key(&mut rt, Key::Escape);
    assert!(
        matches!(step(&rt.state), Some(Step::Project(_))),
        "Esc goes back to the projects, not out of the box"
    );
    assert_eq!(typed(&rt.state).as_deref(), Some("web"));
    // Esc empties the search first, then goes back a step.
    key(&mut rt, Key::Escape);
    assert_eq!(typed(&rt.state).as_deref(), Some(""));
    assert!(matches!(step(&rt.state), Some(Step::Project(_))));
    key(&mut rt, Key::Escape);
    assert_eq!(step(&rt.state), Some(Step::Workspace));
    assert_eq!(typed(&rt.state).as_deref(), Some("Beehives"));

    // Forward again to the same project: the form is as it was left.
    key(&mut rt, Key::Enter);
    type_text(&mut rt, "web");
    key(&mut rt, Key::Enter);
    assert_eq!(
        form(&rt.state).map(|form| form.purpose_text()),
        Some("Keeps the site up.")
    );

    // Back to the workspaces, where Backspace in the empty search goes back
    // too: to the command list, as it was searched.
    key(&mut rt, Key::Escape);
    key(&mut rt, Key::Escape);
    key(&mut rt, Key::Backspace);
    assert_eq!(step(&rt.state), Some(Step::Workspace));
    key(&mut rt, Key::Escape);
    key(&mut rt, Key::Backspace);
    // The form with its purpose is still kept, and goes with the steps.
    crate::dialog::discard::let_go(&mut rt);
    assert!(list(&rt.state).is_some_and(|list| list.flow.is_none()));
    assert_eq!(typed(&rt.state).as_deref(), Some("New Fonso"));
    // At the command list Esc empties the search, then closes.
    key(&mut rt, Key::Escape);
    key(&mut rt, Key::Escape);
    assert!(rt.state.windows.first().dialog.is_none());
    assert!(writes(&calls).is_empty(), "going back makes nothing");
}

/// Whoever picked the wrong project goes back with Esc and picks another one:
/// what they typed goes along, also twice, and the name each form came up with
/// by itself doesn't.
#[test]
fn typed_words_go_along_to_the_form_of_another_project() {
    let (mut rt, _) = window(made_and_hired());
    start(&mut rt);
    type_text(&mut rt, "Beehives");
    key(&mut rt, Key::Enter);
    let pick = |rt: &mut Runtime<App>, spot: usize| {
        for _ in 0..spot {
            key(rt, Key::Down);
        }
        key(rt, Key::Enter);
        until(rt, "a form", |s| form(s).is_some_and(|form| form.ready()));
        step(&rt.state).unwrap()
    };
    let first = pick(&mut rt, 0);
    type_text(&mut rt, "Keeps the site up.");
    key(&mut rt, Key::Escape);
    let second = pick(&mut rt, 1);
    assert_ne!(first, second, "another project");
    let words = |rt: &Runtime<App>| form(&rt.state).unwrap().purpose_text().to_owned();
    assert_eq!(words(&rt), "Keeps the site up.");
    assert!(
        form(&rt.state).unwrap().holds_changes(),
        "leaving still asks"
    );
    key(&mut rt, Key::Escape);
    pick(&mut rt, 0);
    assert_eq!(words(&rt), "Keeps the site up.");
}

#[test]
fn empty_model_lists_in_new_fonso_refresh_and_open_the_right_pages() {
    use std::cell::Cell;

    for (reason, expect_page) in [
        ("list_pending", None),
        ("no_login_fits", Some(crate::panes::sign_ins::TITLE)),
        ("switched_off", Some(crate::views::SETTINGS_PLACE)),
    ] {
        let (mut rt, calls) = window(made_and_hired());
        let empty = Rc::new(Cell::new(true));
        let serving = empty.clone();
        let reads = calls.clone();
        rt.update(move |s, _| {
            s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
                if op != Op::RoutingHeadChoices {
                    return reply(&reads, &made_and_hired(), op, params);
                }
                let model =
                    |id| json!({"provider":"example", "model":id,"service_tiers":["standard"]});
                let mut result =
                    json!({"catalog_version":"41", "runner_module":params["runner_module"]});
                if serving.get() {
                    result["models"] = json!([]);
                    result["empty"] = json!({"reason":reason});
                } else {
                    result["models"] = json!([model("example-first"), model("example-second")]);
                }
                reads.borrow_mut().push((op, params));
                Ok(json!({"result":result}).to_string().into_bytes())
            }));
        });
        start(&mut rt);
        type_text(&mut rt, "Beehives");
        key(&mut rt, Key::Enter);
        type_text(&mut rt, "web");
        key(&mut rt, Key::Enter);
        let expected = match reason {
            "list_pending" => "Its models show in a few minutes.",
            "no_login_fits" => "No sign-in or key here works with",
            _ => "Your model settings leave no model for",
        };
        for _ in 0..120 {
            if rt.elements().iter().any(|e| {
                !e.exiting
                    && e.text
                        .as_deref()
                        .is_some_and(|text| text.contains(expected))
            }) {
                break;
            }
            rt.frame(0.05);
        }
        assert!(
            rt.elements().iter().any(|e| !e.exiting
                && e.text
                    .as_deref()
                    .is_some_and(|text| text.contains(expected))),
            "{reason}"
        );
        rt.update(|_, tx| tx.focus(hire::NAME, true));
        key(&mut rt, Key::End);
        type_text(&mut rt, " Finch");
        rt.update(|_, tx| tx.focus(hire::PURPOSE, true));
        type_text(&mut rt, "Keeps the site up.");
        let held = form(&rt.state).unwrap();
        let before_step = step(&rt.state);
        let name = held.name_text().to_owned();
        assert!(name.contains("Finch"));
        assert_eq!(held.purpose_text(), "Keeps the site up.");
        empty.set(false);
        if let Some(page) = expect_page {
            let rect = rect_of(&rt, "hire-empty-models-open").expect("settings button");
            click(&mut rt, rect);
            settle(&mut rt, 4);
            assert_eq!(rt.state.view_of(FIRST).id, crate::views::place_key(page));
            if reason == "switched_off" {
                assert_eq!(
                    *crate::panes::settings::shown_page(&rt.state, FIRST),
                    alfonso_core::panes::settings::Page::Module(
                        Op::RoutingSettingsPage.module().into()
                    )
                );
            }
            assert!(form(&rt.state).is_none());
            rt.update(|s, tx| super::begin(s, "", tx));
        } else {
            // The program may be waiting for a sign-in, so the way there
            // stands beside "still starting", too.
            assert!(rect_of(&rt, "hire-empty-models-open").is_some());
            rt.frame(9.);
            assert_eq!(sent(&calls, Op::RoutingHeadChoices).len(), 1);
            rt.frame(1.1);
        }
        let field = || {
            format!(
                "new models available after {reason} (reads: {:?})",
                sent(&calls, Op::RoutingHeadChoices)
            )
        };
        for _ in 0..120 {
            if rect_of(&rt, hire::MODEL).is_some() {
                break;
            }
            rt.frame(0.05);
        }
        assert!(rect_of(&rt, hire::MODEL).is_some(), "{}", field(),);
        let held = form(&rt.state).unwrap();
        assert_eq!(step(&rt.state), before_step);
        assert_eq!(held.name_text(), name);
        assert_eq!(held.purpose_text(), "Keeps the site up.");
        let rect = rect_of(&rt, hire::MODEL).unwrap();
        click(&mut rt, rect);
        settle(&mut rt, 3);
        type_text(&mut rt, "second");
        assert_eq!(
            crate::dialog::choose_model::picked(&rt.state, FIRST).as_deref(),
            Some("Example Second")
        );
        key(&mut rt, Key::Enter);
        assert!(form(&rt.state).is_some());
        assert!(
            rt.elements()
                .iter()
                .any(|e| !e.exiting && e.text.as_deref() == Some("Example Second"))
        );
        assert!(writes(&calls).is_empty());
    }
}

/// The New menu's Alfonso… opens the workspace step with nothing typed
/// over a window with no command list open, and the step is the command
/// list's own: its workspaces, Esc back to an empty command list. The
/// window's rail list stays as the person set it.
#[test]
fn the_workspace_step_opens_with_nothing_typed_with_no_command_list_open() {
    let (mut rt, calls) = window(made_and_hired());
    let chosen = alfonso_core::panes::rail::RailList {
        sort: alfonso_core::panes::rail::Sort::Name,
        choices: vec![alfonso_core::panes::rail::Choice::Workspace(
            "beehives".into(),
        )],
    };
    rt.update(|s, _| *s.windows.first_mut().rail_list = chosen.clone());
    assert!(rt.state.windows.first().dialog.is_none());
    rt.update(|s, tx| super::begin(s, "", tx));
    settle(&mut rt, 3);
    assert_eq!(step(&rt.state), Some(Step::Workspace));
    assert_eq!(typed(&rt.state).as_deref(), Some(""));
    type_text(&mut rt, "Beehives");
    key(&mut rt, Key::Enter);
    assert!(
        matches!(step(&rt.state), Some(Step::Project(Space::Listed { id, .. })) if id == "beehives")
    );
    key(&mut rt, Key::Escape);
    key(&mut rt, Key::Escape);
    assert_eq!(step(&rt.state), Some(Step::Workspace));
    assert_eq!(typed(&rt.state).as_deref(), Some(""));
    key(&mut rt, Key::Escape);
    assert!(list(&rt.state).is_some_and(|list| list.flow.is_none()));
    assert_eq!(typed(&rt.state).as_deref(), Some(""));
    key(&mut rt, Key::Escape);
    assert!(rt.state.windows.first().dialog.is_none());
    assert_eq!(*rt.state.windows.first().rail_list, chosen);
    assert!(writes(&calls).is_empty());
}

#[test]
fn a_window_drawn_for_a_picture_opens_no_picker_and_makes_nothing() {
    let (mut rt, calls) = window(made_and_hired());
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    start(&mut rt);
    type_text(&mut rt, "Garden");
    key(&mut rt, Key::Enter);
    from_folder(&mut rt);
    assert!(
        rt.resolve_file_dialog(Some(std::path::PathBuf::from("/fixture/planting")))
            .is_err(),
        "no picker opened"
    );
    // A form whose reads answered, in a window that then only looks: its
    // Hire passes nothing.
    let (mut rt, calls_b) = window(made_and_hired());
    start(&mut rt);
    type_text(&mut rt, "Beehives");
    key(&mut rt, Key::Enter);
    type_text(&mut rt, "web");
    key(&mut rt, Key::Enter);
    until(&mut rt, "beehives-web's form", |s| {
        form(s).is_some_and(|form| form.ready())
    });
    type_text(&mut rt, "Keeps the site up.");
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    press_hire(&mut rt);
    assert!(writes(&calls).is_empty() && writes(&calls_b).is_empty());
}

/// The step's content as drawn: how opaque it is, and how far it stands
/// from where layout puts it.
fn step_drawn(rt: &Runtime<App>) -> (f32, f32) {
    let changes = step_changes(&rt.state);
    let element = rt
        .elements()
        .into_iter()
        .find(|element| {
            element.key.as_deref() == Some(&format!("new-alfonso-step-{changes}"))
                && !element.exiting
        })
        .expect("the step is drawn");
    (element.opacity, element.rect[0] - element.target[0])
}

fn step_changes(s: &App) -> u64 {
    list(s)
        .and_then(|list| list.flow.as_deref())
        .or_else(|| form(s).and_then(|form| form.steps()))
        .map(|flow| flow.rules.changes())
        .expect("the steps")
}

#[test]
fn each_step_slides_in_and_lands_at_once_under_reduced_motion() {
    let (mut rt, _) = window(made_and_hired());
    rt.update(|s, _| crate::panes::commands::open(s, FIRST));
    settle(&mut rt, 3);
    type_text(&mut rt, "New Fonso");
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    rt.frame(1. / 60.);
    let (opacity, offset) = step_drawn(&rt);
    assert!(
        opacity < 1. && offset > 0.,
        "the step comes in from the right, fading in: {opacity} {offset}"
    );
    settle(&mut rt, 30);
    assert_eq!(step_drawn(&rt), (1., 0.), "and lands");
    // Going back comes in from the left.
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rt.frame(1. / 60.);
    // The command list it went back to comes in from the left.
    let back = rt
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some("new-alfonso-step-list") && !element.exiting)
        .expect("the command list is drawn");
    assert!(back.rect[0] < back.target[0], "{:?}", back.rect);

    let (mut rt, _) = window(made_and_hired());
    rt.set_system_reduced_motion(true);
    rt.update(|s, _| crate::panes::commands::open(s, FIRST));
    settle(&mut rt, 3);
    type_text(&mut rt, "New Fonso");
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    rt.frame(1. / 60.);
    assert_eq!(step_drawn(&rt), (1., 0.), "with less motion, at once");
}
