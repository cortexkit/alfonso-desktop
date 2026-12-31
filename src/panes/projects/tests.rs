use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use alfonso_core::{
    gate::Gate,
    wire::{Op, projects::Failure},
};
use cortexkit_agent_identity::{AgentFleetIdentityReply, Presence};
use rune::Runtime;
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::*;
use crate::screen_tests::{click, is_new_id, rect_of, settle, top_of, window_of};

mod cards;
mod changes;
mod clone_pause;
mod computers;
mod folder_jobs;
mod folder_windows;
mod folders;
mod heads;
mod keys;
mod kind_review;
mod list_again;
mod new_menu;
mod no_folder;
mod pack;
mod pack_default;
mod pack_pins;
mod paired;
mod placement;
mod removal;

const SAMPLE: &str = include_str!("../../../fixtures/projects-place-v1/list.json");
const WRITES: &str = include_str!("../../../fixtures/projects-place-v1/project-writes.json");

fn pin(text: &str, name: &str) -> Value {
    let rows: Vec<Value> = serde_json::from_str(text).unwrap();
    rows.into_iter().find(|row| row["case"] == name).unwrap()["reply"].clone()
}

fn bytes(reply: &Value) -> Result<Vec<u8>, CallError> {
    if reply.get("result").is_some() {
        Ok(serde_json::to_vec(reply).unwrap())
    } else {
        Err(CallError::Module(
            serde_json::from_value(reply.clone()).unwrap(),
        ))
    }
}

type Recorded = Vec<(Op, Vec<u8>)>;

#[derive(Clone, Default)]
struct Calls(Arc<Mutex<Recorded>>);

impl Calls {
    fn ops(&self) -> Vec<Op> {
        self.0.lock().unwrap().iter().map(|(op, _)| *op).collect()
    }

    fn install(
        &self,
        s: &mut App,
        mut reply: impl FnMut(Op, Value) -> Option<Value> + Send + 'static,
    ) {
        self.install_answers(s, move |op, params| {
            reply(op, params).map(|answer| bytes(&answer))
        });
    }

    /// As `install`, for replies that aren't a recorded value, such as a
    /// route that died before the reply came back.
    fn install_answers(
        &self,
        s: &mut App,
        reply: impl FnMut(Op, Value) -> Option<Result<Vec<u8>, CallError>> + Send + 'static,
    ) {
        let held = self.clone();
        let reply = Mutex::new((reply, crate::screen_tests::new_ids::NewIds::default()));
        s.data.projects.calls = Some(Arc::new(move |request| {
            let body = request.body();
            let op = request.op();
            let value: Value = serde_json::from_slice(&body).unwrap();
            held.0.lock().unwrap().push((op, body));
            let (reply, new_ids) = &mut *reply.lock().unwrap();
            if let Some(answer) = reply(op, value["params"].clone()) {
                return answer.map(|answer| new_ids.answer(&value["params"], &answer));
            }
            match op {
                Op::ProjectsEnumerate => bytes(&pin(SAMPLE, "list")),
                Op::ProjectContext => bytes(&pin(SAMPLE, "domain")),
                Op::ProjectGetPack => bytes(&pin(SAMPLE, "memory-pack")),
                Op::ProjectCatalogDefaults => bytes(&json!({"result":{"defaults":[]}})),
                // Entorhinal before 0.1.123 doesn't offer the kinds of
                // project; the Kind menu falls back to the catalog defaults.
                Op::ProjectKinds => bytes(&json!({"code":"unknown_op","message":"unknown op"})),
                _ => panic!("a Projects write was not expected: {value}"),
            }
        }));
    }

    fn writes(&self) -> Vec<(Op, Value)> {
        self.0
            .lock()
            .unwrap()
            .iter()
            .filter(|(op, _)| {
                matches!(
                    op,
                    Op::ProjectRegister
                        | Op::ProjectRemove
                        | Op::WorkspaceRemove
                        | Op::ProjectAssignWorkspace
                        | Op::ProjectApproveRoot
                        | Op::ProjectRebindRoot
                        | Op::ProjectRelocateRoot
                        | Op::ProjectSetWorkspaceRoot
                        | Op::ProjectSetDomain
                )
            })
            .map(|(op, bytes)| (*op, serde_json::from_slice(bytes).unwrap()))
            .collect()
    }
}

fn setup(
    s: &mut App,
    calls: &Calls,
    reply: impl FnMut(Op, Value) -> Option<Value> + Send + 'static,
) {
    let now = crate::gate::now(s);
    *s.windows.first_mut().gate = Gate::settled(now);
    let held: AgentFleetIdentityReply =
        alfonso_core::wire::decode(&bytes(&pin(SAMPLE, "fleet")).unwrap()).unwrap();
    let Presence::Present(agents) = held.agents else {
        panic!("the pinned fleet is complete")
    };
    s.data.fleet.replace(agents);
    calls.install(s, reply);
}

fn until(rt: &mut Runtime<App>, ready: impl Fn(&Runtime<App>) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        rt.frame(1. / 60.);
        if ready(rt) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "the Projects window didn't reach the expected state"
        );
    }
}

fn window(
    size: (f32, f32),
    calls: &Calls,
    reply: impl FnMut(Op, Value) -> Option<Value> + Send + 'static,
) -> Runtime<App> {
    let mut rt = window_of(size);
    rt.update(|s, _| {
        setup(s, calls, reply);
        s.show_view_keyed(rules::TITLE);
    });
    until(&mut rt, |rt| {
        rect_of(rt, "projects-project:pj-atlas").is_some()
    });
    rt
}

fn press(rt: &mut Runtime<App>, id: &str) {
    let rect = rect_of(rt, id).unwrap_or_else(|| panic!("no control {id}"));
    click(rt, rect);
}

fn key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

#[test]
fn projects_place_lists_the_sample_and_searches_without_reads() {
    let calls = Calls::default();
    let mut rt = window((1400., 1000.), &calls, |_, _| None);
    assert!(top_of(&rt, "Studio").is_some());
    assert!(top_of(&rt, "Field Notes").is_some());
    press(&mut rt, "projects-project:pj-atlas");
    until(&mut rt, |rt| {
        top_of(rt, "Neri").is_some() && top_of(rt, "@example/atlas-domain").is_some()
    });
    assert!(top_of(&rt, "Mira").unwrap() < top_of(&rt, "Neri").unwrap());
    let before = calls.ops();
    key(&mut rt, Key::Text("/".into()));
    for ch in ["S", "T", "U", "D", "I", "O"] {
        key(&mut rt, Key::Text(ch.into()));
    }
    until(&mut rt, |rt| {
        top_of(rt, "No project matches “STUDIO”.").is_some()
    });
    for _ in 0..6 {
        key(&mut rt, Key::Backspace);
    }
    assert!(rect_of(&rt, "projects-project:pj-atlas").is_some());
    assert!(rect_of(&rt, "projects-project:pj-notes").is_some());
    for ch in ["N", "o", "t", "e", "s"] {
        key(&mut rt, Key::Text(ch.into()));
    }
    assert!(rect_of(&rt, "projects-project:pj-atlas").is_none());
    assert!(rect_of(&rt, "projects-project:pj-notes").is_some());
    assert_eq!(calls.ops(), before, "typing must not re-read projects");
}

#[test]
fn projects_cancelled_approval_sends_one_gated_write_and_never_refreshes() {
    let calls = Calls::default();
    let mut rt = window((1400., 1000.), &calls, |op, _| {
        (op == Op::ProjectApproveRoot).then(|| pin(WRITES, "register-cancel"))
    });
    crate::gate::take_authorized();
    press(&mut rt, "projects-project:pj-notes");
    let before = calls
        .ops()
        .iter()
        .filter(|op| **op == Op::ProjectsEnumerate)
        .count();
    press(&mut rt, "projects-button-approve:/fixture/notes");
    settle(&mut rt, 4);
    let words = Failure::Refusal("operator_declined".into()).words();
    assert_eq!(
        calls
            .ops()
            .iter()
            .filter(|op| **op == Op::ProjectsEnumerate)
            .count(),
        before,
        "a cancelled prompt must not be handled as a success"
    );
    until(&mut rt, |rt| top_of(rt, words).is_some());
    let writes = calls.writes();
    assert_eq!(
        writes,
        [(
            Op::ProjectApproveRoot,
            json!({"method":"approve_root","params":{"root":"/fixture/notes"}})
        )]
    );
    let passed = crate::gate::take_authorized();
    assert_eq!(passed.len(), 1);
    assert_eq!(passed[0].target, "/fixture/notes");
    assert!(rect_of(&rt, "projects-button-approve:/fixture/notes").is_some());
}

#[test]
fn projects_folder_refusal_refreshes_operator_prompt_for_the_next_press() {
    use crate::source::settings_reads::{Request as SettingsRequest, take_operator_prompt};

    let decode = |bytes| {
        let mut description: Value = serde_json::from_str(bytes).unwrap();
        serde_json::from_value::<Option<alfonso_core::wire::settings::lifecycle::OperatorPrompt>>(
            description["operator_prompt"].take(),
        )
        .unwrap()
    };
    let setup = decode(include_str!(
        "../../../fixtures/server-describe-operator-prompt-v1/setup-required.json"
    ));
    let ready = decode(include_str!(
        "../../../fixtures/server-describe-operator-prompt-v1/ready.json"
    ));
    let first = "This computer can’t ask you to verify it’s you, so nothing was changed.";
    let longer = format!(
        "{first} {}",
        setup.as_ref().unwrap().message.replace('`', "")
    );
    let folder = std::env::temp_dir();
    let calls = Calls::default();
    let mut rt = window((1400., 1000.), &calls, |op, _| {
        (op == Op::ProjectRegister).then(|| {
            json!({
                "code": "operator_presence_unavailable", "message": "could not ask",
            })
        })
    });
    rt.update(|s, _| {
        s.settings_reads.calls = Some(Vec::new());
        *s.data.link = alfonso_core::wire::Link::Connected {
            modules: 1,
            ready: 1,
        };
        take_operator_prompt(&mut s.data, setup);
    });
    press(&mut rt, "projects-workspace:wk-studio");
    press(&mut rt, "projects-button-project-add");
    press(&mut rt, "projects-button-choose");
    rt.resolve_file_dialog(Some(folder)).unwrap();
    until(&mut rt, |rt| {
        rt.state
            .panes
            .projects
            .form
            .as_ref()
            .is_some_and(|form| form.project_folder.is_some())
            && rect_of(rt, "projects-button-add").is_some()
    });
    press(&mut rt, "projects-button-add");
    let refreshes = |rt: &Runtime<App>| {
        rt.state
            .settings_reads
            .calls
            .as_ref()
            .unwrap()
            .iter()
            .filter(|request| **request == SettingsRequest::RefreshOperatorPrompt)
            .count()
    };
    until(&mut rt, |rt| {
        top_of(rt, &longer).is_some() && refreshes(rt) == 1
    });
    let command = "ck setup operator-prompt";
    let start = longer.find(command).unwrap();
    let line = rt
        .elements()
        .into_iter()
        .find(|element| element.text.as_deref() == Some(&longer))
        .unwrap();
    rt.update(|_, tx| tx.select_text(line.path, start..start + command.len()));
    until(&mut rt, |rt| rt.selected_text().as_deref() == Some(command));
    rt.update(|s, tx| {
        tx.clear_text_selection();
        take_operator_prompt(&mut s.data, ready);
        // The next press is a new attempt after setup, not a double click.
        s.gate_clock += 1.;
    });
    rt.frame(1.);
    assert!(rt.selected_text().is_none());
    press(&mut rt, "projects-button-add");
    until(&mut rt, |rt| {
        top_of(rt, first).is_some() && refreshes(rt) == 2
    });
    assert!(top_of(&rt, &longer).is_none());
    assert_eq!(calls.writes().len(), 2);
}

#[test]
fn projects_with_nothing_picked_says_to_pick_one() {
    let calls = Calls::default();
    let mut rt = window((1400., 1000.), &calls, |_, _| None);
    assert!(
        top_of(&rt, rules::PICK_ONE).is_some(),
        "the side beside the list was empty while nothing was picked"
    );
    press(&mut rt, "projects-project:pj-atlas");
    assert!(top_of(&rt, rules::PICK_ONE).is_none());
}

/// A window that a script drives can have a link. It must then read the list,
/// or the place would say "Reading" forever.
#[test]
fn projects_in_a_look_only_window_with_a_link_reads_the_list() {
    let calls = Calls::default();
    let mut rt = window_of((1400., 1000.));
    rt.update(|s, _| {
        setup(s, &calls, |_, _| None);
        s.windows.first_mut().gate.look_only();
        s.show_view_keyed(rules::TITLE);
    });
    until(&mut rt, |rt| {
        rect_of(rt, "projects-project:pj-atlas").is_some()
    });
    assert!(calls.ops().contains(&Op::ProjectsEnumerate));
    assert!(calls.writes().is_empty());
}

#[test]
fn projects_look_only_cannot_send_the_approval() {
    let calls = Calls::default();
    let mut rt = window((1400., 1000.), &calls, |op, _| {
        (op == Op::ProjectApproveRoot).then(|| pin(WRITES, "register-cancel"))
    });
    press(&mut rt, "projects-project:pj-notes");
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    crate::gate::take_authorized();
    let before = calls.ops();
    press(&mut rt, "projects-button-approve:/fixture/notes");
    settle(&mut rt, 3);
    assert_eq!(
        calls.ops(),
        before,
        "look-only window sent an unadmitted write"
    );
    assert!(crate::gate::take_authorized().is_empty());
}

#[test]
fn projects_narrow_pick_replaces_the_list_and_escape_restores_it() {
    let calls = Calls::default();
    let mut rt = window((900., 700.), &calls, |_, _| None);
    assert!(rect_of(&rt, DETAIL).is_none());
    press(&mut rt, "projects-project:pj-atlas");
    assert!(rect_of(&rt, DETAIL).is_some());
    assert!(rect_of(&rt, SEARCH).is_none());
    key(&mut rt, Key::Escape);
    assert!(rect_of(&rt, SEARCH).is_some());
    assert!(rect_of(&rt, DETAIL).is_none());
}

#[test]
fn projects_registry_is_read_once_and_never_while_hidden() {
    let calls = Calls::default();
    let mut rt = window_of((1400., 1000.));
    rt.update(|s, _| setup(s, &calls, |_, _| None));
    settle(&mut rt, 10);
    assert_eq!(calls.ops(), [], "no list is wanted by another place");
    rt.update(|s, _| s.show_view_keyed(rules::TITLE));
    until(&mut rt, |rt| {
        rect_of(rt, "projects-project:pj-atlas").is_some()
    });
    // The place is open, but no project page has been opened and the
    // window hasn't been reactivated: this visit needs only its first read.
    settle(&mut rt, 15);
    assert_eq!(
        calls.ops(),
        [Op::ProjectsEnumerate],
        "a quiet place must not read its list again"
    );
    rt.update(|s, _| s.show_view_keyed("Computers"));
    settle(&mut rt, 10);
    assert_eq!(calls.ops(), [Op::ProjectsEnumerate]);
}

#[test]
fn projects_register_sends_the_typed_name_and_chosen_folder() {
    let calls = Calls::default();
    let mut rt = window((1400., 1000.), &calls, |op, p| {
        (op == Op::ProjectRegister).then(|| json!({"result":{"projectId": p["projectId"], "name":p["name"], "roots":p["roots"],"generation":14,"noop":false}}))
    });
    press(&mut rt, "projects-workspace:wk-studio");
    press(&mut rt, "projects-button-project-add");
    press(&mut rt, "projects-button-choose");
    rt.resolve_file_dialog(Some(std::path::PathBuf::from("/fixture/file")))
        .unwrap();
    until(&mut rt, |rt| {
        rt.state
            .panes
            .projects
            .form
            .as_ref()
            .is_some_and(|form| form.project_name.text == "file")
    });
    rt.update(|_, tx| tx.focus(forms::PROJECT_NAME, false));
    for ch in [" ", "O", "n", "e"] {
        key(&mut rt, Key::Text(ch.into()));
    }
    press(&mut rt, "projects-button-add");
    until(&mut rt, |_| {
        calls
            .ops()
            .iter()
            .filter(|op| **op == Op::ProjectsEnumerate)
            .count()
            == 3
    });
    let writes = calls.writes();
    assert_eq!(writes.len(), 1);
    let params = &writes[0].1["params"];
    assert_eq!(params["name"], "file One");
    assert_eq!(params["roots"], json!(["/fixture/file"]));
    assert_eq!(params["workspaceId"], "wk-studio");
    assert!(params["requestKey"].as_str().is_some());
    assert_eq!(
        calls
            .ops()
            .iter()
            .filter(|op| **op == Op::ProjectsEnumerate)
            .count(),
        3
    );
}

fn type_name(rt: &mut Runtime<App>, field: &str, name: &str) {
    rt.update(|_, tx| tx.focus(field, false));
    for ch in name.chars() {
        key(rt, Key::Text(ch.to_string()));
    }
}

fn choose(rt: &mut Runtime<App>, button: &str, path: &str, workspace: bool) {
    press(rt, button);
    rt.resolve_file_dialog(Some(std::path::PathBuf::from(path)))
        .unwrap();
    until(rt, |rt| {
        rt.state.panes.projects.form.as_ref().is_some_and(|form| {
            (if workspace {
                &form.workspace_folder
            } else {
                &form.project_folder
            })
            .as_deref()
                == Some(path)
        })
    });
}

/// The form opens with the keyboard in the name, so a name can be there
/// before a folder is. A folder names the project only while the person hasn't,
/// and another folder picked instead takes the first one's name with it.
#[test]
fn projects_a_typed_name_outlives_the_folder_and_a_suggested_one_follows_it() {
    let calls = Calls::default();
    let mut rt = window((1400., 1000.), &calls, |_, _| None);
    press(&mut rt, "projects-workspace:wk-studio");
    press(&mut rt, "projects-button-project-add");
    let name = |rt: &Runtime<App>| {
        let form = rt.state.panes.projects.form.as_ref().unwrap();
        form.project_name.text.clone()
    };
    choose(&mut rt, "projects-button-choose", "/fixture/alpha", false);
    assert_eq!(name(&rt), "alpha");
    choose(&mut rt, "projects-button-choose", "/fixture/beta", false);
    assert_eq!(name(&rt), "beta", "the name is still the first folder's");
    type_name(&mut rt, forms::PROJECT_NAME, " site");
    choose(&mut rt, "projects-button-choose", "/fixture/alpha", false);
    assert_eq!(name(&rt), "beta site");

    key(&mut rt, Key::Escape);
    until(&mut rt, |rt| rt.state.panes.projects.form.is_none());
    press(&mut rt, "projects-button-project-add");
    type_name(&mut rt, forms::PROJECT_NAME, "Bakery site");
    choose(&mut rt, "projects-button-choose", "/fixture/site-v2", false);
    assert_eq!(name(&rt), "Bakery site", "the typed name was replaced");
}

fn added(p: &Value) -> Value {
    json!({"result":{"projectId":p["projectId"],"name":p["name"],"roots":p["roots"],"generation":20,"noop":false}})
}

fn assigned(p: &Value) -> Value {
    json!({"result":{"projectId":p["projectId"],"workspaceId":p["workspaceId"],"generation":21,"noop":false}})
}

fn set_folder(p: &Value) -> Value {
    json!({"result":{"workspaceId":p["workspaceId"],"root":p["root"],"generation":22,"noop":false}})
}

fn workspace_form(rt: &mut Runtime<App>, folder: bool) {
    press(rt, "projects-button-workspace-add");
    type_name(rt, forms::WORKSPACE_NAME, "Garden");
    if folder {
        choose(
            rt,
            "projects-button-choose-workspace",
            "/fixture/garden",
            true,
        );
    }
    choose(rt, "projects-button-choose", "/fixture/planner", false);
}

/// A Fonso that was hired under a head which has retired since doesn't report to
/// the next one, so it stands beside that head and not under it.
#[test]
fn only_a_fonso_that_reports_to_the_head_stands_under_it() {
    let mut rt = window_of((1400., 1000.));
    rt.update(|s, _| scenes::scene(s, "project"));
    settle(&mut rt, 3);
    let project = |s: &App| {
        let list = s.data.projects.registry.as_ref().unwrap();
        let mut projects = list.projects.as_ref().unwrap().iter();
        let tree = projects.find_map(|project| {
            let tree = rules::tree(&s.data.fleet, project)?;
            (tree.head.is_some() && tree.hired.len() == 2).then(|| {
                let hired = tree.hired.iter().map(|one| one.agent_id.clone());
                (project.id().unwrap().to_owned(), hired.collect::<Vec<_>>())
            })
        });
        tree.expect("a project with a head and two hires")
    };
    let (project, hired) = project(&rt.state);
    let at = |rt: &Runtime<App>, id: &str| {
        let key = Action::Agent(id.to_owned()).id();
        let mut elements = rt.elements().into_iter();
        let row = elements
            .find(|one| one.key.as_deref() == Some(&key))
            .unwrap();
        let mut elements = rt.elements().into_iter();
        let words = elements.find(|one| one.path.starts_with(&row.path) && one.text.is_some());
        let words = words.expect("its name");
        [words.rect[0], words.rect[1]]
    };
    rt.update(move |s, _| {
        s.windows.first_mut().panes.projects.cursor = Some(Pick::Project(project));
    });
    settle(&mut rt, 3);
    let [first, second] = [at(&rt, &hired[0]), at(&rt, &hired[1])];
    assert_eq!(first[0], second[0], "both report to the head");
    assert!(first[1] < second[1], "by their names");

    let left = hired[0].clone();
    rt.update(move |s, _| {
        let mut agents = s.model.agents.iter_mut();
        let agent = agents.find(|agent| agent.id == left).unwrap();
        agent.project_supervisor = None;
    });
    settle(&mut rt, 3);
    let [first, second] = [at(&rt, &hired[0]), at(&rt, &hired[1])];
    assert!(first[0] < second[0], "it stands beside the head");
    assert!(first[1] > second[1], "after those under the head");
}

#[test]
fn projects_workspace_press_uses_fresh_ids_and_freezes_the_call_order() {
    for folder in [true, false] {
        let calls = Calls::default();
        let mut reads = 0;
        let mut rt = window((1400., 1000.), &calls, move |op, p| match op {
            Op::ProjectsEnumerate => {
                reads += 1;
                let mut record = pin(SAMPLE, "list");
                if reads >= 2 {
                    record["result"]["workspaces"]
                        .as_array_mut()
                        .unwrap()
                        .push(json!({"workspaceId":"wk-garden","name":"Old garden","root":null}));
                    record["result"]["projects"].as_array_mut().unwrap().push(json!({"projectId":"pj-planner","name":"Older planner","workspaceId":"wk-garden","roots":[]}));
                }
                Some(record)
            }
            Op::ProjectRegister => Some(added(&p)),
            Op::ProjectAssignWorkspace => Some(assigned(&p)),
            Op::ProjectSetWorkspaceRoot => Some(set_folder(&p)),
            _ => None,
        });
        workspace_form(&mut rt, folder);
        let before = calls.ops().len();
        crate::gate::take_authorized();
        press(&mut rt, "projects-button-add");
        until(&mut rt, |_| {
            calls
                .ops()
                .iter()
                .filter(|op| **op == Op::ProjectsEnumerate)
                .count()
                == 3
        });
        let mut expected = vec![Op::ProjectRegister, Op::ProjectAssignWorkspace];
        if folder {
            expected.push(Op::ProjectSetWorkspaceRoot);
        }
        expected.push(Op::ProjectsEnumerate);
        assert_eq!(calls.ops()[before..], expected);
        let writes = calls.writes();
        let params = &writes[0].1["params"];
        assert!(
            is_new_id(&params["projectId"], "pj-planner"),
            "the new id must not identify a listed project: {params}"
        );
        assert!(params["workspaceId"].is_null());
        let workspace = &writes[1].1["params"]["workspaceId"];
        assert!(is_new_id(workspace, "wk-garden"));
        assert_eq!(writes[1].1["params"]["workspaceName"], "Garden");
        assert_eq!(writes[1].1["params"]["projectId"], params["projectId"]);
        if folder {
            assert_eq!(writes[2].1["params"]["root"], "/fixture/garden");
            assert_eq!(writes[2].1["params"]["workspaceId"], *workspace);
        }
        let passed = crate::gate::take_authorized();
        assert_eq!(passed.len(), 1);
        assert_eq!(passed[0].kind, "workspace.add");
        let recorded = calls.0.lock().unwrap();
        let sent = recorded[before..before + writes.len()]
            .iter()
            .map(|(_, bytes)| std::str::from_utf8(bytes).unwrap())
            .collect::<Vec<_>>()
            .join("\n");
        assert_eq!(
            passed[0].choice, sent,
            "each sent request must reproduce the authorized bytes"
        );
    }
}

#[test]
fn projects_workspace_assignment_failure_retries_only_the_frozen_remaining_steps() {
    let calls = Calls::default();
    let mut tries = 0;
    let mut rt = window((1400., 1000.), &calls, move |op, p| match op {
        Op::ProjectRegister => Some(added(&p)),
        Op::ProjectAssignWorkspace => {
            tries += 1;
            Some(if tries == 1 {
                pin(WRITES, "assign-name-taken")
            } else {
                assigned(&p)
            })
        }
        Op::ProjectSetWorkspaceRoot => Some(set_folder(&p)),
        _ => None,
    });
    workspace_form(&mut rt, true);
    press(&mut rt, "projects-button-add");
    until(&mut rt, |rt| {
        top_of(
            rt,
            "planner was added, but workspace Garden wasn’t created.",
        )
        .is_some()
    });
    assert_eq!(
        calls.writes().iter().map(|(op, _)| *op).collect::<Vec<_>>(),
        [Op::ProjectRegister, Op::ProjectAssignWorkspace]
    );
    let form = rt.state.panes.projects.form.as_ref().unwrap().number;
    press(&mut rt, &Action::Retry(Target::Form(form)).id());
    until(&mut rt, |rt| rt.state.panes.projects.form.is_none());
    let writes = calls.writes();
    assert_eq!(
        writes.iter().map(|(op, _)| *op).collect::<Vec<_>>(),
        [
            Op::ProjectRegister,
            Op::ProjectAssignWorkspace,
            Op::ProjectAssignWorkspace,
            Op::ProjectSetWorkspaceRoot
        ]
    );
    assert_eq!(
        writes[1], writes[2],
        "retry changes neither the ids nor the request key"
    );
}

#[test]
fn projects_workspace_cancelled_register_keeps_the_form_and_sends_no_later_step() {
    let calls = Calls::default();
    let mut rt = window((1400., 1000.), &calls, |op, _| {
        (op == Op::ProjectRegister).then(|| pin(WRITES, "register-cancel"))
    });
    workspace_form(&mut rt, true);
    press(&mut rt, "projects-button-add");
    until(&mut rt, |rt| {
        top_of(
            rt,
            "Verifying it\u{2019}s you didn\u{2019}t complete, so nothing was changed.",
        )
        .is_some()
    });
    assert_eq!(calls.writes().len(), 1);
    let form = rt.state.panes.projects.form.as_ref().unwrap();
    assert_eq!(form.workspace_name.text, "Garden");
    assert_eq!(form.project_name.text, "planner");
}

#[test]
fn projects_place_is_after_computers_and_available_in_the_command_list() {
    let mut rt = window_of((1728., 1080.));
    let computers = rect_of(&rt, "place-Computers").expect("Computers rail row");
    let projects = rect_of(&rt, "place-Projects & Workspaces").expect("Projects rail row");
    let usage = rect_of(&rt, "place-Usage").expect("Usage rail row");
    assert!(computers[1] < projects[1] && projects[1] < usage[1]);
    key(&mut rt, Key::Command('k'));
    settle(&mut rt, 3);
    key(&mut rt, Key::Text("Go to Projects & Workspaces".into()));
    settle(&mut rt, 3);
    let command = crate::screen_tests::labelled(&rt, "Go to Projects & Workspaces")
        .expect("Projects command");
    click(&mut rt, command);
    settle(&mut rt, 3);
    assert_eq!(rt.state.view_of(crate::state::FIRST).id, rules::TITLE);
}

#[test]
fn projects_domain_read_is_lazy_and_an_empty_list_keeps_the_current_choice() {
    let calls = Calls::default();
    let mut rt = window((1400., 1000.), &calls, |op, p| match op {
        Op::ProjectSetDomain => Some(
            json!({"result":{"project_id":p["project_id"],"domain":p["domain"],"generation":20,"noop":false}}),
        ),
        // A service version that cannot preview kind changes.
        Op::ProjectPackChangePreview => {
            Some(json!({"code":"invalid_params","detail":null,"message":"unknown field `domain`"}))
        }
        _ => None,
    });
    press(&mut rt, "projects-project:pj-atlas");
    until(&mut rt, |rt| {
        rect_of(rt, "projects-button-domain").is_some()
    });
    assert!(!calls.ops().contains(&Op::ProjectCatalogDefaults));
    press(&mut rt, "projects-button-domain");
    until(&mut rt, |rt| top_of(rt, rules::NO_KIND).is_some());
    assert!(top_of(&rt, "@example/atlas-domain").is_some());
    key(&mut rt, Key::Escape);
    press(&mut rt, "projects-button-domain");
    assert_eq!(
        calls
            .ops()
            .iter()
            .filter(|op| **op == Op::ProjectCatalogDefaults)
            .count(),
        1
    );
    let no_kind = crate::screen_tests::labelled(&rt, rules::NO_KIND)
        .or_else(|| {
            rt.elements()
                .into_iter()
                .find(|e| e.label.as_deref() == Some(rules::NO_KIND))
                .map(|e| e.rect)
        })
        .expect("the Kind menu's last choice");
    click(&mut rt, no_kind);
    // The choice is reviewed before it is written.
    until(&mut rt, |rt| {
        rect_of(rt, &Action::KindConfirm(0).id()).is_some()
    });
    assert!(calls.writes().is_empty());
    press(&mut rt, &Action::KindConfirm(0).id());
    assert_eq!(calls.writes().len(), 1);
    assert!(calls.writes()[0].1["params"]["domain"].is_null());
    assert_eq!(calls.writes()[0].1["params"]["project_id"], "pj-atlas");
}

#[test]
fn projects_workspace_fresh_list_failure_disables_submit_and_offers_read_again() {
    let calls = Calls::default();
    let mut reads = 0;
    let mut rt = window((1400., 1000.), &calls, move |op, _| {
        if op != Op::ProjectsEnumerate {
            return None;
        }
        reads += 1;
        (reads == 2).then(|| json!({"code":"unavailable","message":"not available","detail":null}))
    });
    workspace_form(&mut rt, false);
    let book = &rt.state.panes.projects;
    assert!(!book.form.as_ref().unwrap().ready(&rt.state));
    assert!(top_of(&rt, "The list of projects can’t be read right now.").is_some());
    press(&mut rt, "projects-button-add");
    assert!(calls.writes().is_empty());
    press(&mut rt, "projects-button-read-again");
    until(&mut rt, |rt| {
        rt.state
            .panes
            .projects
            .form
            .as_ref()
            .unwrap()
            .ready(&rt.state)
    });
    assert!(calls.writes().is_empty());
    assert_eq!(
        calls
            .ops()
            .iter()
            .filter(|op| **op == Op::ProjectsEnumerate)
            .count(),
        3
    );
}

#[test]
fn projects_optional_folder_refusal_opens_the_created_workspace() {
    let calls = Calls::default();
    let mut created = false;
    let mut rt = window((1400., 1000.), &calls, move |op, p| match op {
        Op::ProjectRegister => Some(added(&p)),
        Op::ProjectAssignWorkspace => {
            created = true;
            Some(assigned(&p))
        }
        Op::ProjectSetWorkspaceRoot => Some(pin(WRITES, "register-cancel")),
        Op::ProjectsEnumerate if created => {
            let mut list = pin(SAMPLE, "list");
            list["result"]["workspaces"]
                .as_array_mut()
                .unwrap()
                .push(json!({"workspaceId":"wk-garden","name":"Garden","root":null}));
            list["result"]["projects"].as_array_mut().unwrap().push(json!({"projectId":"pj-planner","name":"planner","workspaceId":"wk-garden","roots":["/fixture/planner"]}));
            Some(list)
        }
        _ => None,
    });
    workspace_form(&mut rt, true);
    press(&mut rt, "projects-button-add");
    until(&mut rt, |rt| {
        top_of(rt, "Workspace Garden was added without its folder.").is_some()
    });
    assert!(rt.state.panes.projects.form.is_none());
    assert!(rect_of(&rt, "projects-button-folder").is_some());
    assert_eq!(calls.writes().len(), 3);
}

#[test]
fn a_long_purpose_takes_only_the_space_after_the_alfonsos_name() {
    let purpose =
        "Look after the order slips, keep their wording the same and check each cake. ".repeat(12);
    for size in [(980., 640.), (1280., 800.), (1728., 1080.)] {
        let mut rt = window_of(size);
        rt.update(|s, _| scenes::scene(s, "project"));
        settle(&mut rt, 4);
        let rect = |rt: &Runtime<App>, text: &str| {
            rt.elements()
                .into_iter()
                .find(|e| {
                    !e.exiting
                        && e.path.contains("projects-alfonsos")
                        && e.text.as_deref() == Some(text)
                })
                .unwrap_or_else(|| panic!("missing project text at {size:?}: {text}"))
                .rect
        };
        let before = rect(&rt, "Maja");
        rt.update(|s, _| {
            let id = s
                .data
                .fleet
                .agents
                .values()
                .find(|agent| agent.display_name == "Maja")
                .unwrap()
                .agent_id
                .clone();
            s.data.details.by_agent.entry(id).or_default().purpose = Some(purpose.clone());
        });
        settle(&mut rt, 4);
        let name = rect(&rt, "Maja");
        let description = rect(&rt, &purpose);
        let bounds = rect_of(&rt, "projects-alfonsos").unwrap();
        assert!(
            name[2] > 0. && name[2] >= before[2] - 0.5,
            "{size:?}: name {name:?}, before {before:?}, description {description:?}"
        );
        assert!(description[2] > name[2] && description[0] >= name[0] + name[2]);
        assert!(description[0] + description[2] <= bounds[0] + bounds[2] + 1.);
    }
}

#[test]
fn projects_archived_head_is_listed_without_a_live_status() {
    let mut rt = window_of((1400., 1000.));
    rt.update(|s, _| scenes::scene(s, "project"));
    settle(&mut rt, 3);
    assert!(top_of(&rt, "Head · Archived").is_none());
    rt.update(|s, _| {
        let id = s
            .data
            .fleet
            .agents
            .values()
            .find(|row| row.display_name == "Mae")
            .unwrap()
            .agent_id
            .clone();
        s.data.places.by_agent.insert(
            id.clone(),
            crate::chat::scenes::archived::place(&id, "mae-file", None),
        );
    });
    let until = Instant::now() + Duration::from_secs(5);
    while top_of(&rt, "Head · Archived").is_none() {
        assert!(
            Instant::now() < until,
            "the archived status did not reach the project row"
        );
        rt.frame(0.);
    }
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.label.as_deref() == Some("Show Fonso Mae, head, archived"))
    );
}

#[test]
fn projects_detail_parts_and_workspace_rows_follow_their_order() {
    let mut rt = window_of((1400., 1000.));
    let positions = |rt: &Runtime<App>, keys: &[&str]| {
        let y: Vec<_> = keys
            .iter()
            .map(|key| {
                rect_of(rt, key)
                    .unwrap_or_else(|| panic!("missing {key}"))
                    .get(1)
                    .copied()
                    .unwrap()
            })
            .collect();
        assert!(
            y.windows(2).all(|pair| pair[0] < pair[1]),
            "parts must be in order: {keys:?} at {y:?}"
        );
    };
    rt.update(|s, _| scenes::scene(s, "project"));
    settle(&mut rt, 3);
    positions(
        &rt,
        &[
            "projects-head",
            "projects-folder:0",
            "projects-folder:1",
            "projects-fact:domain",
            "projects-fact:pack",
            "projects-alfonsos",
        ],
    );
    // The cards read in rows, left to right: each card stands below the one
    // before it or beside it on the same row.
    let cards = [
        "projects-workspace:ck",
        "projects-project:subc",
        "projects-project:desktop",
        "projects-project:avatar",
        "projects-project:occi",
        "projects-project:mc",
        "projects-project:prefrontal",
    ]
    .map(|key| rect_of(&rt, key).unwrap_or_else(|| panic!("missing {key}")));
    assert!(
        cards
            .windows(2)
            .all(|pair| pair[0][1] < pair[1][1]
                || (pair[0][1] == pair[1][1] && pair[0][0] < pair[1][0])),
        "cards must be in reading order: {cards:?}"
    );
    rt.update(|s, _| scenes::scene(s, "workspace"));
    settle(&mut rt, 3);
    positions(
        &rt,
        &[
            "projects-head",
            "projects-fact:folder",
            // The Workspace heads section, under the folder, in place of the
            // single Workspace head row it replaced.
            "projects-heads",
            "projects-projects",
            "projects-row:0",
            "projects-row:1",
            "projects-row:2",
            "projects-row:3",
            "projects-row:4",
            "projects-row:5",
        ],
    );
    let rows = [
        "bakery-kitchen",
        "bakery-orders",
        "cake-photos",
        "order-emails",
        "phrasebook",
        "trail-club",
    ];
    for (index, name) in rows.into_iter().enumerate() {
        let node = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(&format!("projects-row:{index}")))
            .unwrap();
        assert_eq!(
            node.label.as_deref(),
            Some(format!("Show project {name}").as_str())
        );
        assert!(node.focusable);
    }
}

/// A real workspace holds dozens of projects. Its list runs on down the page
/// and scrolls with it, not inside a box of its own that showed twelve rows
/// above an empty page.
#[test]
fn a_workspace_with_many_projects_lists_them_down_the_page() {
    let mut rt = window_of((1400., 1000.));
    rt.update(|s, _| scenes::scene(s, "many"));
    settle(&mut rt, 3);
    let list = rect_of(&rt, "projects-workspace-projects").expect("the workspace's projects");
    // Six projects of the sample and thirty more, 36 points a row.
    assert!(
        list[3] >= 36. * 36.,
        "the project list was boxed at {} points",
        list[3]
    );
    let detail = rect_of(&rt, DETAIL).expect("the detail side");
    assert!(
        list[3] > detail[3],
        "the list must run past the detail's height and scroll with the page"
    );
}

/// The form opened in one window shows, and takes presses, only there: a
/// second window on the same list draws the list, and its Cancel leaves the
/// first window's form as it was.
#[test]
fn projects_form_belongs_to_the_window_it_was_opened_in() {
    let calls = Calls::default();
    let mut rt = window((1400., 1000.), &calls, |_, _| None);
    crate::windows::let_tests_open_windows();
    rt.key(KeyEvent {
        key: Key::Command('n'),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    });
    settle(&mut rt, 2);
    let b = rt.shared_window_keys()[0].to_owned();
    press(&mut rt, "projects-workspace:wk-studio");
    press(&mut rt, "projects-button-project-add");
    until(&mut rt, |rt| rect_of(rt, forms::PROJECT_NAME).is_some());
    let pane = rt
        .state
        .shown_panes(None::<&str>)
        .into_iter()
        .find(|(_, component)| *component == crate::views::Component::Projects)
        .expect("the Projects pane")
        .0;

    let drawn = rt
        .with_window(&b, |window| {
            settle(window, 3);
            window.elements()
        })
        .expect("the second window is open");
    assert!(
        drawn.iter().any(|element| !element.exiting
            && element.key.as_deref() == Some("projects-workspace:wk-studio")),
        "B draws the list"
    );
    assert!(
        !drawn
            .iter()
            .any(|element| !element.exiting && element.key.as_deref() == Some(forms::PROJECT_NAME)),
        "B draws A's form"
    );
    rt.with_window(&b, |window| {
        window.update(move |s, tx| actions::activate(s, Action::CancelForm, pane, tx));
    })
    .expect("the second window is open");
    assert!(
        rt.state.panes.projects.form.is_some(),
        "B's Cancel closed A's form"
    );
    settle(&mut rt, 2);
    assert!(
        rect_of(&rt, forms::PROJECT_NAME).is_some(),
        "A still shows its form"
    );
}

/// The list stays visible while any window shows it: the frames of a window
/// on another page, alternating with those of the window showing the list,
/// neither start a new visit nor drop the name the person is changing.
#[test]
fn projects_stay_visible_while_any_window_shows_them() {
    let calls = Calls::default();
    let mut rt = window((1400., 1000.), &calls, |_, _| None);
    crate::windows::let_tests_open_windows();
    rt.key(KeyEvent {
        key: Key::Command('n'),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    });
    settle(&mut rt, 2);
    let b = rt.shared_window_keys()[0].to_owned();
    rt.with_window(&b, |window| {
        window.update(|s, tx| s.open_view_keyed(crate::views::COMPUTERS_PLACE, tx));
        settle(window, 2);
    })
    .expect("the second window is open");
    rt.update(|s, _| {
        let pane = s
            .shown_panes(None::<&str>)
            .into_iter()
            .find(|(_, component)| *component == crate::views::Component::Projects)
            .expect("the Projects pane")
            .0;
        s.panes.projects.renaming = Some(Renaming {
            window: s.windows.first_id(),
            pane,
            project: "pj-atlas".into(),
            name: TextEdit::new("Atlas"),
        });
    });
    let visit = rt.state.panes.projects.visit;
    for _ in 0..3 {
        rt.frame(1. / 60.);
        rt.with_window(&b, |window| window.frame(1. / 60.))
            .expect("the second window is open");
    }
    assert_eq!(
        rt.state.panes.projects.visit, visit,
        "B's frames started a new visit"
    );
    assert!(
        rt.state.panes.projects.renaming.is_some(),
        "B's frames dropped the name the person is changing"
    );
}

/// A folder holding a Git repository starts the new project as Software
/// engineering, and one press both adds the project and sets its kind. When
/// the kind's own write is refused, the project stays added and the form
/// says where to set the kind instead.
#[test]
fn projects_new_project_in_a_git_folder_is_added_with_its_kind_in_one_press() {
    let folder = std::env::temp_dir().join(format!("alfonso-kind-{}", std::process::id()));
    std::fs::create_dir_all(folder.join(".git")).unwrap();
    let name = folder.file_name().unwrap().to_str().unwrap().to_owned();
    let calls = Calls::default();
    let mut rt = window((1400., 1000.), &calls, |op, p| match op {
        Op::ProjectRegister => Some(
            json!({"result":{"projectId": p["projectId"], "name":p["name"], "roots":p["roots"],"generation":14,"noop":false}}),
        ),
        Op::ProjectSetDomain => Some(
            json!({"code":"operator_declined","detail":null,"message":"the operator declined this write at the prompt"}),
        ),
        _ => None,
    });
    press(&mut rt, "projects-workspace:wk-studio");
    press(&mut rt, "projects-button-project-add");
    assert!(top_of(&rt, rules::folder_kind(true).reason).is_none());
    press(&mut rt, "projects-button-choose");
    rt.resolve_file_dialog(Some(folder.clone())).unwrap();
    until(&mut rt, |rt| {
        top_of(rt, rules::folder_kind(true).reason).is_some()
    });
    assert!(top_of(&rt, "Software engineering").is_some());
    crate::gate::take_authorized();
    press(&mut rt, "projects-button-add");
    let words = format!(
        "Added {name}, but its kind wasn\u{2019}t set: {} Change it on the project\u{2019}s Kind row.",
        Failure::Refusal("operator_declined".into()).words()
    );
    until(&mut rt, |rt| top_of(rt, &words).is_some());
    let writes = calls.writes();
    let ops: Vec<Op> = writes.iter().map(|(op, _)| *op).collect();
    assert_eq!(ops, [Op::ProjectRegister, Op::ProjectSetDomain]);
    assert_eq!(
        writes[1].1["params"]["domain"],
        "@cortexkit/domain-software"
    );
    assert_eq!(
        writes[1].1["params"]["project_id"],
        writes[0].1["params"]["projectId"]
    );
    let passed = crate::gate::take_authorized();
    assert_eq!(passed.len(), 1, "one press authorises both writes");
    assert_eq!(passed[0].kind, "project.add");
    assert!(
        rect_of(&rt, "projects-button-add").is_none(),
        "the project is added; the form doesn't add it again"
    );
    std::fs::remove_dir_all(&folder).ok();
}

/// The kinds Entorhinal gives name themselves by the signed defaults list's
/// titles, with what each is for under it in the Kind menu; a kind with no
/// title keeps the app's own name for it.
#[test]
fn projects_kind_menu_names_each_kind_by_its_title_with_its_summary() {
    const TITLED: &str = include_str!("../../../fixtures/project-kinds-v1/with-display-text.json");
    let calls = Calls::default();
    let mut rt = window((1400., 1000.), &calls, |op, _| {
        (op == Op::ProjectKinds).then(|| {
            let rows: Vec<Value> = serde_json::from_str(TITLED).unwrap();
            rows[0]["reply"].clone()
        })
    });
    press(&mut rt, "projects-project:pj-atlas");
    until(&mut rt, |rt| {
        rect_of(rt, "projects-button-domain").is_some()
    });
    press(&mut rt, "projects-button-domain");
    until(&mut rt, |rt| {
        top_of(rt, "Project memory for software work.").is_some()
    });
    assert!(top_of(&rt, "Software engineering").is_some());
    assert!(top_of(&rt, "Research").is_some());
    assert!(top_of(&rt, rules::KINDS_NOT_YET).is_none());
}

/// Two projects of one name keep their places however the registry lists
/// them, so nothing moves when it is read again.
#[test]
fn projects_of_one_name_keep_their_order() {
    let mut s = App::new();
    let mut ids = |order: [&str; 3]| {
        let rows = order.map(|id| {
            let name = if id == "pj-c" {
                "Almanac"
            } else {
                "Field notes"
            };
            json!({"projectId": id, "name": name, "workspaceId": null})
        });
        let list = json!({"workspaces": [], "projects": rows});
        s.data.projects.registry = Some(serde_json::from_value(list).unwrap());
        let listed = projects(&s).unwrap().into_iter();
        listed.map(|(id, _)| id).collect::<Vec<_>>()
    };
    let first = ids(["pj-a", "pj-b", "pj-c"]);
    assert_eq!(first, ["pj-c", "pj-a", "pj-b"]);
    assert_eq!(ids(["pj-b", "pj-c", "pj-a"]), first);
}
